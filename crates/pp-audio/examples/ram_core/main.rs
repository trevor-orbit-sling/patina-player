//! Headless Rust-only memory probe. Run against a worktree-local COPY of the dev mirror.
//! It reads /proc and plays to a PipeWire sink, so it only exists on Linux.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod probe;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    probe::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("ram_core measures memory through /proc and only runs on Linux.");
    std::process::exit(1);
}
