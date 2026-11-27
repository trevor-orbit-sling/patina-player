//! Offline-first information for artist and album popovers.
use crate::{App, Event, covers};
use crate::{
    library::{Track, tracks_for_queue},
    server::{Failure, blocking},
};
use pp_subsonic::{PlainInfo, TextLink};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

const TTL: u64 = 7 * 24 * 60 * 60;
#[derive(Clone)]
pub(crate) struct InfoCache {
    dir: PathBuf,
    pending: Arc<Mutex<HashSet<String>>>,
}
impl InfoCache {
    pub fn new(path: &Path) -> Self {
        Self {
            dir: path.join("info"),
            pending: Arc::default(),
        }
    }
}
fn key(server: &str, kind: &str, id: &str) -> String {
    let mut h = Sha256::new();
    for x in [server, kind, id] {
        h.update((x.len() as u64).to_be_bytes());
        h.update(x.as_bytes());
    }
    format!("{:x}", h.finalize())
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    fetched_at: u64,
    text: PlainInfo,
    music_brainz_id: Option<String>,
    last_fm_url: Option<String>,
    image: bool,
    similar: Vec<Similar>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Similar {
    id: String,
    name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarArtist {
    pub id: Option<String>,
    pub name: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: String,
    pub name: String,
    pub album_count: i64,
    pub track_count: i64,
    pub year: Option<i64>,
    pub first_year: Option<i64>,
    pub last_year: Option<i64>,
    pub duration_secs: i64,
    pub formats: Vec<String>,
    pub cover_id: Option<String>,
    pub paragraphs: Vec<String>,
    pub links: Vec<TextLink>,
    pub music_brainz_id: Option<String>,
    #[serde(skip)]
    pub image: Option<InfoImage>,
    pub similar_artists: Vec<SimilarArtist>,
    pub loading: bool,
    pub stale: bool,
}
/// An account-scoped reference to a cached artist image.
#[derive(Clone)]
pub struct InfoImage {
    key: String,
    server: String,
    pub revision: u64,
}

impl InfoImage {
    pub fn cache_key(&self) -> &str {
        &self.key
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoEvent {
    pub kind: String,
    pub id: String,
    pub server_id: String,
    pub error: Option<Failure>,
}
fn needs_refresh(value: Option<&Stored>, time: u64) -> bool {
    value.is_none_or(|v| v.fetched_at > time || time.saturating_sub(v.fetched_at) >= TTL)
}
fn read_cache(dir: &Path, k: &str) -> Option<Stored> {
    serde_json::from_slice(&fs::read(dir.join(format!("{k}.json"))).ok()?).ok()
}
fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().expect("cache path");
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    file.persist(path)?;
    Ok(())
}

fn facts(
    db: &rusqlite::Connection,
    server: &str,
    kind: &str,
    id: &str,
    cached: Option<Stored>,
    loading: bool,
) -> Result<Info, Failure> {
    type FactRow = (String, Option<String>, Option<i64>, i64, i64, i64);
    let row: Option<FactRow> = db.query_row(
        "SELECT i.title,COALESCE(i.cover,(SELECT t.cover FROM items t WHERE i.kind='album' AND t.server=i.server AND t.kind='track' AND t.parent=i.id AND t.cover IS NOT NULL LIMIT 1)),json_extract(i.data,'$.year'),\n        CASE WHEN i.kind='artist' THEN (SELECT count(*) FROM credits c JOIN items x ON x.rowid=c.item WHERE c.artist_id=i.id AND c.role='album' AND x.server=i.server AND x.kind='album') ELSE 0 END,\n        CASE WHEN i.kind='artist' THEN (SELECT count(*) FROM credits c JOIN items x ON x.rowid=c.item WHERE c.artist_id=i.id AND c.role='track' AND x.server=i.server AND x.kind='track') ELSE (SELECT count(*) FROM items x WHERE x.server=i.server AND x.kind='track' AND x.parent=i.id) END,\n        CASE WHEN i.kind='artist' THEN COALESCE((SELECT sum(x.duration) FROM credits c JOIN items x ON x.rowid=c.item WHERE c.artist_id=i.id AND c.role='track' AND x.server=i.server AND x.kind='track'),0) ELSE COALESCE((SELECT sum(x.duration) FROM items x WHERE x.server=i.server AND x.kind='track' AND x.parent=i.id),0) END\n        FROM items i WHERE i.server=?1 AND i.kind=?2 AND i.id=?3", params![server,kind,id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
    let (name, cover_id, year, album_count, track_count, duration_secs) =
        row.ok_or_else(|| Failure::new("missing", "That item is no longer in the library."))?;
    let mut stmt = db.prepare("SELECT DISTINCT upper(json_extract(x.data,'$.suffix')) FROM items x WHERE x.server=?1 AND x.kind='track' AND ((?2='album' AND x.parent=?3) OR (?2='artist' AND EXISTS (SELECT 1 FROM credits c WHERE c.item=x.rowid AND c.role='track' AND c.artist_id=?3))) AND json_extract(x.data,'$.suffix') IS NOT NULL ORDER BY 1")?;
    let formats = stmt
        .query_map(params![server, kind, id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let (first_year, last_year): (Option<i64>, Option<i64>) = db.query_row("SELECT min(json_extract(x.data,'$.year')),max(json_extract(x.data,'$.year')) FROM items x WHERE x.server=?1 AND x.kind='track' AND ((?2='album' AND x.parent=?3) OR (?2='artist' AND EXISTS (SELECT 1 FROM credits c WHERE c.item=x.rowid AND c.role='track' AND c.artist_id=?3)))", params![server, kind, id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let stale = cached.is_some() && needs_refresh(cached.as_ref(), now());
    let stored = cached.unwrap_or_default();
    let similar_artists = stored.similar.into_iter().map(|artist| -> Result<_, Failure> {
        let exact: Option<String> = db.query_row("SELECT id FROM items WHERE server=?1 AND kind='artist' AND id=?2", params![server, artist.id], |r| r.get(0)).optional()?;
        let local = if exact.is_some() { exact } else {
            db.query_row("SELECT CASE WHEN count(*)=1 THEN min(id) ELSE NULL END FROM items WHERE server=?1 AND kind='artist' AND title=?2 COLLATE NOCASE", params![server, artist.name], |r| r.get(0))?
        };
        Ok(SimilarArtist { id: local, name: artist.name })
    }).collect::<Result<Vec<_>, _>>()?;
    let mut links = stored.text.links;
    if let Some(url) = stored
        .last_fm_url
        .filter(|url| pp_subsonic::allowed_external_url(url))
        && !links.iter().any(|link| link.url == url)
    {
        links.push(TextLink {
            label: "Last.fm".into(),
            url,
        });
    }
    if let Some(mbid) = stored
        .music_brainz_id
        .as_ref()
        .filter(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
    {
        links.push(TextLink {
            label: "MusicBrainz".into(),
            url: format!("https://musicbrainz.org/{kind}/{mbid}"),
        });
    }
    Ok(Info {
        id: id.into(),
        name,
        album_count,
        track_count,
        year,
        first_year,
        last_year,
        duration_secs,
        formats,
        cover_id,
        paragraphs: stored.text.paragraphs,
        links,
        music_brainz_id: stored.music_brainz_id,
        image: stored.image.then(|| InfoImage {
            key: key(server, kind, id),
            server: server.to_owned(),
            revision: stored.fetched_at,
        }),
        similar_artists,
        loading,
        stale,
    })
}

fn refresh(app: App, server: String, kind: String, id: String, cache: InfoCache, k: String) {
    {
        let mut pending = cache.pending.lock().unwrap();
        if !pending.insert(k.clone()) {
            return;
        }
    }
    tokio::spawn(async move {
        let result: Result<(), Failure> = async {
            let (active, client) = app.core.accounts.client().await?;
            if active != server {
                return Err(Failure::new("server-changed", "The music server changed."));
            }
            let (text, mbid, lastfm, image, similar) = if kind == "artist" {
                let data = client.get_artist_info2(&id).await?;
                (
                    data.biography,
                    data.music_brainz_id,
                    data.last_fm_url,
                    data.large_image_url
                        .or(data.medium_image_url)
                        .or(data.small_image_url),
                    data.similar_artist
                        .into_iter()
                        .map(|a| Similar {
                            id: a.id,
                            name: a.name,
                        })
                        .collect(),
                )
            } else {
                let data = client.get_album_info2(&id).await?;
                (
                    data.notes,
                    data.music_brainz_id,
                    data.last_fm_url,
                    None,
                    Vec::new(),
                )
            };
            let image = if let Some(url) = image {
                match client.info_image(&url).await {
                    Ok(bytes) => write_atomic(&cache.dir.join(format!("{k}.png")), &bytes).is_ok(),
                    Err(_) => false,
                }
            } else {
                false
            };
            let stored = Stored {
                fetched_at: now(),
                text: pp_subsonic::sanitize_info(&text),
                music_brainz_id: mbid,
                last_fm_url: lastfm,
                image,
                similar,
            };
            let bytes = serde_json::to_vec(&stored)
                .map_err(|_| Failure::new("info-cache", "Could not cache information."))?;
            write_atomic(&cache.dir.join(format!("{k}.json")), &bytes)
                .map_err(|_| Failure::new("info-cache", "Could not cache information."))?;
            Ok(())
        }
        .await;
        cache.pending.lock().unwrap().remove(&k);
        app.publish(Event::InfoUpdated(InfoEvent {
            kind,
            id,
            server_id: server,
            error: result.err(),
        }));
    });
}
async fn get_info(app: &App, kind: &'static str, id: String) -> Result<Info, Failure> {
    let server = app
        .core
        .accounts
        .id()
        .ok_or_else(|| Failure::new("signed-out", "Connect a music server first."))?;
    let cache = app.core.info_cache.clone();
    let key = key(&server, kind, &id);
    let reader = app.clone();
    let (info, id, server, key) = blocking(move || {
        let db = reader.core.mirror.open()?;
        let (stored, needs) = if server == pp_library::local::SOURCE_ID {
            let mbid = db.query_row(
                "SELECT json_extract(data,'$.musicBrainzId') FROM items WHERE server=? AND kind=? AND id=?",
                params![server, kind, id], |row| row.get::<_, Option<String>>(0),
            ).optional()?.flatten();
            (Some(Stored { music_brainz_id: mbid, fetched_at: now(), ..Stored::default() }), false)
        } else {
            let stored = read_cache(&reader.core.info_cache.dir, &key);
            let needs = needs_refresh(stored.as_ref(), now());
            (stored, needs)
        };
        Ok((
            facts(&db, &server, kind, &id, stored, needs)?,
            id,
            server,
            key,
        ))
    })
    .await?;
    if info.loading {
        refresh(app.clone(), server, kind.into(), id, cache, key);
    }
    Ok(info)
}

async fn local_tracks(app: App, server: String, ids: Vec<String>) -> Result<Vec<Track>, Failure> {
    blocking(move || {
        let db = app.core.mirror.open()?;
        Ok(tracks_for_queue(&db, &server, ids)?
            .into_iter()
            .flatten()
            .map(|(track, _)| track)
            .collect())
    })
    .await
}

fn open_external(url: String) -> Result<(), Failure> {
    if !pp_subsonic::allowed_external_url(&url) {
        return Err(Failure::new(
            "external-url",
            "This link is not an allowed reference site.",
        ));
    }
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|_| Failure::new("external-url", "Could not open the link."))?;
    Ok(())
}

impl crate::InfoApi<'_> {
    pub async fn image_bytes(&self, image: &InfoImage) -> Result<Vec<u8>, Failure> {
        if self.0.core.accounts.id().as_deref() != Some(image.server.as_str()) {
            return Err(Failure::new("server-changed", "The music server changed."));
        }
        self.cached_image_bytes(image.cache_key()).await
    }

    pub async fn image_rgba(
        &self,
        image: &InfoImage,
        size: u32,
    ) -> Result<covers::RgbaImage, Failure> {
        let permit = self.0.core.covers.decode_slot(size).await?;
        let bytes = self.image_bytes(image).await?;
        blocking(move || {
            let _permit = permit;
            covers::rgba(bytes, size)
        })
        .await
    }

    /// Resolve an opaque cache key from a local image protocol request.
    #[doc(hidden)]
    pub async fn cached_image_bytes(&self, key: &str) -> Result<Vec<u8>, Failure> {
        let missing = || Failure::new("info-image", "That artist image is unavailable.");
        if key.len() != 64 || !key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(missing());
        }
        let path = self.0.core.info_cache.dir.join(format!("{key}.png"));
        blocking(move || fs::read(path).map_err(|_| missing())).await
    }

    pub fn open_external(&self, url: String) -> Result<(), Failure> {
        open_external(url)
    }

    pub async fn artist(&self, artist_id: String) -> Result<Info, Failure> {
        let app = self.0;
        get_info(app, "artist", artist_id).await
    }

    pub async fn album(&self, album_id: String) -> Result<Info, Failure> {
        let app = self.0;
        get_info(app, "album", album_id).await
    }

    pub async fn artist_top_songs(
        &self,
        artist_id: String,
        count: u32,
    ) -> Result<Vec<Track>, Failure> {
        let app = self.0;
        let server = app
            .core
            .accounts
            .id()
            .ok_or_else(|| Failure::new("signed-out", "Connect a music server first."))?;
        if server == pp_library::local::SOURCE_ID {
            return Ok(app
                .library()
                .tracks(Some(crate::library::Browse {
                    limit: Some(count),
                    filter: crate::library::Filter {
                        artist_id: Some(artist_id),
                        ..Default::default()
                    },
                    ..Default::default()
                }))
                .await?
                .items);
        }
        let name: String = app
            .core
            .mirror
            .open()?
            .query_row(
                "SELECT title FROM items WHERE server=? AND kind='artist' AND id=?",
                params![server, artist_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Failure::new("missing", "That artist is no longer in the library."))?;
        let (active, client) = app.core.accounts.client().await?;
        if active != server {
            return Err(Failure::new("server-changed", "The music server changed."));
        }
        let ids = client
            .get_top_songs(&name, count)
            .await?
            .into_iter()
            .map(|t| t.id)
            .collect();
        local_tracks(app.clone(), server, ids).await
    }

    pub async fn similar_songs(&self, track_id: String, count: u32) -> Result<Vec<Track>, Failure> {
        let app = self.0;
        if app.core.accounts.is_local() {
            return Ok(Vec::new());
        }
        let (server, client) = app.core.accounts.client().await?;
        let ids = client
            .get_similar_songs2(&track_id, count)
            .await?
            .into_iter()
            .map(|t| t.id)
            .collect();
        local_tracks(app.clone(), server, ids).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_is_scoped_and_expires() {
        let tmp = tempfile::tempdir().unwrap();
        let a = key("one", "artist", "x");
        assert_ne!(a, key("two", "artist", "x"));
        assert_ne!(a, key("one", "album", "x"));
        let data = Stored {
            fetched_at: now() - TTL,
            ..Default::default()
        };
        write_atomic(
            &tmp.path().join(format!("{a}.json")),
            &serde_json::to_vec(&data).unwrap(),
        )
        .unwrap();
        let cached = read_cache(tmp.path(), &a).unwrap();
        assert!(needs_refresh(Some(&cached), now()));
        assert!(!needs_refresh(Some(&cached), cached.fetched_at + TTL - 1));
        assert!(needs_refresh(Some(&cached), cached.fetched_at - 1));
        assert!(needs_refresh(None, now()));
        assert!(read_cache(tmp.path(), "missing").is_none());
    }
    #[test]
    fn facts_use_mirror_and_map_only_unambiguous_similar_artists() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(r#"CREATE TABLE items(server TEXT,kind TEXT,id TEXT,title TEXT,cover TEXT,data TEXT,parent TEXT,duration INTEGER); CREATE TABLE credits(item INTEGER,role TEXT,artist_id TEXT); INSERT INTO items VALUES('s','artist','a','Artist',NULL,'{}',NULL,NULL),('s','artist','b','Other',NULL,'{}',NULL,NULL),('s','album','z','Album',NULL,'{"year":2021}',NULL,NULL),('s','track','t','Song',NULL,'{"year":2021,"suffix":"flac"}','z',120); INSERT INTO credits VALUES(3,'album','a'),(4,'track','a');"#).unwrap();
        let stored = Stored {
            fetched_at: now(),
            similar: vec![
                Similar {
                    id: "remote".into(),
                    name: "Other".into(),
                },
                Similar {
                    id: "unknown".into(),
                    name: "Absent".into(),
                },
            ],
            ..Default::default()
        };
        let artist = facts(&db, "s", "artist", "a", Some(stored), false).unwrap();
        assert_eq!(
            (artist.album_count, artist.track_count, artist.duration_secs),
            (1, 1, 120)
        );
        assert_eq!(artist.first_year, Some(2021));
        assert_eq!(artist.formats, ["FLAC"]);
        assert_eq!(artist.similar_artists[0].id.as_deref(), Some("b"));
        assert_eq!(artist.similar_artists[1].id, None);
        let album = facts(&db, "s", "album", "z", None, true).unwrap();
        assert_eq!(
            (album.year, album.track_count, album.duration_secs),
            (Some(2021), 1, 120)
        );
        assert!(album.loading);
    }
}
