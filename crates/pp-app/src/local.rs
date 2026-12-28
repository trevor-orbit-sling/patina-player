//! Background folder scans and inotify reconciliation.
use crate::{App, Event, Failure, LocalApi, server::blocking};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use pp_library::{
    CancellationToken,
    local::{Folder, Progress, SOURCE_ID},
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Mutex as AsyncMutex, mpsc, oneshot};

#[derive(Clone, Debug)]
pub enum ScanState {
    Idle,
    Scanning(Progress),
    Cancelled,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct MusicFolder {
    pub folder: Folder,
    pub state: ScanState,
}

struct FolderState {
    item: MusicFolder,
    scan: Option<CancellationToken>,
}

pub(crate) struct Local {
    folders: Mutex<Vec<FolderState>>,
    watcher: Mutex<Option<RecommendedWatcher>>,
    watched: Mutex<HashSet<PathBuf>>,
    started: AtomicBool,
    scan_gate: AsyncMutex<()>,
    changes: AsyncMutex<()>,
}

impl Local {
    pub fn new(folders: Vec<Folder>) -> Self {
        Self {
            folders: Mutex::new(folders.into_iter().map(FolderState::new).collect()),
            watcher: Mutex::new(None),
            watched: Mutex::new(HashSet::new()),
            started: AtomicBool::new(false),
            scan_gate: AsyncMutex::new(()),
            changes: AsyncMutex::new(()),
        }
    }

    fn watch(&self, folder: &Folder) {
        let mut watcher = self.watcher.lock().unwrap();
        if let Some(watcher) = &mut *watcher {
            let mut watched = self.watched.lock().unwrap();
            if !watched.contains(&folder.path) {
                match watcher.watch(&folder.path, RecursiveMode::Recursive) {
                    Ok(()) => {
                        watched.insert(folder.path.clone());
                    }
                    Err(error) => {
                        tracing::warn!(path=?folder.path, %error, "could not watch music folder")
                    }
                }
            }
        }
    }
}

impl FolderState {
    fn new(folder: Folder) -> Self {
        Self {
            item: MusicFolder {
                folder,
                state: ScanState::Idle,
            },
            scan: None,
        }
    }
}

fn changed(app: &App, catalog_changed: bool) {
    app.publish(Event::LocalLibrary { catalog_changed });
}

pub(crate) fn activate(app: &App) {
    let local = &app.core.local;
    if !app.local().has_folders() || local.started.swap(true, Ordering::AcqRel) {
        return;
    }
    let weak = std::sync::Arc::downgrade(&app.core);
    let (send, mut incoming) = mpsc::unbounded_channel::<notify::Result<notify::Event>>();
    match notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event
            .as_ref()
            .is_ok_and(|event| matches!(event.kind, EventKind::Access(_)))
        {
            return;
        }
        let _ = send.send(event);
    }) {
        Ok(watcher) => *local.watcher.lock().unwrap() = Some(watcher),
        Err(error) => tracing::warn!(%error, "could not start folder watcher"),
    }
    app.core.runtime.spawn(async move {
        while let Some(first) = incoming.recv().await {
            // Group bursts from a tag editor/copy. Bound the window so a steady stream
            // of events cannot starve reconciliation.
            tokio::time::sleep(Duration::from_millis(350)).await;
            let mut events = vec![first];
            while events.len() < 16_384 {
                let Ok(event) = incoming.try_recv() else {
                    break;
                };
                events.push(event);
            }
            let Some(core) = weak.upgrade() else { break };
            let app = App { core };
            reconcile(&app, events).await;
        }
    });
    for item in app.local().folders() {
        local.watch(&item.folder);
        schedule(app, item.folder.id, Vec::new());
    }
}

async fn reconcile(app: &App, events: Vec<notify::Result<notify::Event>>) {
    let folders = app.local().folders();
    let mut dirty: HashMap<i64, Vec<PathBuf>> = HashMap::new();
    let mut full = false;
    for event in events {
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                tracing::warn!(%error, "music folder watcher lost events");
                full = true;
                continue;
            }
        };
        full |= event.need_rescan();
        if !matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any
        ) {
            continue;
        }
        for path in event.paths {
            if let Some(item) = folders
                .iter()
                .find(|item| path.starts_with(&item.folder.path))
            {
                dirty.entry(item.folder.id).or_default().push(path);
            }
        }
    }
    for item in folders {
        let id = item.folder.id;
        if full || dirty.contains_key(&id) {
            scan(
                app,
                id,
                if full {
                    Vec::new()
                } else {
                    dirty.remove(&id).unwrap_or_default()
                },
            )
            .await;
        }
    }
}

fn schedule(app: &App, id: i64, paths: Vec<PathBuf>) {
    let handle = app.clone();
    app.core.runtime.spawn(async move {
        scan(&handle, id, paths).await;
    });
}

async fn scan(app: &App, id: i64, paths: Vec<PathBuf>) {
    let local = &app.core.local;
    let _gate = local.scan_gate.lock().await;
    let cancel = CancellationToken::new();
    let folder = {
        let mut folders = local.folders.lock().unwrap();
        let Some(row) = folders.iter_mut().find(|row| row.item.folder.id == id) else {
            return;
        };
        row.scan = Some(cancel.clone());
        row.item.state = ScanState::Scanning(Progress::default());
        row.item.folder.clone()
    };
    local.watch(&folder);
    changed(app, false);
    let started = Instant::now();
    let worker = app.clone();
    let (send, receive) = oneshot::channel();
    let task = std::thread::Builder::new()
        .name("patina-folder-scan".into())
        .spawn(move || {
            // macOS and Windows have no safe way to lower one thread's priority.
            #[cfg(target_os = "linux")]
            let _ = rustix::process::nice(10);
            let library = &worker.core.accounts.library;
            let result = (|| {
                let report = library.scan_local(&folder, &paths, &cancel, |progress| {
                    let mut folders = worker.core.local.folders.lock().unwrap();
                    if let Some(row) = folders.iter_mut().find(|row| row.item.folder.id == id)
                        && matches!(row.item.state, ScanState::Scanning(old) if progress.checked >= old.checked)
                    {
                        row.item.state = ScanState::Scanning(progress);
                        changed(&worker, false);
                    }
                })?;
                let folder = library.reader()?.local_folders()?.into_iter().find(|folder| folder.id == id);
                Ok((folder, report))
            })();
            let _ = send.send(result);
        });
    let result = match task {
        Ok(_) => receive.await.unwrap_or(Err(pp_library::Error::Worker)),
        Err(error) => Err(error.into()),
    };
    let mut folders = local.folders.lock().unwrap();
    let Some(row) = folders.iter_mut().find(|row| row.item.folder.id == id) else {
        return;
    };
    row.scan = None;
    let mut catalog_changed = false;
    row.item.state = match result {
        Ok((folder, report)) => {
            if let Some(folder) = folder {
                row.item.folder = folder;
            }
            catalog_changed = report.changed;
            tracing::info!(
                folder_id = id,
                checked = report.checked,
                retagged = report.retagged,
                skipped = report.skipped,
                elapsed_ms = started.elapsed().as_millis(),
                "music folder scan finished"
            );
            ScanState::Idle
        }
        Err(pp_library::Error::Cancelled) => ScanState::Cancelled,
        Err(error) => ScanState::Error(error.to_string()),
    };
    drop(folders);
    changed(app, catalog_changed);
}

impl LocalApi<'_> {
    pub async fn choose_folder(&self) -> Result<Option<PathBuf>, Failure> {
        pp_desktop::choose_music_folder().await.map_err(|error| {
            tracing::debug!(%error, "folder chooser unavailable");
            Failure::new(
                "file-chooser",
                "The desktop file chooser is unavailable. Enter the folder path.",
            )
        })
    }

    pub async fn rating(&self, track: String) -> Result<u8, Failure> {
        let library = self.0.core.accounts.library.clone();
        blocking(move || Ok(library.reader()?.local_rating(&track)?)).await
    }

    pub fn folders(&self) -> Vec<MusicFolder> {
        self.0
            .core
            .local
            .folders
            .lock()
            .unwrap()
            .iter()
            .map(|state| state.item.clone())
            .collect()
    }

    pub fn has_folders(&self) -> bool {
        !self.0.core.local.folders.lock().unwrap().is_empty()
    }

    pub fn is_active(&self) -> bool {
        self.0.core.accounts.is_local()
    }

    pub async fn add(&self, path: PathBuf) -> Result<(), Failure> {
        if !path.is_absolute() {
            return Err(Failure::new(
                "folder",
                if cfg!(windows) {
                    r"Enter an absolute folder path, such as C:\Users\user\Music."
                } else if cfg!(target_os = "macos") {
                    "Enter an absolute folder path, such as /Users/user/Music."
                } else {
                    "Enter an absolute folder path, such as /home/user/Music."
                },
            ));
        }
        let app = self.0;
        let _changes = app.core.local.changes.lock().await;
        let lib = app.core.accounts.library.clone();
        let folder = blocking(move || Ok(lib.add_local_folder(&path)?)).await?;
        let id = folder.id;
        {
            let mut folders = app.core.local.folders.lock().unwrap();
            if !folders.iter().any(|row| row.item.folder.id == id) {
                folders.push(FolderState::new(folder));
            }
        }
        if app.core.accounts.id().is_none() {
            app.server().set_active(SOURCE_ID.into()).await?;
        }
        changed(app, true);
        // Activation also handles adds in shells that have not called App::activate.
        if app.core.local.started.load(Ordering::Acquire) {
            schedule(app, id, Vec::new());
        } else {
            activate(app);
        }
        Ok(())
    }

    pub async fn remove(&self, id: i64) -> Result<(), Failure> {
        let app = self.0;
        let local = &app.core.local;
        let _changes = local.changes.lock().await;
        self.cancel(id);
        let _gate = local.scan_gate.lock().await;
        let lib = app.core.accounts.library.clone();
        blocking(move || Ok(lib.remove_local_folder(id)?)).await?;
        let path = {
            let mut folders = local.folders.lock().unwrap();
            let path = folders
                .iter()
                .find(|row| row.item.folder.id == id)
                .map(|row| row.item.folder.path.clone());
            folders.retain(|row| row.item.folder.id != id);
            path
        };
        if let Some(path) = path {
            let mut watcher = local.watcher.lock().unwrap();
            local.watched.lock().unwrap().remove(&path);
            if let Some(watcher) = &mut *watcher {
                let _ = watcher.unwatch(&path);
            }
        }
        if !self.has_folders() {
            crate::server::select_local(app, false).await?;
        }
        changed(app, true);
        Ok(())
    }

    pub fn rescan(&self, id: i64) {
        schedule(self.0, id, Vec::new());
    }

    pub fn cancel(&self, id: i64) {
        if let Some(cancel) = self
            .0
            .core
            .local
            .folders
            .lock()
            .unwrap()
            .iter()
            .find(|row| row.item.folder.id == id)
            .and_then(|row| row.scan.as_ref())
        {
            cancel.cancel();
        }
    }

    pub async fn rate(&self, track: String, rating: u8) -> Result<(), Failure> {
        if !self.is_active() || rating > 5 {
            return Err(Failure::new(
                "rating",
                "Choose a rating from zero to five for a local track.",
            ));
        }
        let library = self.0.core.accounts.library.clone();
        blocking(move || Ok(library.set_local_rating(&track, rating)?)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn observes_new_files_and_rejects_local_casts_before_connecting() {
        let profile = tempfile::tempdir().unwrap();
        let music = profile.path().join("music");
        std::fs::create_dir(&music).unwrap();
        let app = App::open(
            profile.path(),
            &profile.path().join("cache"),
            tokio::runtime::Handle::current(),
            crate::BuildInfo::default(),
        )
        .unwrap();
        let mut events = app.subscribe();
        app.local().add(music.clone()).await.unwrap();
        assert_eq!(app.library().source_id().as_deref(), Some(SOURCE_ID));
        let receiver = crate::cast::Device {
            id: "fixture".into(),
            name: "Test receiver".into(),
            protocol: crate::cast::Protocol::GoogleCast,
            kind: pp_cast::DeviceKind::Tv,
            address: "127.0.0.1:9".parse().unwrap(),
        };
        let refusal = app.cast().select(receiver).await.unwrap_err();
        assert_eq!(
            refusal.message,
            "Casting music from this computer is coming soon"
        );
        tokio::time::timeout(Duration::from_secs(10), async {
            while app.local().folders()[0].folder.last_scan.is_none() {
                events.recv().await.unwrap();
            }
            std::fs::write(
                music.join("Watcher test file.mp3"),
                include_bytes!("../../pp-audio/tests/fixtures/short-silence.mp3"),
            )
            .unwrap();
            loop {
                events.recv().await.unwrap();
                if app.library().counts().await.unwrap().tracks == 1 {
                    break;
                }
            }
        })
        .await
        .unwrap();
        let id = app.local().folders()[0].folder.id;
        app.local().remove(id).await.unwrap();
        assert_eq!(app.library().source_id(), None);
        assert!(app.local().folders().is_empty());
    }
}
