//! Account metadata lives in the mirror. The verified secret only lives in the system's password store.
use crate::{App, Event};
use pp_library::{CancellationToken, Library, Progress, Server, SyncMode, local::SOURCE_ID};
use pp_subsonic::{AuthMode, Client, ConnectionOptions, Error, Secret, SecretService, ServerInfo};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::Mutex;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
    pub fingerprint: Option<String>,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            fingerprint: None,
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        // Server-provided errors can echo submitted data. Do not pass their text through.
        let code = match &error {
            Error::Auth(_) => "auth",
            Error::Unreachable => "unreachable",
            Error::Certificate { .. } => "certificate",
            Error::Tls => "tls",
            Error::Server { .. } => "server",
            Error::Protocol(_) => "protocol",
            Error::PlainHttp => "plain-http",
            Error::WriteDenied => "write-denied",
            Error::Keyring => "keyring",
            Error::ApiKeyRequired => "api-key-required",
        };
        let fingerprint = match &error {
            Error::Certificate { fingerprint } => Some(fingerprint.clone()),
            _ => None,
        };
        let message = match error {
            Error::Server { code, .. } => {
                format!("The music server returned Subsonic error {code}.")
            }
            _ => error.to_string(),
        };
        Self {
            code,
            message,
            fingerprint,
        }
    }
}

impl From<pp_library::Error> for Failure {
    fn from(error: pp_library::Error) -> Self {
        match error {
            pp_library::Error::Protocol(error) => error.into(),
            pp_library::Error::Busy => Self::new("busy", "A library sync is already running."),
            pp_library::Error::Inconsistent(why) => Self::new(
                "library",
                format!("The server's answer did not add up: {why}."),
            ),
            pp_library::Error::Cancelled => Self::new("cancelled", "The sync was cancelled."),
            other => {
                eprintln!("patina-player: library error: {other:?}");
                Self::new(
                    "library",
                    format!("Could not read or update the local library ({other})."),
                )
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    pub url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub allow_plain_http: bool,
    pub trusted_fingerprint: Option<String>,
    pub use_api_key: Option<bool>,
}

impl Credentials {
    async fn verify(self, accounts: &Accounts) -> Result<(Client, ServerInfo, String), Failure> {
        let address = self.url.trim();
        let address = if address.contains("://") {
            address.to_owned()
        } else {
            format!("https://{address}")
        };
        let previous = self.id.as_ref().and_then(|id| accounts.profile(id));
        let secret = if self.password.is_empty() {
            let id = self.id.ok_or(Error::Auth(40))?;
            let store = accounts.credentials.clone();
            blocking(move || Ok(store.load(&id)?)).await?
        } else {
            Secret::new(self.password)
        };
        let mode = match self.use_api_key {
            Some(true) => AuthMode::ApiKey,
            Some(false) => AuthMode::SaltedToken,
            None => previous.as_ref().map_or(AuthMode::SaltedToken, |profile| {
                profile.server.info.auth_mode
            }),
        };
        let trusted_fingerprint = self.trusted_fingerprint.or_else(|| {
            previous
                .as_ref()
                .filter(|profile| {
                    profile.server.address.trim_end_matches('/') == address.trim_end_matches('/')
                })
                .and_then(|profile| profile.server.options.trusted_fingerprint.clone())
        });
        let client = Client::new(
            &address,
            self.username.trim(),
            mode,
            secret,
            ConnectionOptions {
                allow_plain_http: self.allow_plain_http,
                trusted_fingerprint,
                ..Default::default()
            },
        )?;
        if previous
            .as_ref()
            .is_some_and(|profile| profile.server.id != account_id(&client))
        {
            return Err(Failure::new(
                "protocol",
                "Add a separate server to use a different address or username.",
            ));
        }
        let info = client.verify().await?;
        let name = display_name(&self.name, &client.server_address());
        Ok((client, info, name))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionInfo {
    pub server_type: Option<String>,
    pub server_version: Option<String>,
    pub api_version: String,
    pub open_subsonic: bool,
    pub extensions: Vec<Extension>,
    pub auth_mode: &'static str,
}

#[derive(Clone, Serialize)]
pub struct Extension {
    pub name: String,
    pub versions: Vec<i64>,
}

impl From<ServerInfo> for ConnectionInfo {
    fn from(info: ServerInfo) -> Self {
        Self {
            api_version: info.ping.version,
            server_version: info.ping.server_version,
            server_type: info.ping.server_type,
            open_subsonic: info.ping.open_subsonic.unwrap_or(false),
            extensions: info
                .extensions
                .into_iter()
                .map(|ext| Extension {
                    name: ext.name,
                    versions: ext.versions,
                })
                .collect(),
            auth_mode: match info.auth_mode {
                AuthMode::SaltedToken => "salted-token",
                AuthMode::ApiKey => "api-key",
            },
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerProfile {
    pub id: String,
    pub name: String,
    pub url: String,
    pub username: String,
    pub probe: ConnectionInfo,
    pub allow_plain_http: bool,
    pub active: bool,
    pub last_synced_at: Option<String>,
}

#[derive(Clone)]
struct Profile {
    server: Server,
    name: String,
    active: bool,
}

impl From<Profile> for ServerProfile {
    fn from(profile: Profile) -> Self {
        let server = profile.server;
        Self {
            id: server.id,
            name: profile.name,
            url: server.address,
            username: server.username,
            probe: server.info.into(),
            allow_plain_http: server.options.allow_plain_http,
            active: profile.active,
            last_synced_at: server.last_sync.and_then(|stamp| {
                time::OffsetDateTime::from_unix_timestamp(stamp)
                    .ok()?
                    .format(&time::format_description::well_known::Rfc3339)
                    .ok()
            }),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum SyncStatus {
    #[default]
    Idle,
    Running {
        progress: SyncProgress,
    },
    Complete {
        progress: SyncProgress,
        #[serde(rename = "finishedAt")]
        finished_at: i64,
    },
    Error {
        error: Failure,
    },
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgress {
    pub albums_seen: usize,
    pub albums_fetched: usize,
    pub tracks_fetched: usize,
    pub tracks_compared: usize,
}

impl From<Progress> for SyncProgress {
    fn from(progress: Progress) -> Self {
        Self {
            albums_seen: progress.albums_seen,
            albums_fetched: progress.albums_fetched,
            tracks_fetched: progress.tracks_fetched,
            tracks_compared: progress.tracks_compared,
        }
    }
}

#[derive(Default)]
struct SyncSlot {
    status: SyncStatus,
    generation: u64,
    cancel: CancellationToken,
    last: Option<serde_json::Value>,
}

pub(crate) struct Accounts {
    pub library: Library,
    db: PathBuf,
    profiles: RwLock<Vec<Profile>>,
    local_active: AtomicBool,
    client: Mutex<Option<(String, Client)>>,
    sync: RwLock<SyncSlot>,
    sync_gate: Mutex<()>,
    pub(crate) operations: Mutex<()>,
    credentials: Arc<dyn pp_subsonic::CredentialStore>,
}

impl Accounts {
    pub fn open(dir: &Path) -> pp_library::Result<Self> {
        Self::open_with_store(dir, Arc::new(SecretService))
    }

    fn open_with_store(
        dir: &Path,
        credentials: Arc<dyn pp_subsonic::CredentialStore>,
    ) -> pp_library::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let db = dir.join("library.sqlite");
        let library = Library::open(&db)?;
        let connection = account_db(&db)?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS patina_accounts (
            id TEXT PRIMARY KEY REFERENCES servers ON DELETE CASCADE,
            name TEXT NOT NULL, active INTEGER NOT NULL
        ) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS patina_account_writes (
            id TEXT PRIMARY KEY REFERENCES servers ON DELETE CASCADE,
            scrobble INTEGER NOT NULL DEFAULT 0, favourites INTEGER NOT NULL DEFAULT 0,
            playlists INTEGER NOT NULL DEFAULT 0, play_queue INTEGER NOT NULL DEFAULT 0
        ) WITHOUT ROWID;",
        )?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS patina_local_selection (
            selected INTEGER PRIMARY KEY CHECK(selected=1)
        ) WITHOUT ROWID;",
        )?;
        let has_folders = !library.reader()?.local_folders()?.is_empty();
        let local_selected = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM patina_local_selection)",
            [],
            |row| row.get::<_, bool>(0),
        )?;
        let mut profiles = Vec::new();
        for server in library.reader()?.servers()? {
            let stored = connection.query_row(
                "SELECT name,active FROM patina_accounts WHERE id=?",
                [&server.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            );
            let (name, active): (String, bool) = match stored {
                Ok(value) => value,
                Err(rusqlite::Error::QueryReturnedNoRows) => (host_name(&server.address), false),
                Err(error) => return Err(error.into()),
            };
            // Before names defaulted to the host, an unnamed server was saved under its whole
            // address. Those become the host name once; a name the user typed is left alone.
            let name = if is_address(&name, &server.address) {
                let host = host_name(&server.address);
                connection.execute(
                    "UPDATE patina_accounts SET name=? WHERE id=?",
                    params![host, server.id],
                )?;
                host
            } else {
                name
            };
            profiles.push(Profile {
                server,
                name,
                active,
            });
        }
        if !profiles.iter().any(|profile| profile.active)
            && let Some(first) = profiles.first_mut()
        {
            first.active = true;
        }
        Ok(Self {
            library,
            db,
            local_active: AtomicBool::new(has_folders && (local_selected || profiles.is_empty())),
            profiles: RwLock::new(profiles),
            client: Mutex::new(None),
            sync: RwLock::new(SyncSlot {
                last: std::fs::read(dir.join("last-sync.json"))
                    .ok()
                    .and_then(|data| serde_json::from_slice(&data).ok()),
                ..SyncSlot::default()
            }),
            sync_gate: Mutex::new(()),
            operations: Mutex::new(()),
            credentials,
        })
    }

    fn profile(&self, id: &str) -> Option<Profile> {
        self.profiles
            .read()
            .unwrap()
            .iter()
            .find(|profile| profile.server.id == id)
            .cloned()
    }

    fn active(&self) -> Option<Profile> {
        self.profiles
            .read()
            .unwrap()
            .iter()
            .find(|profile| profile.active)
            .cloned()
    }

    pub fn is_local(&self) -> bool {
        self.local_active.load(Ordering::Acquire)
    }

    pub(crate) fn active_server_address(&self) -> Option<String> {
        if self.is_local() {
            return None;
        }
        self.active().map(|profile| profile.server.address)
    }

    pub fn id(&self) -> Option<String> {
        if self.is_local() {
            return Some(SOURCE_ID.into());
        }
        self.profiles
            .read()
            .unwrap()
            .iter()
            .find(|profile| profile.active)
            .map(|profile| profile.server.id.clone())
    }

    pub fn supports(&self, id: &str, extension: &str) -> bool {
        self.profile(id).is_some_and(|profile| {
            profile
                .server
                .info
                .extensions
                .iter()
                .any(|item| item.name == extension && !item.versions.is_empty())
        })
    }

    pub async fn client(&self) -> Result<(String, Client), Failure> {
        let mut cached = self.client.lock().await;
        if self.is_local() {
            return Err(signed_out());
        }
        let server = self.active().ok_or_else(signed_out)?.server;
        let id = server.id.clone();
        if let Some((key, client)) = cached.as_ref()
            && key == &id
        {
            return Ok((id, client.clone()));
        }
        let store = self.credentials.clone();
        let client = blocking(move || server.reconnect(&*store).map_err(Into::into)).await?;
        *cached = Some((id.clone(), client.clone()));
        Ok((id, client))
    }

    async fn save(
        &self,
        client: Client,
        info: ServerInfo,
        name: String,
    ) -> Result<ServerProfile, Failure> {
        let mut cached = self.client.lock().await;
        let id = account_id(&client);
        let previous = self.profile(&id);
        let profile = Profile {
            active: self.active().is_none()
                || previous.as_ref().is_some_and(|profile| profile.active),
            name,
            server: Server {
                id,
                address: client.server_address(),
                username: client.username().to_owned(),
                options: client.options().clone(),
                info,
                last_sync: previous
                    .as_ref()
                    .and_then(|profile| profile.server.last_sync),
            },
        };
        let stored = profile.clone();
        let writer = self.library.clone();
        let store = self.credentials.clone();
        let verified = client.clone();
        let db = self.db.clone();
        blocking(move || {
            let old = if previous.is_some() {
                store.load(&stored.server.id).ok()
            } else {
                None
            };
            verified.save_credential(&*store, &stored.server.id)?;
            let saved = (|| -> Result<(), Failure> {
                writer.save_server(&stored.server.id, &verified, &stored.server.info)?;
                save_profile(&account_db(&db)?, &stored)?;
                Ok(())
            })();
            if let Err(error) = saved {
                if let Some(old) = old {
                    let _ = store.save(&stored.server.id, &old);
                } else {
                    let _ = store.remove(&stored.server.id);
                    if previous.is_none()
                        && let Ok(db) = account_db(&db)
                    {
                        let _ = db.execute("DELETE FROM servers WHERE id=?", [&stored.server.id]);
                    }
                }
                return Err(error);
            }
            Ok(())
        })
        .await?;
        if profile.active {
            *cached = Some((profile.server.id.clone(), client));
        }
        let mut profiles = self.profiles.write().unwrap();
        if let Some(saved) = profiles
            .iter_mut()
            .find(|saved| saved.server.id == profile.server.id)
        {
            let mut updated = profile.clone();
            updated.server.last_sync = saved.server.last_sync.or(updated.server.last_sync);
            *saved = updated;
        } else {
            profiles.push(profile.clone());
        }
        Ok(profile.into())
    }
}

/// What Patina may change on one server. Everything is off until the user turns it on:
/// a player that edits a shared library without being asked is not acceptable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Writes {
    /// Report plays (scrobble, play counts). Stored; nothing sends them yet.
    pub scrobble: bool,
    /// Star and unstar on the server when a favourite changes here.
    pub favourites: bool,
    /// Create and edit playlists. Stored; nothing sends them yet.
    pub playlists: bool,
    /// Save the play queue for other clients. Stored; nothing sends it yet.
    pub play_queue: bool,
}

fn read_writes(db: &Connection, id: &str) -> rusqlite::Result<Writes> {
    let found = db.query_row(
        "SELECT scrobble,favourites,playlists,play_queue FROM patina_account_writes WHERE id=?",
        [id],
        |row| {
            Ok(Writes {
                scrobble: row.get(0)?,
                favourites: row.get(1)?,
                playlists: row.get(2)?,
                play_queue: row.get(3)?,
            })
        },
    );
    match found {
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(Writes::default()),
        other => other,
    }
}

impl Accounts {
    /// The active server's write permissions, read fresh from disk.
    pub async fn writes(&self) -> Result<Writes, Failure> {
        let id = self.id().ok_or_else(signed_out)?;
        let db = self.db.clone();
        blocking(move || Ok(read_writes(&account_db(&db)?, &id)?)).await
    }

    /// A client for the active server that is allowed to write. Callers check [`Writes`] first.
    pub async fn write_client(&self) -> Result<Client, Failure> {
        let mut server = self.active().ok_or_else(signed_out)?.server;
        server.options.write_policy = pp_subsonic::WritePolicy::Allow;
        let (id, cached) = self.client().await?;
        if id != server.id {
            return Err(signed_out());
        }
        let activity = cached.activity();
        let store = self.credentials.clone();
        blocking(move || Ok(server.reconnect(&*store)?.with_activity(activity))).await
    }
}

/// The part of a server address people recognise: `music.example.net`, or `127.0.0.1:4533`.
/// No scheme, sign-in, path or trailing slash.
pub(crate) fn host_name(address: &str) -> String {
    let rest = address.trim();
    let rest = rest.split_once("://").map_or(rest, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host.is_empty() {
        address.trim().to_owned()
    } else {
        host.to_lowercase()
    }
}

/// True when a saved name is only the server's address written out.
fn is_address(name: &str, address: &str) -> bool {
    let plain = |text: &str| text.trim().trim_end_matches('/').to_lowercase();
    let name = plain(name);
    !name.is_empty() && (name == plain(address) || name.contains("://"))
}

const NAME_LIMIT: usize = 80;

/// The name to show for a server: what the user typed, or its host name when they typed nothing.
fn display_name(typed: &str, address: &str) -> String {
    let typed = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    if typed.is_empty() {
        host_name(address)
    } else {
        let cut: String = typed.chars().take(NAME_LIMIT).collect();
        cut.trim_end().to_owned()
    }
}

fn account_db(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(8))?;
    db.pragma_update(None, "foreign_keys", true)?;
    Ok(db)
}

fn save_profile(db: &Connection, profile: &Profile) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO patina_accounts(id,name,active) VALUES(?,?,?)
        ON CONFLICT(id) DO UPDATE SET name=excluded.name,active=excluded.active",
        params![profile.server.id, profile.name, profile.active],
    )?;
    Ok(())
}

fn account_id(client: &Client) -> String {
    let mut hash = Sha256::new();
    hash.update(client.server_address().as_bytes());
    hash.update([0]);
    hash.update(client.username().as_bytes());
    format!("{:x}", hash.finalize())
}

fn signed_out() -> Failure {
    Failure::new("signed-out", "Connect a music server first.")
}

pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Failure::new("worker", "A background task stopped unexpectedly."))?
}

fn publish(app: &App, state: &Accounts, generation: u64, status: SyncStatus) {
    let mut slot = state.sync.write().unwrap();
    if slot.generation == generation {
        slot.status = status.clone();
        app.publish(Event::LibrarySync(status));
    }
}

fn reset_sync(app: &App, state: &Accounts) {
    let mut slot = state.sync.write().unwrap();
    slot.cancel.cancel();
    slot.generation += 1;
    slot.status = SyncStatus::Idle;
    app.publish(Event::LibrarySync(SyncStatus::Idle));
}

fn log_error_chain(error: &(dyn std::error::Error + 'static)) {
    let mut current = Some(error);
    let mut depth = 0;
    while let Some(cause) = current {
        let message = if matches!(
            cause.downcast_ref::<pp_library::Error>(),
            Some(pp_library::Error::Protocol(
                pp_subsonic::Error::Server { .. }
            ))
        ) || matches!(
            cause.downcast_ref::<pp_subsonic::Error>(),
            Some(pp_subsonic::Error::Server { .. })
        ) {
            "Subsonic server error (server text omitted)".to_owned()
        } else {
            pp_subsonic::redact_text(&cause.to_string())
        };
        tracing::error!(depth, message, "sync error cause");
        current = cause.source();
        depth += 1;
    }
}

pub(crate) fn start_sync(app: &App) -> Result<(), Failure> {
    let state = &app.core.accounts;
    let id = state
        .id()
        .filter(|id| id != SOURCE_ID)
        .ok_or_else(signed_out)?;
    let (generation, cancel) = {
        let mut slot = state.sync.write().unwrap();
        if matches!(slot.status, SyncStatus::Running { .. }) {
            return Ok(());
        }
        slot.generation += 1;
        slot.cancel = CancellationToken::new();
        slot.status = SyncStatus::Running {
            progress: SyncProgress::default(),
        };
        app.publish(Event::LibrarySync(slot.status.clone()));
        (slot.generation, slot.cancel.clone())
    };
    let app = app.clone();
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        tracing::info!("library sync started");
        let state = &app.core.accounts;
        let _gate = state.sync_gate.lock().await;
        if cancel.is_cancelled() {
            return;
        }
        let result = async {
            let (active, client) = state.client().await?;
            if active != id {
                return Err(signed_out());
            }
            let report = state
                .library
                .sync(&id, &client, SyncMode::Incremental, &cancel, |progress| {
                    publish(
                        &app,
                        state,
                        generation,
                        SyncStatus::Running {
                            progress: progress.into(),
                        },
                    );
                })
                .await
                .map_err(|error| {
                    log_error_chain(&error);
                    Failure::from(error)
                })?;
            if let Some(current) = state
                .profiles
                .write()
                .unwrap()
                .iter_mut()
                .find(|profile| profile.server.id == id)
            {
                current.server.last_sync = Some(report.finished_at);
            }
            Ok::<_, Failure>(SyncStatus::Complete {
                progress: report.progress.into(),
                finished_at: report.finished_at,
            })
        }
        .await;
        match &result {
            Ok(SyncStatus::Complete { progress, .. }) => tracing::info!(
                albums = progress.albums_fetched,
                tracks = progress.tracks_fetched,
                elapsed_ms = started.elapsed().as_millis(),
                "library sync complete"
            ),
            Err(error) => tracing::error!(
                code = error.code,
                elapsed_ms = started.elapsed().as_millis(),
                "library sync failed"
            ),
            _ => {}
        }
        {
            let mut slot = state.sync.write().unwrap();
            if slot.generation == generation {
                let progress = match &slot.status {
                    SyncStatus::Running { progress } => *progress,
                    _ => SyncProgress::default(),
                };
                let (ok, error) = match &result {
                    Ok(_) => (true, None),
                    Err(e) => (false, Some(e.code)),
                };
                let last = serde_json::json!({"serverId": id, "at": time::OffsetDateTime::now_utc().unix_timestamp(), "ok": ok, "error": error, "albums": progress.albums_fetched, "tracks": progress.tracks_fetched, "durationMs": started.elapsed().as_millis()});
                if let Some(dir) = state.db.parent()
                    && let Ok(data) = serde_json::to_vec(&last)
                {
                    let _ = std::fs::write(dir.join("last-sync.json"), data);
                }
                slot.last = Some(last);
            }
        }
        publish(
            &app,
            state,
            generation,
            result.unwrap_or_else(|error| SyncStatus::Error { error }),
        );
    });
    Ok(())
}

async fn select(app: &App, id: String, remove: bool) -> Result<(), Failure> {
    let state = &app.core.accounts;
    let _ops = state.operations.lock().await;
    let profile = state
        .profile(&id)
        .ok_or_else(|| Failure::new("account", "That music server is no longer configured."))?;
    if !remove && profile.active && !state.is_local() {
        return Ok(());
    }
    let mut next = state.profiles.read().unwrap().clone();
    if remove {
        next.retain(|profile| profile.server.id != id);
        if profile.active
            && let Some(first) = next.first_mut()
        {
            first.active = true;
        }
    } else {
        for profile in &mut next {
            profile.active = profile.server.id == id;
        }
    }
    let changes_active = !remove || (profile.active && !state.is_local());
    if changes_active {
        app.core.control.clear().await?;
        reset_sync(app, state);
    }
    let mut cached = state.client.lock().await;
    let db_path = state.db.clone();
    let profiles = next.clone();
    let removed = remove.then_some(id);
    let store = state.credentials.clone();
    let result = blocking(move || {
        let mut db = account_db(&db_path)?;
        let tx = db.transaction()?;
        for profile in profiles {
            save_profile(&tx, &profile)?;
        }
        if let Some(id) = &removed {
            tx.execute("DELETE FROM servers WHERE id=?", [id])?;
        } else {
            tx.execute("DELETE FROM patina_local_selection", [])?;
        }
        tx.commit()?;
        if let Some(id) = removed {
            // An unavailable keyring should not prevent deleting a server's local metadata.
            let _ = store.remove(&id);
        }
        Ok(())
    })
    .await;
    if result.is_ok() {
        if changes_active {
            *cached = None;
            state.local_active.store(false, Ordering::Release);
        }
        *state.profiles.write().unwrap() = next;
    }
    drop(cached);
    if changes_active && state.id().is_some() {
        crate::player::warm(app);
        start_sync(app)?;
    }
    result
}

pub(crate) async fn select_local(app: &App, enabled: bool) -> Result<(), Failure> {
    let state = &app.core.accounts;
    let _ops = state.operations.lock().await;
    if enabled && !app.local().has_folders() {
        return Err(Failure::new("folder", "Add a music folder first."));
    }
    if enabled == state.is_local() {
        return Ok(());
    }
    // Source changes clear the source-scoped queue and hand audio back to the computer.
    let _route = app.core.cast_selection.lock().await;
    app.core.control.clear().await?;
    if app.cast().current().is_some() {
        app.core.control.route(None).await?;
    }
    let db = state.db.clone();
    blocking(move || {
        let db = account_db(&db)?;
        if enabled {
            db.execute("INSERT OR IGNORE INTO patina_local_selection VALUES(1)", [])?;
        } else {
            db.execute("DELETE FROM patina_local_selection", [])?;
        }
        Ok(())
    })
    .await?;
    state.local_active.store(enabled, Ordering::Release);
    reset_sync(app, state);
    if !enabled && state.id().is_some() {
        start_sync(app)?;
    }
    Ok(())
}

pub(crate) fn diagnostics_last_sync(state: &Accounts) -> Option<serde_json::Value> {
    let id = state.id()?;
    let mut last = state.sync.read().unwrap().last.clone()?;
    if last["serverId"].as_str() != Some(&id) {
        return None;
    }
    last.as_object_mut()?.remove("serverId");
    Some(last)
}

impl crate::ServerApi<'_> {
    /// Reading the popover never constructs a client or touches the keyring or network.
    pub async fn recent_activity(&self, account: &str) -> pp_subsonic::ActivitySnapshot {
        self.0
            .core
            .accounts
            .client
            .lock()
            .await
            .as_ref()
            .filter(|(id, _)| id == account)
            .map(|(_, client)| client.activity().snapshot())
            .unwrap_or_default()
    }

    pub async fn writes(&self, id: String) -> Result<Writes, Failure> {
        let state = &self.0.core.accounts;
        let db = state.db.clone();
        blocking(move || Ok(read_writes(&account_db(&db)?, &id)?)).await
    }

    pub async fn set_writes(&self, id: String, writes: Writes) -> Result<(), Failure> {
        let state = &self.0.core.accounts;
        if state.profile(&id).is_none() {
            return Err(Failure::new(
                "account",
                "That music server is no longer configured.",
            ));
        }
        let db = state.db.clone();
        blocking(move || {
        account_db(&db)?.execute(
            "INSERT INTO patina_account_writes(id,scrobble,favourites,playlists,play_queue)
            VALUES(?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET scrobble=excluded.scrobble,
            favourites=excluded.favourites,playlists=excluded.playlists,play_queue=excluded.play_queue",
            params![id, writes.scrobble, writes.favourites, writes.playlists, writes.play_queue],
        )?;
        Ok(())
    })
    .await
    }

    /// Rename a saved server. An empty name puts the host name back. Nothing is sent to the server.
    pub async fn rename(&self, id: String, name: String) -> Result<ServerProfile, Failure> {
        let state = &self.0.core.accounts;
        let _ops = state.operations.lock().await;
        let mut profile = state
            .profile(&id)
            .ok_or_else(|| Failure::new("account", "That music server is no longer configured."))?;
        profile.name = display_name(&name, &profile.server.address);
        let db = state.db.clone();
        let stored = profile.clone();
        blocking(move || Ok(save_profile(&account_db(&db)?, &stored)?)).await?;
        if let Some(saved) = state
            .profiles
            .write()
            .unwrap()
            .iter_mut()
            .find(|saved| saved.server.id == id)
        {
            saved.name.clone_from(&profile.name);
            profile.active = saved.active;
            profile.server.last_sync = saved.server.last_sync;
        }
        Ok(profile.into())
    }

    pub fn list(&self) -> Vec<ServerProfile> {
        let state = &self.0.core.accounts;
        state
            .profiles
            .read()
            .unwrap()
            .iter()
            .cloned()
            .map(|mut profile| {
                profile.active &= !state.is_local();
                profile.into()
            })
            .collect()
    }

    pub async fn test(&self, input: Credentials) -> Result<ConnectionInfo, Failure> {
        let state = &self.0.core.accounts;
        let (_, info, _) = input.verify(state).await?;
        Ok(info.into())
    }

    pub async fn save(&self, input: Credentials) -> Result<ServerProfile, Failure> {
        let app = self.0;
        let state = &app.core.accounts;
        let _ops = state.operations.lock().await;
        let (client, info, name) = input.verify(state).await?;
        let mut server = state.save(client, info, name).await?;
        server.active &= !state.is_local();
        if server.active {
            crate::player::warm(app);
            start_sync(app)?;
        }
        Ok(server)
    }

    pub async fn remove(&self, id: String) -> Result<(), Failure> {
        let app = self.0;
        select(app, id, true).await?;
        if app.core.accounts.id().is_none() && app.local().has_folders() {
            select_local(app, true).await?;
        }
        Ok(())
    }

    pub async fn set_active(&self, id: String) -> Result<(), Failure> {
        let app = self.0;
        if id == SOURCE_ID {
            select_local(app, true).await
        } else {
            select(app, id, false).await
        }
    }
}

impl crate::LibraryApi<'_> {
    pub async fn sync(&self) -> Result<(), Failure> {
        let app = self.0;
        let state = &app.core.accounts;
        let _ops = state.operations.lock().await;
        start_sync(app)
    }

    pub fn sync_status(&self) -> SyncStatus {
        let state = &self.0.core.accounts;
        state.sync.read().unwrap().status.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_classify_tls_pin_and_scrub_server_text() {
        let fingerprint = "ab".repeat(32);
        let display = Failure::from(Error::Certificate {
            fingerprint: fingerprint.clone(),
        });
        assert_eq!(display.code, "certificate");
        assert_eq!(display.fingerprint.as_deref(), Some(fingerprint.as_str()));
        let failure = Failure::from(Error::Server {
            code: 0,
            message: "untrusted response".into(),
        });
        assert_eq!(failure.code, "server");
        assert!(!failure.message.contains("untrusted response"));
    }

    #[test]
    fn a_server_is_named_after_its_host_unless_the_user_names_it() {
        assert_eq!(host_name("https://music.example.net/"), "music.example.net");
        assert_eq!(
            host_name("https://Music.Example.net/navidrome/"),
            "music.example.net"
        );
        assert_eq!(host_name("http://127.0.0.1:4533"), "127.0.0.1:4533");
        assert_eq!(
            host_name("https://me:secret@music.example.net/x?y#z"),
            "music.example.net"
        );
        assert_eq!(host_name("music.example.net"), "music.example.net");
        assert_eq!(
            display_name("  ", "https://music.example.net/"),
            "music.example.net"
        );
        assert_eq!(
            display_name("  Home   server ", "https://music.example.net/"),
            "Home server"
        );
        assert_eq!(
            display_name(&"x".repeat(200), "https://a.b/")
                .chars()
                .count(),
            NAME_LIMIT
        );
        assert!(is_address(
            "https://music.example.net",
            "https://music.example.net/"
        ));
        assert!(is_address(
            "HTTPS://music.example.net/",
            "https://music.example.net/"
        ));
        assert!(!is_address("Home server", "https://music.example.net/"));
        assert!(!is_address(
            "music.example.net",
            "https://music.example.net/"
        ));
    }

    /// A profile saved before names defaulted to the host: its name is the whole address.
    #[test]
    fn servers_named_by_their_address_become_the_host_name_once() {
        let dir = tempfile::tempdir().unwrap();
        let ids = {
            let accounts = Accounts::open(dir.path()).unwrap();
            let info: ServerInfo = serde_json::from_value(serde_json::json!({
                "ping": { "status": "ok", "version": "1.16.1" }, "extensions": [], "auth_mode": "SaltedToken"
            }))
            .unwrap();
            let db = account_db(&accounts.db).unwrap();
            let mut ids = Vec::new();
            for (address, name) in [
                ("https://music.example.net", "https://music.example.net/"),
                ("https://other.example.net", "Kitchen"),
            ] {
                let client = Client::new(
                    address,
                    "listener",
                    AuthMode::SaltedToken,
                    Secret::new("not-used"),
                    ConnectionOptions::default(),
                )
                .unwrap();
                let id = account_id(&client);
                accounts.library.save_server(&id, &client, &info).unwrap();
                db.execute(
                    "INSERT INTO patina_accounts(id,name,active) VALUES(?,?,0)",
                    params![id, name],
                )
                .unwrap();
                ids.push(id);
            }
            ids
        };
        let accounts = Accounts::open(dir.path()).unwrap();
        assert_eq!(accounts.profile(&ids[0]).unwrap().name, "music.example.net");
        assert_eq!(accounts.profile(&ids[1]).unwrap().name, "Kitchen");
        let stored: String = account_db(&accounts.db)
            .unwrap()
            .query_row(
                "SELECT name FROM patina_accounts WHERE id=?",
                [&ids[0]],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "music.example.net");
    }

    #[tokio::test]
    #[ignore = "requires local Navidrome and Secret Service on the private D-Bus session"]
    async fn account_round_trip_on_loopback_navidrome() {
        assert_eq!(std::env::var("PP_HEADLESS").as_deref(), Ok("1"));
        assert!(
            std::env::var("XDG_RUNTIME_DIR").is_ok_and(|dir| dir.starts_with("/tmp/pp-headless-"))
        );
        let password = std::env::var("PATINA_DEV_PASSWORD").expect("local fixture credential");
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let accounts = Accounts::open(dir.path()).unwrap();
        let input = Credentials {
            id: None,
            name: "Rust integration fixture".into(),
            url: "http://127.0.0.1:4533".into(),
            username: "admin".into(),
            password: password.clone(),
            allow_plain_http: true,
            trusted_fingerprint: None,
            use_api_key: None,
        };
        let (client, info, name) = input.verify(&accounts).await.unwrap();
        assert_eq!(info.ping.server_type.as_deref(), Some("navidrome"));
        let profile = accounts.save(client, info, name).await.unwrap();
        assert!(profile.active);
        drop(accounts);

        let accounts = Accounts::open(dir.path()).unwrap();
        let (id, client) = accounts.client().await.unwrap();
        // Clean the unique item on the private service after taking a client-owned copy.
        accounts.credentials.remove(&id).unwrap();
        assert_eq!(id, profile.id);
        assert!(client.verify().await.is_ok());
        assert_eq!(
            client.options().write_policy,
            pp_subsonic::WritePolicy::Deny
        );
        for file in std::fs::read_dir(dir.path()).unwrap() {
            let data = std::fs::read(file.unwrap().path()).unwrap();
            assert!(
                !data
                    .windows(password.len())
                    .any(|part| part == password.as_bytes())
            );
        }
    }
}
