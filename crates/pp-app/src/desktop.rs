//! Desktop services. The system's callbacks post intents to the same owner as the shell.
use crate::{App, Core, Event};
use crate::{
    covers,
    player::{Intent, Repeat, Snapshot, Status},
    server::{Failure, blocking},
};
use pp_desktop::{ColorScheme, Command, Desktop, DesktopSettings, PlayerControl};
pub use pp_desktop::{
    TRACK_NOTIFICATIONS, WindowState, cache_dir, config_dir, home_dir, reduced_motion, report_dir,
    show_error,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DesktopHints {
    pub button_layout: String,
    pub accent: Option<u32>,
    pub prefers_dark: Option<bool>,
}

impl Default for DesktopHints {
    fn default() -> Self {
        Self {
            button_layout: if pp_desktop::is_tiling_session() {
                ":".into()
            } else {
                std::env::var("PATINA_BUTTON_LAYOUT")
                    .ok()
                    .filter(|layout| layout.contains(':'))
                    .unwrap_or_else(|| pp_desktop::default_button_layout().into())
            },
            accent: None,
            prefers_dark: None,
        }
    }
}

impl From<DesktopSettings> for DesktopHints {
    fn from(settings: DesktopSettings) -> Self {
        let mut hints = Self::default();
        if !pp_desktop::is_tiling_session()
            && std::env::var_os("PATINA_BUTTON_LAYOUT").is_none()
            && let Some(layout) = settings.button_layout.filter(|layout| layout.contains(':'))
        {
            hints.button_layout = layout;
        }
        hints.accent = settings.accent_color.and_then(|(r, g, b)| {
            [r, g, b].iter().all(|c| c.is_finite()).then(|| {
                let channel = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
                0xff00_0000 | (channel(r) << 16) | (channel(g) << 8) | channel(b)
            })
        });
        hints.prefers_dark = match settings.color_scheme {
            ColorScheme::PreferDark => Some(true),
            ColorScheme::PreferLight => Some(false),
            ColorScheme::NoPreference => None,
        };
        hints
    }
}

fn apply_settings(app: &App, settings: DesktopSettings) {
    let hints = DesktopHints::from(settings);
    app.publish(Event::ButtonLayout(hints.button_layout.clone()));
    app.core.theme.update_hints(app, hints);
}

fn watch_portal(app: &App) {
    // Windows and macOS answer at once, so the window can open in the right colours. On Linux
    // the desktop portal may take a while, or have to start first.
    if cfg!(not(target_os = "linux"))
        && let Ok(settings) = pp_desktop::desktop_settings()
    {
        apply_settings(app, settings);
    }
    let app = Arc::downgrade(&app.core);
    std::thread::spawn(move || {
        let changes = pp_desktop::watch_desktop_settings();
        let update = |settings: DesktopSettings| {
            let Some(app) = app.upgrade().map(|core| App { core }) else {
                return false;
            };
            apply_settings(&app, settings);
            true
        };
        if let Ok(settings) = pp_desktop::desktop_settings() {
            update(settings);
        }
        if let Ok(changes) = changes {
            for settings in changes {
                if !update(settings) {
                    break;
                }
            }
        }
    });
}

fn watch_omarchy(app: &App) {
    let Some(current) = pp_desktop::omarchy_watch_dir() else {
        return;
    };
    let app = Arc::downgrade(&app.core);
    std::thread::spawn(move || {
        let Ok(changes) = pp_desktop::watch_omarchy(current.clone()) else {
            return;
        };
        let initial = pp_desktop::read_omarchy_palette(&current);
        for palette in std::iter::once(initial).chain(changes) {
            let Some(app) = app.upgrade().map(|core| App { core }) else {
                break;
            };
            app.core.theme.update_omarchy(&app, palette);
        }
    });
}

/// Track-change notifications are off by default (Trevor).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub notifications: bool,
}

pub(crate) struct Settings {
    dir: PathBuf,
    preferences: Mutex<Preferences>,
    window: Mutex<WindowState>,
    close_requested: AtomicBool,
    running_here: OnceLock<bool>,
    mpris: OnceLock<Arc<Desktop>>,
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        let preferences = fs::read(dir.join("desktop.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let window = WindowState::load(&dir.join("window.json")).unwrap_or_else(|_| WindowState {
            width: 1280,
            ..WindowState::default()
        });
        Self {
            dir: dir.to_owned(),
            preferences: Mutex::new(preferences),
            window: Mutex::new(window),
            close_requested: AtomicBool::new(false),
            running_here: OnceLock::new(),
            mpris: OnceLock::new(),
        }
    }

    fn notifications(&self) -> bool {
        self.preferences.lock().unwrap().notifications
    }

    fn save_window(&self, state: &WindowState) -> std::io::Result<()> {
        // Use the crate's document and atomically replace the last saved state.
        let scratch = tempfile::NamedTempFile::new_in(&self.dir)?;
        state.save(scratch.path())?;
        scratch.persist(self.dir.join("window.json"))?;
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelWidths {
    pub sidebar: u32,
    pub queue: u32,
}

fn window_failure() -> Failure {
    Failure::new("window-settings", "Could not save window settings.")
}

struct Bridge(Weak<Core>);

impl PlayerControl for Bridge {
    fn command(&self, command: Command) {
        let Some(app) = self.0.upgrade().map(|core| App { core }) else {
            return;
        };
        let control = &app.core.control;
        let intent = match command {
            Command::Show => {
                app.publish(Event::ShowWindow);
                return;
            }
            Command::PlayPause => Intent::Toggle,
            Command::Play => Intent::Play,
            Command::Pause => Intent::Pause,
            Command::Stop => Intent::Stop,
            Command::Next => Intent::Next,
            Command::Previous => Intent::Previous,
            Command::Seek(micros) => {
                let current = control.view().borrow().state.position_secs;
                Intent::Seek(current + micros as f64 / 1_000_000.0)
            }
            Command::SetPosition(path, micros) => {
                let Some(id) = path.strip_prefix(TRACK_PATH) else {
                    return;
                };
                Intent::SetPosition(id.into(), micros as f64 / 1_000_000.0)
            }
            Command::Volume(volume) => Intent::Volume(volume as f32),
            Command::Shuffle(shuffle) => {
                let runtime = app.core.runtime.clone();
                runtime.spawn(async move {
                    let _ = app.player().set_shuffle(shuffle).await;
                });
                return;
            }
            Command::LoopStatus(value) => Intent::Repeat(match value.as_str() {
                "Track" => Repeat::One,
                "Playlist" => Repeat::All,
                _ => Repeat::Off,
            }),
        };
        control.post(intent);
    }
}

const TRACK_PATH: &str = "/io/github/trevororbitsling/PatinaPlayer/Track/t";

fn mpris(snapshot: &Snapshot, cover: Option<PathBuf>) -> pp_desktop::PlayerState {
    let state = &snapshot.state;
    let mut desktop = pp_desktop::PlayerState {
        playback_status: match state.status {
            Status::Playing => "Playing",
            Status::Paused => "Paused",
            Status::Stopped => "Stopped",
        }
        .into(),
        loop_status: match state.repeat {
            Repeat::Off => "None",
            Repeat::All => "Playlist",
            Repeat::One => "Track",
        }
        .into(),
        shuffle: state.shuffle,
        volume: if state.muted {
            0.0
        } else {
            f64::from(state.volume)
        },
        position: (state.position_secs * 1_000_000.0) as i64,
        can_play: snapshot.queue_len > 0,
        can_go_next: ((state.index + 1) as usize) < snapshot.queue_len
            || (state.repeat == Repeat::All && snapshot.queue_len > 0),
        can_go_previous: state.index > 0
            || state.position_secs > 3.0
            || (state.repeat == Repeat::All && snapshot.queue_len > 0),
        can_pause: state.current.is_some(),
        can_seek: state.current.is_some(),
        cover,
        ..Default::default()
    };
    if let Some(row) = &state.current {
        desktop.track_id = format!("{TRACK_PATH}{}", row.queue_id);
        desktop.title.clone_from(&row.track.title);
        desktop.album.clone_from(&row.track.album);
        desktop.artists = vec![row.track.artist.clone()];
        desktop.length = row.track.duration_secs.saturating_mul(1_000_000);
    }
    desktop
}

pub(crate) fn observe(app: &App) {
    let mut player = app.core.control.view();
    let weak = Arc::downgrade(&app.core);
    app.core.runtime.spawn(async move {
        let mut cover_id = None;
        let mut cover_path = None;
        let mut next_cover = None;
        let mut notifications = None;
        let mut fetch: Option<tokio::task::JoinHandle<Option<covers::Cover>>> = None;
        let mut previous_seek = 0;
        loop {
            let mut dirty = false;
            tokio::select! {
                update = player.changed() => {
                    if update.is_err() { break; }
                    dirty = true;
                }
                result = async {
                    match &mut fetch {
                        Some(task) => task.await.ok().flatten(),
                        None => std::future::pending().await,
                    }
                } => {
                    fetch = None;
                    let Some(app) = weak.upgrade().map(|core| App { core }) else { break; };
                    let current = current_cover(&player.borrow());
                    if cover_id == current {
                        cover_path = result.as_ref().map(|cover| cover.path.clone());
                        let bytes = result.map(|cover| cover.bytes);
                        let theme_app = app.clone();
                        let _ = blocking(move || {
                            theme_app.core.theme.playing_cover(&theme_app, bytes);
                            Ok(())
                        }).await;
                        dirty = true;
                    }
                }
            }
            let Some(app) = weak.upgrade().map(|core| App { core }) else {
                break;
            };
            let snapshot = player.borrow_and_update().clone();
            let cover = current_cover(&snapshot);
            if cover_id != cover {
                cover_id = cover;
                cover_path = None;
                if let Some(task) = fetch.take() {
                    task.abort();
                }
                if let Some(id) = cover_id.clone() {
                    let handle = app.clone();
                    fetch = Some(tokio::spawn(async move {
                        covers::get(&handle, &id, covers::SIZE).await.ok()
                    }));
                } else {
                    app.core.theme.playing_cover(&app, None);
                }
            }
            if next_cover != snapshot.next_cover {
                next_cover.clone_from(&snapshot.next_cover);
                if let Some(id) = next_cover
                    .clone()
                    .filter(|id| Some(id) != cover_id.as_ref())
                {
                    let handle = app.clone();
                    tokio::spawn(async move {
                        let _ = covers::get(&handle, &id, covers::SIZE).await;
                    });
                }
            }
            if dirty && let Some(desktop) = app.core.desktop.mpris.get() {
                let media = mpris(&snapshot, cover_path.clone());
                let position = media.position;
                let seeked = snapshot.state.seek_revision != previous_seek;
                previous_seek = snapshot.state.seek_revision;
                let row = snapshot
                    .state
                    .current
                    .as_ref()
                    .map(|row| row.queue_id.clone());
                if row.is_none() {
                    notifications = None;
                }
                let notify = snapshot.state.status == Status::Playing
                    && fetch.is_none()
                    && row != notifications
                    && app.core.desktop.notifications();
                if notify {
                    notifications = row;
                }
                let desktop = desktop.clone();
                let _ = blocking(move || {
                    if let Err(error) = desktop.update(media) {
                        tracing::debug!(%error, "system media controls");
                    }
                    if seeked {
                        let _ = desktop.seeked(position);
                    }
                    if notify {
                        let _ = desktop.notify_track(Duration::from_millis(800));
                    }
                    Ok(())
                })
                .await;
            }
        }
    });
}

fn current_cover(snapshot: &Snapshot) -> Option<String> {
    snapshot
        .state
        .current
        .as_ref()
        .and_then(|row| row.track.cover_id.clone())
}

/// Single-instance command sent by a desktop launcher or a second process.
pub struct StartupCommand(&'static str, Command);

impl StartupCommand {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Self {
        for argument in args {
            match argument.as_str() {
                "--play-pause" => return Self("play-pause", Command::PlayPause),
                "--next" => return Self("next", Command::Next),
                "--previous" => return Self("previous", Command::Previous),
                "--show" => break,
                _ => {}
            }
        }
        Self("show", Command::Show)
    }

    /// Try the existing instance before opening the profile.
    pub fn forward(&self) -> bool {
        pp_desktop::forward(self.0).is_ok()
    }
}

impl crate::DesktopApi<'_> {
    /// Start desktop integration once. Returns false if another instance took the command.
    pub fn start(&self, startup: StartupCommand) -> bool {
        let app = self.0;
        let settings = &app.core.desktop;
        *settings.running_here.get_or_init(|| {
            let bridge = Arc::new(Bridge(Arc::downgrade(&app.core)));
            match Desktop::start(bridge.clone(), pp_desktop::PlayerState::default()) {
                Ok(desktop) => {
                    let _ = settings.mpris.set(Arc::new(desktop));
                }
                Err(_) if startup.forward() => return false,
                Err(_) => {}
            }
            watch_portal(app);
            watch_omarchy(app);
            if startup.1 != Command::Show {
                bridge.command(startup.1);
            }
            true
        })
    }

    pub fn window_state(&self) -> WindowState {
        self.0.core.desktop.window.lock().unwrap().clone()
    }

    /// Record logical size and position as reported by the shell.
    pub fn window_changed(
        &self,
        maximised: bool,
        size: Option<(u32, u32)>,
        position: Option<(i32, i32)>,
    ) {
        let mut state = self.0.core.desktop.window.lock().unwrap();
        state.maximised = maximised;
        if !maximised {
            if let Some((width, height)) = size {
                state.width = width.max(900);
                state.height = height.max(600);
            }
            if let Some((x, y)) = position {
                state.x = Some(x);
                state.y = Some(y);
            }
        }
    }

    pub fn close_requested(&self) -> bool {
        self.0.core.desktop.close_requested.load(Ordering::Relaxed)
    }

    /// Save window and playback state. Returns true when the shell should hide its window.
    pub fn request_close(&self) -> bool {
        let app = self.0;
        let settings = &app.core.desktop;
        settings.close_requested.store(true, Ordering::Relaxed);
        let _ = settings.save_window(&settings.window.lock().unwrap());
        app.core.control.checkpoint(&app.core.settings);
        app.player().state().status == Status::Playing && app.core.prefs.close_to_background()
    }

    pub fn button_layout(&self) -> String {
        let state = &self.0.core.theme;
        state.button_layout()
    }

    pub fn panel_widths(&self) -> PanelWidths {
        let settings = &self.0.core.desktop;
        let state = settings.window.lock().unwrap();
        PanelWidths {
            sidebar: state.sidebar_width,
            queue: state.queue_width,
        }
    }

    pub async fn set_panel_widths(&self, sidebar: u32, queue: u32) -> Result<(), Failure> {
        let app = self.0.clone();
        blocking(move || {
            let settings = &app.core.desktop;
            let mut state = settings.window.lock().unwrap();
            let mut next = state.clone();
            next.sidebar_width = sidebar.clamp(160, 440);
            next.queue_width = queue.clamp(240, 640);
            settings.save_window(&next).map_err(|_| window_failure())?;
            *state = next;
            Ok(())
        })
        .await
    }

    pub fn preferences(&self) -> Preferences {
        let settings = &self.0.core.desktop;
        settings.preferences.lock().unwrap().clone()
    }

    pub async fn set_notifications(&self, enabled: bool) -> Result<(), Failure> {
        let app = self.0.clone();
        blocking(move || {
            let settings = &app.core.desktop;
            let mut preferences = settings.preferences.lock().unwrap();
            let next = Preferences {
                notifications: enabled,
            };
            let save = || -> std::io::Result<()> {
                let mut scratch = tempfile::NamedTempFile::new_in(&settings.dir)?;
                serde_json::to_writer(&mut scratch, &next)?;
                scratch.flush()?;
                scratch.persist(settings.dir.join("desktop.json"))?;
                Ok(())
            };
            save().map_err(|_| {
                Failure::new(
                    "desktop-settings",
                    "Could not save notification preferences.",
                )
            })?;
            *preferences = next;
            Ok(())
        })
        .await
    }
}
