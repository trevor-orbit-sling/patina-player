#![deny(unsafe_code)]
// Slint generates internal unsafe code; this is the sole generated-code exception.
#[allow(unsafe_code)]
mod generated {
    slint::include_modules!();
}
mod app;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run()
}
