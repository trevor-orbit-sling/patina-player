use crate::*;
use pp_subsonic::{ArtistRef, Named};
use rusqlite::{Transaction, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(crate) fn revision(value: &impl Serialize) -> Result<Vec<u8>> {
    Ok(Sha256::digest(serde_json::to_vec(value)?).to_vec())
}

#[derive(Default)]
struct Tags<'a> {
    artist: String,
    album: &'a str,
    album_artist: String,
    genre: String,
    composer: String,
    parent: Option<&'a str>,
    cover: Option<&'a str>,
    created: Option<&'a str>,
    played: Option<&'a str>,
    starred: Option<&'a str>,
    rating: Option<i64>,
    plays: Option<i64>,
    disc: Option<i64>,
    number: Option<i64>,
    duration: Option<i64>,
}
fn names(artists: &[ArtistRef], fallback: Option<&str>) -> String {
    if artists.is_empty() {
        fallback.unwrap_or_default().into()
    } else {
        artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(" • ")
    }
}
fn genres(tags: &[Named], fallback: Option<&str>) -> String {
    if tags.is_empty() {
        fallback.unwrap_or_default().into()
    } else {
        tags.iter()
            .map(|g| g.name.as_str())
            .collect::<Vec<_>>()
            .join(" • ")
    }
}
pub(crate) fn is_cjk(c: char) -> bool {
    matches!(c as u32,0x3040..=0x30ff|0x3400..=0x9fff|0xac00..=0xd7af|0x20000..=0x323af)
}
pub(crate) struct Batch<'a, 'db> {
    pub tx: &'a Transaction<'db>,
    pub server: &'a str,
    vocabulary: BTreeSet<String>,
}
impl<'a, 'db> Batch<'a, 'db> {
    pub fn new(tx: &'a Transaction<'db>, server: &'a str) -> Self {
        Self {
            tx,
            server,
            vocabulary: BTreeSet::new(),
        }
    }
    fn item(
        &mut self,
        kind: &str,
        id: &str,
        title: &str,
        t: Tags<'_>,
        value: &impl Serialize,
        revision: Option<&[u8]>,
    ) -> Result<i64> {
        let mut cjk = Vec::new();
        for field in [
            title,
            &t.artist,
            t.album,
            &t.album_artist,
            &t.genre,
            &t.composer,
        ] {
            let folded = fold(field);
            for word in folded
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
            {
                if word.chars().any(is_cjk) {
                    cjk.push(word.to_owned());
                    let chars: Vec<_> = word.chars().collect();
                    for (i, &c) in chars.iter().enumerate().filter(|(_, c)| is_cjk(**c)) {
                        cjk.push(c.to_string());
                        if let Some(next) = chars.get(i + 1).filter(|c| is_cjk(**c)) {
                            cjk.push(format!("{c}{next}"));
                        }
                    }
                }
                if word.chars().count() >= 3 {
                    self.vocabulary.insert(word.to_owned());
                }
            }
        }
        let mut upsert=self.tx.prepare_cached(
            "INSERT INTO items(server,kind,id,title,folded,artist,album,album_artist,genre,composer,cjk,
                parent,cover,created,played,starred,rating,plays,disc,number,duration,data,revision)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(server,kind,id)
             DO UPDATE SET title=excluded.title,folded=excluded.folded,artist=excluded.artist,
                album=excluded.album,album_artist=excluded.album_artist,genre=excluded.genre,
                composer=excluded.composer,cjk=excluded.cjk,parent=excluded.parent,cover=excluded.cover,
                created=excluded.created,played=excluded.played,starred=excluded.starred,rating=excluded.rating,
                plays=excluded.plays,disc=excluded.disc,number=excluded.number,duration=excluded.duration,
                data=excluded.data,revision=excluded.revision RETURNING rowid")?;
        let rowid = upsert.query_row(
            params![
                self.server,
                kind,
                id,
                title,
                fold(title),
                t.artist,
                t.album,
                t.album_artist,
                t.genre,
                t.composer,
                cjk.join(" "),
                t.parent,
                t.cover,
                t.created,
                t.played,
                t.starred,
                t.rating,
                t.plays.unwrap_or(0),
                t.disc,
                t.number,
                t.duration,
                serde_json::to_string(value)?,
                revision
            ],
            |r| r.get(0),
        )?;
        Ok(rowid)
    }
    fn credits(
        &self,
        item: i64,
        role: &str,
        refs: &[ArtistRef],
        fallback: Option<&str>,
    ) -> Result<()> {
        let mut stmt = self
            .tx
            .prepare_cached("INSERT OR IGNORE INTO credits VALUES(?,?,?)")?;
        for id in refs.iter().map(|a| a.id.as_str()).chain(fallback) {
            stmt.execute(params![item, role, id])?;
        }
        Ok(())
    }
    fn tags(&self, item: i64, tags: &[Named], fallback: Option<&str>) -> Result<()> {
        self.tx
            .prepare_cached("DELETE FROM credits WHERE item=?")?
            .execute([item])?;
        self.tx
            .prepare_cached("DELETE FROM item_genres WHERE item=?")?
            .execute([item])?;
        let mut stmt = self
            .tx
            .prepare_cached("INSERT OR IGNORE INTO item_genres VALUES(?,?)")?;
        for tag in tags.iter().map(|g| g.name.as_str()).chain(fallback) {
            stmt.execute(params![item, tag])?;
        }
        Ok(())
    }
    pub fn album(&mut self, mut a: Album, rev: &[u8]) -> Result<()> {
        let tracks = std::mem::take(&mut a.song);
        // Servers often report a songCount that disagrees with the songs they return
        // (missing files, partial scans). Keep the songs we were given; never abort the sync.
        let artist = names(&a.artists, a.artist.as_deref());
        let row = self.item(
            "album",
            &a.id,
            &a.name,
            Tags {
                artist: artist.clone(),
                album_artist: artist,
                genre: genres(&a.genres, a.genre.as_deref()),
                cover: a.cover_art.as_deref(),
                created: a.created.as_deref(),
                played: a.played.as_deref(),
                starred: a.starred.as_deref(),
                rating: a.user_rating,
                plays: a.play_count,
                duration: a.duration,
                ..Default::default()
            },
            &a,
            Some(rev),
        )?;
        self.tags(row, &a.genres, a.genre.as_deref())?;
        self.credits(row, "album", &a.artists, a.artist_id.as_deref())?;
        let mut existing: BTreeSet<String> = self
            .tx
            .prepare_cached("SELECT id FROM items WHERE server=? AND kind='track' AND parent=?")?
            .query_map(params![self.server, a.id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut seen = BTreeSet::new();
        for t in tracks {
            if !seen.insert(t.id.clone()) || t.album_id.as_ref().is_some_and(|id| id != &a.id) {
                return Err(Error::Inconsistent("track identity mismatch"));
            }
            existing.remove(&t.id);
            let album_refs = if t.album_artists.is_empty() {
                &a.artists
            } else {
                &t.album_artists
            };
            let composer = t
                .contributors
                .iter()
                .filter(|c| c.role.eq_ignore_ascii_case("composer"))
                .map(|c| c.artist.name.as_str())
                .chain(t.display_composer.as_deref())
                .collect::<Vec<_>>()
                .join(" ");
            let row = self.item(
                "track",
                &t.id,
                &t.title,
                Tags {
                    artist: names(&t.artists, t.artist.as_deref()),
                    album: &a.name,
                    album_artist: names(
                        album_refs,
                        t.display_album_artist.as_deref().or(a.artist.as_deref()),
                    ),
                    genre: genres(&t.genres, t.genre.as_deref()),
                    composer,
                    parent: Some(&a.id),
                    cover: t.cover_art.as_deref().or(a.cover_art.as_deref()),
                    created: t.created.as_deref(),
                    played: t.played.as_deref(),
                    starred: t.starred.as_deref(),
                    rating: t.user_rating,
                    plays: t.play_count,
                    disc: t.disc_number,
                    number: t.track,
                    duration: t.duration,
                },
                &t,
                None,
            )?;
            if let Some(played) = &t.played {
                self.tx
                    .prepare_cached(
                        "INSERT OR IGNORE INTO play_history(server,track,played)
                    SELECT ?1,?2,unixepoch(?3) WHERE unixepoch(?3) IS NOT NULL",
                    )?
                    .execute(params![self.server, t.id, played])?;
            }
            self.tags(row, &t.genres, t.genre.as_deref())?;
            self.credits(row, "track", &t.artists, t.artist_id.as_deref())?;
            self.credits(row, "album", album_refs, a.artist_id.as_deref())?;
        }
        // The local scanner reconciles file identity before rebuilding affected
        // albums. An edited file can move between albums in the same transaction.
        if self.server != crate::local::SOURCE_ID {
            for id in existing {
                self.delete("track", &id)?;
            }
        }
        Ok(())
    }
    pub fn delete(&self, kind: &str, id: &str) -> Result<()> {
        if kind == "album" {
            self.tx
                .prepare_cached("DELETE FROM items WHERE server=? AND kind='track' AND parent=?")?
                .execute(params![self.server, id])?;
        }
        self.tx
            .prepare_cached("DELETE FROM items WHERE server=? AND kind=? AND id=?")?
            .execute(params![self.server, kind, id])?;
        Ok(())
    }
    pub fn artist(&mut self, a: &Artist, rev: &[u8]) -> Result<()> {
        self.item(
            "artist",
            &a.id,
            &a.name,
            Tags {
                cover: a.cover_art.as_deref(),
                starred: a.starred.as_deref(),
                rating: a.user_rating,
                plays: a.play_count,
                played: a.played.as_deref(),
                ..Default::default()
            },
            a,
            Some(rev),
        )?;
        Ok(())
    }
    pub fn genre(&mut self, g: &Genre, rev: &[u8]) -> Result<()> {
        self.item("genre", &g.value, &g.value, Tags::default(), g, Some(rev))?;
        Ok(())
    }
    pub fn playlist(&mut self, mut p: Playlist, rev: &[u8]) -> Result<()> {
        let entries = std::mem::take(&mut p.entry);
        if p.song_count.is_some_and(|n| n != entries.len() as i64) {
            return Err(Error::Inconsistent("incomplete playlist"));
        }
        let row = self.item(
            "playlist",
            &p.id,
            &p.name,
            Tags {
                cover: p.cover_art.as_deref(),
                created: p.created.as_deref(),
                duration: p.duration,
                ..Default::default()
            },
            &p,
            Some(rev),
        )?;
        self.tx
            .prepare_cached("DELETE FROM playlist_entries WHERE playlist=?")?
            .execute([row])?;
        let mut insert = self
            .tx
            .prepare_cached("INSERT INTO playlist_entries VALUES(?,?,?)")?;
        for (i, t) in entries.iter().enumerate() {
            insert.execute(params![row, i as i64, t.id])?;
        }
        Ok(())
    }
    pub fn finish(self) -> Result<()> {
        let mut insert = self
            .tx
            .prepare_cached("INSERT OR IGNORE INTO vocabulary(term) VALUES(?)")?;
        for term in self.vocabulary {
            insert.execute([term])?;
        }
        Ok(())
    }
}
