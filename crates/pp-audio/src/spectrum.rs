use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{io, thread};

use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;

use crate::AudioSpec;
use crate::decoder::frames_to_duration;
use crate::player::MAX_CHANNELS;

pub const SPECTRUM_BANDS: RangeInclusive<usize> = 48..=64;
const MAX_BANDS: usize = *SPECTRUM_BANDS.end();
const WINDOW: usize = 2048;
const HOP: usize = WINDOW / 2;
const LOW_HZ: f32 = 30.0;
const HIGH_HZ: f32 = 16_000.0;
const DB_RANGE: f32 = 60.0;
const ATTACK_SECS: f32 = 0.015;
const RELEASE_SECS: f32 = 0.200;
const FRAME_PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);
const BLOCK_FRAMES: usize = 128;
const RING_BLOCKS: usize = 128;
const PENDING_WINDOWS: usize = 256;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpectrumFrame {
    /// Increases by one for each frame sent on this subscription, starting at zero.
    pub sequence: u64,
    /// Predicted playback time of the FFT window's center, in Unix milliseconds.
    /// Repeated windows retain their timestamp. Synthetic decay uses the delivery clock.
    pub audible_at_ms: f64,
    /// Low to high frequency, with 0 at -60 dBFS and 255 at 0 dBFS.
    pub bands: Vec<u8>,
}

/// Connects the device's SPSC tap to one optional analysis worker.
#[derive(Clone, Default)]
pub struct Spectrum(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    // Zero means there is nothing to capture. A new generation discards samples
    // from a previous subscription or playback interval.
    capture_generation: Arc<AtomicU64>,
    windows: AtomicU64,
}

#[derive(Default)]
struct State {
    subscription: Option<u32>,
    next_subscription: u32,
    playing: bool,
    generation: u64,
    input: Option<Input>,
    input_revision: u64,
}

impl Spectrum {
    /// Replaces the current subscription. Returning false from the sink closes it.
    pub fn subscribe(
        &self,
        bands: usize,
        send: impl FnMut(SpectrumFrame) -> bool + Send + 'static,
    ) -> io::Result<u32> {
        if !SPECTRUM_BANDS.contains(&bands) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected 48–64 spectrum bands",
            ));
        }

        let mut state = self.0.state.lock().unwrap();
        let id = state.next_subscription.wrapping_add(1).max(1);
        let spectrum = self.clone();
        thread::Builder::new()
            .name("patina-spectrum".into())
            .spawn(move || spectrum.run(id, bands, send))?;
        state.next_subscription = id;
        state.subscription = Some(id);
        self.update_capture(&mut state);
        Ok(id)
    }

    /// An old subscription's cleanup cannot close its replacement.
    pub fn unsubscribe(&self, id: u32) {
        let mut state = self.0.state.lock().unwrap();
        if state.subscription == Some(id) {
            state.subscription = None;
            self.update_capture(&mut state);
        }
    }

    /// Buffering can be treated as playing when the device continues to render PCM.
    pub fn set_playing(&self, playing: bool) {
        let mut state = self.0.state.lock().unwrap();
        if state.playing != playing {
            state.playing = playing;
            self.update_capture(&mut state);
        }
    }

    /// Lifetime count of executed FFTs, including any previous subscriptions.
    pub fn analyzed_windows(&self) -> u64 {
        self.0.windows.load(Ordering::Relaxed)
    }

    fn update_capture(&self, state: &mut State) {
        let generation = if state.playing && state.subscription.is_some() {
            state.generation = state.generation.wrapping_add(1).max(1);
            state.generation
        } else {
            0
        };
        self.0
            .capture_generation
            .store(generation, Ordering::Release);
        self.0.changed.notify_all();
    }

    pub(crate) fn tap(&self, spec: AudioSpec) -> (Tap, Input) {
        let (producer, consumer) = RingBuffer::new(RING_BLOCKS);
        (
            Tap {
                generation: Arc::clone(&self.0.capture_generation),
                producer,
                offset: 0,
                block: Block::default(),
                rate: spec.rate,
            },
            Input { consumer, spec },
        )
    }

    pub(crate) fn attach(&self, input: Input) {
        let mut state = self.0.state.lock().unwrap();
        state.input = Some(input);
        state.input_revision = state.input_revision.wrapping_add(1);
    }

    fn run(&self, id: u32, bands: usize, mut send: impl FnMut(SpectrumFrame) -> bool) {
        let clock = TimestampClock::new();
        let mut analysis = Analysis::new(bands);
        let mut sequence = 0;
        let mut deadline = Instant::now();
        loop {
            let mut state = self.0.state.lock().unwrap();
            if state.subscription != Some(id) {
                break;
            }
            if !state.playing && analysis.at_floor() {
                drop(self.0.changed.wait(state).unwrap());
                deadline = Instant::now();
                continue;
            }
            let now = Instant::now();
            if now < deadline {
                drop(self.0.changed.wait_timeout(state, deadline - now).unwrap());
                continue;
            }
            if state.playing {
                analysis.drain(&mut state, &self.0.windows);
            }
            // Use the predicted playback time, which can fall between two delivery ticks.
            let (audible_at, levels) = analysis.present(now);
            drop(state);
            if !send(SpectrumFrame {
                sequence,
                audible_at_ms: clock.unix_ms(audible_at),
                bands: levels[..bands].to_vec(),
            }) {
                self.unsubscribe(id);
                break;
            }
            sequence += 1;
            deadline += FRAME_PERIOD;
            let now = Instant::now();
            if deadline <= now {
                deadline = now + FRAME_PERIOD;
            }
        }
    }
}

struct TimestampClock {
    origin: Instant,
    unix_ms: f64,
}

impl TimestampClock {
    fn new() -> Self {
        Self {
            origin: Instant::now(),
            unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64()
                * 1000.0,
        }
    }

    fn unix_ms(&self, time: Instant) -> f64 {
        self.unix_ms + time.saturating_duration_since(self.origin).as_secs_f64() * 1000.0
            - self.origin.saturating_duration_since(time).as_secs_f64() * 1000.0
    }
}

#[derive(Clone, Copy)]
struct Block {
    pcm: [[f32; MAX_CHANNELS]; BLOCK_FRAMES],
    len: usize,
    generation: u64,
    epoch: u64,
    offset: u64,
    playback: Instant,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            pcm: [[0.0; MAX_CHANNELS]; BLOCK_FRAMES],
            len: 0,
            generation: 0,
            epoch: 0,
            offset: 0,
            playback: Instant::now(),
        }
    }
}

pub(crate) struct Input {
    consumer: Consumer<Block>,
    spec: AudioSpec,
}

pub(crate) struct Tap {
    generation: Arc<AtomicU64>,
    producer: Producer<Block>,
    offset: u64,
    block: Block,
    rate: u32,
}

impl Tap {
    pub(crate) fn begin(&mut self, latency: Duration) -> Option<Capture<'_>> {
        let generation = self.generation.load(Ordering::Acquire);
        (generation != 0).then(|| Capture {
            tap: self,
            generation,
            start: Instant::now() + latency,
            frames: 0,
        })
    }
}

/// Borrows a reusable block for the length of a callback. Ring pressure drops
/// blocks immediately. The sequence of sample offsets lets the reader detect gaps.
pub(crate) struct Capture<'a> {
    tap: &'a mut Tap,
    generation: u64,
    start: Instant,
    frames: u64,
}

impl Capture<'_> {
    pub(crate) fn push(&mut self, pcm: &[f32], transport: f32, epoch: u64) {
        let block = &mut self.tap.block;
        if block.len == 0 {
            block.generation = self.generation;
            block.epoch = epoch;
            block.offset = self.tap.offset;
            block.playback = self.start + frames_to_duration(self.frames, self.tap.rate);
        }
        let row = &mut block.pcm[block.len];
        if pcm.is_empty() {
            row.fill(0.0);
        } else {
            for (sample, value) in row.iter_mut().zip(pcm) {
                *sample = value * transport;
            }
        }
        block.len += 1;
        self.frames += 1;
        self.tap.offset = self.tap.offset.wrapping_add(1);
        if block.len == BLOCK_FRAMES {
            self.flush();
        }
    }

    fn flush(&mut self) {
        // The spare block is preallocated. Ring entries and their replacements
        // contain only inline PCM and metadata.
        if self.tap.block.len != 0 {
            let _ = self
                .tap
                .producer
                .push_entire_slice(std::slice::from_ref(&self.tap.block));
            self.tap.block.len = 0;
        }
    }
}

impl Drop for Capture<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

struct Analysis {
    bands: usize,
    analyzer: Option<Analyzer>,
    input_revision: u64,
    generation: u64,
    pending: VecDeque<Window>,
    shown: [f32; MAX_BANDS],
    shown_at: Option<Instant>,
}

struct Window {
    center: Instant,
    levels: [f32; MAX_BANDS],
}

impl Analysis {
    fn new(bands: usize) -> Self {
        Self {
            bands,
            analyzer: None,
            input_revision: 0,
            generation: 0,
            pending: VecDeque::new(),
            shown: [0.0; MAX_BANDS],
            shown_at: None,
        }
    }

    fn drain(&mut self, state: &mut State, windows: &AtomicU64) {
        let Some(input) = &mut state.input else {
            return;
        };
        if self.input_revision != state.input_revision || self.generation != state.generation {
            self.pending.clear();
            self.analyzer = None;
            self.input_revision = state.input_revision;
            self.generation = state.generation;
        }
        for _ in 0..RING_BLOCKS {
            let Ok(block) = input.consumer.pop() else {
                break;
            };
            if block.generation != self.generation {
                continue;
            }
            let analyzer = self
                .analyzer
                .get_or_insert_with(|| Analyzer::new(input.spec.rate, self.bands));
            analyzer.push(&block, input.spec.channels, &mut |window| {
                windows.fetch_add(1, Ordering::Relaxed);
                if self.pending.len() == PENDING_WINDOWS {
                    self.pending.pop_front();
                }
                self.pending.push_back(window);
            });
        }
    }

    fn at_floor(&self) -> bool {
        self.pending.is_empty() && self.shown.iter().all(|level| quantize(*level) == 0)
    }

    fn present(&mut self, now: Instant) -> (Instant, [u8; MAX_BANDS]) {
        let mut advanced = false;
        while self
            .pending
            .front()
            .is_some_and(|window| window.center <= now)
        {
            let window = self.pending.pop_front().unwrap();
            self.shown = window.levels;
            self.shown_at = Some(window.center);
            advanced = true;
        }

        let audible_at = self.shown_at.unwrap_or(now);
        // Hold overlapping windows between analysis updates. If rendered audio
        // stops or the device stalls, fall back to time-based release.
        let hold = self.analyzer.as_ref().map_or(Duration::ZERO, |analyzer| {
            frames_to_duration(HOP as u64, analyzer.rate)
        }) + FRAME_PERIOD;
        let timestamp = if !advanced && now.saturating_duration_since(audible_at) > hold {
            let release = (-FRAME_PERIOD.as_secs_f32() / RELEASE_SECS).exp();
            self.shown.iter_mut().for_each(|level| *level *= release);
            now
        } else {
            audible_at
        };
        (timestamp, self.shown.map(quantize))
    }
}

fn quantize(level: f32) -> u8 {
    (level * 255.0).round() as u8
}

struct Analyzer {
    rate: u32,
    bands: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    buffer: Vec<f32>,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
    hann: [f32; WINDOW],
    samples: [f32; WINDOW],
    filled: usize,
    next_offset: u64,
    epoch: u64,
    smoothed: [f32; MAX_BANDS],
    attack: f32,
    release: f32,
}

impl Analyzer {
    fn new(rate: u32, bands: usize) -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(WINDOW);
        let hop_secs = HOP as f32 / rate as f32;
        Self {
            rate,
            bands,
            buffer: fft.make_input_vec(),
            bins: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            hann: std::array::from_fn(|i| 0.5 - 0.5 * (TAU * i as f32 / WINDOW as f32).cos()),
            samples: [0.0; WINDOW],
            filled: 0,
            next_offset: 0,
            epoch: 0,
            smoothed: [0.0; MAX_BANDS],
            attack: 1.0 - (-hop_secs / ATTACK_SECS).exp(),
            release: 1.0 - (-hop_secs / RELEASE_SECS).exp(),
        }
    }

    fn push(&mut self, block: &Block, channels: usize, mut emit: impl FnMut(Window)) {
        if block.epoch != self.epoch || block.offset != self.next_offset {
            self.epoch = block.epoch;
            self.filled = 0;
            self.smoothed.fill(0.0);
        }
        self.next_offset = block.offset.wrapping_add(block.len as u64);
        for (index, row) in block.pcm[..block.len].iter().enumerate() {
            self.samples[self.filled] = row[..channels].iter().sum::<f32>() / channels as f32;
            self.filled += 1;
            if self.filled == WINDOW {
                let last = block.playback + frames_to_duration(index as u64, self.rate);
                let center = last - frames_to_duration((HOP - 1) as u64, self.rate);
                let levels = self.transform();
                emit(Window { center, levels });
                self.samples.copy_within(HOP.., 0);
                self.filled = HOP;
            }
        }
    }

    fn transform(&mut self) -> [f32; MAX_BANDS] {
        for ((input, sample), weight) in self.buffer.iter_mut().zip(self.samples).zip(self.hann) {
            *input = sample * weight;
        }
        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.bins, &mut self.scratch)
            .expect("FFT arrays match the plan");
        let per_bin = self.rate as f32 / WINDOW as f32;
        let log_span = (HIGH_HZ / LOW_HZ).ln();
        let last = ((HIGH_HZ / per_bin).ceil() as usize).min(self.bins.len() - 2);
        let mut peaks = [0.0_f32; MAX_BANDS];

        for (i, bins) in self.bins[..=last + 1].windows(3).enumerate() {
            let bin = (i + 1) as f32;
            let [left, mid, right] = [bins[0].norm_sqr(), bins[1].norm_sqr(), bins[2].norm_sqr()];
            if mid <= left || mid < right {
                continue;
            }
            // Count a Hann lobe once and interpolate its peak in log power.
            // Otherwise its neighboring bins can light unrelated bass bands.
            let [left, mid, right] = [left, mid, right].map(|p| p.max(f32::MIN_POSITIVE).ln());
            let offset = 0.5 * (left - right) / (left - 2.0 * mid + right);
            let bin = bin + offset;
            let power = (mid - 0.25 * (left - right) * offset).exp();
            let hz = bin * per_bin;
            // Keep half a bin of tolerance at the edges for peak interpolation.
            if hz >= LOW_HZ - per_bin / 2.0 && hz <= HIGH_HZ + per_bin / 2.0 {
                let band = (((hz / LOW_HZ).ln() / log_span) * self.bands as f32) as usize;
                let band = band.min(self.bands - 1);
                peaks[band] = peaks[band].max(power);
            }
        }

        // One-sided amplitude calibration, including the Hann coherent gain of 0.5.
        let db_offset = 20.0 * (4.0 / WINDOW as f32).log10();
        for (level, power) in self.smoothed.iter_mut().zip(peaks) {
            let db = 10.0 * power.log10() + db_offset;
            let target = (1.0 + db / DB_RANGE).clamp(0.0, 1.0);
            let alpha = if target > *level {
                self.attack
            } else {
                self.release
            };
            *level += alpha * (target - *level);
        }
        self.smoothed
    }
}

#[cfg(test)]
mod tests;
