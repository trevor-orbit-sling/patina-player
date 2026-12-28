//! Output discovery and default-device tracking, one module per audio system.
//! Both expose outputs, label and DefaultRoute.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod native;

#[cfg(target_os = "linux")]
pub(crate) use linux::{DefaultRoute, label, outputs};
#[cfg(not(target_os = "linux"))]
pub(crate) use native::{DefaultRoute, label, outputs};
