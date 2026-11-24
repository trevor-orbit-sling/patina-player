use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use pp_audio::{DeviceId, DeviceOutput, DeviceSelection, LocalFile, Player, PlayerEvent};

use super::{CHANNELS, WAV_SCALE, ffmpeg, sweep, wait_for_buffer, write_wav};

const RATE: u32 = 48_000;
const DEADLINE: Duration = Duration::from_secs(5);

fn pactl(args: &[&str]) -> String {
    let result = Command::new("pactl").args(args).output().unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

struct Sink {
    name: &'static str,
    module: Option<String>,
}

impl Sink {
    fn new(name: &'static str) -> Self {
        let module = pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={name}"),
            "rate=48000",
            "channels=2",
            "channel_map=front-left,front-right",
        ]);
        pactl(&["set-sink-volume", name, "100%"]);
        Self {
            name,
            module: Some(module),
        }
    }

    fn device(&self) -> DeviceId {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(device) = DeviceOutput::list_devices()
                .unwrap()
                .into_iter()
                .find(|device| device.id.id() == self.name)
            {
                return device.id;
            }
            assert!(Instant::now() < deadline, "{} not enumerated", self.name);
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn make_default(&self) {
        pactl(&["set-default-sink", self.name]);
    }

    fn remove(&mut self) {
        if let Some(module) = self.module.take() {
            pactl(&["unload-module", &module]);
        }
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        if let Some(module) = self.module.take() {
            let _ = Command::new("pactl")
                .args(["unload-module", &module])
                .status();
        }
    }
}

struct Capture {
    child: Child,
    path: PathBuf,
}

impl Capture {
    fn start(sink: &Sink, path: PathBuf) -> Self {
        let file = File::create(&path).unwrap();
        let child = Command::new("parec")
            .args([
                "--raw",
                "--format=float32le",
                "--rate=48000",
                "--channels=2",
                "--latency-msec=10",
                "--process-time-msec=10",
                &format!("--device={}.monitor", sink.name),
            ])
            .stdout(Stdio::from(file))
            .spawn()
            .unwrap();
        // Let Pulse attach the capture stream before starting playback.
        thread::sleep(Duration::from_millis(150));
        Self { child, path }
    }

    fn finish(mut self) -> Vec<f32> {
        self.stop();
        let bytes = fs::read(&self.path).unwrap();
        println!(
            "PipeWire capture {} ({} bytes)",
            self.path.display(),
            bytes.len()
        );
        let (samples, tail) = bytes.as_chunks::<4>();
        assert!(tail.is_empty());
        samples.iter().copied().map(f32::from_le_bytes).collect()
    }

    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

fn drive_until(
    player: &mut Player,
    device: &mut DeviceOutput,
    done: impl Fn(&Player, &DeviceOutput) -> bool,
) {
    let deadline = Instant::now() + DEADLINE;
    while !done(player, device) {
        device.pump(player).unwrap();
        assert!(
            Instant::now() < deadline,
            "PipeWire stalled at {:?}",
            player.position()
        );
        thread::sleep(Duration::from_millis(2));
    }
    player.poll();
}

fn isolated() {
    assert_eq!(
        std::env::var("PP_AUDIO_PRIVATE_PIPEWIRE").as_deref(),
        Ok("1"),
        "run crates/pp-audio/tests/with-pipewire.sh"
    );
}

fn proof_path(fixture_dir: &Path, name: &str) -> PathBuf {
    let dir = std::env::var_os("PP_AUDIO_PROOF_DIR")
        .map_or_else(|| fixture_dir.to_owned(), PathBuf::from);
    fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
#[ignore = "requires crates/pp-audio/tests/with-pipewire.sh"]
fn null_sink_loopback_matches_gapless_24_bit_flac() {
    isolated();
    let sink = Sink::new("patina_reference");
    sink.make_default();
    let dir = tempfile::tempdir().unwrap();
    let track_frames = [15_563, 17_417, 16_345];
    let frames: usize = track_frames.iter().sum();
    let pcm = sweep(RATE, frames);
    let (mut player, mut device) =
        DeviceOutput::open(16_384, DeviceSelection::Device(sink.device())).unwrap();
    let mut start = 0;
    for (i, count) in track_frames.into_iter().enumerate() {
        let wav = dir.path().join(format!("{i}.wav"));
        let flac = dir.path().join(format!("{i}.flac"));
        write_wav(
            &wav,
            RATE,
            &pcm[start * CHANNELS..(start + count) * CHANNELS],
        );
        ffmpeg(&wav, &flac, &["-c:a", "flac"]);
        player.enqueue(LocalFile::new(flac));
        start += count;
    }
    let monitor = Capture::start(&sink, proof_path(dir.path(), "gapless.f32le"));
    wait_for_buffer(&mut player, 16_384);
    device.play().unwrap();
    drive_until(&mut player, &mut device, |player, _| player.is_finished());
    thread::sleep(device.buffer_time() + Duration::from_millis(120));
    let captured = monitor.finish();
    let expected: Vec<_> = pcm
        .iter()
        .map(|&sample| sample as f32 / WAV_SCALE)
        .collect();
    let start = captured
        .as_chunks::<CHANNELS>()
        .0
        .iter()
        .position(|samples| samples == &expected[..CHANNELS])
        .expect("could not find the opening stereo sample in the loopback");
    let captured = &captured[start * CHANNELS..start * CHANNELS + expected.len()];
    let error = super::max_error(captured, &expected);
    assert_eq!(error, 0.0);
    println!("PipeWire gapless: {frames} frames, max error {error:.8}");
}

#[test]
#[ignore = "requires crates/pp-audio/tests/with-pipewire.sh"]
fn unplug_recovers_on_default_and_follows_a_later_default_change() {
    isolated();
    let mut unplug = Sink::new("patina_unplug");
    let fallback = Sink::new("patina_fallback");
    let next_default = Sink::new("patina_next_default");
    fallback.make_default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sustained.wav");
    write_wav(&path, RATE, &vec![2_097_152; RATE as usize * CHANNELS * 5]);
    let fallback_capture =
        Capture::start(&fallback, proof_path(dir.path(), "unplug-fallback.f32le"));
    let (mut player, mut device) =
        DeviceOutput::open(8192, DeviceSelection::Device(unplug.device())).unwrap();
    let events = player.events();
    let track = player.enqueue(LocalFile::new(&path));
    wait_for_buffer(&mut player, 8192);
    device.play().unwrap();
    drive_until(&mut player, &mut device, |p, _| {
        p.position()
            .is_some_and(|pos| pos.time() >= Duration::from_millis(160))
    });
    let before = player.position().unwrap();
    unplug.remove();
    drive_until(&mut player, &mut device, |p, device| {
        device.selection() == &DeviceSelection::SystemDefault
            && p.position()
                .is_some_and(|pos| pos.time() > before.time() + Duration::from_millis(120))
    });
    let recovered = player.position().unwrap();
    let fallback_pcm = fallback_capture.finish();
    assert!(
        fallback_pcm
            .iter()
            .filter(|&&sample| sample == 0.25)
            .count()
            > 2048
    );
    println!(
        "PipeWire unplug: {:?} → {:?} via {}",
        before.time(),
        recovered.time(),
        device.description()
    );

    assert_eq!(
        events
            .try_iter()
            .filter(|event| *event == PlayerEvent::NowPlaying(track))
            .count(),
        1,
        "rebind duplicated or lost NowPlaying"
    );
    let monitor = Capture::start(
        &next_default,
        proof_path(dir.path(), "changed-default.f32le"),
    );
    next_default.make_default();
    let mut routed = false;
    let deadline = Instant::now() + DEADLINE;
    while !routed {
        device.pump(&mut player).unwrap();
        for event in events.try_iter() {
            assert_ne!(
                event,
                PlayerEvent::NowPlaying(track),
                "rebind duplicated NowPlaying"
            );
            routed |= matches!(event, PlayerEvent::OutputChanged(_));
        }
        assert!(
            Instant::now() < deadline,
            "default route change not reported"
        );
        thread::sleep(Duration::from_millis(2));
    }
    let at_route_change = player.position().unwrap();
    drive_until(&mut player, &mut device, |p, _| {
        p.position()
            .is_some_and(|pos| pos.time() > at_route_change.time() + Duration::from_millis(250))
    });
    let routed_pcm = monitor.finish();
    assert!(routed_pcm.iter().filter(|&&sample| sample == 0.25).count() > 2048);
    assert_eq!(player.position().unwrap().track, track);
    println!("PipeWire route change: continued on the new default null sink");
}
