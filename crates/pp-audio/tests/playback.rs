#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use pp_audio::{
    AudioSpec, Decoder, LocalFile, Player, Position, Source, SourceReader, SymphoniaDecoder,
};
use tempfile::TempDir;

#[path = "playback/engine.rs"]
mod engine;
#[cfg(target_os = "linux")]
#[path = "playback/pipewire.rs"]
mod pipewire;
#[path = "playback/range.rs"]
mod range;
#[path = "playback/sound.rs"]
mod sound;

const RATE: u32 = 44_100;
const CHANNELS: usize = 2;
const TRACK_FRAMES: [usize; 3] = [15_563, 17_417, 16_345];
const WAV_SCALE: f32 = 8_388_608.0;

struct Album {
    dir: TempDir,
    reference: Vec<f32>,
}

impl Album {
    fn path(&self, name: impl AsRef<Path>) -> PathBuf {
        self.dir.path().join(name)
    }

    fn paths(&self, extension: &str) -> Vec<PathBuf> {
        let args: &[&str] = match extension {
            "flac" => &["-c:a", "flac"],
            "mp3" => &["-c:a", "libmp3lame", "-b:a", "320k"],
            _ => panic!("unknown generated track type {extension}"),
        };
        (0..TRACK_FRAMES.len())
            .map(|i| {
                let output = self.path(format!("{i}.{extension}"));
                if !output.exists() {
                    ffmpeg(&self.path(format!("{i}.wav")), &output, args);
                }
                output
            })
            .collect()
    }
}

fn album() -> Album {
    let dir = tempfile::tempdir().unwrap();
    let frames: usize = TRACK_FRAMES.iter().sum();
    let samples = sweep(RATE, frames);
    write_wav(&dir.path().join("whole.wav"), RATE, &samples);

    let mut start = 0;
    for (i, count) in TRACK_FRAMES.into_iter().enumerate() {
        let wav = dir.path().join(format!("{i}.wav"));
        write_wav(
            &wav,
            RATE,
            &samples[start * CHANNELS..(start + count) * CHANNELS],
        );
        start += count;
    }
    let reference = samples
        .iter()
        .map(|&sample| sample as f32 / WAV_SCALE)
        .collect();
    Album { dir, reference }
}

fn sweep(rate: u32, frames: usize) -> Vec<i32> {
    let secs = frames as f64 / f64::from(rate);
    (0..frames)
        .flat_map(|frame| {
            let t = frame as f64 / f64::from(rate);
            let phase = std::f64::consts::TAU * (190.0 * t + 1100.0 * t * t / secs);
            [
                (phase.sin() * 0.45 * f64::from(WAV_SCALE)).round() as i32,
                ((phase * 0.7 + 0.8).sin() * 0.31 * f64::from(WAV_SCALE)).round() as i32,
            ]
        })
        .collect()
}

fn write_wav(path: &Path, rate: u32, samples: &[i32]) {
    let channels = CHANNELS as u16;
    let block_align = channels * 3;
    let data_size = u32::try_from(samples.len() * 3).unwrap();
    let mut bytes = Vec::with_capacity(44 + data_size as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&24_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    for &sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes()[..3]);
    }
    fs::write(path, bytes).unwrap();
}

fn ffmpeg(input: &Path, output: &Path, args: &[&str]) {
    let result = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(input)
        .args(["-threads", "1"])
        .args(args)
        .arg(output)
        .output()
        .expect(
            "install FFmpeg with libmp3lame, libvorbis and libopus to generate the audio tests",
        );
    assert!(
        result.status.success(),
        "ffmpeg failed for {}: {}",
        output.display(),
        String::from_utf8_lossy(&result.stderr)
    );
}

fn wait_for_buffer(player: &mut Player, frames: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        player.pump().unwrap();
        if player.buffered_frames() >= frames || player.input_finished() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "decoder stopped filling the ring"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn capture(paths: &[PathBuf], rate: u32) -> (Vec<f32>, Position) {
    let spec = AudioSpec {
        rate,
        channels: CHANNELS,
    };
    let (mut player, mut output) = Player::new(spec, 8192).unwrap();
    for path in paths {
        player.enqueue(LocalFile::new(path));
    }
    let mut pcm = Vec::new();
    let mut callback = [f32::NAN; 733 * CHANNELS];
    wait_for_buffer(&mut player, 8192);
    assert_eq!(
        player.position(),
        None,
        "prefetch and decode do not advance position"
    );
    while !player.is_finished() {
        wait_for_buffer(&mut player, 4096);
        let buffered = player.buffered_frames();
        let frames = output.render(&mut callback);
        assert_eq!(frames, buffered.min(733));
        assert!(frames == 733 || player.input_finished(), "capture underrun");
        pcm.extend_from_slice(&callback[..frames * CHANNELS]);
        assert!(callback[frames * CHANNELS..].iter().all(|&s| s == 0.0));
    }
    (pcm, player.position().unwrap())
}

fn max_error(actual: &[f32], reference: &[f32]) -> f32 {
    assert_eq!(actual.len(), reference.len());
    actual
        .iter()
        .zip(reference)
        .map(|(a, b)| {
            assert!(a.is_finite());
            (a - b).abs()
        })
        .fold(0.0, f32::max)
}

fn boundary_errors(actual: &[f32], reference: &[f32]) -> (f32, f32) {
    let mut first = 0;
    let mut window_error: f32 = 0.0;
    let mut step_error: f32 = 0.0;
    for frames in &TRACK_FRAMES[..2] {
        first += frames * CHANNELS;
        let window = first - 128 * CHANNELS..first + 128 * CHANNELS;
        window_error = window_error.max(max_error(&actual[window.clone()], &reference[window]));
        for channel in 0..CHANNELS {
            let right = first + channel;
            let left = right - CHANNELS;
            step_error = step_error
                .max(((actual[right] - actual[left]) - (reference[right] - reference[left])).abs());
        }
    }
    (window_error, step_error)
}

#[test]
fn flac_album_is_sample_exact_at_24_bits() {
    let album = album();
    let (captured, position) = capture(&album.paths("flac"), RATE);
    let error = max_error(&captured, &album.reference);
    let (window, step) = boundary_errors(&captured, &album.reference);
    println!(
        "FLAC: {} frames, max error {error:.8}, boundary window {window:.8}, step error {step:.8}",
        captured.len() / CHANNELS
    );
    assert_eq!(error, 0.0);
    assert_eq!(
        position,
        Position {
            track: 2,
            frame: TRACK_FRAMES[2] as u64,
            rate: RATE
        }
    );
}

#[test]
fn mp3_album_has_exact_frame_count_and_no_boundary_click() {
    let album = album();
    let (captured, position) = capture(&album.paths("mp3"), RATE);
    let error = max_error(&captured, &album.reference);
    let (window, step) = boundary_errors(&captured, &album.reference);
    println!(
        "MP3: {} frames, max error {error:.8}, boundary window {window:.8}, step error {step:.8}",
        captured.len() / CHANNELS
    );
    assert!(error < 0.15);
    assert!(window < 0.07);
    assert!(step < 0.035);
    assert_eq!(position.frame, TRACK_FRAMES[2] as u64);
}

#[test]
fn resampled_join_matches_resampling_the_unbroken_signal() {
    let album = album();
    let whole_path = album.path("whole.flac");
    ffmpeg(&album.path("whole.wav"), &whole_path, &["-c:a", "flac"]);
    for rate in [32_000, 48_000] {
        let (split, position) = capture(&album.paths("flac"), rate);
        let whole = capture(std::slice::from_ref(&whole_path), rate).0;
        let frames = album.reference.len() / CHANNELS;
        let expected = (frames * rate as usize + RATE as usize / 2) / RATE as usize;
        assert_eq!(whole.len() / CHANNELS, expected);
        assert_eq!(position.track, 2);
        let error = max_error(&split, &whole);
        println!(
            "Resampled FLAC at {rate} Hz: {expected} frames, max error vs continuous resample {error:.8}"
        );
        assert_eq!(error, 0.0);
    }
}

#[test]
fn seeking_discards_prefilled_audio_and_lands_on_the_requested_sample() {
    let album = album();
    let spec = AudioSpec {
        rate: RATE,
        channels: CHANNELS,
    };
    let target = Duration::from_millis(211);
    let frame = (target.as_millis() * u128::from(RATE) / 1000) as usize;
    for extension in ["flac", "mp3"] {
        let paths = album.paths(extension);
        let reference = decode_file(&paths[0]);
        let (mut player, mut output) = Player::new(spec, 24_576).unwrap();
        for path in paths {
            player.enqueue(LocalFile::new(path));
        }
        wait_for_buffer(&mut player, 24_576);
        let mut block = [0.0; 256 * CHANNELS];
        assert_eq!(output.render(&mut block), 256);
        assert_eq!(player.position().unwrap().track, 0);
        assert!(player.seek(Duration::from_secs(20)).is_err());
        assert_eq!(player.position().unwrap().frame, 256);
        player.seek(target).unwrap();
        assert_eq!(player.position(), None);
        player.pump().unwrap();
        assert_eq!(output.render(&mut block), 256);
        let expected = &reference[frame * CHANNELS..frame * CHANNELS + block.len()];
        let error = max_error(&block, expected);
        let tolerance = if extension == "flac" { 0.0 } else { 0.000_01 };
        assert!(error <= tolerance, "{extension} seek PCM error {error}");
        let position = player.position().unwrap();
        assert_eq!(
            position,
            Position {
                track: 0,
                frame: frame as u64 + 256,
                rate: RATE
            }
        );
        println!(
            "{extension} seek: requested {} ms, landed at frame {frame}, timing error {:.4} ms, PCM error {error:.8}",
            target.as_millis(),
            target.as_secs_f64() * 1_000.0 - frame as f64 * 1_000.0 / f64::from(RATE)
        );
    }
}

fn decode_file(path: &Path) -> Vec<f32> {
    let mut decoder = SymphoniaDecoder::open(&LocalFile::new(path)).unwrap();
    let mut pcm = Vec::new();
    let mut block = Vec::new();
    while decoder.decode(&mut block).unwrap() {
        pcm.extend_from_slice(&block);
    }
    pcm
}

#[test]
fn wav_alac_vorbis_and_opus_decode() {
    let album = album();
    let wav = album.path("whole.wav");
    assert_eq!(max_error(&decode_file(&wav), &album.reference), 0.0);

    let alac = album.path("whole-alac.m4a");
    ffmpeg(&wav, &alac, &["-c:a", "alac"]);
    assert_eq!(max_error(&decode_file(&alac), &album.reference), 0.0);

    let vorbis = album.path("whole.ogg");
    ffmpeg(&wav, &vorbis, &["-c:a", "libvorbis", "-q:a", "8"]);
    assert!(max_error(&decode_file(&vorbis), &album.reference) < 0.15);

    let opus_wav = album.path("opus.wav");
    let opus = album.path("whole.opus");
    let opus_pcm = sweep(48_000, 51_923);
    write_wav(&opus_wav, 48_000, &opus_pcm);
    ffmpeg(&opus_wav, &opus, &["-c:a", "libopus", "-b:a", "192k"]);
    let reference: Vec<_> = opus_pcm
        .iter()
        .map(|&sample| sample as f32 / WAV_SCALE)
        .collect();
    assert!(max_error(&decode_file(&opus), &reference) < 0.15);
    println!(
        "WAV and ALAC: sample-exact at 24 bits. Vorbis and Opus: exact frame count with lossy PCM."
    );
}

#[test]
fn apple_mp4_itunsmpb_removes_priming_and_remainder() {
    let album = album();
    let path = album.path("primed.m4a");
    ffmpeg(
        &album.path("whole.wav"),
        &path,
        &["-c:a", "aac", "-b:a", "256k", "-use_editlist", "0"],
    );
    let raw_pcm = decode_file(&path);
    let delay = 1024;
    let frames = album.reference.len() / CHANNELS;
    let padding = raw_pcm.len() / CHANNELS - frames - delay;
    let value = format!(" 00000000 {delay:08X} {padding:08X} {frames:016X} 00000000");
    write_itunes_mp4_tag(&path, &value);
    let pcm = decode_file(&path);
    assert_eq!(pcm, raw_pcm[delay * CHANNELS..(delay + frames) * CHANNELS]);
    println!(
        "iTunSMPB AAC: removed {delay} priming and {padding} padding frames, retained {frames}"
    );
}

fn write_itunes_mp4_tag(path: &Path, value: &str) {
    fn atom(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = ((data.len() + 8) as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(data);
        bytes
    }

    let mut tag = atom(b"mean", b"\0\0\0\0com.apple.iTunes");
    tag.extend(atom(b"name", b"\0\0\0\0iTunSMPB"));
    let mut data = b"\0\0\0\x01\0\0\0\0".to_vec();
    data.extend_from_slice(value.as_bytes());
    tag.extend(atom(b"data", &data));
    let tag = atom(b"----", &tag);

    // FFmpeg writes moov after mdat. Insertion only shifts metadata, leaving
    // the absolute chunk offsets pointing at the original AAC packets.
    let mut mp4 = fs::read(path).unwrap();
    let mut insert = 0;
    let mut start = 0;
    for name in [b"moov", b"udta", b"meta", b"ilst"] {
        loop {
            let size = u32::from_be_bytes(mp4[start..start + 4].try_into().unwrap()) as usize;
            assert!(size > 0);
            if &mp4[start + 4..start + 8] == name {
                insert = start + size;
                mp4[start..start + 4].copy_from_slice(&((size + tag.len()) as u32).to_be_bytes());
                start += if name == b"meta" { 12 } else { 8 };
                break;
            }
            start += size;
        }
    }
    mp4.splice(insert..insert, tag);
    fs::write(path, mp4).unwrap();
}

#[test]
fn apple_mp3_itunsmpb_works_without_lame_trim() {
    let album = album();
    let reference_path = &album.paths("mp3")[0];
    let pcm = decode_file(reference_path);
    let value = format!(
        " 00000000 00000451 {:08X} {:016X} 00000000",
        TRACK_FRAMES[0].checked_next_multiple_of(1152).unwrap() + 1152 - TRACK_FRAMES[0] - 1105,
        TRACK_FRAMES[0]
    );
    let tagged = album.path("itunes.mp3");
    ffmpeg(
        &album.path("0.wav"),
        &tagged,
        &[
            "-c:a",
            "libmp3lame",
            "-b:a",
            "320k",
            "-metadata",
            &format!("iTunSMPB={value}"),
        ],
    );
    let mut bytes = fs::read(&tagged).unwrap();
    let info = bytes.windows(4).position(|word| word == b"Info").unwrap();
    let encoder = bytes[info..]
        .windows(4)
        .position(|word| word == b"Lavc" || word == b"LAME")
        .unwrap()
        + info;
    bytes[encoder..encoder + 9].fill(0);
    fs::write(&tagged, bytes).unwrap();
    assert_eq!(max_error(&decode_file(&tagged), &pcm), 0.0);
    println!("iTunSMPB MP3: exact match to LAME-trimmed decode with the LAME marker removed");
}

struct GatedSource {
    file: LocalFile,
    opened: mpsc::Sender<()>,
    resume: Mutex<mpsc::Receiver<()>>,
}

impl Source for GatedSource {
    fn open(&self) -> io::Result<Box<dyn SourceReader>> {
        self.opened.send(()).unwrap();
        self.resume
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(3))
            .map_err(io::Error::other)?;
        self.file.open()
    }
}

#[test]
fn prefetch_opens_next_source_without_blocking_current_output() {
    let album = album();
    let (opened, notify) = mpsc::channel();
    let (resume, gate) = mpsc::channel();
    let (mut player, mut output) = Player::new(
        AudioSpec {
            rate: RATE,
            channels: CHANNELS,
        },
        8192,
    )
    .unwrap();
    player.enqueue(LocalFile::new(album.path("0.wav")));
    player.enqueue(GatedSource {
        file: LocalFile::new(album.path("1.wav")),
        opened,
        resume: Mutex::new(gate),
    });
    wait_for_buffer(&mut player, 8192);
    notify.recv_timeout(Duration::from_secs(2)).unwrap();
    let mut pcm = [f32::NAN; 256 * CHANNELS];
    assert_eq!(output.render(&mut pcm), 256);
    assert_eq!(max_error(&pcm, &album.reference[..pcm.len()]), 0.0);
    assert_eq!(player.position().unwrap().track, 0);
    resume.send(()).unwrap();

    let mut captured = pcm.to_vec();
    while !player.is_finished() {
        wait_for_buffer(&mut player, 4096);
        let frames = output.render(&mut pcm);
        captured.extend_from_slice(&pcm[..frames * CHANNELS]);
    }
    let count: usize = TRACK_FRAMES[..2].iter().sum();
    assert_eq!(
        max_error(&captured, &album.reference[..count * CHANNELS]),
        0.0
    );
    println!(
        "Prefetch: first track rendered while the next source was blocked in open, then joined sample-exactly"
    );
}

#[test]
fn source_rate_change_delivers_the_previous_resampler_tail() {
    let album = album();
    let first = album.path("0.wav");
    let second = album.path("different-rate.wav");
    let device_rate = 48_000;
    write_wav(&second, device_rate, &sweep(device_rate, 1_337));
    let expected: Vec<_> = capture(std::slice::from_ref(&first), device_rate)
        .0
        .into_iter()
        .chain(decode_file(&second))
        .collect();
    let (actual, position) = capture(&[first, second], device_rate);
    assert_eq!(max_error(&actual, &expected), 0.0);
    assert_eq!(position.frame, 1_337);
}
