//! Linux desktop integration, independent of the playback engine.
#![forbid(unsafe_code)]

mod mpris;
mod settings;
mod window;
pub use mpris::*;
pub use settings::*;
pub use window::*;
