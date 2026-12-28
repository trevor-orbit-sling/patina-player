//! The parts of Windows and macOS integration that are the same on both.
use crate::{
    Error, PlayerControl, PlayerState, Result, config_dir, instance::Instance, pacing::Pacing,
    system::Panel,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Notifications would need a registered application. The now-playing panel shows the track.
pub const TRACK_NOTIFICATIONS: bool = false;

fn instance_dir() -> Result<PathBuf> {
    config_dir().ok_or_else(|| Error::new("No profile directory available"))
}

/// Keep this object alive for as long as the primary instance is running.
pub struct Desktop {
    _instance: Instance,
    published: Mutex<Published>,
}
struct Published {
    state: PlayerState,
    pacing: Pacing,
    /// None when the system has no media panel. Everything else keeps working without it.
    panel: Option<Panel>,
}

impl Desktop {
    /// Fails when another instance is running. A missing media panel is logged and not an error.
    pub fn start(control: Arc<dyn PlayerControl>, initial: PlayerState) -> Result<Self> {
        let instance = Instance::claim(&instance_dir()?, control.clone())?;
        let panel = Panel::new(control)
            .inspect_err(|error| tracing::warn!(%error, "system media controls are unavailable"))
            .ok();
        Ok(Self {
            _instance: instance,
            published: Mutex::new(Published {
                state: initial,
                pacing: Pacing::default(),
                panel,
            }),
        })
    }

    /// Publish a complete snapshot. Call `seeked` after a discontinuous seek.
    pub fn update(&self, state: PlayerState) -> Result<()> {
        let mut published = self.published.lock().unwrap();
        let due = published.pacing.due(&state, Instant::now());
        published.state = state;
        if due { published.send() } else { Ok(()) }
    }

    pub fn seeked(&self, position: i64) -> Result<()> {
        let mut published = self.published.lock().unwrap();
        published.state.position = position;
        published.send()
    }

    /// Always false: see `TRACK_NOTIFICATIONS`.
    pub fn notify_track(&self, _minimum_interval: Duration) -> Result<bool> {
        Ok(false)
    }
}

impl Published {
    fn send(&mut self) -> Result<()> {
        match &mut self.panel {
            Some(panel) => panel.publish(&self.state),
            None => Ok(()),
        }
    }
}

/// Forward a CLI argument to the primary instance. An absent owner is returned as an error.
pub fn forward(command: &str) -> Result<()> {
    crate::instance::forward(&instance_dir()?, command)
}

/// The system's folder chooser. A dismissed chooser returns None.
pub async fn choose_music_folder() -> Result<Option<PathBuf>> {
    let folder = rfd::AsyncFileDialog::new()
        .set_title("Choose a music folder")
        .pick_folder()
        .await;
    Ok(folder.map(|folder| Path::to_owned(folder.path())))
}

/// Report a failure that happened before a window could show it. Call from the main thread.
pub fn show_error(title: &str, message: &str) {
    eprintln!("{title}: {message}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(message)
        .show();
}

/// Tiling compositors that own the window buttons are a Linux arrangement.
pub fn is_tiling_session() -> bool {
    false
}
