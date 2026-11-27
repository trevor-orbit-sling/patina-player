//! Local integration proof runner for a paired Sendspin server on an isolated network.

use std::{
    f32::consts::TAU,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    thread,
    time::{Duration, Instant},
};

use pp_cast::{
    Device, DeviceKind, Media, PCM_CHANNELS, PCM_RATE, Pairing, Protocol, Renderer, Sendspin,
};

fn media(queue_id: &str, title: &str) -> Media {
    Media {
        queue_id: queue_id.into(),
        url: "fixture://sendspin/tone".into(),
        mime_type: "audio/raw".into(),
        mp3_url: None,
        cover_url: None,
        title: title.into(),
        artist: "Patina fixture".into(),
        album: "Sendspin protocol proof".into(),
        duration: Some(Duration::from_secs(6)),
        tv: Default::default(),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .init();
    let device = if let Ok(address) = std::env::var("PP_SENDSPIN_PROOF_ADDRESS") {
        let address: std::net::SocketAddr = address.parse()?;
        if !address.ip().is_loopback() {
            return Err("The explicit proof endpoint must be loopback".into());
        }
        Device {
            id: format!("manual:{address}"),
            name: "Music Assistant proof".into(),
            protocol: Protocol::Sendspin,
            kind: DeviceKind::MusicAssistant,
            address,
        }
    } else {
        Sendspin::discover(Duration::from_secs(5))?
            .into_iter()
            .next()
            .ok_or("no Sendspin server discovered on the isolated network")?
    };
    println!("using {} at {}", device.name, device.address);

    let mut renderer = Sendspin::connect(&device)?;
    let Some(Pairing::Code(code)) = renderer.pairing() else {
        return Err("a fresh source should offer a pairing code".into());
    };
    if let Some(path) = std::env::var_os("PP_SENDSPIN_PROOF_CODE_FILE") {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?
            .write_all(code.as_bytes())?;
    }
    renderer.load(
        &media("fixture-a", "Continuous fixture A"),
        Duration::ZERO,
        true,
    )?;
    renderer.play()?;

    let waiting_since = Instant::now();
    let approval_delay: u64 = std::env::var("PP_SENDSPIN_APPROVAL_DELAY")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(180);
    println!("waiting for Music Assistant source approval");
    while renderer.waiting_for_approval() {
        assert!(waiting_since.elapsed() < Duration::from_secs(approval_delay + 60));
        renderer.poll()?;
        thread::sleep(Duration::from_millis(100));
    }
    assert!(waiting_since.elapsed() >= Duration::from_secs(approval_delay));
    assert!(matches!(renderer.pairing(), Some(Pairing::Connected)));
    println!("source opened after the configured approval wait");

    let frames_per_chunk = PCM_RATE as usize / 10;
    let mut sample_index = 0usize;
    for chunk_index in 0..60 {
        if chunk_index == 30 {
            // Natural track changes update queue metadata but preserve the source stream.
            renderer.load(
                &media("fixture-b", "Continuous fixture B"),
                Duration::ZERO,
                true,
            )?;
        }
        let mut samples = Vec::with_capacity(frames_per_chunk * PCM_CHANNELS);
        for _ in 0..frames_per_chunk {
            let phase = TAU * 440.0 * sample_index as f32 / PCM_RATE as f32;
            let sample = (phase.sin() * i16::MAX as f32 * 0.15) as i16;
            samples.extend([sample, sample]);
            sample_index += 1;
        }
        renderer.push_pcm(&samples)?;
        if let Some(status) = renderer.poll()? {
            println!("server playback status: {:?}", status.playback);
        }
        thread::sleep(Duration::from_millis(100));
    }
    renderer.stop()?;
    renderer.disconnect()?;
    println!(
        "proof complete: {} frames, {} Hz stereo i16, one natural track change",
        sample_index, PCM_RATE
    );
    if std::env::var_os("PP_SENDSPIN_PROOF_RECONNECT").is_some() {
        let mut renderer = Sendspin::connect(&device)?;
        assert!(matches!(
            renderer.pairing(),
            Some(Pairing::Paired | Pairing::Connected)
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !matches!(renderer.pairing(), Some(Pairing::Connected)) {
            assert!(
                Instant::now() < deadline,
                "The remembered pairing did not activate"
            );
            renderer.poll()?;
            thread::sleep(Duration::from_millis(100));
        }
        renderer.disconnect()?;
        println!(
            "proof complete: the remembered identity recovered the source role without pairing again"
        );
    }
    Ok(())
}
