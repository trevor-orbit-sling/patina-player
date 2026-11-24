use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
};

/// Coordinates are optional because Wayland compositors generally do not permit restoring them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximised: bool,
    pub sidebar_width: u32,
    pub queue_width: u32,
}
impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: 1200,
            height: 800,
            x: None,
            y: None,
            maximised: false,
            sidebar_width: 232,
            queue_width: 320,
        }
    }
}
impl WindowState {
    pub fn config_path() -> io::Result<PathBuf> {
        let dir = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| Path::new(p).is_absolute())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No XDG config directory"))?;
        Ok(dir.join("patina-player/window.json"))
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let data = std::fs::read(path)?;
        serde_json::from_slice(&data).map_err(io::Error::other)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing parent"))?;
        std::fs::create_dir_all(parent)?;
        let data = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        std::fs::write(path, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_and_loads_state_from_disk() {
        let dir = std::env::temp_dir().join(format!("patina-window-test-{}", std::process::id()));
        let path = dir.join("nested/window.json");
        let state = WindowState {
            width: 1440,
            x: Some(-120),
            ..Default::default()
        };
        state.save(&path).unwrap();
        assert_eq!(WindowState::load(&path).unwrap(), state);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn state_round_trips_with_wayland_and_x11_positions() {
        for position in [None, Some(-25)] {
            let state = WindowState {
                x: position,
                y: position,
                maximised: true,
                queue_width: 400,
                ..Default::default()
            };
            let json = serde_json::to_string(&state).unwrap();
            assert_eq!(serde_json::from_str::<WindowState>(&json).unwrap(), state);
        }
    }
}
