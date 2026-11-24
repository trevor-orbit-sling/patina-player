use crate::{
    store::{Batch, revision},
    *,
};
use futures_util::{StreamExt, TryStreamExt, stream};
use rusqlite::Transaction;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    time::{SystemTime, UNIX_EPOCH},
};
type Revisions = HashMap<(String, String), Vec<u8>>;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Progress {
    pub albums_seen: usize,
    pub albums_fetched: usize,
    pub tracks_fetched: usize,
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
        server: &str,
        work: impl FnOnce(&mut Batch<'_, '_>) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let server = server.to_owned();
        self.database(move |db| {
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
        let path = self.path.with_added_extension("sync-lock");
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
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
        let (mut previous, watermark) = self
            .database(move |db| {
                let watermark = db.query_row(
                    "SELECT index_modified FROM servers WHERE id=? AND address=? AND username=?",
                    params![account, addr, user],
                    |r| r.get::<_, Option<i64>>(0),
                )?;
                let revisions = db
                    .prepare("SELECT kind,id,revision FROM items WHERE server=? AND kind!='track'")?
                    .query_map([account], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
                    .collect::<rusqlite::Result<Revisions>>()?;
                Ok((revisions, watermark))
            })
            .await?;
        let mut stats = Progress {
            albums_seen: 0,
            albums_fetched: 0,
            tracks_fetched: 0,
        };
        progress(stats);
        // Only race cancellation against network I/O. Always join an in-flight SQL batch before releasing the lock.
        macro_rules! fetch {($f:expr)=>{tokio::select!{biased; _=cancel.cancelled()=>return Err(Error::Cancelled),result=$f=>result?}};}
        let index = fetch!(client.get_indexes(watermark.unwrap_or(0)));
        let (artists, genres, playlists, stars) = fetch!(async {
            tokio::try_join!(
                client.get_artists(),
                client.get_genres(),
                client.get_playlists(),
                client.get_starred2()
            )
        });
        let mut changed_artists = Vec::new();
        let mut changed_genres = Vec::new();
        for a in artists {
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
        self.batch(server, move |b| {
            for (a, r) in changed_artists {
                b.artist(&a, &r)?;
            }
            for (g, r) in changed_genres {
                b.genre(&g, &r)?;
            }
            Ok(())
        })
        .await?;
        let account = server.to_owned();
        let mut star_changes=self.database(move|db|{
            let current:HashMap<String,(String,String)>=db.prepare("SELECT id,parent,starred FROM items WHERE server=? AND kind='track' AND starred IS NOT NULL")?.query_map([account],|r|Ok((r.get(0)?,(r.get(1)?,r.get(2)?))))?.collect::<rusqlite::Result<_>>()?;
            let mut old=current;let mut changed=HashSet::new();
            for t in stars.song {let prior=old.remove(&t.id);if prior.as_ref().map(|p|&p.1)!=t.starred.as_ref() && let Some(album)=t.album_id {changed.insert(album);}}
            changed.extend(old.into_values().map(|(album,_)|album));Ok(changed)
        }).await?;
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
                if mode == SyncMode::RefreshAll
                    || prior.as_ref() != Some(&r)
                    || star_changes.remove(&a.id)
                {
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
                self.batch(server, move |b| {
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
                self.batch(server, move |b| b.playlist(detail, &rev))
                    .await?;
            }
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let deleted_albums = previous.keys().filter(|(k, _)| k == "album").count();
        let finished_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        self.batch(server, move |b| {
            for (kind, id) in previous.into_keys() {
                b.delete(&kind, &id)?;
            }
            mark_synced(
                b.tx,
                b.server,
                index.last_modified.or(watermark),
                finished_at,
            )
        })
        .await?;
        Ok(SyncReport {
            progress: stats,
            deleted_albums,
            finished_at,
        })
    }
}
fn mark_synced(
    tx: &Transaction<'_>,
    server: &str,
    index: Option<i64>,
    finished: i64,
) -> Result<()> {
    tx.execute(
        "UPDATE servers SET index_modified=?,last_sync=? WHERE id=?",
        params![index, finished, server],
    )?;
    Ok(())
}
