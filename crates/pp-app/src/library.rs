//! Paged, offline UI projections of the mirror. FTS ranking and the sync writer stay in pp-library.
use crate::App;
use crate::server::{Failure, blocking};
pub use pp_library::{HistoryKind, Kind};
use pp_library::{Item, Shelf};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Params, Row, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone)]
pub(crate) struct Mirror(PathBuf);

impl Mirror {
    pub fn new(config_dir: &Path) -> Self {
        Self(config_dir.join("library.sqlite"))
    }

    fn writer(&self) -> Result<Connection, Failure> {
        let conn = Connection::open(&self.0)?;
        conn.busy_timeout(std::time::Duration::from_secs(8))?;
        Ok(conn)
    }

    pub fn favourite(&self, server: &str, track: &str, favourite: bool) -> Result<(), Failure> {
        let conn = self.writer()?;
        let changed = conn.execute(
            "INSERT INTO patina_track_favourites (server,track,favourite)
            SELECT server,id,?3 FROM items WHERE server=?1 AND id=?2 AND kind='track'
            ON CONFLICT(server,track) DO UPDATE SET favourite=excluded.favourite",
            params![server, track, favourite],
        )?;
        if changed == 0 {
            return Err(Failure::new(
                "track-missing",
                "That track is no longer in the library.",
            ));
        }
        Ok(())
    }

    pub fn open(&self) -> Result<Connection, Failure> {
        let conn = Connection::open_with_flags(&self.0, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.create_scalar_function(
            "patina_fold",
            1,
            rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(fold(ctx.get::<String>(0)?.as_str())),
        )?;
        Ok(conn)
    }
}

impl From<rusqlite::Error> for Failure {
    fn from(_: rusqlite::Error) -> Self {
        Self::new("library", "Could not read the local library.")
    }
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub offset: u32,
    pub total: i64,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Browse {
    pub offset: u32,
    pub limit: Option<u32>,
    pub sort: Option<Sort>,
    pub filter: Filter,
}

#[derive(Deserialize)]
pub struct Sort {
    pub key: String,
    pub descending: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Filter {
    pub text: String,
    pub genre_id: Option<String>,
    pub artist_id: Option<String>,
    pub album_id: Option<String>,
    pub favourite: bool,
    pub lossless: bool,
    pub playlist_id: Option<String>,
}

impl Browse {
    fn limit(&self) -> u32 {
        self.limit.unwrap_or(100).min(5000)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub album: String,
    pub album_id: String,
    pub cover_id: Option<String>,
    pub year: Option<i64>,
    pub duration_secs: i64,
    pub play_count: i64,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
    pub favourite: bool,
    pub quality: Option<String>,
}

/// An ordered, navigable artist credit on a track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackArtist {
    pub id: String,
    pub name: String,
}

fn track_artists(raw: pp_subsonic::Track) -> Vec<TrackArtist> {
    let mut artists: Vec<_> = raw
        .artists
        .into_iter()
        .filter(|artist| !artist.id.is_empty() && !artist.name.is_empty())
        .map(|artist| TrackArtist {
            id: artist.id,
            name: artist.name,
        })
        .collect();
    if artists.is_empty()
        && let (Some(id), Some(name)) = (raw.artist_id, raw.artist)
        && !id.is_empty()
        && !name.is_empty()
    {
        artists.push(TrackArtist { id, name });
    }
    artists
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub year: Option<i64>,
    pub cover_id: Option<String>,
    pub track_count: i64,
    pub duration_secs: i64,
    pub quality: Option<String>,
    pub favourite: bool,
    pub genre: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub album_count: i64,
    pub track_count: i64,
    pub cover_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Genre {
    pub id: String,
    pub name: String,
    pub album_count: i64,
    pub track_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub track_count: i64,
    pub duration_secs: i64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub albums: i64,
    pub artists: i64,
    pub album_artists: i64,
    pub genres: i64,
    pub tracks: i64,
    pub playlists: i64,
}

const IS_ALBUM_ARTIST: &str =
    "EXISTS (SELECT 1 FROM credits c INDEXED BY artist_members CROSS JOIN items a ON a.rowid=c.item
    WHERE c.artist_id=i.id AND c.role='album' AND a.server=i.server AND a.kind='album')";
const ARTIST_ID: &str =
    "COALESCE(json_extract(i.data,'$.artistId'),json_extract(i.data,'$.artists[0].id'),'')";
const YEAR: &str = "json_extract(i.data,'$.year')";
const TRACK_COUNTS: &str =
    "SELECT count(*) FROM items t WHERE t.server=i.server AND t.kind='track'";
const ARTIST_TRACK_COUNT: &str =
    "(SELECT count(*) FROM credits c INDEXED BY artist_members CROSS JOIN items t ON t.rowid=c.item
    WHERE c.artist_id=i.id AND c.role='track' AND t.server=i.server AND t.kind='track')";
const ALBUM_COUNT: &str = "COALESCE(json_extract(i.data,'$.albumCount'),0)";
const SONG_COUNT: &str = "COALESCE(json_extract(i.data,'$.songCount'),0)";
const FIRST_TRACK: &str = "SELECT t.data FROM items t WHERE t.server=i.server AND t.kind='track'
    AND t.parent=i.id ORDER BY t.disc,t.number,t.id LIMIT 1";

// Some servers only attach embedded artwork to songs. Use the first covered song
// for the album and as a fallback for songs that have no image of their own.
fn first_track_cover(album_id: &str) -> String {
    format!(
        "(SELECT t.cover FROM items t
        WHERE t.server=i.server AND t.kind='track' AND t.parent={album_id} AND NULLIF(t.cover,'') IS NOT NULL
        ORDER BY t.disc,t.number,t.id LIMIT 1)"
    )
}

const IS_TRACK_FAVOURITE: &str = "COALESCE((SELECT f.favourite FROM patina_track_favourites f
    WHERE f.server=i.server AND f.track=i.id),i.starred IS NOT NULL)";

fn track_cols() -> String {
    format!(
        "i.id,i.title,i.artist,i.album,i.parent,
         COALESCE(NULLIF(i.cover,''),(SELECT NULLIF(a.cover,'') FROM items a
             WHERE a.server=i.server AND a.kind='album' AND a.id=i.parent),{}),i.duration,i.plays + CASE WHEN i.server='local:' THEN COALESCE(
             (SELECT p.plays FROM patina_track_plays p WHERE p.server=i.server AND p.track=i.id),0)
             ELSE 0 END,{IS_TRACK_FAVOURITE},i.data",
        first_track_cover("i.parent"),
    )
}

fn quality(track: &pp_subsonic::Track) -> Option<String> {
    let suffix = track
        .suffix
        .as_deref()
        .filter(|suffix| !suffix.is_empty())?
        .to_uppercase();
    if crate::quality::LOSSLESS.contains(&suffix.to_ascii_lowercase().as_str()) {
        if let (Some(bits), Some(rate)) = (
            track.bit_depth.filter(|n| *n > 0),
            track.sampling_rate.filter(|n| *n > 0),
        ) {
            return Some(format!("{suffix} {bits}/{}", rate as f64 / 1000.0));
        }
        Some(suffix)
    } else {
        let bitrate = track.bit_rate.filter(|n| *n > 0).or_else(|| {
            let bytes = track.size.filter(|n| *n > 0)?;
            let seconds = track.duration.filter(|n| *n > 0)?;
            Some((bytes as f64 / seconds as f64 / 125.0).round() as i64).filter(|n| *n > 0)
        });
        Some(bitrate.map_or_else(
            || format!("{suffix} · bitrate unknown"),
            |rate| format!("{suffix} {rate}"),
        ))
    }
}

fn track_row(row: &Row<'_>) -> rusqlite::Result<(Track, pp_subsonic::Track)> {
    let raw = decode::<pp_subsonic::Track>(row, 9)?;
    let track = Track {
        id: row.get(0)?,
        title: row.get(1)?,
        artist: row.get(2)?,
        artist_id: raw
            .artist_id
            .clone()
            .or_else(|| raw.artists.first().map(|a| a.id.clone()))
            .unwrap_or_default(),
        album: row.get(3)?,
        album_id: row.get::<_, Option<_>>(4)?.unwrap_or_default(),
        cover_id: nonempty(row.get(5)?),
        year: raw.year,
        duration_secs: row.get::<_, Option<i64>>(6)?.unwrap_or(0).max(0),
        play_count: row.get(7)?,
        track_number: raw.track,
        disc_number: raw.disc_number,
        favourite: row.get(8)?,
        quality: quality(&raw),
    };
    Ok((track, raw))
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.is_empty())
}

fn decode<T: serde::de::DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(index)?).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(err))
    })
}

trait Projection: Sized + Serialize {
    const KIND: &'static str;
    fn columns() -> String;
    fn read(row: &Row<'_>) -> rusqlite::Result<Self>;
}

impl Projection for Track {
    const KIND: &'static str = "track";

    fn columns() -> String {
        track_cols()
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        track_row(row).map(|(track, _)| track)
    }
}

impl Projection for Album {
    const KIND: &'static str = "album";

    fn columns() -> String {
        let cover = format!("COALESCE(NULLIF(i.cover,''),{})", first_track_cover("i.id"));
        format!("i.id,i.title,i.artist,{ARTIST_ID},{YEAR},{cover},
            COALESCE(json_extract(i.data,'$.songCount'),({TRACK_COUNTS} AND t.parent=i.id)),
            COALESCE(i.duration,(SELECT sum(t.duration) FROM items t WHERE t.server=i.server AND t.kind='track' AND t.parent=i.id),0),
            i.starred IS NOT NULL,COALESCE(json_extract(i.data,'$.genre'),json_extract(i.data,'$.genres[0].name')),({FIRST_TRACK})")
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let sample = row.get::<_, Option<String>>(10)?;
        Ok(Self {
            id: row.get(0)?,
            title: row.get(1)?,
            artist: row.get(2)?,
            artist_id: row.get(3)?,
            year: row.get(4)?,
            cover_id: nonempty(row.get(5)?),
            track_count: row.get(6)?,
            duration_secs: row.get(7)?,
            favourite: row.get(8)?,
            genre: nonempty(row.get(9)?),
            quality: sample
                .and_then(|s| serde_json::from_str(&s).ok())
                .as_ref()
                .and_then(quality),
        })
    }
}

impl Projection for Artist {
    const KIND: &'static str = "artist";

    fn columns() -> String {
        format!("i.id,i.title,{ALBUM_COUNT},{ARTIST_TRACK_COUNT},i.cover")
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            album_count: row.get(2)?,
            track_count: row.get(3)?,
            cover_id: nonempty(row.get(4)?),
        })
    }
}

impl Projection for Genre {
    const KIND: &'static str = "genre";

    fn columns() -> String {
        "i.id,i.title,COALESCE(json_extract(i.data,'$.albumCount'),0),COALESCE(json_extract(i.data,'$.songCount'),0)".into()
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            album_count: row.get(2)?,
            track_count: row.get(3)?,
        })
    }
}

impl Projection for Playlist {
    const KIND: &'static str = "playlist";

    fn columns() -> String {
        "i.id,i.title,COALESCE(json_extract(i.data,'$.songCount'),0),COALESCE(i.duration,0)".into()
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            track_count: row.get(2)?,
            duration_secs: row.get(3)?,
        })
    }
}

fn read_one<T: Projection>(conn: &Connection, id: &str, item: &str) -> rusqlite::Result<Option<T>> {
    conn.prepare_cached(&format!(
        "SELECT {} FROM items i WHERE i.server=? AND i.kind='{}' AND i.id=?",
        T::columns(),
        T::KIND
    ))?
    .query_row(params![id, item], T::read)
    .optional()
}

fn read_rows<T: Projection>(
    conn: &Connection,
    sql: &str,
    values: impl Params,
) -> rusqlite::Result<Vec<T>> {
    conn.prepare_cached(sql)?
        .query_map(values, T::read)?
        .collect()
}

pub(crate) fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .nfc()
        .collect()
}

fn page<T: Projection>(
    conn: &Connection,
    id: &str,
    browse: &Browse,
    album_artists: bool,
) -> rusqlite::Result<Page<T>> {
    let mut predicates = String::from("FROM items i");
    let playlist = T::KIND == "track" && browse.filter.playlist_id.is_some();
    if playlist {
        predicates.push_str(
            " JOIN playlist_entries e ON e.track_id=i.id
            JOIN items p ON p.rowid=e.playlist AND p.server=i.server AND p.kind='playlist'",
        );
    }
    predicates.push_str(&format!(" WHERE i.server=? AND i.kind='{}'", T::KIND));
    let mut values = vec![rusqlite::types::Value::from(id.to_owned())];
    let text = fold(browse.filter.text.trim());
    for (condition, value) in [
        (
            "instr(i.folded || ' ' || patina_fold(i.artist || ' ' || i.album || ' ' || i.genre),?)>0",
            (!text.is_empty()).then_some(text),
        ),
        (
            "i.rowid IN (SELECT item FROM item_genres WHERE genre=?)",
            browse.filter.genre_id.clone(),
        ),
        (
            "i.rowid IN (SELECT item FROM credits WHERE artist_id=?)",
            browse.filter.artist_id.clone(),
        ),
        ("i.parent=?", browse.filter.album_id.clone()),
        (
            "p.id=?",
            browse.filter.playlist_id.clone().filter(|_| playlist),
        ),
    ] {
        if let Some(value) = value {
            predicates.push_str(" AND ");
            predicates.push_str(condition);
            values.push(value.into());
        }
    }
    if browse.filter.lossless && matches!(T::KIND, "track" | "album") {
        let media = if T::KIND == "album" {
            format!("({FIRST_TRACK})")
        } else {
            "i.data".into()
        };
        predicates.push_str(&format!(
            " AND (lower(json_extract({media},'$.suffix')) IN ('flac','alac','wav','aif','aiff','dsf','dff','ape','wv')
              OR lower(json_extract({media},'$.contentType')) IN ('audio/flac','audio/x-flac','audio/alac','audio/x-alac'))"));
    }
    if browse.filter.favourite {
        predicates.push_str(" AND ");
        predicates.push_str(if T::KIND == "track" {
            IS_TRACK_FAVOURITE
        } else {
            "i.starred IS NOT NULL"
        });
    }
    if album_artists {
        predicates.push_str(" AND ");
        predicates.push_str(IS_ALBUM_ARTIST);
    }
    let default_sort = if playlist { "e.position" } else { "i.folded" };
    let (order, desc) = browse.sort.as_ref().map_or((default_sort, false), |sort| {
        let field = match sort.key.as_str() {
            "recently-added" => "i.created",
            "artist" => "i.artist COLLATE NOCASE",
            "album" => "i.album COLLATE NOCASE",
            "year" => YEAR,
            "playCount" => "i.plays",
            "durationSecs" => "i.duration",
            "trackNumber" => "i.disc ASC,i.number",
            "albumCount" => ALBUM_COUNT,
            "trackCount" if T::KIND == "artist" => ARTIST_TRACK_COUNT,
            "trackCount" => SONG_COUNT,
            _ => "i.folded",
        };
        (field, sort.descending)
    });
    let direction = if desc { "DESC" } else { "ASC" };
    let total = conn
        .prepare_cached(&format!("SELECT count(*) {predicates}"))?
        .query_row(rusqlite::params_from_iter(&values), |row| row.get(0))?;
    values.extend([
        i64::from(browse.limit()).into(),
        i64::from(browse.offset).into(),
    ]);
    let secondary = if playlist { ",e.position" } else { "" };
    let items = read_rows(
        conn,
        &format!(
            "SELECT {} {predicates} ORDER BY {order} {direction},i.id{secondary} LIMIT ? OFFSET ?",
            T::columns()
        ),
        rusqlite::params_from_iter(&values),
    )?;
    Ok(Page {
        items,
        offset: browse.offset,
        total,
    })
}

async fn read<T: Send + 'static>(
    app: App,
    work: impl FnOnce(&Connection, &str) -> Result<T, Failure> + Send + 'static,
    empty: T,
) -> Result<T, Failure> {
    let Some(id) = app.core.accounts.id() else {
        return Ok(empty);
    };
    blocking(move || {
        let db = app.core.mirror.open()?;
        let tx = db.unchecked_transaction()?;
        work(&tx, &id)
    })
    .await
}

async fn browse<T: Projection + Send + 'static>(
    app: App,
    request: Option<Browse>,
    album_artists: bool,
) -> Result<Page<T>, Failure> {
    let request = request.unwrap_or_default();
    let empty = Page {
        items: vec![],
        offset: request.offset,
        total: 0,
    };
    read(
        app,
        move |conn, id| Ok(page(conn, id, &request, album_artists)?),
        empty,
    )
    .await
}

macro_rules! list {
    ($name:ident, $item:ty, $album_artists:expr) => {
        pub async fn $name(&self, request: Option<Browse>) -> Result<Page<$item>, Failure> {
            browse(self.0.clone(), request, $album_artists).await
        }
    };
}

pub enum PersonalEntry {
    Album(Album),
    Track(Track),
}

pub struct PersonalShelf {
    pub albums: bool,
    pub has_repeat_albums: bool,
    pub kind: HistoryKind,
    pub entries: Vec<PersonalEntry>,
}

#[derive(Serialize)]
pub struct HomeShelf {
    pub id: &'static str,
    pub albums: Vec<Album>,
}

fn hydrate<T: Projection>(
    conn: &Connection,
    id: &str,
    items: Vec<Item>,
) -> rusqlite::Result<Vec<T>> {
    items
        .into_iter()
        .filter_map(|item| read_one(conn, id, &item.id).transpose())
        .collect()
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "item", rename_all = "lowercase")]
pub enum Hit {
    Artist(Artist),
    Album(Album),
    Track(Track),
    Genre(Genre),
    Playlist(Playlist),
}

fn hit(conn: &Connection, id: &str, item: Item) -> rusqlite::Result<Option<Hit>> {
    let id_of = &item.id;
    Ok(match item.kind {
        Kind::Artist => read_one(conn, id, id_of)?.map(Hit::Artist),
        Kind::Album => read_one(conn, id, id_of)?.map(Hit::Album),
        Kind::Track => read_one(conn, id, id_of)?.map(Hit::Track),
        Kind::Genre => read_one(conn, id, id_of)?.map(Hit::Genre),
        Kind::Playlist => read_one(conn, id, id_of)?.map(Hit::Playlist),
    })
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    pub query: String,
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub genres: Vec<Genre>,
    pub top: Option<Hit>,
    pub recent: Vec<Hit>,
}

#[derive(Serialize)]
pub struct AlbumDetail {
    pub album: Album,
    pub tracks: Vec<Track>,
}

#[derive(Serialize)]
pub struct ArtistDetail {
    pub artist: Artist,
    pub albums: Vec<Album>,
}

#[derive(Serialize)]
struct TrackId(String);

impl Projection for TrackId {
    const KIND: &'static str = "track";

    fn columns() -> String {
        "i.id".into()
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self(row.get(0)?))
    }
}

pub(crate) async fn shuffle_candidates(
    app: App,
    days: u32,
) -> Result<Vec<crate::shuffle::Candidate>, Failure> {
    read(
        app,
        move |conn, server| {
            let mut query = conn.prepare(
                "SELECT i.id,i.title,i.artist,i.parent,i.disc,i.number,i.data,
             COALESCE(f.favourite,i.starred IS NOT NULL),i.rating,(i.plays + COALESCE(p.plays,0)),
             (COALESCE(unixepoch(i.played) >= unixepoch('now') - ?2 * 86400,0) OR COALESCE(p.played >= unixepoch('now') - ?2 * 86400,0))
             FROM items i LEFT JOIN patina_track_favourites f ON f.server=i.server AND f.track=i.id
             LEFT JOIN patina_track_plays p ON p.server=i.server AND p.track=i.id
             WHERE i.server=?1 AND i.kind='track'",
            )?;
            let rows = query.query_map(params![server, days], |row| {
                let data: String = row.get(6)?;
                let raw: pp_subsonic::Track = serde_json::from_str(&data).unwrap_or_default();
                let mut genres: Vec<String> = raw.genres.into_iter().map(|g| g.name).collect();
                if let Some(genre) = raw.genre {
                    genres.push(genre);
                }
                let suffix = raw
                    .suffix
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                Ok(crate::shuffle::Candidate {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    artist: row.get(2)?,
                    album: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    disc: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    number: row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                    quality: (
                        matches!(
                            suffix.as_str(),
                            "flac" | "alac" | "wav" | "aiff" | "ape" | "wv"
                        ),
                        raw.bit_depth.unwrap_or(0),
                        raw.sampling_rate.unwrap_or(0),
                        raw.bit_rate.unwrap_or(0),
                    ),
                    favourite: row.get(7)?,
                    rating: row.get::<_, Option<i64>>(8)?.unwrap_or(0),
                    plays: row.get(9)?,
                    recent: row.get(10)?,
                    genres,
                    order: 0,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        },
        vec![],
    )
    .await
}

pub(crate) fn tracks_for_queue(
    conn: &Connection,
    server: &str,
    ids: Vec<String>,
) -> Result<Vec<Option<(Track, pp_subsonic::Track)>>, Failure> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {} FROM items i WHERE i.server=? AND i.kind='track' AND i.id=?",
        track_cols()
    ))?;
    ids.into_iter()
        .map(|id| Ok(stmt.query_row(params![server, id], track_row).optional()?))
        .collect()
}

impl crate::LibraryApi<'_> {
    pub fn source_id(&self) -> Option<String> {
        self.0.core.accounts.id()
    }

    list!(albums, Album, false);
    list!(artists, Artist, false);
    list!(album_artists, Artist, true);
    list!(genres, Genre, false);
    list!(tracks, Track, false);
    list!(playlists, Playlist, false);
    /// Return the track's ordered credited artists from the active account's mirror.
    pub async fn track_artists(&self, track_id: String) -> Result<Vec<TrackArtist>, Failure> {
        read(
            self.0.clone(),
            move |db, server| {
                let raw: Option<String> = db
                    .query_row(
                        "SELECT data FROM items WHERE server=?1 AND kind='track' AND id=?2",
                        params![server, track_id],
                        |row| row.get(0),
                    )
                    .optional()?;
                raw.map(|data| {
                    serde_json::from_str::<pp_subsonic::Track>(&data)
                        .map(track_artists)
                        .map_err(|_| Failure::new("library", "Could not read the local library."))
                })
                .transpose()
                .map(Option::unwrap_or_default)
            },
            Vec::new(),
        )
        .await
    }
    pub async fn counts(&self) -> Result<Counts, Failure> {
        let app = self.0;
        let accounts = app.core.accounts.library.clone();
        read(app.clone(), move |conn, id| {
        let counts = accounts.reader()?.counts(id)?;
        let album_artists = conn.query_row(
            &format!("SELECT count(*) FROM items i WHERE i.server=? AND i.kind='artist' AND {IS_ALBUM_ARTIST}"),
            [id], |row| row.get(0))?;
        Ok(Counts { albums: counts.albums, artists: counts.artists, album_artists,
            genres: counts.genres, tracks: counts.tracks, playlists: counts.playlists })
    }, Counts::default()).await
    }

    pub async fn for_you(
        &self,
        account: String,
        force: bool,
        repeat_albums: bool,
    ) -> Result<Vec<PersonalShelf>, Failure> {
        let app = self.0.clone();
        blocking(move || {
            let ranked = app.core.accounts.library.for_you(&account, force)?;
            let conn = app.core.mirror.open()?;
            let tx = conn.unchecked_transaction()?;
            let mut shelves = Vec::new();
            for shelf in ranked {
                let has_repeat_albums = !shelf.repeat_albums.is_empty();
                let show_repeat_albums = has_repeat_albums && repeat_albums;
                let albums = show_repeat_albums
                    || matches!(
                        shelf.kind,
                        HistoryKind::NeverPlayed | HistoryKind::NewUnplayed
                    );
                let mut entries = Vec::new();
                for id in if show_repeat_albums {
                    shelf.repeat_albums
                } else {
                    shelf.ids
                } {
                    let entry = if albums {
                        read_one::<Album>(&tx, &account, &id)?.map(PersonalEntry::Album)
                    } else {
                        read_one::<Track>(&tx, &account, &id)?.map(PersonalEntry::Track)
                    };
                    entries.extend(entry);
                }
                if !entries.is_empty() {
                    shelves.push(PersonalShelf {
                        albums,
                        has_repeat_albums,
                        kind: shelf.kind,
                        entries,
                    });
                }
            }
            Ok(shelves)
        })
        .await
    }

    pub async fn home(&self) -> Result<Vec<HomeShelf>, Failure> {
        let app = self.0;
        let accounts = app.core.accounts.library.clone();
        read(
            app.clone(),
            move |conn, id| {
                let reader = accounts.reader()?;
                let mut result = Vec::new();
                for (key, shelf) in [
                    ("recently-added", Shelf::RecentlyAdded),
                    ("recently-played", Shelf::RecentlyPlayed),
                    ("favourite-albums", Shelf::Favourites),
                    ("random", Shelf::Random),
                ] {
                    result.push(HomeShelf {
                        id: key,
                        albums: hydrate(conn, id, reader.shelf(id, shelf, 16)?)?,
                    });
                }
                Ok(result)
            },
            vec![],
        )
        .await
    }

    pub async fn search(&self, query: String, limit: Option<u32>) -> Result<Search, Failure> {
        let app = self.0;
        let accounts = app.core.accounts.library.clone();
        let empty = Search {
            query: query.clone(),
            ..Default::default()
        };
        read(
            app.clone(),
            move |conn, id| {
                let matches = accounts.reader()?.search(id, &query, limit.unwrap_or(8))?;
                Ok(Search {
                    query,
                    artists: hydrate(conn, id, matches.artists)?,
                    albums: hydrate(conn, id, matches.albums)?,
                    tracks: hydrate(conn, id, matches.tracks)?,
                    playlists: hydrate(conn, id, matches.playlists)?,
                    genres: hydrate(conn, id, matches.genres)?,
                    top: matches
                        .top_hit
                        .map(|hit_row| hit(conn, id, hit_row))
                        .transpose()?
                        .flatten(),
                    recent: matches
                        .recent
                        .into_iter()
                        .filter_map(|item| hit(conn, id, item).transpose())
                        .collect::<rusqlite::Result<_>>()?,
                })
            },
            empty,
        )
        .await
    }

    pub async fn record_jump(&self, kind: Kind, id: String) -> Result<(), Failure> {
        let app = self.0;
        let state = &app.core.accounts;
        let Some(server) = state.id() else {
            return Ok(());
        };
        let library = state.library.clone();
        blocking(move || {
            library.record_jump(&server, kind, &id)?;
            Ok(())
        })
        .await
    }

    pub async fn album(&self, id: String) -> Result<Option<AlbumDetail>, Failure> {
        let app = self.0;
        read(
            app.clone(),
            move |conn, server| {
                let Some(album) = read_one(conn, server, &id)? else {
                    return Ok(None);
                };
                let tracks = read_rows(
                    conn,
                    &format!(
                        "SELECT {} FROM items i WHERE i.server=? AND i.kind='track' AND i.parent=?
            ORDER BY i.disc,i.number,i.folded,i.id",
                        track_cols()
                    ),
                    params![server, id],
                )?;
                Ok(Some(AlbumDetail { album, tracks }))
            },
            None,
        )
        .await
    }

    pub async fn artist(&self, id: String) -> Result<Option<ArtistDetail>, Failure> {
        let app = self.0;
        read(
            app.clone(),
            move |conn, server| {
                let Some(artist) = read_one(conn, server, &id)? else {
                    return Ok(None);
                };
                let request = Browse {
                    filter: Filter {
                        artist_id: Some(id),
                        ..Default::default()
                    },
                    sort: Some(Sort {
                        key: "recently-added".into(),
                        descending: true,
                    }),
                    limit: Some(5000),
                    ..Default::default()
                };
                Ok(Some(ArtistDetail {
                    artist,
                    albums: page(conn, server, &request, false)?.items,
                }))
            },
            None,
        )
        .await
    }

    pub async fn playlist(&self, id: String) -> Result<Option<Playlist>, Failure> {
        let app = self.0;
        read(
            app.clone(),
            move |conn, server| Ok(read_one(conn, server, &id)?),
            None,
        )
        .await
    }

    pub async fn genre(&self, id: String) -> Result<Option<Genre>, Failure> {
        let app = self.0;
        read(
            app.clone(),
            move |conn, server| Ok(read_one(conn, server, &id)?),
            None,
        )
        .await
    }

    pub async fn track_ids(&self, request: Option<Browse>) -> Result<Vec<String>, Failure> {
        let app = self.0;
        Ok(browse::<TrackId>(app.clone(), request, false)
            .await?
            .items
            .into_iter()
            .map(|row| row.0)
            .collect())
    }

    pub async fn album_track_ids(&self, album_id: String) -> Result<Vec<String>, Failure> {
        let state = &self.0.core.accounts;
        let Some(id) = state.id() else {
            return Ok(vec![]);
        };
        let library = state.library.clone();
        blocking(move || {
            Ok(library
                .reader()?
                .album(&id, &album_id)?
                .map_or_else(Vec::new, |album| {
                    album.song.into_iter().map(|track| track.id).collect()
                }))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_subsonic::{AuthMode, Client, ConnectionOptions, Secret, ServerInfo};

    #[test]
    fn quality_uses_bitrate_for_lossy_sources() {
        let mut track = pp_subsonic::Track {
            suffix: Some("mp3".into()),
            bit_depth: Some(0),
            sampling_rate: Some(44100),
            bit_rate: Some(320),
            ..Default::default()
        };
        assert_eq!(quality(&track).as_deref(), Some("MP3 320"));
        track.bit_depth = Some(16);
        assert_eq!(quality(&track).as_deref(), Some("MP3 320"));
        track.bit_rate = None;
        track.size = Some(800_000);
        track.duration = Some(20);
        assert_eq!(quality(&track).as_deref(), Some("MP3 320"));
        track.suffix = Some("flac".into());
        assert_eq!(quality(&track).as_deref(), Some("FLAC 16/44.1"));
        track.bit_depth = None;
        assert_eq!(quality(&track).as_deref(), Some("FLAC"));
    }

    #[test]
    fn track_credits_keep_server_order_and_fall_back_to_legacy_artist() {
        let raw = pp_subsonic::Track {
            artists: vec![
                pp_subsonic::ArtistRef {
                    id: "a".into(),
                    name: "東京".into(),
                },
                pp_subsonic::ArtistRef {
                    id: "b".into(),
                    name: "Björk 🎵".into(),
                },
            ],
            artist_id: Some("legacy".into()),
            artist: Some("Legacy".into()),
            ..Default::default()
        };
        let credits = track_artists(raw);
        assert_eq!(
            credits.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        let fallback = track_artists(pp_subsonic::Track {
            artist_id: Some("legacy".into()),
            artist: Some("Legacy".into()),
            ..Default::default()
        });
        assert_eq!(
            fallback,
            [TrackArtist {
                id: "legacy".into(),
                name: "Legacy".into()
            }]
        );
        assert!(track_artists(pp_subsonic::Track::default()).is_empty());
    }

    #[test]
    fn offline_pages_count_matches_and_preserve_playlist_duplicates() {
        let temp = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let lib = pp_library::Library::open(temp.path().join("library.sqlite")).unwrap();
        let mirror = Mirror::new(temp.path());
        let client = Client::new(
            "http://127.0.0.1:4533",
            "identity",
            AuthMode::SaltedToken,
            Secret::new("unused-fixture"),
            ConnectionOptions {
                allow_plain_http: true,
                ..Default::default()
            },
        )
        .unwrap();
        lib.save_server(
            "one",
            &client,
            &ServerInfo {
                ping: Default::default(),
                extensions: vec![],
                auth_mode: AuthMode::SaltedToken,
            },
        )
        .unwrap();
        mirror.writer().unwrap().execute_batch(r#"
            INSERT INTO items (rowid,server,kind,id,title,folded,artist,cover,duration,number,parent,data)
            VALUES
                (1,'one','album','a','Café','cafe','Émilie',NULL,5,NULL,NULL,
                    '{"id":"a","name":"Café","year":2021}'),
                (2,'one','track','t1','Blue','blue','Émilie','cover-a',5,1,'a',
                    '{"id":"t1","title":"Blue","year":2021,"suffix":"flac","track":1}'),
                (3,'one','track','t2','Apple','apple','Sam',NULL,2,2,'a',
                    '{"id":"t2","title":"Apple","year":1999,"suffix":"mp3","track":2}'),
                (4,'one','playlist','p','Mix','mix','',NULL,12,NULL,NULL,
                    '{"id":"p","name":"Mix","songCount":3}');
            INSERT INTO playlist_entries (playlist,position,track_id) VALUES (4,0,'t2'),(4,1,'t1'),(4,2,'t2');
        "#).unwrap();
        let conn = mirror.open().unwrap();
        let matching: Browse = serde_json::from_value(serde_json::json!({
            "limit": 1, "filter": { "text": "Emilie", "lossless": true },
            "sort": { "key": "year", "descending": true }
        }))
        .unwrap();
        let filtered = page::<Track>(&conn, "one", &matching, false).unwrap();
        assert_eq!(filtered.total, 1);
        assert_eq!(filtered.items[0].id, "t1");
        assert_eq!(filtered.items[0].track_number, Some(1));
        let album = read_one::<Album>(&conn, "one", "a").unwrap().unwrap();
        assert_eq!(album.track_count, 2);
        assert_eq!(album.cover_id.as_deref(), Some("cover-a"));
        let track = read_one::<Track>(&conn, "one", "t2").unwrap().unwrap();
        assert_eq!(track.cover_id.as_deref(), Some("cover-a"));
        mirror
            .writer()
            .unwrap()
            .execute("UPDATE items SET cover='album-art' WHERE rowid=1", [])
            .unwrap();
        let queued = tracks_for_queue(&conn, "one", vec!["t2".into(), "t1".into()]).unwrap();
        assert_eq!(
            queued[0].as_ref().unwrap().0.cover_id.as_deref(),
            Some("album-art")
        );
        assert_eq!(
            queued[1].as_ref().unwrap().0.cover_id.as_deref(),
            Some("cover-a")
        );
        assert_eq!(album.quality.as_deref(), Some("FLAC"));
        let list: Browse = serde_json::from_value(serde_json::json!({
            "offset": 1, "filter": { "playlistId": "p" }
        }))
        .unwrap();
        let playlist = page::<TrackId>(&conn, "one", &list, false).unwrap();
        assert_eq!(playlist.total, 3);
        assert_eq!(
            playlist
                .items
                .into_iter()
                .map(|id| id.0)
                .collect::<Vec<_>>(),
            ["t1", "t2"]
        );
        lib.record_play("one", "t2").unwrap();
        lib.record_play("one", "t2").unwrap();
        let (recent, plays): (bool, i64) = conn.query_row(
            "SELECT played >= unixepoch('now') - 86400, plays FROM patina_track_plays WHERE server=?1 AND track=?2",
            params!["one", "t2"], |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert!(recent);
        assert_eq!(plays, 2);
        mirror.favourite("one", "t1", true).unwrap();
        let starred: Browse = serde_json::from_value(serde_json::json!({
            "filter": { "favourite": true }
        }))
        .unwrap();
        assert_eq!(
            page::<Track>(&conn, "one", &starred, false).unwrap().total,
            1
        );
        assert_eq!(
            page::<Track>(&conn, "another", &starred, false)
                .unwrap()
                .total,
            0
        );
    }
}
