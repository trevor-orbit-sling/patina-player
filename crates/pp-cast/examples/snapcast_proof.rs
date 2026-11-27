//! Local-only Snapcast fixture driver; see ../proof/README.md.
use pp_cast::{Media, Playback, Renderer, Snapcast};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    thread,
    time::Duration,
};

fn rpc(method: &str, params: Value) -> Value {
    let mut stream = TcpStream::connect(std::env::var("PATINA_SNAPCAST_SERVER").unwrap()).unwrap();
    writeln!(
        stream,
        "{}",
        json!({"jsonrpc":"2.0", "id":1, "method":method, "params":params})
    )
    .unwrap();
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        if response["id"] == 1 {
            assert!(response.get("error").is_none(), "{response}");
            return response["result"].clone();
        }
    }
}
fn media(id: &str) -> Media {
    Media {
        queue_id: id.into(),
        url: String::new(),
        mime_type: String::new(),
        mp3_url: None,
        cover_url: None,
        title: id.into(),
        artist: String::new(),
        album: String::new(),
        duration: None,
        tv: Default::default(),
    }
}
fn audio(renderer: &mut Snapcast, frequency: f32, seconds: u32) {
    for block in 0..seconds * 50 {
        let mut samples = Vec::with_capacity(1920);
        for frame in 0..960 {
            let t = (block * 960 + frame) as f32 / 48_000.0;
            let sample = (f32::sin(t * frequency * std::f32::consts::TAU) * 12_000.0) as i16;
            samples.extend([sample, sample]);
        }
        renderer.push_pcm(&samples).unwrap();
        thread::sleep(Duration::from_millis(20));
    }
}
fn main() {
    let device = Snapcast::discover(Duration::from_millis(100))
        .unwrap()
        .into_iter()
        .find(|d| d.address.to_string() == std::env::var("PATINA_SNAPCAST_SERVER").unwrap())
        .unwrap();
    let mut renderer = Snapcast::connect(&device).unwrap();
    let status = rpc("Server.GetStatus", json!({}));
    let client = status["server"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["clients"].as_array().unwrap())
        .find(|c| c["connected"] == true)
        .expect("fixture client connected")["id"]
        .as_str()
        .unwrap()
        .to_string();
    println!("connected client={client} control={}", device.address);
    renderer
        .load(&media("first"), Duration::ZERO, true)
        .unwrap();
    audio(&mut renderer, 440.0, 3);
    renderer
        .load(&media("second"), Duration::ZERO, true)
        .unwrap();
    audio(&mut renderer, 660.0, 3);
    renderer.set_volume(0.4).unwrap();
    let status = renderer.poll().unwrap().unwrap();
    assert_eq!(status.queue_id.as_deref(), Some("second"));
    assert_eq!(status.playback, Playback::Playing);
    assert_eq!(status.volume, Some(0.4));
    rpc(
        "Client.SetVolume",
        json!({"id":client,"volume":{"percent":61,"muted":true}}),
    );
    let status = renderer.poll().unwrap().unwrap();
    assert_eq!(status.volume, Some(0.61));
    assert_eq!(status.muted, Some(true));
    renderer.set_muted(false).unwrap();
    assert_eq!(renderer.poll().unwrap().unwrap().volume, Some(0.61));
    println!("remote volume=61 mute=true; unmute preserved volume");
    renderer.pause().unwrap();
    assert_eq!(renderer.poll().unwrap().unwrap().playback, Playback::Paused);
    renderer.seek(Duration::from_secs(10)).unwrap();
    renderer.play().unwrap();
    audio(&mut renderer, 880.0, 3);
    assert!(renderer.poll().unwrap().unwrap().position >= Duration::from_secs(13));
    renderer.seek(Duration::from_secs(20)).unwrap();
    audio(&mut renderer, 1100.0, 2);
    renderer.stop().unwrap();
    println!("track change, pause, seek, resume, second seek and stop passed");
    let sync = std::path::PathBuf::from(std::env::var("PATINA_PROOF_SYNC").unwrap());
    std::fs::write(sync.join("ready"), "").unwrap();
    wait_for(&sync.join("down"));
    assert!(renderer.poll().is_err(), "lost server must report an error");
    std::fs::write(sync.join("lost"), "").unwrap();
    wait_for(&sync.join("up"));
    let mut reconnected = (0..50)
        .find_map(|_| match Snapcast::connect(&device) {
            Ok(renderer) => Some(renderer),
            Err(_) => {
                thread::sleep(Duration::from_millis(100));
                None
            }
        })
        .expect("server recovery");
    reconnected
        .load(&media("recovered"), Duration::ZERO, true)
        .unwrap();
    audio(&mut reconnected, 440.0, 1);
    assert_eq!(
        reconnected.poll().unwrap().unwrap().queue_id.as_deref(),
        Some("recovered")
    );
    reconnected.stop().unwrap();
    println!("server loss detected and reconnect succeeded");
    thread::sleep(Duration::from_secs(2));
}

fn wait_for(path: &std::path::Path) {
    for _ in 0..200 {
        if path.exists() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out waiting for {}", path.display());
}
