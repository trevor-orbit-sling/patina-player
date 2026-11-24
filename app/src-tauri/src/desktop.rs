//! Linux desktop services. D-Bus callbacks post intents to the same owner as the webview.
use crate::{
    covers,
    player::{Control, Intent, Repeat, Snapshot, Status},
    server::{Failure, blocking},
    theme::ThemeState,
};
use pp_desktop::{ColorScheme, Command, Desktop, DesktopSettings, PlayerControl, WindowState};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State, Window, WindowEvent};
use tokio::sync::watch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopHints {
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
                    .unwrap_or_else(|| "appmenu:close".into())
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

pub fn watch_portal(app: AppHandle) {
    std::thread::spawn(move || {
        let changes = pp_desktop::watch_desktop_settings();
        let update = |settings: DesktopSettings| {
            let hints = DesktopHints::from(settings);
            let _ = app.emit("desktop:button-layout", &hints.button_layout);
            app.state::<ThemeState>().update_hints(&app, hints);
        };
        if let Ok(settings) = pp_desktop::desktop_settings() {
            update(settings);
        }
        if let Ok(changes) = changes {
            for settings in changes {
                update(settings);
            }
        }
    });
}

#[tauri::command]
pub fn window_button_layout(state: State<'_, ThemeState>) -> String {
    state.button_layout()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    notifications: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            notifications: true,
        }
    }
}

pub struct Settings {
    dir: PathBuf,
    preferences: Mutex<Preferences>,
    window: Mutex<WindowState>,
    close_requested: AtomicBool,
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
        }
    }

    fn notifications(&self) -> bool {
        self.preferences.lock().unwrap().notifications
    }

    pub fn close_requested(&self) -> bool {
        self.close_requested.load(Ordering::Relaxed)
    }

    pub fn restore(&self, window: &tauri::WebviewWindow) {
        let state = self.window.lock().unwrap().clone();
        let _ = window.set_size(tauri::LogicalSize::new(state.width, state.height));
        if let (Some(x), Some(y)) = (state.x, state.y) {
            let _ = window.set_position(tauri::LogicalPosition::new(x, y));
        }
        if state.maximised {
            let _ = window.maximize();
        }
    }

    fn save_window(&self, state: &WindowState) -> std::io::Result<()> {
        // Use the crate's document and atomically replace the last saved state.
        let scratch = tempfile::NamedTempFile::new_in(&self.dir)?;
        state.save(scratch.path())?;
        scratch.persist(self.dir.join("window.json"))?;
        Ok(())
    }
}

pub fn window_event(window: &Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let Some(settings) = window.try_state::<Settings>() else {
        return;
    };
    let maximised = window.is_maximized().unwrap_or(false);
    let scale = window.scale_factor().unwrap_or(1.0);
    let mut state = settings.window.lock().unwrap();
    state.maximised = maximised;
    match event {
        WindowEvent::Resized(size) if !maximised => {
            let size = size.to_logical::<u32>(scale);
            state.width = size.width.max(900);
            state.height = size.height.max(600);
        }
        WindowEvent::Moved(position)
            if !maximised && std::env::var_os("WAYLAND_DISPLAY").is_none() =>
        {
            let pos = position.to_logical::<i32>(scale);
            state.x = Some(pos.x);
            state.y = Some(pos.y);
        }
        WindowEvent::CloseRequested { api, .. } => {
            settings.close_requested.store(true, Ordering::Relaxed);
            let _ = settings.save_window(&state);
            let control = window.try_state::<Control>();
            if let (Some(control), Some(views)) =
                (&control, window.try_state::<crate::settings::Settings>())
            {
                control.checkpoint(&views);
            }
            // Settings > General: with music playing, closing the window only hides it. Launching
            // Patina again, or the desktop's media controls, brings it back.
            let playing = control.is_some_and(|control| {
                control.view().borrow().state.status == crate::player::Status::Playing
            });
            let background = window
                .try_state::<crate::prefs::Prefs>()
                .is_some_and(|prefs| prefs.close_to_background());
            if playing && background {
                api.prevent_close();
                let _ = window.hide();
            }
        }
        _ => {}
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelWidths {
    sidebar: u32,
    queue: u32,
}

#[tauri::command]
pub fn desktop_panel_widths(settings: State<'_, Settings>) -> PanelWidths {
    let state = settings.window.lock().unwrap();
    PanelWidths {
        sidebar: state.sidebar_width,
        queue: state.queue_width,
    }
}

#[tauri::command(async)]
pub fn desktop_set_panel_widths(
    settings: State<'_, Settings>,
    sidebar: u32,
    queue: u32,
) -> Result<(), Failure> {
    let mut state = settings.window.lock().unwrap();
    let mut next = state.clone();
    next.sidebar_width = sidebar.clamp(160, 440);
    next.queue_width = queue.clamp(240, 640);
    settings.save_window(&next).map_err(|_| window_failure())?;
    *state = next;
    Ok(())
}

fn window_failure() -> Failure {
    Failure::new("window-settings", "Could not save window settings.")
}

#[tauri::command]
pub fn desktop_preferences(settings: State<'_, Settings>) -> Preferences {
    settings.preferences.lock().unwrap().clone()
}

#[tauri::command(async)]
pub fn desktop_set_notifications(
    settings: State<'_, Settings>,
    enabled: bool,
) -> Result<(), Failure> {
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
}

pub struct Bridge {
    pub app: AppHandle,
    pub control: Control,
}

impl PlayerControl for Bridge {
    fn command(&self, command: Command) {
        let intent = match command {
            Command::Show => {
                let app = self.app.clone();
                let _ = self.app.run_on_main_thread(move || {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                    }
                });
                return;
            }
            Command::PlayPause => Intent::Toggle,
            Command::Play => Intent::Play,
            Command::Pause => Intent::Pause,
            Command::Stop => Intent::Stop,
            Command::Next => Intent::Next,
            Command::Previous => Intent::Previous,
            Command::Seek(micros) => {
                let current = self.control.view().borrow().state.position_secs;
                Intent::Seek(current + micros as f64 / 1_000_000.0)
            }
            Command::SetPosition(path, micros) => {
                let Some(id) = path.as_str().strip_prefix(TRACK_PATH) else {
                    return;
                };
                Intent::SetPosition(id.into(), micros as f64 / 1_000_000.0)
            }
            Command::Volume(volume) => Intent::Volume(volume as f32),
            Command::Shuffle(shuffle) => Intent::Shuffle(shuffle),
            Command::LoopStatus(value) => Intent::Repeat(match value.as_str() {
                "Track" => Repeat::One,
                "Playlist" => Repeat::All,
                _ => Repeat::Off,
            }),
        };
        self.control.post(intent);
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
        desktop.track_id = format!("{TRACK_PATH}{}", row.queue_id)
            .try_into()
            .expect("queue IDs are numeric");
        desktop.title.clone_from(&row.track.title);
        desktop.album.clone_from(&row.track.album);
        desktop.artists = vec![row.track.artist.clone()];
        desktop.length = row.track.duration_secs.saturating_mul(1_000_000);
    }
    desktop
}

pub fn observe(
    app: AppHandle,
    mut player: watch::Receiver<Snapshot>,
    desktop: Option<Arc<Desktop>>,
) {
    tauri::async_runtime::spawn(async move {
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
                    let current = current_cover(&player.borrow());
                    if cover_id == current {
                        cover_path = result.as_ref().map(|cover| cover.path.clone());
                        let bytes = result.map(|cover| cover.bytes);
                        let theme_app = app.clone();
                        let _ = blocking(move || {
                            theme_app.state::<ThemeState>().playing_cover(&theme_app, bytes);
                            Ok(())
                        }).await;
                        dirty = true;
                    }
                }
            }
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
                    app.state::<ThemeState>().playing_cover(&app, None);
                }
            }
            if next_cover != snapshot.next_cover {
                next_cover.clone_from(&snapshot.next_cover);
                if let Some(id) = next_cover
                    .clone()
                    .filter(|id| Some(id) != cover_id.as_ref())
                {
                    let handle = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = covers::get(&handle, &id, covers::SIZE).await;
                    });
                }
            }
            if dirty && let Some(desktop) = &desktop {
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
                    && app.state::<Settings>().notifications();
                if notify {
                    notifications = row;
                }
                let desktop = desktop.clone();
                let _ = blocking(move || {
                    let _ = desktop.update(media);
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

pub fn startup_command() -> (&'static str, Command) {
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--play-pause" => return ("play-pause", Command::PlayPause),
            "--next" => return ("next", Command::Next),
            "--previous" => return ("previous", Command::Previous),
            "--show" => return ("show", Command::Show),
            _ => {}
        }
    }
    ("show", Command::Show)
}

pub fn start(app: &AppHandle, intent: (&str, Command)) -> std::io::Result<bool> {
    let control = Control::start(app.clone())?;
    let bridge = Arc::new(Bridge {
        app: app.clone(),
        control: control.clone(),
    });
    let desktop = match Desktop::start(bridge.clone(), pp_desktop::PlayerState::default()) {
        Ok(desktop) => Some(Arc::new(desktop)),
        Err(_) if pp_desktop::forward(intent.0).is_ok() => return Ok(false),
        Err(_) => None,
    };
    let player = control.view();
    app.manage(control);
    observe(app.clone(), player, desktop);
    if intent.1 != Command::Show {
        bridge.command(intent.1);
    }
    Ok(true)
}
