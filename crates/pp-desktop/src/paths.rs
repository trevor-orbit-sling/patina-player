//! Where Patina keeps its files on each system.
use std::path::PathBuf;

/// The user's home directory.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::home_dir();
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    home.filter(|home| home.is_absolute())
}

/// `PATINA_CONFIG_DIR` replaces every per-user directory with one folder.
fn portable() -> Option<PathBuf> {
    std::env::var_os("PATINA_CONFIG_DIR").map(PathBuf::from)
}

/// Settings and the library.
pub fn config_dir() -> Option<PathBuf> {
    portable().or_else(system::config)
}

/// Files that can be fetched again.
pub fn cache_dir() -> Option<PathBuf> {
    portable()
        .map(|dir| dir.join("cache"))
        .or_else(system::cache)
}

#[cfg(target_os = "linux")]
mod system {
    use crate::APP_ID;
    use std::{env::var_os, path::PathBuf};

    fn xdg(var: &str, fallback: &str) -> Option<PathBuf> {
        var_os(var)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| var_os("HOME").map(|home| PathBuf::from(home).join(fallback)))
            .map(|dir| dir.join(APP_ID))
    }
    pub fn config() -> Option<PathBuf> {
        xdg("XDG_CONFIG_HOME", ".config")
    }
    pub fn cache() -> Option<PathBuf> {
        xdg("XDG_CACHE_HOME", ".cache")
    }
    fn state() -> Option<PathBuf> {
        var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
            .map(|dir| dir.join("patina-player"))
    }
    /// Logs stay in the state directory even with `PATINA_CONFIG_DIR`, as they always have.
    pub fn log_dir() -> Option<PathBuf> {
        state().map(|dir| dir.join("logs"))
    }
    /// Input reports the user asked Patina to save.
    pub fn report_dir() -> Option<PathBuf> {
        state().map(|dir| dir.join("bug-reports"))
    }
}

#[cfg(windows)]
mod system {
    use super::{home_dir, portable};
    use std::path::PathBuf;

    const FOLDER: &str = "Patina Player";

    fn app_data(var: &str, fallback: &str) -> Option<PathBuf> {
        std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| home_dir().map(|home| home.join("AppData").join(fallback)))
            .map(|dir| dir.join(FOLDER))
    }
    fn local() -> Option<PathBuf> {
        app_data("LOCALAPPDATA", "Local")
    }
    pub fn config() -> Option<PathBuf> {
        app_data("APPDATA", "Roaming")
    }
    pub fn cache() -> Option<PathBuf> {
        local().map(|dir| dir.join("Cache"))
    }
    pub fn log_dir() -> Option<PathBuf> {
        portable().or_else(local).map(|dir| dir.join("Logs"))
    }
    /// Input reports the user asked Patina to save.
    pub fn report_dir() -> Option<PathBuf> {
        portable().or_else(local).map(|dir| dir.join("Bug Reports"))
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::{home_dir, portable};
    use crate::APP_ID;
    use std::path::PathBuf;

    fn library(folder: &str) -> Option<PathBuf> {
        home_dir().map(|home| home.join("Library").join(folder).join(APP_ID))
    }
    pub fn config() -> Option<PathBuf> {
        library("Application Support")
    }
    pub fn cache() -> Option<PathBuf> {
        library("Caches")
    }
    pub fn log_dir() -> Option<PathBuf> {
        portable()
            .map(|dir| dir.join("Logs"))
            .or_else(|| library("Logs"))
    }
    /// Input reports the user asked Patina to save.
    pub fn report_dir() -> Option<PathBuf> {
        log_dir().map(|dir| dir.join("Bug Reports"))
    }
}
pub use system::{log_dir, report_dir};
