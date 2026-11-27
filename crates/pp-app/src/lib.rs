//! Application services shared by the desktop shells.
#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

pub mod cast;
pub mod covers;
pub mod desktop;
pub mod diagnostics;
pub mod info;
pub mod library;
pub mod local;
mod logging;
pub mod lyrics;
pub mod player;
pub mod prefs;
pub mod quality;
pub mod server;
mod settings;
mod shuffle;
pub mod spectrum;
pub mod theme;

use std::{path::Path, sync::Arc};
use tokio::{runtime::Handle, sync::broadcast};

pub use diagnostics::BuildInfo;
pub use server::Failure;

#[derive(Clone)]
#[non_exhaustive]
pub enum Event {
    LibrarySync(server::SyncStatus),
    LocalLibrary { catalog_changed: bool },
    PlayerState(Arc<player::PlayerState>),
    PlayerPosition(player::PlaybackPosition),
    PlayerQueue(u64),
    PlayerError(Failure),
    PlayerWaveform(player::WaveformUpdate),
    ThemeChanged(Arc<theme::ThemePayload>),
    InfoUpdated(info::InfoEvent),
    ButtonLayout(String),
    ShowWindow,
}

#[derive(Clone)]
pub struct App {
    core: Arc<Core>,
}

struct Core {
    accounts: server::Accounts,
    mirror: library::Mirror,
    local: local::Local,
    covers: covers::Cache,
    info_cache: info::InfoCache,
    audio_cache: player::AudioCache,
    prefs: prefs::Prefs,
    probes: quality::Probes,
    spectrum: spectrum::SpectrumState,
    theme: theme::ThemeState,
    desktop: desktop::Settings,
    settings: Arc<settings::Settings>,
    control: player::Control,
    cast_selection: tokio::sync::Mutex<()>,
    events: broadcast::Sender<Event>,
    runtime: Handle,
    build: BuildInfo,
}

impl App {
    /// Open the profile and start the local playback worker. Activation of a saved server and
    /// registration with the desktop can be deferred until the shell has subscribed to events.
    pub fn open(
        config_dir: &Path,
        cache_dir: &Path,
        runtime: Handle,
        build: BuildInfo,
    ) -> Result<Self, Failure> {
        let accounts = server::Accounts::open(config_dir)?;
        let mirror = library::Mirror::new(config_dir);
        let local = local::Local::new(accounts.library.reader()?.local_folders()?);
        let prefs = prefs::Prefs::load(config_dir);
        let audio_cache = player::AudioCache::new(cache_dir.to_owned(), prefs.get().audio_cache_mb);
        let settings = Arc::new(settings::Settings::load(config_dir));
        let spectrum = spectrum::SpectrumState::default();
        let (events, _) = broadcast::channel(256);
        let control = player::Control::start(
            spectrum.analyzer.clone(),
            settings.clone(),
            events.clone(),
            accounts.library.clone(),
        )
        .map_err(|_| Failure::new("worker", "Could not start the playback worker."))?;
        let app = Self {
            core: Arc::new(Core {
                accounts,
                mirror,
                local,
                covers: covers::Cache::new(cache_dir),
                info_cache: info::InfoCache::new(cache_dir),
                audio_cache,
                prefs,
                probes: quality::Probes::default(),
                spectrum,
                theme: theme::ThemeState::load(Some(config_dir), desktop::DesktopHints::default()),
                desktop: desktop::Settings::load(config_dir),
                settings,
                control,
                cast_selection: Default::default(),
                events,
                runtime,
                build,
            }),
        };
        prefs::apply_gain(&app);
        desktop::observe(&app);
        Ok(app)
    }

    /// Register a receiver for future events. Read the current snapshots after subscribing.
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.core.events.subscribe()
    }

    /// Warm playback and start an incremental sync if this profile already has an active server.
    pub async fn activate(&self) -> Result<(), Failure> {
        local::activate(self);
        let _ops = self.core.accounts.operations.lock().await;
        if self.core.accounts.id().is_some() {
            player::warm(self);
            if !self.core.accounts.is_local() {
                server::start_sync(self)?;
            }
            let app = self.clone();
            self.core.runtime.spawn(async move {
                if let Err(error) = app.cast().restore_default().await {
                    app.publish(Event::PlayerError(error));
                }
            });
        }
        Ok(())
    }

    fn publish(&self, event: Event) {
        let _ = self.core.events.send(event);
    }
}

macro_rules! services {
    ($($accessor:ident: $service:ident),+ $(,)?) => {
        $(pub struct $service<'a>(&'a App);)+
        impl App {
            $(pub fn $accessor(&self) -> $service<'_> {
                $service(self)
            })+
        }
    };
}

services! {
    server: ServerApi,
    library: LibraryApi,
    local: LocalApi,
    player: PlayerApi,
    cast: CastApi,
    queue: QueueApi,
    theme: ThemeApi,
    settings: SettingsApi,
    prefs: PrefsApi,
    info: InfoApi,
    lyrics: LyricsApi,
    covers: CoversApi,
    spectrum: SpectrumApi,
    diagnostics: DiagnosticsApi,
    desktop: DesktopApi,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn app_projects_state_and_broadcasts_changes_without_a_shell() {
        let profile = tempfile::tempdir().unwrap();
        let cache = profile.path().join("cache");
        let open = || {
            App::open(
                profile.path(),
                &cache,
                Handle::current(),
                BuildInfo::default(),
            )
            .unwrap()
        };
        let app = open();
        let mut events = app.subscribe();
        assert!(app.library().albums(None).await.unwrap().items.is_empty());
        assert!(app.queue().items().await.unwrap().is_empty());

        app.player().set_volume(0.25).await.unwrap();
        let Event::PlayerState(state) = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap()
        else {
            panic!("expected player state after changing volume");
        };
        assert_eq!(state.volume, 0.25);
        assert_eq!(state.revision, app.player().state().revision);

        let theme = app.theme().system(true).await.unwrap();
        let Event::ThemeChanged(update) = events.recv().await.unwrap() else {
            panic!("expected a theme event");
        };
        assert_eq!(theme.rev, update.rev);
        assert!(update.role_argb("on-surface").is_some());

        app.settings()
            .set("albums/view".into(), "grid".into())
            .await
            .unwrap();
        drop(app);
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(2), events.recv())
                .await
                .unwrap(),
            Err(broadcast::error::RecvError::Closed)
        ));
        assert_eq!(
            open().settings().get("albums/view".into()),
            Some("grid".into())
        );
    }
}
