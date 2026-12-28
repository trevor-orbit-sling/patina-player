//! D-Bus services: MPRIS, notifications and the desktop portals.
mod mpris;
mod portal;
mod settings;

pub use mpris::*;
pub use portal::choose_music_folder;
pub use settings::*;

/// Whether `Desktop::notify_track` can show anything here.
pub const TRACK_NOTIFICATIONS: bool = true;
