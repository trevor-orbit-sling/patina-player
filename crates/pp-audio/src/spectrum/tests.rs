use std::io::Write;
use std::sync::mpsc;

use super::*;
use crate::{
    DspSettings, EqBand, FilterKind, LocalFile, Player, QueueItem, ReplayGainMode,
    ReplayGainSettings,
};

const RATE: u32 = 48_000;
const SPEC: AudioSpec = AudioSpec {
    rate: RATE,
    channels: 2,
};
const BANDS: usize = 64;

fn peak(levels: &[f32]) -> usize {
    (0..levels.len())
        .max_by(|&a, &b| levels[a].total_cmp(&levels[b]))
        .unwrap()
}

fn frequency_band(hz: f32, count: usize) -> usize {
    ((hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * count as f32) as usize
}

fn analyze(
    count: usize,
    frames: usize,
    mut sample: impl FnMut(usize) -> f32,
    mut observe: impl FnMut(Window),
) {
    let mut analyzer = Analyzer::new(RATE, count);
    let start = Instant::now();
    let mut block = Block {
        epoch: 1,
        ..Block::default()
    };
    for offset in (0..frames).step_by(BLOCK_FRAMES) {
        block.playback = start + frames_to_duration(offset as u64, RATE);
        block.offset = offset as u64;
        block.len = BLOCK_FRAMES.min(frames - offset);
        for (i, row) in block.pcm[..block.len].iter_mut().enumerate() {
            // A tone present only on the left should reach the FFT at half amplitude.
            row[0] = sample(offset + i);
        }
        analyzer.push(&block, SPEC.channels, &mut observe);
    }
}

#[test]
fn logarithmic_sine_sweep_advances_monotonically() {
    let seconds = 16.0_f64;
    let span = f64::from(HIGH_HZ / LOW_HZ).ln();
    for count in [48, BANDS] {
        let mut observed = Vec::new();
        analyze(
            count,
            (f64::from(RATE) * seconds) as usize,
            |i| {
                let t = i as f64 / f64::from(RATE);
                let phase = std::f64::consts::TAU * f64::from(LOW_HZ) * seconds / span
                    * (t * span / seconds).exp_m1();
                0.5 * phase.sin() as f32
            },
            |window| observed.push(peak(&window.levels[..count])),
        );
        assert_eq!(observed.first(), Some(&0));
        assert_eq!(observed.last(), Some(&(count - 1)));
        let reversals: Vec<_> = observed
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| pair[0] > pair[1])
            .collect();
        assert!(
            reversals.is_empty(),
            "{count} bands, backwards steps: {reversals:?}"
        );
        observed.dedup();
        eprintln!(
            "Log sweep, {count} bands: {} visited in increasing order, {observed:?}",
            observed.len()
        );
        assert!(observed.len() >= count - 2);
    }
}

#[test]
fn mono_tone_lights_expected_band_and_silence_is_floor() {
    let hz = 1000.0;
    let mut last = [f32::NAN; MAX_BANDS];
    analyze(
        BANDS,
        RATE as usize / 4,
        |i| 0.5 * (TAU * hz * i as f32 / RATE as f32).sin(),
        |window| last = window.levels,
    );
    let band = peak(&last);
    let expected = (1.0 + 20.0 * 0.25_f32.log10() / DB_RANGE) * 255.0;
    assert_eq!(band, frequency_band(hz, BANDS));
    assert!((f32::from(quantize(last[band])) - expected).abs() <= 2.0);
    eprintln!(
        "1 kHz: band {band} (zero based), level {}",
        quantize(last[band])
    );
    analyze(
        BANDS,
        WINDOW + HOP,
        |_| 0.0,
        |window| {
            assert_eq!(window.levels.map(quantize), [0; MAX_BANDS]);
        },
    );
    eprintln!("Silence: {} bands at 0", BANDS);
}

fn tone_capture(tap: &mut Tap, offset: usize, len: usize, latency: Duration) {
    if let Some(mut capture) = tap.begin(latency) {
        for i in offset..offset + len {
            let tone = 0.4 * (TAU * 1000.0 * (i % 48) as f32 / RATE as f32).sin();
            capture.push(&[tone, tone], 1.0, 1);
        }
    }
}

#[test]
fn subscription_timestamps_decay_and_idle_work() {
    let spectrum = Spectrum::default();
    let (mut tap, input) = spectrum.tap(SPEC);
    spectrum.attach(input);
    spectrum.set_playing(true);
    tone_capture(&mut tap, 0, WINDOW, Duration::ZERO);
    assert_eq!(tap.offset, 0);
    assert_eq!(spectrum.analyzed_windows(), 0);

    let (tx, rx) = mpsc::channel();
    let first = spectrum.subscribe(48, |_| false).unwrap();
    let second = spectrum
        .subscribe(BANDS, move |frame| tx.send(frame).is_ok())
        .unwrap();
    spectrum.unsubscribe(first);

    let now = Instant::now();
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.0;
    let latency = Duration::from_millis(120);
    tone_capture(&mut tap, 0, WINDOW + HOP, latency);
    let mut sequence = 0;
    let active = loop {
        let frame = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(frame.sequence, sequence);
        assert_eq!(frame.bands.len(), BANDS);
        sequence += 1;
        if frame.bands.iter().any(|&value| value != 0) {
            break frame;
        }
    };
    let first_center =
        unix_ms + latency.as_secs_f64() * 1000.0 + HOP as f64 / f64::from(RATE) * 1000.0;
    // At a tick the worker can skip to the second already-audible window.
    assert!(active.audible_at_ms >= first_center - 1.0);
    assert!(active.audible_at_ms < first_center + 80.0);
    assert!(now.elapsed() >= latency);
    assert_eq!(spectrum.analyzed_windows(), 2);
    let band = frequency_band(1000.0, BANDS);
    assert!(active.bands[band] > 150);

    spectrum.set_playing(false);
    let mut decays = 0;
    let mut previous = active.bands[band];
    loop {
        let frame = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(frame.sequence, sequence);
        sequence += 1;
        let level = frame.bands[band];
        if level < previous {
            decays += 1;
        }
        previous = level;
        if frame.bands.iter().all(|&value| value == 0) {
            break;
        }
    }
    assert!(decays > 5);
    assert!(matches!(
        rx.recv_timeout(FRAME_PERIOD * 4),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    assert_eq!(spectrum.analyzed_windows(), 2);
    spectrum.unsubscribe(second);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));

    spectrum.set_playing(true);
    tone_capture(&mut tap, 0, WINDOW, Duration::ZERO);
    assert_eq!(tap.offset as usize, WINDOW + HOP);
    assert_eq!(spectrum.analyzed_windows(), 2);
    eprintln!(
        "Unsubscribed while playing: 0 captured samples, 0 FFTs; paused: {decays} falling levels, then no frames"
    );
}

#[test]
fn realtime_render_and_ring_pressure_allocate_nothing() {
    let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
    // A constant 0.5 full-scale stereo signal in a 16-bit PCM WAV.
    let data_bytes = 2 * WINDOW as u32 * SPEC.channels as u32;
    file.write_all(b"RIFF").unwrap();
    file.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt ").unwrap();
    file.write_all(&[16, 0, 0, 0, 1, 0, 2, 0]).unwrap();
    file.write_all(&RATE.to_le_bytes()).unwrap();
    file.write_all(&(4 * RATE).to_le_bytes()).unwrap();
    file.write_all(&[4, 0, 16, 0]).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&data_bytes.to_le_bytes()).unwrap();
    for _ in 0..WINDOW * SPEC.channels {
        file.write_all(&16384_i16.to_le_bytes()).unwrap();
    }

    let (mut player, mut output) = Player::new(SPEC, WINDOW).unwrap();
    let minus_six_db = 20.0 * 0.5_f64.log10();
    player
        .set_dsp(DspSettings {
            eq: vec![EqBand {
                kind: FilterKind::LowShelf,
                frequency_hz: 1000.0,
                gain_db: minus_six_db,
                q: 0.707,
            }],
            ..Default::default()
        })
        .unwrap();
    player.set_replay_gain(ReplayGainSettings {
        mode: ReplayGainMode::Track,
        fallback_db: minus_six_db,
        ..Default::default()
    });
    player.set_muted(true);
    player.play_now([QueueItem::new(LocalFile::new(file.path()))]);
    player.pump().unwrap();
    assert_eq!(player.buffered_frames(), WINDOW);

    let spectrum = Spectrum::default();
    let (mut tap, mut input) = spectrum.tap(SPEC);
    let mut device = [1.0; WINDOW * SPEC.channels];
    tap.generation.store(1, Ordering::Release);
    let allocations = allocation_counter::measure(|| {
        let mut capture = tap.begin(Duration::ZERO).unwrap();
        let written = output.render_with_tap(
            &mut device,
            |sample| sample,
            |pcm, level, epoch| capture.push(pcm, level, epoch),
        );
        assert_eq!(written, WINDOW);
        drop(capture);
        // More silence buffers than fit in the ring exercise its nonblocking drop path.
        for _ in 0..RING_BLOCKS {
            let mut capture = tap.begin(Duration::ZERO).unwrap();
            output.render_with_tap(
                &mut device,
                |sample| sample,
                |pcm, level, epoch| capture.push(pcm, level, epoch),
            );
        }
    });
    assert_eq!(allocations.count_total, 0);
    assert_eq!(allocations.bytes_total, 0);
    assert!(device.iter().all(|&sample| sample == 0.0));
    assert_eq!(input.consumer.slots(), RING_BLOCKS);
    let settled = (0..WINDOW / BLOCK_FRAMES)
        .map(|_| input.consumer.pop().unwrap())
        .last()
        .unwrap();
    assert!((settled.pcm[BLOCK_FRAMES - 1][0] - 0.125).abs() < 0.0001);
    eprintln!(
        "Render with tap, mute, EQ, ReplayGain and ring overflow: {} allocations / {} bytes",
        allocations.count_total, allocations.bytes_total
    );
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "timed proof; run by itself at low system load"]
fn spectrum_thread_cpu_cost() {
    use rustix::time::{ClockId, clock_gettime};

    fn cpu_nanos() -> i64 {
        let time = clock_gettime(ClockId::ThreadCPUTime);
        time.tv_sec * 1_000_000_000 + time.tv_nsec
    }

    let spectrum = Spectrum::default();
    let (mut tap, input) = spectrum.tap(SPEC);
    spectrum.attach(input);
    spectrum.set_playing(true);
    let (tx, rx) = mpsc::channel();
    let subscription = spectrum
        .subscribe(BANDS, move |frame| {
            tx.send((frame.sequence, Instant::now(), cpu_nanos()))
                .is_ok()
        })
        .unwrap();

    const BLOCK: usize = 480;
    let time = Instant::now();
    for offset in (0..RATE as usize * 10).step_by(BLOCK) {
        let when = time + frames_to_duration(offset as u64, RATE);
        thread::sleep(when.saturating_duration_since(Instant::now()));
        tone_capture(&mut tap, offset, BLOCK, Duration::from_millis(24));
    }
    spectrum.unsubscribe(subscription);
    let readings: Vec<_> = rx.into_iter().collect();
    let (sequence_start, start, cpu_start) = readings[0];
    let (sequence_end, end, cpu_end) = *readings.last().unwrap();
    let elapsed = (end - start).as_secs_f64();
    let cpu_ms = (cpu_end - cpu_start) as f64 / 1_000_000.0;
    eprintln!(
        "48 kHz stereo, 64 bands, debug worker: {elapsed:.3} s wall, {cpu_ms:.2} ms thread CPU ({:.3}% of one core), {:.2} frames/s, {} FFTs",
        cpu_ms / (elapsed * 10.0),
        (sequence_end - sequence_start) as f64 / elapsed,
        spectrum.analyzed_windows()
    );
    assert!(sequence_end - sequence_start > 540);
    assert!((450..=470).contains(&spectrum.analyzed_windows()));
}
