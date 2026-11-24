//! Linux desktop integration, independent of the playback engine.
#![forbid(unsafe_code)]

mod mpris;
mod omarchy;
mod settings;
mod window;
pub use mpris::*;
pub use omarchy::*;
pub use settings::*;
pub use window::*;
