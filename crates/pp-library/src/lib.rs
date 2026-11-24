//! On-disk Subsonic mirror. Give each UI worker a Reader; sync owns a separate
//! connection. All public read operations are offline.
#![forbid(unsafe_code)]
mod read;
mod search;
pub use search::*;
mod store;
mod sync;

pub use pp_subsonic::{Album, Artist, ConnectionOptions, Genre, Playlist, ServerInfo, Track};
pub use read::*;
pub use sync::*;
pub use tokio_util::sync::CancellationToken;

use pp_subsonic::Client;
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Protocol(#[from] pp_subsonic::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("Sync cancelled")]
    Cancelled,
    #[error("Another sync is running")]
    Busy,
    #[error("Mirror schema is newer than this player")]
    NewerSchema,
    #[error("Mirror worker stopped")]
    Worker,
    #[error("Inconsistent library: {0}")]
    Inconsistent(&'static str),
}
pub type Result<T> = std::result::Result<T, Error>;
#[derive(Clone)]
pub struct Library {
    path: PathBuf,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub address: String,
    pub username: String,
    pub info: ServerInfo,
    pub options: ConnectionOptions,
    pub last_sync: Option<i64>,
}
impl Library {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let library = Self {
            path: path.as_ref().to_owned(),
        };
        let mut db = library.writer()?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > 2 {
            return Err(Error::NewerSchema);
        }
        if version < 1 {
            tx.execute_batch(include_str!("schema.sql"))?;
        }
        if version < 2 {
            tx.execute_batch("DROP TRIGGER words_insert; DROP TRIGGER words_update; DROP TRIGGER words_delete; DROP TABLE words;")?;
            for kind in search::KINDS {
                tx.execute_batch(&include_str!("search-index.sql").replace("KIND", kind.key()))?;
            }
            tx.pragma_update(None, "user_version", 2)?;
        }
        tx.commit()?;
        Ok(library)
    }
    fn writer(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_secs(8))?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.set_prepared_statement_cache_capacity(64);
        Ok(db)
    }
    pub fn reader(&self) -> Result<Reader> {
        let db = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        db.set_prepared_statement_cache_capacity(96);
        Ok(Reader { db })
    }
    /// Store only non-secret connection metadata. Account IDs identify an immutable server/user pair.
    pub fn save_server(
        &self,
        id: &str,
        client: &Client,
        info: &ServerInfo,
        options: &ConnectionOptions,
    ) -> Result<()> {
        let db = self.writer()?;
        let changed=db.execute("INSERT INTO servers(id,address,username,info,options) VALUES(?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET info=excluded.info,options=excluded.options WHERE address=excluded.address AND username=excluded.username",
            params![id,client.server_address(),client.username(),serde_json::to_string(info)?,serde_json::to_string(options)?])?;
        if changed == 0 {
            return Err(Error::Inconsistent("server ID belongs to another account"));
        }
        Ok(())
    }
}
pub(crate) fn fold(input: &str) -> String {
    input
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .nfc()
        .collect()
}
