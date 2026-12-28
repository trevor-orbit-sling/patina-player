//! Music folders share the offline source namespace and FTS indices with server libraries.
mod paths;
mod projection;
mod tags;

use crate::{CancellationToken, Error, Library, Reader, Result};
use paths::{bytes, path};
use rayon::prelude::*;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, Metadata},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use walkdir::WalkDir;

pub const SOURCE_ID: &str = "local:";
const MAX_ART_BYTES: usize = 12 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Folder {
    pub id: i64,
    pub path: PathBuf,
    pub last_scan: Option<i64>,
    pub status: String,
    pub tracks: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub checked: usize,
    pub total: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScanReport {
    pub checked: usize,
    pub retagged: usize,
    pub skipped: usize,
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stamp {
    mtime: i64,
    size: i64,
}

impl Stamp {
    fn from(metadata: &Metadata) -> Self {
        Self {
            mtime: metadata.modified().map_or(0, unix_nanos),
            size: metadata.len() as i64,
        }
    }
}

/// Stored in existing libraries, so it must not change.
fn unix_nanos(time: SystemTime) -> i64 {
    let nanos = |duration: Duration| i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX);
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => nanos(after),
        Err(before) => -nanos(before.duration()),
    }
}

#[derive(Clone, Debug)]
pub struct LocalFile {
    pub path: PathBuf,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Record {
    stamp: Stamp,
    album: Option<String>,
    data: Option<String>,
    embedded: bool,
    cover: Option<String>,
    art_path: Option<Vec<u8>>,
}

impl Record {
    fn read(path: &Path, metadata: &Metadata, stamp: Stamp) -> Result<Self> {
        let Some(file) = tags::read(path, true) else {
            return Ok(Self {
                stamp,
                album: None,
                data: None,
                embedded: false,
                cover: None,
                art_path: None,
            });
        };
        let entry = tags::track(path, &file, metadata, stamp);
        Ok(Self {
            stamp,
            album: entry.track.album_id.clone(),
            data: Some(serde_json::to_string(&entry)?),
            embedded: tags::picture(&file).is_some_and(|pic| pic.data().len() <= MAX_ART_BYTES),
            cover: None,
            art_path: None,
        })
    }

    fn update_cover(&mut self, path: &Path, covers: &HashMap<PathBuf, Option<FolderCover>>) {
        let (cover, art_path) = if self.embedded {
            (Some(asset_id(path, self.stamp)), None)
        } else if let Some((id, art)) = path
            .parent()
            .and_then(|parent| covers.get(parent))
            .and_then(Option::as_ref)
        {
            (Some(id.clone()), Some(art.clone()))
        } else {
            (None, None)
        };
        self.cover = cover;
        self.art_path = art_path;
    }
}

type FolderCover = (String, Vec<u8>);

fn identity(kind: &str, parts: &[&[u8]]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.len().to_le_bytes());
        hash.update(part);
    }
    format!("local:{kind}:{:x}", hash.finalize())
}

fn asset_id(path: &Path, stamp: Stamp) -> String {
    identity(
        "cover",
        &[
            &bytes(path),
            &stamp.mtime.to_le_bytes(),
            &stamp.size.to_le_bytes(),
        ],
    )
}

fn check(cancel: &CancellationToken) -> Result<()> {
    if cancel.is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

impl Library {
    pub fn add_local_folder(&self, path: &Path) -> Result<Folder> {
        // Without the \\?\ prefix that Windows adds, unless the path needs it.
        let path = dunce::canonicalize(path)?;
        fs::read_dir(&path)?;
        let mut db = self.writer()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for folder in folders(&tx)? {
            if folder.path == path {
                return Ok(folder);
            }
            if folder.path.starts_with(&path) || path.starts_with(&folder.path) {
                return Err(Error::Io(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "This folder overlaps a music folder you already added.",
                )));
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO servers(id,address,username,info,options,source_kind)
             VALUES(?1,'','','{}','{}','local')",
            [SOURCE_ID],
        )?;
        tx.execute("INSERT INTO local_folders(path) VALUES(?)", [bytes(&path)])?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Folder {
            id,
            path,
            last_scan: None,
            status: String::new(),
            tracks: 0,
        })
    }

    pub fn remove_local_folder(&self, id: i64) -> Result<()> {
        let mut db = self.writer()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let albums = tx
            .prepare_cached(
                "SELECT DISTINCT album FROM local_files WHERE folder=? AND album IS NOT NULL",
            )?
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<BTreeSet<String>>>()?;
        delete_missing(&tx, id, None)?;
        tx.execute("DELETE FROM local_folders WHERE id=?", [id])?;
        projection::refresh(&tx, &albums, &CancellationToken::new())?;
        tx.commit()?;
        Ok(())
    }

    /// An empty list reconciles the whole folder. A watcher supplies only paths that
    /// changed, including a subtree for a moved directory or artwork replacement.
    pub fn scan_local(
        &self,
        folder: &Folder,
        paths: &[PathBuf],
        cancel: &CancellationToken,
        progress: impl Fn(Progress) + Sync,
    ) -> Result<ScanReport> {
        let scopes = compact_paths(&folder.path, paths);
        if !folder.path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "The music folder is unavailable. Reconnect it and rescan.",
            )
            .into());
        }
        let mut old = HashMap::new();
        let mut files = HashMap::new();
        let mut covers = HashMap::new();
        let db = self.reader()?.db;
        for scope in &scopes {
            check(cancel)?;
            old.extend(records(&db, folder.id, scope)?);
            for entry in WalkDir::new(scope)
                .follow_links(false)
                .follow_root_links(false)
                .into_iter()
                .filter_entry(|entry| !paths::in_system_dir(&folder.path, entry.path()))
            {
                check(cancel)?;
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error)
                        if error
                            .io_error()
                            .is_some_and(|err| err.kind() == io::ErrorKind::NotFound) =>
                    {
                        continue;
                    }
                    Err(error) => return Err(io::Error::from(error).into()),
                };
                if !entry.file_type().is_file() || !tags::supported(entry.path()) {
                    continue;
                }
                let file = entry.into_path();
                let Some(parent) = file.parent() else {
                    continue;
                };
                if !covers.contains_key(parent) {
                    covers.insert(parent.to_owned(), folder_cover(parent)?);
                }
                if let Some(metadata) = metadata(&file)? {
                    files.insert(file, metadata);
                }
            }
        }
        drop(db);
        let total = files.len();
        progress(Progress { checked: 0, total });
        let checked = AtomicUsize::new(0);
        let retagged = AtomicUsize::new(0);
        let skipped = AtomicUsize::new(0);
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(3)
            .thread_name(|id| format!("patina-tags-{id}"))
            .start_handler(|_| {
                // Only Linux applies this to one thread. On macOS it would slow the
                // whole process, audio included.
                #[cfg(target_os = "linux")]
                let _ = rustix::process::nice(10);
            })
            .build()
            .map_err(io::Error::other)?;
        let updates: Vec<_> = pool.install(|| {
            files
                .par_iter()
                .filter_map(|(path, metadata)| {
                    let result = (|| {
                        check(cancel)?;
                        let before = old.get(path);
                        let stamp = Stamp::from(metadata);
                        let mut after = match before.filter(|record| record.stamp == stamp) {
                            Some(record) => record.clone(),
                            None => {
                                retagged.fetch_add(1, Relaxed);
                                Record::read(path, metadata, stamp)?
                            }
                        };
                        if after.data.is_none() {
                            skipped.fetch_add(1, Relaxed);
                        } else {
                            after.update_cover(path, &covers);
                        }
                        Ok((before != Some(&after)).then_some((path, after)))
                    })();
                    let done = checked.fetch_add(1, Relaxed) + 1;
                    if done.is_multiple_of(64) || done == total {
                        progress(Progress {
                            checked: done,
                            total,
                        });
                    }
                    result.transpose()
                })
                .collect::<Result<_>>()
        })?;
        check(cancel)?;

        let deleted: Vec<_> = old
            .keys()
            .filter(|path| !files.contains_key(*path))
            .collect();
        let report = ScanReport {
            checked: total,
            retagged: retagged.load(Relaxed),
            skipped: skipped.load(Relaxed),
            changed: !updates.is_empty() || !deleted.is_empty(),
        };
        let mut db = self.writer()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut albums = BTreeSet::new();
        for path in deleted {
            check(cancel)?;
            albums.extend(old[path].album.clone());
            delete_missing(&tx, folder.id, Some(path))?;
        }
        for (path, record) in updates {
            check(cancel)?;
            albums.extend(old.get(path).and_then(|record| record.album.clone()));
            albums.extend(record.album.clone());
            if record.album.is_none() {
                delete_track(&tx, folder.id, path)?;
            }
            tx.prepare_cached(
                "INSERT INTO local_files VALUES(?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET mtime=excluded.mtime,size=excluded.size,
                     album=excluded.album,data=excluded.data,embedded=excluded.embedded,
                     cover=excluded.cover,art_path=excluded.art_path",
            )?
            .execute(params![
                identity("track", &[&bytes(path)]),
                folder.id,
                bytes(path),
                record.stamp.mtime,
                record.stamp.size,
                record.album,
                record.data,
                record.embedded,
                record.cover,
                record.art_path,
            ])?;
        }
        projection::refresh(&tx, &albums, cancel)?;
        let skipped = tx.query_row(
            "SELECT count(*) FROM local_files WHERE folder=? AND album IS NULL",
            [folder.id],
            |r| r.get::<_, i64>(0),
        )?;
        let status = if skipped == 0 {
            String::new()
        } else {
            format!("{skipped} unreadable")
        };
        tx.execute(
            "UPDATE local_folders SET last_scan=unixepoch(),status=?1 WHERE id=?2",
            params![status, folder.id],
        )?;
        check(cancel)?;
        tx.commit()?;
        Ok(report)
    }

    pub fn set_local_rating(&self, track: &str, rating: u8) -> Result<()> {
        let mut db = self.writer()?;
        let tx = db.transaction()?;
        let rating = (rating != 0).then_some(rating);
        if tx.execute(
            "UPDATE items SET rating=?1,data=json_set(data,'$.userRating',?1) WHERE server=?2 AND kind='track' AND id=?3",
            params![rating, SOURCE_ID, track],
        )? != 0
        {
            if let Some(rating) = rating {
                tx.execute("INSERT INTO local_ratings VALUES(?,?) ON CONFLICT(track) DO UPDATE SET rating=excluded.rating", params![track, rating])?;
            } else {
                tx.execute("DELETE FROM local_ratings WHERE track=?", [track])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

/// Watch events can overlap (a directory move and its descendants, for example).
fn compact_paths(root: &Path, paths: &[PathBuf]) -> Vec<PathBuf> {
    if paths.is_empty() {
        return vec![root.to_owned()];
    }
    let ordered: BTreeSet<_> = paths
        .iter()
        .filter(|path| path.starts_with(root) && !paths::in_system_dir(root, path))
        .map(|path| {
            if path != root && tags::is_cover(path) {
                path.parent().unwrap_or(root)
            } else {
                path
            }
        })
        .collect();
    ordered
        .iter()
        .filter(|path| {
            !path
                .ancestors()
                .skip(1)
                .any(|parent| ordered.contains(parent))
        })
        .map(|path| (*path).to_owned())
        .collect()
}

fn records(
    db: &rusqlite::Connection,
    folder: i64,
    scope: &Path,
) -> Result<HashMap<PathBuf, Record>> {
    let (lower, upper) = paths::descendants(scope);
    let mut stmt = db.prepare_cached(
        "SELECT path,mtime,size,album,data,embedded,cover,art_path FROM local_files
         WHERE folder=?1 AND (path=?2 OR (path>=?3 AND path<?4))",
    )?;
    Ok(stmt
        .query_map(params![folder, bytes(scope), lower, upper], |r| {
            Ok((
                path(r.get(0)?),
                Record {
                    stamp: Stamp {
                        mtime: r.get(1)?,
                        size: r.get(2)?,
                    },
                    album: r.get(3)?,
                    data: r.get(4)?,
                    embedded: r.get(5)?,
                    cover: r.get(6)?,
                    art_path: r.get(7)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

fn metadata(path: &Path) -> Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.file_type().is_file().then_some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn folder_cover(dir: &Path) -> Result<Option<FolderCover>> {
    let candidates = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut covers = Vec::new();
    for entry in candidates {
        let entry = entry?;
        let path = entry.path();
        if tags::is_cover(&path)
            && let Some(metadata) = metadata(&path)?
            && metadata.len() <= MAX_ART_BYTES as u64
        {
            covers.push((path, Stamp::from(&metadata)));
        }
    }
    covers.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    Ok(covers
        .first()
        .map(|(path, stamp)| (asset_id(path, *stamp), bytes(path).into_owned())))
}

fn delete_track(tx: &Transaction<'_>, folder: i64, path: &Path) -> Result<()> {
    tx.prepare_cached(
        "DELETE FROM items WHERE server=?1 AND kind='track' AND id=
        (SELECT id FROM local_files WHERE folder=?2 AND path=?3)",
    )?
    .execute(params![SOURCE_ID, folder, bytes(path)])?;
    Ok(())
}

fn delete_missing(tx: &Transaction<'_>, folder: i64, path: Option<&PathBuf>) -> Result<()> {
    if let Some(path) = path {
        delete_track(tx, folder, path)?;
        tx.prepare_cached("DELETE FROM local_files WHERE folder=? AND path=?")?
            .execute(params![folder, bytes(path)])?;
    } else {
        tx.execute(
            "DELETE FROM items WHERE server=? AND kind='track' AND id IN
            (SELECT id FROM local_files WHERE folder=?)",
            params![SOURCE_ID, folder],
        )?;
    }
    Ok(())
}

fn folders(db: &rusqlite::Connection) -> Result<Vec<Folder>> {
    Ok(db
        .prepare(
            "SELECT id,path,last_scan,status,(SELECT count(*) FROM local_files
        WHERE folder=f.id AND album IS NOT NULL) FROM local_folders f ORDER BY id",
        )?
        .query_map([], |r| {
            Ok(Folder {
                id: r.get(0)?,
                path: path(r.get(1)?),
                last_scan: r.get(2)?,
                status: r.get(3)?,
                tracks: r.get::<_, i64>(4)? as usize,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

impl Reader {
    pub fn local_rating(&self, track: &str) -> Result<u8> {
        Ok(self
            .db
            .query_row(
                "SELECT rating FROM local_ratings WHERE track=?",
                [track],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    pub fn local_folders(&self) -> Result<Vec<Folder>> {
        folders(&self.db)
    }

    pub fn local_file(&self, id: &str) -> Result<Option<LocalFile>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT path,mtime,size FROM local_files WHERE id=? AND album IS NOT NULL",
            )?
            .query_row([id], |r| {
                Ok(LocalFile {
                    path: path(r.get(0)?),
                    revision: format!("{id}:{}:{}", r.get::<_, i64>(1)?, r.get::<_, i64>(2)?),
                })
            })
            .optional()?)
    }

    pub fn local_cover(&self, id: &str) -> Result<Option<Vec<u8>>> {
        type CoverRow = (Vec<u8>, Option<Vec<u8>>);
        let file: Option<CoverRow> = self
            .db
            .prepare_cached("SELECT path,art_path FROM local_files WHERE cover=? LIMIT 1")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((audio, art)) = file else {
            return Ok(None);
        };
        if let Some(art) = art {
            return read_small(&path(art), MAX_ART_BYTES);
        }
        Ok(tags::read(&path(audio), false)
            .as_ref()
            .and_then(tags::picture)
            .filter(|picture| picture.data().len() <= MAX_ART_BYTES)
            .map(|picture| picture.data().to_vec()))
    }
}

pub fn read_small(path: &Path, limit: usize) -> Result<Option<Vec<u8>>> {
    let Some(metadata) = metadata(path)? else {
        return Ok(None);
    };
    if metadata.len() > limit as u64 {
        return Ok(None);
    }
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    Ok((data.len() <= limit).then_some(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_times_are_signed_unix_nanoseconds() {
        let offset = Duration::new(1_700_000_000, 123_456_700);
        assert_eq!(unix_nanos(UNIX_EPOCH + offset), 1_700_000_000_123_456_700);
        assert_eq!(unix_nanos(UNIX_EPOCH - offset), -1_700_000_000_123_456_700);

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let file = tempfile::NamedTempFile::new().unwrap();
            for time in [UNIX_EPOCH + offset, UNIX_EPOCH - offset] {
                file.as_file().set_modified(time).unwrap();
                let metadata = file.as_file().metadata().unwrap();
                assert_eq!(
                    Stamp::from(&metadata).mtime,
                    metadata.mtime() * 1_000_000_000 + metadata.mtime_nsec()
                );
            }
        }
    }

    /// Existing libraries refer to tracks by these IDs.
    #[test]
    #[cfg(unix)]
    fn track_ids_stay_the_same() {
        let id = |path: &[u8]| identity("track", &[&bytes(&self::path(path.into()))]);
        assert_eq!(
            id(b"/music/a.mp3"),
            "local:track:129e2a0cdd2717af528d93cfadd95065e4ff8176f18d4be3a0a14deeb95062e9"
        );
        assert_eq!(
            id(b"/music/\xff.mp3"),
            "local:track:26e1d83b2ac3008e6653d632d706ddbed22af43d5f66569e0f2f7f31e5cff30e"
        );
    }
}
