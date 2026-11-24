use crate::{
    store::{Batch, revision},
    *,
};
use futures_util::{StreamExt, TryStreamExt, stream};
use rusqlite::OptionalExtension;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    sync::Arc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
type Revisions = HashMap<(String, String), Vec<u8>>;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Progress {
    pub albums_seen: usize,
    pub albums_fetched: usize,
    pub tracks_fetched: usize,
    pub tracks_compared: usize,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SyncReport {
    pub progress: Progress,
    pub deleted_albums: usize,
    pub finished_at: i64,
}

/// A detail can change without a corresponding change in an older server's album list.
/// RefreshAll is also available for servers that do not expose a change feed.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum SyncMode {
    #[default]
    Incremental,
    /// Compare all song tags in bulk on OpenSubsonic, including track ratings.
    AuditTracks,
    RefreshAll,
}

impl Library {
    async fn database<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let lib = self.clone();
        tokio::task::spawn_blocking(move || work(&mut lib.writer()?))
            .await
            .map_err(|_| Error::Worker)?
    }
    async fn batch(
        &self,
        lease: &Arc<File>,
        server: &str,
        work: impl FnOnce(&mut Batch<'_, '_>) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let server = server.to_owned();
        // Keep the lease if the calling task is aborted while SQLite is committing.
        let lease = Arc::clone(lease);
        self.database(move |db| {
            let _lease = lease;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut batch = Batch::new(&tx, &server);
            work(&mut batch)?;
            batch.finish()?;
            tx.commit()?;
            Ok(())
        })
        .await
    }
    /// Every album is an atomic update. A failed or interrupted enumeration never
    /// prunes unseen IDs or advances last_sync. Completed batches are safe to reuse.
    pub async fn sync(
        &self,
        server: &str,
        client: &Client,
        mode: SyncMode,
        cancel: &CancellationToken,
        mut progress: impl FnMut(Progress) + Send,
    ) -> Result<SyncReport> {
        let mut phase = Instant::now();
        let path = self.path.with_added_extension("sync-lock");
        let lock = Arc::new(
            File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(path)?,
        );
        match lock.try_lock() {
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => return Err(Error::Busy),
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let account = server.to_owned();
        let addr = client.server_address();
        let user = client.username().to_owned();
        let (mut previous, state) = self
            .database(move |db| {
                let state = db.query_row(
                    "SELECT index_modified,scan_stamp,audited_at,info FROM servers WHERE id=? AND address=? AND username=?",
                    params![account, addr, user],
                    |r| Ok((r.get::<_,Option<i64>>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<i64>>(2)?,r.get::<_,String>(3)?)),
                )?;
                let revisions = db
                    .prepare("SELECT kind,id,revision FROM items WHERE server=? AND kind!='track'")?
                    .query_map([account], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
                    .collect::<rusqlite::Result<Revisions>>()?;
                Ok((revisions, state))
            })
            .await?;
        let (watermark, last_scan, audited_at, info) = state;
        let info: ServerInfo = serde_json::from_str(&info)?;
        let mut stats = Progress {
            albums_seen: 0,
            albums_fetched: 0,
            tracks_fetched: 0,
            tracks_compared: 0,
        };
        progress(stats);
        // Only race cancellation against network I/O. Always join an in-flight SQL batch before releasing the lock.
        macro_rules! fetch {
            ($request:expr) => {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(Error::Cancelled),
                    response = $request => response?,
                }
            };
        }
        tracing::info!(
            phase = "load",
            duration_ms = phase.elapsed().as_millis(),
            "sync phase complete"
        );
        phase = Instant::now();
        let index = fetch!(client.get_indexes(watermark.unwrap_or(0)));
        let (artists, genres, playlists, stars) = fetch!(async {
            tokio::try_join!(
                client.get_artists(),
                client.get_genres(),
                client.get_playlists(),
                client.get_starred2()
            )
        });
        tracing::info!(
            phase = "metadata",
            artists = artists.len(),
            genres = genres.len(),
            playlists = playlists.len(),
            duration_ms = phase.elapsed().as_millis(),
            "sync phase complete"
        );
        phase = Instant::now();
        let mut changed_artists = Vec::new();
        let mut changed_genres = Vec::new();
        for mut a in artists {
            // Navidrome emits roles from a set in a different order on each request.
            a.roles.sort_unstable();
            let rev = revision(&a)?;
            if previous.remove(&("artist".into(), a.id.clone())).as_ref() != Some(&rev) {
                changed_artists.push((a, rev));
            }
        }
        for g in genres {
            let rev = revision(&g)?;
            if previous.remove(&("genre".into(), g.value.clone())).as_ref() != Some(&rev) {
                changed_genres.push((g, rev));
            }
        }
        self.batch(&lock, server, move |b| {
            for (a, r) in changed_artists {
                b.artist(&a, &r)?;
            }
            for (g, r) in changed_genres {
                b.genre(&g, &r)?;
            }
            Ok(())
        })
        .await?;
        let stars = StarSnapshot::from(stars);
        let track_stars = stars.tracks.clone();
        let account = server.to_owned();
        let mut dirty = self
            .database(move |db| changed_stars(db, &account, track_stars))
            .await?;
        let mut scan = None;
        if info.ping.server_type.as_deref() == Some("navidrome") {
            let status = fetch!(async {
                match client.get_scan_status().await {
                    Ok(s) => Ok(Some(s)),
                    Err(
                        pp_subsonic::Error::Server { code: 0 | 404, .. }
                        | pp_subsonic::Error::Auth(50 | 403),
                    ) => Ok(None),
                    Err(e) => Err(e),
                }
            });
            if let Some(status) = status {
                if status.scanning {
                    return Err(Error::Inconsistent("server scan in progress; retry sync"));
                }
                scan = status.last_scan;
            }
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let open = info.ping.open_subsonic == Some(true);
        let first = previous.keys().all(|(kind, _)| kind != "album");
        let audit = !first
            && mode != SyncMode::RefreshAll
            && open
            && (mode == SyncMode::AuditTracks
                || scan != last_scan
                || (scan.is_none() && index.last_modified != watermark)
                || audited_at.is_none_or(|last| now.saturating_sub(last) >= 86400));
        if audit {
            dirty.extend(fetch!(self.changed_tracks(server, client, |n| {
                stats.tracks_compared = n;
                progress(stats);
            })));
        }
        tracing::info!(
            phase = "audit",
            tracks = stats.tracks_compared,
            duration_ms = phase.elapsed().as_millis(),
            "sync phase complete"
        );
        phase = Instant::now();
        let force_all = mode == SyncMode::RefreshAll || (mode == SyncMode::AuditTracks && !open);
        let audited = if first || audit || force_all {
            Some(now)
        } else {
            audited_at
        };
        let mut ids = HashSet::new();
        loop {
            let offset = u32::try_from(stats.albums_seen)
                .map_err(|_| Error::Inconsistent("album offset overflow"))?;
            let page = fetch!(client.get_album_list2("alphabeticalByName", 500, offset));
            let size = page.len();
            if size == 0 {
                break;
            }
            let mut changed = Vec::new();
            for a in page {
                if !ids.insert(a.id.clone()) {
                    return Err(Error::Inconsistent(
                        "album list changed during enumeration; retry sync",
                    ));
                }
                let r = revision(&a)?;
                let prior = previous.remove(&("album".into(), a.id.clone()));
                if force_all || prior.as_ref() != Some(&r) || dirty.contains(&a.id) {
                    changed.push((a.id, r));
                }
            }
            let mut details = stream::iter(changed)
                .map(|(id, r)| async move {
                    let album = client.get_album(&id).await?;
                    if album.id != id {
                        return Err(Error::Inconsistent("wrong album ID in response"));
                    }
                    Ok((album, r))
                })
                .buffer_unordered(8)
                .try_chunks(48);
            while let Some(chunk) = tokio::select! {biased;_=cancel.cancelled()=>return Err(Error::Cancelled),result=details.next()=>result}
            {
                let chunk = chunk.map_err(|e| e.1)?;
                stats.albums_fetched += chunk.len();
                stats.tracks_fetched += chunk.iter().map(|(a, _)| a.song.len()).sum::<usize>();
                self.batch(&lock, server, move |b| {
                    for (a, r) in chunk {
                        b.album(a, &r)?;
                    }
                    Ok(())
                })
                .await?;
                progress(stats);
            }
            stats.albums_seen += size;
            progress(stats);
            // A server may cap the requested page size. Enumerate to an empty page.
        }
        tracing::info!(
            phase = "albums",
            albums = stats.albums_seen,
            fetched = stats.albums_fetched,
            tracks = stats.tracks_fetched,
            duration_ms = phase.elapsed().as_millis(),
            "sync phase complete"
        );
        phase = Instant::now();
        for p in playlists {
            let rev = revision(&p)?;
            if previous.remove(&("playlist".into(), p.id.clone())).as_ref() != Some(&rev)
                || mode == SyncMode::RefreshAll
                || p.changed.is_none()
            {
                let detail = fetch!(client.get_playlist(&p.id));
                if detail.id != p.id {
                    return Err(Error::Inconsistent("wrong playlist ID in response"));
                }
                self.batch(&lock, server, move |b| b.playlist(detail, &rev))
                    .await?;
            }
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        tracing::info!(
            phase = "playlists",
            duration_ms = phase.elapsed().as_millis(),
            "sync phase complete"
        );
        phase = Instant::now();
        let deleted_albums = previous.keys().filter(|(k, _)| k == "album").count();
        // Offset-based pages can skip a surviving album if a concurrent scan
        // removes an earlier one. Confirm the generation before pruning.
        if deleted_albums > 0 {
            let changed = if let Some(original) = &scan {
                let end = fetch!(client.get_scan_status());
                end.scanning || end.last_scan.as_ref() != Some(original)
            } else if let Some(original) = index.last_modified {
                fetch!(client.get_indexes(original))
                    .last_modified
                    .is_some_and(|end| end != original)
            } else {
                false
            };
            if changed {
                return Err(Error::Inconsistent(
                    "server library changed during enumeration; retry sync",
                ));
            }
        }
        let finished_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        self.batch(&lock, server, move |b| {
            for (kind, id) in previous.into_keys() {
                b.delete(&kind, &id)?;
            }
            stars.reconcile(b)?;
            b.tx.execute("UPDATE servers SET index_modified=?,last_sync=?,scan_stamp=?,audited_at=? WHERE id=?",
                params![index.last_modified.or(watermark),finished_at,scan,audited,b.server])?;
            Ok(())
        })
        .await?;
        tracing::info!(
            phase = "reconcile",
            deleted_albums,
            duration_ms = phase.elapsed().as_millis(),
            "sync phase complete"
        );
        Ok(SyncReport {
            progress: stats,
            deleted_albums,
            finished_at,
        })
    }
    // OpenSubsonic's empty search enumerates songs without a separate getSong
    // per track. Compare one bounded page at a time on a blocking worker.
    async fn changed_tracks(
        &self,
        server: &str,
        client: &Client,
        mut compared: impl FnMut(usize) + Send,
    ) -> Result<HashSet<String>> {
        let mut albums = HashSet::new();
        let mut seen = HashSet::new();
        loop {
            let offset = u32::try_from(seen.len())
                .map_err(|_| Error::Inconsistent("song offset overflow"))?;
            let page = client.search3("", [0, 0, 500], [0, 0, offset]).await?.song;
            if page.is_empty() {
                break;
            }
            for t in &page {
                if !seen.insert(t.id.clone()) {
                    return Err(Error::Inconsistent(
                        "song list changed during enumeration; retry sync",
                    ));
                }
            }
            compared(seen.len());
            let account = server.to_owned();
            albums.extend(
                self.database(move |db| {
                    let mut query = db.prepare(
                        "SELECT data,parent FROM items WHERE server=? AND kind='track' AND id=?",
                    )?;
                    let mut dirty = HashSet::new();
                    for t in page {
                        let prior = query
                            .query_row(params![account, t.id], |r| {
                                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                            })
                            .optional()?;
                        let wire = serde_json::to_string(&t)?;
                        if prior.as_ref().is_none_or(|(data, _)| data != &wire) {
                            dirty.extend(t.album_id);
                            dirty.extend(prior.map(|(_, id)| id));
                        }
                    }
                    Ok(dirty)
                })
                .await?,
            );
        }
        let account = server.to_owned();
        albums.extend(
            self.database(move |db| {
                let mut missing = HashSet::new();
                let mut stmt =
                    db.prepare("SELECT id,parent FROM items WHERE server=? AND kind='track'")?;
                let rows = stmt.query_map([account], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (id, album) = row?;
                    if !seen.contains(&id) {
                        missing.insert(album);
                    }
                }
                Ok(missing)
            })
            .await?,
        );
        Ok(albums)
    }
}
fn changed_stars(
    db: &Connection,
    account: &str,
    tracks: Vec<(String, Option<String>, String)>,
) -> Result<HashSet<String>> {
    let mut stmt=db.prepare("SELECT id,parent,starred FROM items WHERE server=? AND kind='track' AND starred IS NOT NULL")?;
    let mut old = stmt
        .query_map([account], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, String>(1)?, r.get::<_, String>(2)?),
            ))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let mut changed = HashSet::new();
    for (id, album, stamp) in tracks {
        let prior = old.remove(&id);
        if prior.as_ref().is_none_or(|(_, date)| date != &stamp) {
            changed.extend(album);
        }
    }
    changed.extend(old.into_values().map(|(album, _)| album));
    Ok(changed)
}

// Some servers omit annotations on list responses. getStarred2 is authoritative,
// including removals. Keep the indexed fields and typed offline payload in step.
struct StarSnapshot {
    artists: Vec<(String, String)>,
    albums: Vec<(String, String)>,
    tracks: Vec<(String, Option<String>, String)>,
}
impl From<pp_subsonic::SearchResult> for StarSnapshot {
    fn from(response: pp_subsonic::SearchResult) -> Self {
        Self {
            artists: response
                .artist
                .into_iter()
                .map(|a| (a.id, a.starred.unwrap_or_default()))
                .collect(),
            albums: response
                .album
                .into_iter()
                .map(|a| (a.id, a.starred.unwrap_or_default()))
                .collect(),
            tracks: response
                .song
                .into_iter()
                .map(|t| (t.id, t.album_id, t.starred.unwrap_or_default()))
                .collect(),
        }
    }
}
impl StarSnapshot {
    fn reconcile(self, b: &Batch<'_, '_>) -> Result<()> {
        let tracks = self
            .tracks
            .into_iter()
            .map(|(id, _, date)| (id, date))
            .collect();
        let mut read = b.tx.prepare(
            "SELECT id,starred FROM items WHERE server=? AND kind=? AND starred IS NOT NULL",
        )?;
        let mut set=b.tx.prepare("UPDATE items SET starred=?1,data=json_set(data,'$.starred',?1) WHERE server=?2 AND kind=?3 AND id=?4")?;
        let mut clear=b.tx.prepare("UPDATE items SET starred=NULL,data=json_remove(data,'$.starred') WHERE server=? AND kind=? AND id=?")?;
        for (kind, entries) in [
            ("artist", self.artists),
            ("album", self.albums),
            ("track", tracks),
        ] {
            let mut old = read
                .query_map(params![b.server, kind], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<HashMap<_, _>>>()?;
            for (id, stamp) in entries {
                if old.remove(&id).as_ref() != Some(&stamp) {
                    set.execute(params![stamp, b.server, kind, id])?;
                }
            }
            for id in old.into_keys() {
                clear.execute(params![b.server, kind, id])?;
            }
        }
        Ok(())
    }
}
