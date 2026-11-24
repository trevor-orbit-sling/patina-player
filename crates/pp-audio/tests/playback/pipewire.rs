use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use pp_audio::{DeviceId, DeviceOutput, DeviceSelection, LocalFile, Player, PlayerEvent, Spectrum};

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

    fn exact_samples(&self, value: f32) -> usize {
        fs::read(&self.path)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|&&sample| f32::from_le_bytes(sample) == value)
            .count()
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
    mut done: impl FnMut(&Player, &DeviceOutput) -> bool,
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
fn spectrum_reads_pre_volume_pcm_and_follows_device_switch() {
    isolated();
    let first = Sink::new("patina_spectrum_first");
    let second = Sink::new("patina_spectrum_second");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    let tone: Vec<_> = (0..RATE as usize * 3)
        .flat_map(|i| {
            let phase = std::f32::consts::TAU * (i % 48) as f32 / 48.0;
            [(0.4 * WAV_SCALE * phase.sin()) as i32; CHANNELS]
        })
        .collect();
    write_wav(&path, RATE, &tone);
    let spectrum = Spectrum::default();
    let (mut player, mut device) = DeviceOutput::open_with_spectrum(
        8192,
        DeviceSelection::Device(first.device()),
        spectrum.clone(),
    )
    .unwrap();
    player.enqueue(LocalFile::new(path));
    player.set_volume(0.0);
    wait_for_buffer(&mut player, 8192);
    spectrum.set_playing(true);
    device.play().unwrap();
    drive_until(&mut player, &mut device, |player, _| {
        player.position().is_some_and(|pos| pos.frame >= 2048)
    });
    assert_eq!(spectrum.analyzed_windows(), 0);

    let (tx, rx) = mpsc::channel();
    let id = spectrum
        .subscribe(64, move |frame| tx.send(frame).is_ok())
        .unwrap();
    let observe = |player: &mut Player, device: &mut DeviceOutput| {
        let mut observed = None;
        drive_until(player, device, |_, _| {
            rx.try_iter().any(|frame| {
                if frame.bands[35] > 180 {
                    observed = Some(frame);
                    true
                } else {
                    false
                }
            })
        });
        let frame = observed.unwrap();
        assert_eq!(frame.bands.iter().copied().max(), Some(frame.bands[35]));
        frame
    };
    let before = observe(&mut player, &mut device);
    device
        .select(&mut player, DeviceSelection::Device(second.device()))
        .unwrap();
    let windows = spectrum.analyzed_windows();
    drive_until(&mut player, &mut device, |_, _| {
        spectrum.analyzed_windows() >= windows + 4
    });
    rx.try_iter().for_each(drop);
    let after = observe(&mut player, &mut device);
    assert!(after.sequence > before.sequence);
    assert!(after.audible_at_ms > before.audible_at_ms);
    spectrum.unsubscribe(id);
    let windows = spectrum.analyzed_windows();
    let position = player.position().unwrap().frame;
    drive_until(&mut player, &mut device, |player, _| {
        player
            .position()
            .is_some_and(|pos| pos.frame >= position + 4096)
    });
    assert_eq!(spectrum.analyzed_windows(), windows);
    println!(
        "Private PipeWire: 1 kHz at zero volume, band 35 level {}, {} analyzed windows, no FFTs after unsubscribe",
        after.bands[35], windows
    );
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
            // The device clock can advance before parec has written its buffers to disk.
            && fallback_capture.exact_samples(0.25) > 2048
    });
    let recovered = player.position().unwrap();
    fallback_capture.finish();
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
            && monitor.exact_samples(0.25) > 2048
    });
    monitor.finish();
    assert_eq!(player.position().unwrap().track, track);
    println!("PipeWire route change: continued on the new default null sink");
}

fn capture_has_level(path: &Path, left: f32, right: f32) -> bool {
    let data = fs::read(path).unwrap();
    data.as_chunks::<8>().0.iter().any(|&frame| {
        let [a, b] = *frame.as_chunks::<4>().0.first_chunk::<2>().unwrap();
        (f32::from_le_bytes(a) - left).abs() < 0.0001
            && (f32::from_le_bytes(b) - right).abs() < 0.0001
    })
}

#[test]
#[ignore = "requires crates/pp-audio/tests/with-pipewire.sh"]
fn device_profiles_switch_on_selected_and_system_default_null_sinks() {
    use pp_audio::{
        CrossfadeCurve, CrossfadeSettings, DeviceProfile, DspSettings, EqBand, FilterKind,
        QueueItem, ReplayGainMode,
    };

    isolated();
    let a = Sink::new("patina_profile_a");
    let b = Sink::new("patina_profile_b");
    a.make_default();
    let a_id = a.device();
    let b_id = b.device();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.wav");
    write_wav(&path, RATE, &vec![4_194_304; RATE as usize * CHANNELS * 5]);
    let capture_a = Capture::start(&a, proof_path(dir.path(), "profile-a.f32le"));
    let capture_b = Capture::start(&b, proof_path(dir.path(), "profile-b.f32le"));
    let (mut player, mut device) = DeviceOutput::open_default(4096).unwrap();
    assert_eq!(device.active_device(), &a_id);
    let profile_a = DeviceProfile {
        dsp: DspSettings {
            preamp_db: -6.020_599_913,
            ..Default::default()
        },
        ..Default::default()
    };
    let profile_b = DeviceProfile {
        replay_gain: ReplayGainMode::Track,
        dsp: DspSettings {
            eq: vec![EqBand {
                kind: FilterKind::LowPass,
                frequency_hz: 2000.0,
                gain_db: 0.0,
                q: std::f64::consts::FRAC_1_SQRT_2,
            }],
            balance: 0.5,
            ..Default::default()
        },
        crossfade: CrossfadeSettings {
            duration_ms: 180,
            curve: CrossfadeCurve::SCurve,
            smart: true,
        },
        ..Default::default()
    };
    player
        .set_device_profile(a_id.clone(), profile_a.clone())
        .unwrap();
    player
        .set_device_profile(b_id.clone(), profile_b.clone())
        .unwrap();
    let mut item = QueueItem::new(LocalFile::new(path));
    item.replay_gain.track_gain_db = Some(-6.020_599_913);
    let track = player.add(item);
    wait_for_buffer(&mut player, 4096);
    device.play().unwrap();
    drive_until(&mut player, &mut device, |_, _| {
        capture_has_level(&capture_a.path, 0.25, 0.25)
    });

    let start = Instant::now();
    b.make_default();
    drive_until(&mut player, &mut device, |player, device| {
        device.active_device() == &b_id
            && player.active_profile() == &profile_b
            && capture_has_level(&capture_b.path, 0.125, 0.25)
    });
    let default_time = start.elapsed();
    assert!(
        default_time < Duration::from_millis(200),
        "{default_time:?}"
    );
    assert_eq!(player.position().unwrap().track, track);

    // Start a new capture on A so the selected-device check cannot match old PCM.
    let selected_a = Capture::start(&a, proof_path(dir.path(), "profile-a-selected.f32le"));
    for _ in 0..30 {
        device.pump(&mut player).unwrap();
        thread::sleep(Duration::from_millis(2));
    }
    let start = Instant::now();
    device
        .select(&mut player, DeviceSelection::Device(a_id.clone()))
        .unwrap();
    drive_until(&mut player, &mut device, |player, device| {
        device.active_device() == &a_id
            && player.active_profile() == &profile_a
            && capture_has_level(&selected_a.path, 0.25, 0.25)
    });
    let selected_time = start.elapsed();
    assert!(
        selected_time < Duration::from_millis(200),
        "{selected_time:?}"
    );
    assert_eq!(player.position().unwrap().track, track);
    println!(
        "PipeWire profile switch to captured PCM: system default {default_time:?}, explicit selection {selected_time:?}"
    );
    capture_a.finish();
    capture_b.finish();
    selected_a.finish();
}

#[test]
#[ignore = "requires crates/pp-audio/tests/with-pipewire.sh"]
fn loopback_crossfade_curves_match_every_overlap_frame() {
    use pp_audio::{CrossfadeCurve, CrossfadeSettings};

    isolated();
    let sink = Sink::new("patina_crossfade");
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.wav");
    let second = dir.path().join("second.wav");
    let frames = 9600;
    let overlap = 4800;
    write_wav(&first, RATE, &[2_097_152, 0].repeat(frames));
    write_wav(&second, RATE, &[0, 4_194_304].repeat(frames));
    for (curve, name) in [
        (CrossfadeCurve::Linear, "linear"),
        (CrossfadeCurve::EqualPower, "equal-power"),
        (CrossfadeCurve::SCurve, "s-curve"),
    ] {
        let selection = DeviceSelection::Device(sink.device());
        let (mut player, mut device) = DeviceOutput::open(16_384, selection).unwrap();
        player.set_crossfade(CrossfadeSettings {
            duration_ms: 100,
            curve,
            smart: true,
        });
        player.enqueue(LocalFile::new(&first));
        player.enqueue(LocalFile::new(&second));
        wait_for_buffer(&mut player, 16_384);
        let monitor = Capture::start(
            &sink,
            proof_path(dir.path(), &format!("crossfade-{name}.f32le")),
        );
        device.play().unwrap();
        drive_until(&mut player, &mut device, |player, _| player.is_finished());
        thread::sleep(device.buffer_time() + Duration::from_millis(100));
        let pcm = monitor.finish();
        let pcm = pcm.as_chunks::<CHANNELS>().0;
        let start = pcm.iter().position(|frame| *frame == [0.25, 0.0]).unwrap();
        let joined = &pcm[start..start + 2 * frames - overlap];
        assert!(
            joined[..frames - overlap]
                .iter()
                .all(|frame| *frame == [0.25, 0.0])
        );
        assert!(joined[frames..].iter().all(|frame| *frame == [0.0, 0.5]));
        assert!(
            pcm[start + joined.len()..]
                .iter()
                .all(|frame| *frame == [0.0, 0.0])
        );
        let mut error = 0.0_f64;
        for (i, &[left, right]) in joined[frames - overlap..frames].iter().enumerate() {
            let t = i as f64 / (overlap - 1) as f64;
            let (old, new) = match curve {
                CrossfadeCurve::Linear => (1.0 - t, t),
                CrossfadeCurve::EqualPower => (
                    (t * std::f64::consts::FRAC_PI_2).cos(),
                    (t * std::f64::consts::FRAC_PI_2).sin(),
                ),
                CrossfadeCurve::SCurve => (
                    1.0 - 3.0 * t * t + 2.0 * t * t * t,
                    3.0 * t * t - 2.0 * t * t * t,
                ),
            };
            error = error
                .max((f64::from(left) - old * 0.25).abs())
                .max((f64::from(right) - new * 0.5).abs());
        }
        assert!(error < 0.000_001, "{curve:?}: {error}");
        println!(
            "PipeWire {curve:?} crossfade: {overlap} overlap frames, max PCM error {error:.9}"
        );
    }
}
