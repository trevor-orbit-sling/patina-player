//! Desktop integration, independent of the playback engine. Every system has the same API;
//! the code behind it lives in one module per system.
#![forbid(unsafe_code)]

mod error;
#[cfg(any(not(target_os = "linux"), test))]
mod instance;
#[cfg(not(target_os = "linux"))]
mod native;
mod omarchy;
#[cfg(any(not(target_os = "linux"), test))]
mod pacing;
mod paths;
mod player;
mod settings;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
mod window;

pub use error::{Error, Result};
#[cfg(not(target_os = "linux"))]
pub use native::*;
pub use omarchy::*;
pub use paths::*;
pub use player::*;
pub use settings::*;
pub use system::*;
pub use window::*;
