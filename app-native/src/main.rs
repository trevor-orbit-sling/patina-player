#![deny(unsafe_code)]

// Slint's generated toolkit code is isolated in this module; hand-written code keeps unsafe denied.
#[allow(unsafe_code)]
mod generated {
    slint::include_modules!();
}
mod handwritten;

fn main() -> Result<(), slint::PlatformError> {
    handwritten::run()
}
