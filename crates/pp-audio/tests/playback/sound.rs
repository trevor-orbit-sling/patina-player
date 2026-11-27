use std::thread;
use std::time::{Duration, Instant};

use pp_audio::{
    AudioSpec, CrossfadeSettings, DspSettings, EqBand, FilterKind, LocalFile, Player, QueueItem,
    TransportFades,
};

use super::{CHANNELS, RATE, WAV_SCALE, wait_for_buffer, write_wav};

fn spec() -> AudioSpec {
    AudioSpec {
        rate: RATE,
        channels: CHANNELS,
    }
}

#[test]
fn realtime_eq_matches_bilinear_reference_after_live_updates() {
    let dir = tempfile::tempdir().unwrap();
    let channels = [125.0, 4_000.0];
    let frames = RATE as usize;
    let tone: Vec<_> = (0..frames)
        .flat_map(|frame| {
            channels.map(|hz| {
                let phase = std::f64::consts::TAU * hz * frame as f64 / f64::from(RATE);
                (phase.sin() * 0.05 * f64::from(WAV_SCALE)).round() as i32
            })
        })
        .collect();
    let fixture = dir.path().join("tones.wav");
    let bands = [
        (FilterKind::Peaking, 4_000.0, 8.0, 1.1),
        (FilterKind::LowShelf, 250.0, 6.0, 0.8),
        (FilterKind::HighShelf, 4_000.0, -7.0, 0.6),
        (FilterKind::LowPass, 4_000.0, 0.0, 0.65),
        (FilterKind::HighPass, 125.0, 0.0, 0.7),
    ];
    write_wav(&fixture, RATE, &tone.repeat(bands.len()));
    let (mut player, mut output) = Player::new(spec(), frames * bands.len()).unwrap();
    player.enqueue(LocalFile::new(fixture));
    wait_for_buffer(&mut player, frames * bands.len());
    let mut pcm = vec![0.0; tone.len()];
    let mut worst: f64 = 0.0;

    // The prefilled ring receives every DSP revision at the next callback.
    for (kind, frequency_hz, gain_db, q) in bands {
        let band = EqBand {
            kind,
            frequency_hz,
            gain_db,
            q,
        };
        player
            .set_dsp(DspSettings {
                eq: vec![band],
                clipping_guard: false,
                ..DspSettings::default()
            })
            .unwrap();
        assert_eq!(output.render(&mut pcm), frames);
        for (channel, hz) in channels.into_iter().enumerate() {
            let source = tone[frames..]
                .iter()
                .skip(channel)
                .step_by(CHANNELS)
                .map(|&sample| (f64::from(sample) / f64::from(WAV_SCALE)).powi(2))
                .sum::<f64>();
            let filtered = pcm[frames..]
                .iter()
                .skip(channel)
                .step_by(CHANNELS)
                .map(|&sample| f64::from(sample).powi(2))
                .sum::<f64>();
            let measured = 10.0 * (filtered / source).log10();
            let expected = response_db(band, hz);
            let error = (expected - measured).abs();
            println!("{kind:?} {hz:.0} Hz: {measured:.5} dB measured, {expected:.5} dB reference");
            worst = worst.max(error);
        }
    }
    assert!(worst < 0.1, "maximum response error: {worst:.6} dB");
    println!("Maximum EQ response error: {worst:.6} dB");
}

fn response_db(band: EqBand, hz: f64) -> f64 {
    // Evaluate the analog prototypes on the prewarped imaginary axis.
    let warp = |frequency: f64| (std::f64::consts::PI * frequency / f64::from(RATE)).tan();
    let mut x = warp(hz) / warp(band.frequency_hz);
    let a = 10_f64.powf(band.gain_db / 40.0);
    let power = match band.kind {
        FilterKind::Peaking => {
            let base = (1.0 - x * x).powi(2);
            (base + (x * a / band.q).powi(2)) / (base + (x / (a * band.q)).powi(2))
        }
        FilterKind::LowPass | FilterKind::HighPass => {
            let numerator = if band.kind == FilterKind::LowPass {
                1.0
            } else {
                x.powi(4)
            };
            numerator / ((1.0 - x * x).powi(2) + (x / band.q).powi(2))
        }
        FilterKind::LowShelf | FilterKind::HighShelf => {
            if band.kind == FilterKind::HighShelf {
                x = x.recip();
            }
            let imaginary = (x * a.sqrt() / band.q).powi(2);
            a * a * ((a - x * x).powi(2) + imaginary) / ((1.0 - a * x * x).powi(2) + imaginary)
        }
    };
    10.0 * power.log10()
}

#[test]
fn autoeq_import_and_headroom_apply_before_stereo_balance() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("guard.wav");
    let frames = RATE as usize;
    let tone: Vec<_> = (0..frames)
        .flat_map(|frame| {
            let phase = std::f64::consts::TAU * 1_000.0 * frame as f64 / f64::from(RATE);
            [(phase.sin() * 0.8 * f64::from(WAV_SCALE)).round() as i32; CHANNELS]
        })
        .collect();
    write_wav(&path, RATE, &tone);
    let mut settings = DspSettings::from_autoeq("\u{feff}Preamp: 0 dB\r\n# AutoEQ\r\nFilter 1: ON PK Fc 1000 Hz Gain 12 dB Q 0.70\r\nFilter 2: OFF PK Fc 150 Hz Gain 99 dB Q 1\r\n").unwrap();
    assert_eq!(settings.eq.len(), 1);
    let parsed = DspSettings::from_autoeq(
        "Preamp: -8.3 dB\nFilter 1: ON LSC Fc 105 Hz Gain 6 dB Q 0.71\nFilter 2: ON HSC Fc 8000 Hz Gain -2 dB Q 0.72\n"
    ).unwrap();
    assert_eq!(parsed.preamp_db, -8.3);
    assert_eq!(parsed.eq[0].kind, FilterKind::LowShelf);
    assert_eq!(parsed.eq[1].kind, FilterKind::HighShelf);
    assert!(DspSettings::from_autoeq("Filter 1: ON PK Fc NaN Hz Gain 1 dB Q 1").is_err());
    let excess = (1..=11)
        .map(|i| format!("Filter {i}: ON PK Fc 500 Hz Gain 1 dB Q 1\n"))
        .collect::<String>();
    assert!(DspSettings::from_autoeq(&excess).is_err());
    let (mut player, mut output) = Player::new(spec(), frames).unwrap();
    player.enqueue(LocalFile::new(path));
    settings.balance = 0.5;
    player.set_dsp(settings).unwrap();
    wait_for_buffer(&mut player, frames);
    let mut pcm = vec![0.0; tone.len()];
    assert_eq!(output.render(&mut pcm), frames);
    let peaks = [0, 1].map(|channel| {
        pcm[frames..]
            .iter()
            .skip(channel)
            .step_by(CHANNELS)
            .map(|sample| sample.abs())
            .fold(0.0_f32, f32::max)
    });
    assert!(
        (peaks[0] - 0.4).abs() < 0.001 && (peaks[1] - 0.8).abs() < 0.001,
        "{peaks:?}"
    );
    assert!(pcm.iter().all(|sample| sample.abs() <= 1.0));
    println!("AutoEQ +12 dB guard at 1 kHz, 0.5 balance: {peaks:?}");
}

#[test]
fn transport_fades_ramp_buffered_pcm_and_hold_position_when_paused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transport.wav");
    let rate = 8000;
    let frames = 4000;
    let mut track = vec![2_097_152; frames * CHANNELS];
    track[frames..].fill(4_194_304);
    write_wav(&path, rate, &track);
    let (mut player, mut output) = Player::new(
        AudioSpec {
            rate,
            channels: CHANNELS,
        },
        1024,
    )
    .unwrap();
    let mut pcm = [0.0; 128 * CHANNELS];
    assert_eq!(output.render(&mut pcm), 0);
    player.set_transport_fades(TransportFades {
        play_ms: 8,
        pause_ms: 4,
        seek_ms: 6,
    });
    player.enqueue(LocalFile::new(path));
    let assert_ramp = |pcm: &[f32], len: usize, start: f32, end: f32| {
        for (i, frame) in pcm.as_chunks::<CHANNELS>().0.iter().enumerate() {
            let expected = start + (end - start) * ((i + 1).min(len) as f32 / len as f32);
            assert!(
                frame
                    .iter()
                    .all(|sample| (sample - expected).abs() < 0.000_001),
                "{i}: {frame:?} vs {expected}"
            );
        }
    };
    wait_for_buffer(&mut player, 1024);
    assert_eq!(output.render(&mut pcm), 128);
    assert_ramp(&pcm, 64, 0.0, 0.25);
    player.set_paused(true);
    assert_eq!(output.render(&mut pcm), 32);
    assert_ramp(&pcm, 32, 0.25, 0.0);
    let paused = player.position();
    assert_eq!(output.render(&mut pcm), 0);
    assert_eq!(player.position(), paused);
    player.set_paused(false);
    assert_eq!(output.render(&mut pcm), 128);
    assert_ramp(&pcm, 64, 0.0, 0.25);
    player.seek(Duration::from_millis(300)).unwrap();
    assert_eq!(output.render(&mut pcm), 48);
    assert_ramp(&pcm, 48, 0.25, 0.0);
    player.pump().unwrap();
    // Discard pre-seek frames and allow the worker to fill the released slots.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        player.pump().unwrap();
        if output.render(&mut pcm) == 128 {
            break;
        }
        assert!(Instant::now() < deadline);
    }
    assert_ramp(&pcm, 48, 0.0, 0.5);
    assert_eq!(player.position().unwrap().frame, 2528);
    println!(
        "Transport PCM: 64-frame play/resume, 32-frame pause, 48-frame fades on both sides of seek"
    );
}

#[test]
fn smart_crossfade_leaves_contiguous_album_pcm_exact() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.wav");
    let second = dir.path().join("second.wav");
    let frames = RATE as usize / 12;
    let pcm = super::sweep(RATE, frames * 2);
    write_wav(&first, RATE, &pcm[..frames * CHANNELS]);
    write_wav(&second, RATE, &pcm[frames * CHANNELS..]);
    let (mut player, mut output) = Player::new(spec(), frames * 2).unwrap();
    player.set_crossfade(CrossfadeSettings {
        duration_ms: 40,
        ..Default::default()
    });
    let mut first = QueueItem::new(LocalFile::new(first));
    let mut second = QueueItem::new(LocalFile::new(second));
    first.album = Some("test-album".into());
    second.album = first.album.clone();
    first.track_number = Some(3);
    second.track_number = Some(4);
    player.play_now([first, second]);
    wait_for_buffer(&mut player, frames * 2);
    let mut rendered = vec![0.0; pcm.len()];
    assert_eq!(output.render(&mut rendered), frames * 2);
    assert_eq!(
        rendered,
        pcm.into_iter()
            .map(|sample| sample as f32 / WAV_SCALE)
            .collect::<Vec<_>>()
    );
    println!(
        "Smart crossfade: tracks 3 and 4, {} frames, sample-exact",
        frames * 2
    );
}

#[test]
fn crossfade_applies_to_a_short_noncontiguous_track_queued_during_playback() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.wav");
    let second = dir.path().join("second.wav");
    write_wav(&first, RATE, &[2_097_152, 0].repeat(2_000));
    write_wav(&second, RATE, &[0, 4_194_304].repeat(200));
    let (mut player, mut output) = Player::new(spec(), 512).unwrap();
    player.set_crossfade(CrossfadeSettings {
        duration_ms: 12,
        ..Default::default()
    });
    let mut first = QueueItem::new(LocalFile::new(first));
    let mut second = QueueItem::new(LocalFile::new(second));
    first.album = Some("test-album".into());
    second.album = first.album.clone();
    first.track_number = Some(1);
    second.track_number = Some(3);
    player.add(first);
    wait_for_buffer(&mut player, 512);
    let mut buffer = [0.0; 512 * CHANNELS];
    assert_eq!(output.render(&mut buffer), 512);
    player.add(second);
    let mut pcm = buffer.to_vec();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !player.is_finished() {
        player.pump().unwrap();
        let read = output.render(&mut buffer);
        pcm.extend_from_slice(&buffer[..read * CHANNELS]);
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    let pcm = pcm.as_chunks::<CHANNELS>().0;
    assert_eq!(pcm.len(), 2_000);
    assert!(pcm[..1_800].iter().all(|frame| *frame == [0.25, 0.0]));
    for (i, &[left, right]) in pcm[1_800..].iter().enumerate() {
        let t = i as f32 / 199.0;
        assert!((left - 0.25 * (1.0 - t)).abs() < 0.000_001);
        assert!((right - 0.5 * t).abs() < 0.000_001);
    }
}

#[test]
fn network_sink_uses_the_dsp_output_and_leaves_volume_to_the_receiver() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("network.wav");
    let frames = 4096;
    write_wav(
        &path,
        RATE,
        &vec![(WAV_SCALE / 2.0) as i32; frames * CHANNELS],
    );
    let (mut player, _device_output) = Player::new(spec(), frames).unwrap();
    player
        .set_dsp(DspSettings {
            preamp_db: -6.0,
            ..Default::default()
        })
        .unwrap();
    player.set_volume(0.0);
    player.set_muted(true);
    let mut stream = player
        .stream_output(spec(), &pp_audio::Spectrum::default())
        .unwrap();
    player.enqueue(LocalFile::new(path));
    wait_for_buffer(&mut player, frames);
    let mut pcm = vec![0; frames * CHANNELS];
    assert_eq!(stream.render(&mut pcm), frames);
    let expected = (16384.0_f32 * 10_f32.powf(-6.0 / 20.0)).round() as i16;
    assert_eq!(pcm[frames * CHANNELS / 2], expected);
}
