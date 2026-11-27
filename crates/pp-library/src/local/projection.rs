use super::{SOURCE_ID, check, tags::TaggedTrack};
use crate::{
    Album, Artist, CancellationToken, Genre, Result,
    store::{Batch, revision},
};
use rusqlite::{Transaction, params};
use std::collections::{BTreeSet, HashMap};

pub(super) fn refresh(
    tx: &Transaction<'_>,
    albums: &BTreeSet<String>,
    cancel: &CancellationToken,
) -> Result<()> {
    if albums.is_empty() {
        return Ok(());
    }
    let mut batch = Batch::new(tx, SOURCE_ID);
    let mut artists = HashMap::new();
    for id in albums {
        check(cancel)?;
        let mut tracks = tx
            .prepare_cached(
                "SELECT f.data,f.cover,f.embedded,r.rating FROM local_files f
             LEFT JOIN local_ratings r ON r.track=f.id WHERE f.album=? ORDER BY f.path",
            )?
            .query_map([id], |r| {
                Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .map(|row| {
                let (data, cover, embedded, rating) = row?;
                let mut item: TaggedTrack = serde_json::from_str(&data)?;
                item.track.cover_art = cover;
                item.track.user_rating = rating;
                Ok((item, embedded))
            })
            .collect::<Result<Vec<(TaggedTrack, bool)>>>()?;
        if tracks.is_empty() {
            tx.execute(
                "DELETE FROM items WHERE server=? AND kind='album' AND id=?",
                params![SOURCE_ID, id],
            )?;
            continue;
        }
        tracks.sort_by_key(|(row, _)| (row.track.disc_number, row.track.track));
        for (item, _) in &tracks {
            for (reference, mbid) in [
                (&item.track.artists[0], &item.artist_mbid),
                (&item.track.album_artists[0], &item.album_artist_mbid),
            ] {
                let artist = artists
                    .entry(reference.id.clone())
                    .or_insert_with(|| Artist {
                        id: reference.id.clone(),
                        name: reference.name.clone(),
                        ..Artist::default()
                    });
                if artist.music_brainz_id.is_none() {
                    artist.music_brainz_id.clone_from(mbid);
                }
            }
        }
        let (item, _) = &tracks[0];
        let track = &item.track;
        let mut genres: Vec<_> = tracks
            .iter()
            .filter_map(|(item, _)| item.track.genre.as_ref())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|name| pp_subsonic::Named { name: name.clone() })
            .collect();
        if let Some(index) = genres
            .iter()
            .position(|name| Some(&name.name) == track.genre.as_ref())
        {
            genres.swap(0, index);
        }
        let mut album = Album {
            id: id.clone(),
            name: track.album.clone().unwrap_or_default(),
            artist: track.display_album_artist.clone(),
            artist_id: track.album_artists.first().map(|a| a.id.clone()),
            artists: track.album_artists.clone(),
            music_brainz_id: tracks.iter().find_map(|(item, _)| item.release_id.clone()),
            song_count: Some(tracks.len() as i64),
            duration: Some(
                tracks
                    .iter()
                    .filter_map(|(item, _)| item.track.duration)
                    .sum(),
            ),
            created: tracks
                .iter()
                .filter_map(|(item, _)| item.track.created.as_ref())
                .max()
                .cloned(),
            year: tracks.iter().find_map(|(item, _)| item.track.year),
            genre: genres.first().map(|tag| tag.name.clone()),
            genres,
            cover_art: tracks
                .iter()
                .filter(|(_, embedded)| *embedded)
                .chain(tracks.iter())
                .find_map(|(item, _)| item.track.cover_art.clone()),
            ..Album::default()
        };
        album.song = tracks.into_iter().map(|(item, _)| item.track).collect();
        let rev = revision(&album)?;
        batch.album(album, &rev)?;
    }
    for artist in artists.values() {
        check(cancel)?;
        batch.artist(artist, &revision(artist)?)?;
    }
    tx.execute(
        "DELETE FROM items AS a WHERE a.server=? AND a.kind='artist' AND NOT EXISTS(
           SELECT 1 FROM credits c JOIN items i ON i.rowid=c.item
           WHERE c.artist_id=a.id AND i.server=a.server)",
        [SOURCE_ID],
    )?;
    let genres = tx
        .prepare_cached(
            "SELECT g.genre, sum(i.kind='track'), sum(i.kind='album')
         FROM items i JOIN item_genres g ON g.item=i.rowid
         WHERE i.server=? GROUP BY g.genre",
        )?
        .query_map([SOURCE_ID], |r| {
            Ok(Genre {
                value: r.get(0)?,
                song_count: r.get(1)?,
                album_count: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for genre in genres {
        check(cancel)?;
        let rev = revision(&genre)?;
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM items WHERE server=? AND kind='genre' AND id=? AND revision=?)",
            params![SOURCE_ID, genre.value, rev], |r| r.get::<_, bool>(0),
        )? {
            batch.genre(&genre, &rev)?;
        }
    }
    tx.execute(
        "DELETE FROM items AS genre WHERE genre.server=? AND genre.kind='genre' AND NOT EXISTS(
           SELECT 1 FROM item_genres g JOIN items i ON i.rowid=g.item
           WHERE g.genre=genre.id AND i.server=genre.server)",
        [SOURCE_ID],
    )?;
    tx.execute("DELETE FROM for_you_cache WHERE server=?", [SOURCE_ID])?;
    batch.finish()
}
