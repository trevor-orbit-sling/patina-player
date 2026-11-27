use crate::*;
use rusqlite::{OptionalExtension, Row, params_from_iter, types::Value};
use serde::de::DeserializeOwned;

pub struct Reader {
    pub(crate) db: Connection,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Artist,
    Album,
    Track,
    Playlist,
    Genre,
}
impl Kind {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Album => "album",
            Self::Track => "track",
            Self::Playlist => "playlist",
            Self::Genre => "genre",
        }
    }
    pub(crate) fn parse(s: &str) -> rusqlite::Result<Self> {
        match s {
            "artist" => Ok(Self::Artist),
            "album" => Ok(Self::Album),
            "track" => Ok(Self::Track),
            "playlist" => Ok(Self::Playlist),
            "genre" => Ok(Self::Genre),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_art: Option<String>,
    pub duration: Option<i64>,
    pub play_count: i64,
    pub starred: Option<String>,
    pub rating: Option<i64>,
    pub disc: Option<i64>,
    pub track: Option<i64>,
}
pub(crate) const COLUMNS: &str = "i.kind,i.id,i.title,i.artist,i.album,i.cover,i.duration,i.plays,i.starred,i.rating,i.disc,i.number";
pub(crate) fn item(r: &Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        kind: Kind::parse(&r.get::<_, String>(0)?)?,
        id: r.get(1)?,
        title: r.get(2)?,
        artist: r.get(3)?,
        album: r.get(4)?,
        cover_art: r.get(5)?,
        duration: r.get(6)?,
        play_count: r.get(7)?,
        starred: r.get(8)?,
        rating: r.get(9)?,
        disc: r.get(10)?,
        track: r.get(11)?,
    })
}
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Title,
    Artist,
    Album,
    RecentlyAdded,
    RecentlyPlayed,
    PlayCount,
    Duration,
    TrackNumber,
    Rating,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub text: String,
    pub genre: Option<String>,
    pub artist_id: Option<String>,
    pub album_id: Option<String>,
    pub favourites: bool,
    pub album_artists_only: bool,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Page {
    pub offset: u32,
    pub limit: u32,
}
impl Default for Page {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: 100,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub artists: i64,
    pub albums: i64,
    pub tracks: i64,
    pub playlists: i64,
    pub genres: i64,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Shelf {
    RecentlyAdded,
    RecentlyPlayed,
    Favourites,
    Random,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArtistDetail {
    pub artist: Artist,
    pub albums: Vec<Item>,
    pub tracks: Vec<Item>,
}
impl Reader {
    pub fn servers(&self) -> Result<Vec<Server>> {
        let mut stmt = self.db.prepare(
            "SELECT id,address,username,info,options,last_sync FROM servers WHERE source_kind='subsonic' ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get(5)?,
            ))
        })?;
        rows.map(|r| {
            let (id, address, username, info, options, last_sync) = r?;
            Ok(Server {
                id,
                address,
                username,
                info: serde_json::from_str(&info)?,
                options: serde_json::from_str(&options)?,
                last_sync,
            })
        })
        .collect()
    }
    pub fn counts(&self, server: &str) -> Result<Counts> {
        let mut counts = Counts::default();
        for row in self
            .db
            .prepare_cached("SELECT kind,count(*) FROM items WHERE server=? GROUP BY kind")?
            .query_map([server], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?
        {
            let (k, n) = row?;
            match Kind::parse(&k)? {
                Kind::Artist => counts.artists = n,
                Kind::Track => counts.tracks = n,
                Kind::Album => counts.albums = n,
                Kind::Playlist => counts.playlists = n,
                Kind::Genre => counts.genres = n,
            }
        }
        Ok(counts)
    }
    pub fn browse(
        &self,
        server: &str,
        kind: Kind,
        sort: Sort,
        descending: bool,
        filter: &Filter,
        page: Page,
    ) -> Result<Vec<Item>> {
        let mut sql = format!("SELECT {COLUMNS} FROM items i WHERE i.server=? AND i.kind=?");
        let mut args: Vec<Value> = vec![server.to_owned().into(), kind.key().to_owned().into()];
        for (expr, value) in [
            (
                "instr(i.folded,?)>0",
                (!filter.text.is_empty()).then(|| fold(&filter.text)),
            ),
            (
                "i.rowid IN (SELECT item FROM item_genres WHERE genre=?)",
                filter.genre.clone(),
            ),
            (
                "i.rowid IN (SELECT item FROM credits WHERE artist_id=?)",
                filter.artist_id.clone(),
            ),
            ("i.parent=?", filter.album_id.clone()),
        ] {
            if let Some(value) = value {
                sql.push_str(" AND ");
                sql.push_str(expr);
                args.push(value.into());
            }
        }
        if filter.favourites {
            sql.push_str(" AND i.starred IS NOT NULL");
        }
        if filter.album_artists_only {
            sql.push_str(" AND i.kind='artist' AND EXISTS (SELECT 1 FROM credits c JOIN items a ON a.rowid=c.item WHERE c.artist_id=i.id AND c.role='album' AND a.server=i.server AND a.kind='album')");
        }
        let field = match sort {
            Sort::Title => "i.folded",
            Sort::Artist => "i.artist COLLATE NOCASE",
            Sort::Album => "i.album COLLATE NOCASE",
            Sort::RecentlyAdded => "i.created",
            Sort::RecentlyPlayed => "i.played",
            Sort::PlayCount => "i.plays",
            Sort::Duration => "i.duration",
            Sort::TrackNumber => "i.number",
            Sort::Rating => "i.rating",
        };
        let dir = if descending { "DESC" } else { "ASC" };
        sql.push_str(" ORDER BY ");
        if matches!(sort, Sort::TrackNumber) {
            sql.push_str(&format!("i.disc {dir},"));
        }
        sql.push_str(&format!("{field} {dir},i.id LIMIT ? OFFSET ?"));
        args.push(i64::from(page.limit.min(5000)).into());
        args.push(i64::from(page.offset).into());
        Ok(self
            .db
            .prepare_cached(&sql)?
            .query_map(params_from_iter(args), item)?
            .collect::<rusqlite::Result<_>>()?)
    }
    fn data<T: DeserializeOwned>(&self, server: &str, kind: Kind, id: &str) -> Result<Option<T>> {
        let json: Option<String> = self
            .db
            .prepare_cached("SELECT data FROM items WHERE server=? AND kind=? AND id=?")?
            .query_row(params![server, kind.key(), id], |r| r.get(0))
            .optional()?;
        Ok(json.map(|s| serde_json::from_str(&s)).transpose()?)
    }
    pub fn track(&self, server: &str, id: &str) -> Result<Option<Track>> {
        self.data(server, Kind::Track, id)
    }
    pub fn album(&self, server: &str, id: &str) -> Result<Option<Album>> {
        let tx = self.db.unchecked_transaction()?;
        let Some(mut a) = self.data::<Album>(server, Kind::Album, id)? else {
            return Ok(None);
        };
        let mut stmt=tx.prepare_cached("SELECT data FROM items WHERE server=? AND kind='track' AND parent=? ORDER BY disc,number,folded,id")?;
        for s in stmt.query_map(params![server, id], |r| r.get::<_, String>(0))? {
            a.song.push(serde_json::from_str(&s?)?);
        }
        Ok(Some(a))
    }
    pub fn artist(&self, server: &str, id: &str, page: Page) -> Result<Option<ArtistDetail>> {
        let _tx = self.db.unchecked_transaction()?;
        let Some(artist) = self.data(server, Kind::Artist, id)? else {
            return Ok(None);
        };
        let f = Filter {
            artist_id: Some(id.into()),
            ..Default::default()
        };
        Ok(Some(ArtistDetail {
            artist,
            albums: self.browse(server, Kind::Album, Sort::Title, false, &f, page)?,
            tracks: self.browse(server, Kind::Track, Sort::Title, false, &f, page)?,
        }))
    }
    pub fn playlist_entries(&self, server: &str, playlist: &str, page: Page) -> Result<Vec<Item>> {
        let mut stmt=self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM items p JOIN playlist_entries e ON e.playlist=p.rowid
             JOIN items i ON i.server=p.server AND i.kind='track' AND i.id=e.track_id
             WHERE p.server=? AND p.kind='playlist' AND p.id=? ORDER BY e.position LIMIT ? OFFSET ?"))?;
        let rows = stmt.query_map(
            params![server, playlist, page.limit.min(5000), page.offset],
            item,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn shelf(&self, server: &str, shelf: Shelf, limit: u32) -> Result<Vec<Item>> {
        let tail = match shelf {
            Shelf::RecentlyAdded => "ORDER BY created DESC,id",
            Shelf::RecentlyPlayed => "AND played IS NOT NULL ORDER BY played DESC,id",
            Shelf::Favourites => "AND starred IS NOT NULL ORDER BY starred DESC,id",
            Shelf::Random => "ORDER BY random()",
        };
        Ok(self
            .db
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM items i WHERE server=? AND kind='album' {tail} LIMIT ?"
            ))?
            .query_map(params![server, limit.min(500)], item)?
            .collect::<rusqlite::Result<_>>()?)
    }
}
