#![deny(unsafe_code)]
// Only the Slint compiler's generated bindings may use unsafe code.
#[allow(unsafe_code)]
mod generated {
    slint::include_modules!();
}
pub use generated::*;
mod theme;
pub use theme::{apply_theme, material_roles};
