#![forbid(unsafe_code)]

use std::thread;
use std::time::{Duration, Instant};

use pp_audio::{DeviceOutput, DeviceSelection, StreamCache, StreamRequest, Url, header};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw = std::env::args().nth(1).ok_or(
        "usage: cargo run -p pp-audio --example stream -- 'http://127.0.0.1:4533/rest/stream.view?id=<id>'",
    )?;
    let (url, cache_key) = dev_stream_url(&raw)?;
    let selection = match std::env::var("PATINA_AUDIO_DEVICE") {
        Ok(id) => DeviceSelection::Device(id.parse()?),
        Err(_) => DeviceSelection::SystemDefault,
    };
    let directory = tempfile::tempdir()?;
    let limit = 16 * 1024 * 1024;
    let cache = StreamCache::new(directory.path(), limit)?;
    let source = cache.source(StreamRequest {
        url,
        headers: header::HeaderMap::new(),
        cache_key,
        extension: None,
    });
    let (mut player, mut device) = DeviceOutput::open(8192, selection)?;
    println!("Output {}", device.description());

    let start = Instant::now();
    player.enqueue(source);
    let mut first_pcm = None;
    while player.buffered_frames() < 4096 && !player.input_finished() {
        device.pump(&mut player)?;
        thread::sleep(Duration::from_millis(2));
    }
    device.play()?;
    while !player.is_finished() {
        device.pump(&mut player)?;
        if first_pcm.is_none() && player.position().is_some() {
            let observed = start.elapsed();
            let device_buffer = device.buffer_time();
            println!(
                "Cold stream → first PCM callback {:.1} ms, including estimated device buffer {:.1} ms",
                observed.as_secs_f64() * 1000.0,
                observed.saturating_add(device_buffer).as_secs_f64() * 1000.0,
            );
            first_pcm = Some(observed);
        }
        thread::sleep(Duration::from_millis(2));
    }
    thread::sleep(device.buffer_time());
    if let Some(position) = player.position() {
        println!(
            "Rendered {} frames at {} Hz. Cache {} / {} bytes.",
            position.frame,
            position.rate,
            cache.stored_bytes(),
            limit
        );
    }
    if first_pcm.is_none_or(|elapsed| elapsed >= Duration::from_millis(500)) {
        return Err("the localhost stream did not start within 500 ms".into());
    }
    Ok(())
}

fn dev_stream_url(raw: &str) -> Result<(Url, String), Box<dyn std::error::Error>> {
    let input = Url::parse(raw)?;
    if input.scheme() != "http"
        || input.host_str() != Some("127.0.0.1")
        || input.port() != Some(4533)
        || !matches!(input.path(), "/rest/stream" | "/rest/stream.view")
    {
        return Err("the stream example is limited to the local Navidrome dev server".into());
    }
    let mut url = Url::parse("http://127.0.0.1:4533/rest/stream.view")?;
    {
        let mut query = url.query_pairs_mut();
        for (key, value) in input.query_pairs() {
            if matches!(key.as_ref(), "id" | "format" | "maxBitRate") {
                query.append_pair(&key, &value);
            }
        }
    }
    if !url.query_pairs().any(|(key, _)| key == "id") {
        return Err("include the Navidrome song ID in the URL query".into());
    }
    let cache_key = url.to_string();
    let salt = format!("{:016x}", fastrand::u64(..));
    let token = format!("{:x}", md5::compute(format!("patina-dev-only{salt}")));
    url.query_pairs_mut()
        .append_pair("u", "admin")
        .append_pair("t", &token)
        .append_pair("s", &salt)
        .append_pair("v", "1.16.1")
        .append_pair("c", "patina-player-dev");
    Ok((url, cache_key))
}
