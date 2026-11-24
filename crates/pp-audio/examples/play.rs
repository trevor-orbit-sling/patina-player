#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use pp_audio::{DeviceOutput, LocalFile};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        return Err("usage: cargo run -p pp-audio --example play -- a.flac b.flac".into());
    }
    let buffer_frames = 16_384;
    let (mut player, device) = DeviceOutput::open_default(buffer_frames)?;
    for path in &paths {
        player.enqueue(LocalFile::new(path));
    }
    while player.buffered_frames() < buffer_frames && !player.input_finished() {
        player.pump()?;
        device.check_error()?;
        thread::sleep(Duration::from_millis(2));
    }
    eprintln!(
        "Playing {} tracks via {}",
        paths.len(),
        device.description()
    );
    device.play()?;
    while !player.is_finished() {
        player.pump()?;
        device.check_error()?;
        thread::sleep(Duration::from_millis(2));
    }
    thread::sleep(device.buffer_time());
    device.check_error()?;
    if let Some(position) = player.position() {
        eprintln!(
            "Final output position: track {}, frame {} at {} Hz",
            position.track + 1,
            position.frame,
            position.rate
        );
    }
    Ok(())
}
