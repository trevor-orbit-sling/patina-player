use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

use serde::{Deserialize, Serialize};

use crate::player::Frame;

const MAX_FADE_MS: u32 = 10_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TransportFades {
    pub play_ms: u32,
    pub pause_ms: u32,
    /// Applied to both sides of a seek.
    pub seek_ms: u32,
}

impl TransportFades {
    fn encode(self) -> u64 {
        u64::from(self.play_ms.min(MAX_FADE_MS))
            | (u64::from(self.pause_ms.min(MAX_FADE_MS)) << 16)
            | (u64::from(self.seek_ms.min(MAX_FADE_MS)) << 32)
    }

    fn decode(word: u64) -> Self {
        Self {
            play_ms: (word & 0xffff) as u32,
            pause_ms: ((word >> 16) & 0xffff) as u32,
            seek_ms: (word >> 32) as u32,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum CrossfadeCurve {
    #[default]
    Linear,
    EqualPower,
    SCurve,
}

impl CrossfadeCurve {
    fn weights(self, frame: usize, total: usize) -> (f32, f32) {
        let t = frame as f32 / total.saturating_sub(1).max(1) as f32;
        match self {
            Self::Linear => (1.0 - t, t),
            Self::EqualPower if t == 1.0 => (0.0, 1.0),
            Self::EqualPower => {
                let (incoming, outgoing) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
                (outgoing, incoming)
            }
            Self::SCurve => {
                let incoming = t * t * (3.0 - 2.0 * t);
                (1.0 - incoming, incoming)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrossfadeSettings {
    /// Zero keeps gapless playback. Durations above 10 seconds are capped.
    pub duration_ms: u32,
    pub curve: CrossfadeCurve,
    pub smart: bool,
}

impl Default for CrossfadeSettings {
    fn default() -> Self {
        Self {
            duration_ms: 0,
            curve: CrossfadeCurve::Linear,
            smart: true,
        }
    }
}

impl CrossfadeSettings {
    pub(crate) fn frames(self, rate: u32) -> usize {
        frames(self.duration_ms, rate) as usize
    }
}

fn frames(ms: u32, rate: u32) -> u64 {
    (u64::from(ms.min(MAX_FADE_MS)) * u64::from(rate)).div_ceil(1000)
}

#[derive(Default)]
pub(crate) struct Transport {
    settings: AtomicU64,
    pub(crate) seeking: AtomicBool,
    pub(crate) silent: AtomicBool,
    seek_generation: AtomicU64,
    play_generation: AtomicU64,
}

impl Transport {
    pub(crate) fn configure(&self, settings: TransportFades) {
        self.settings.store(settings.encode(), SeqCst);
    }

    pub(crate) fn settings(&self) -> TransportFades {
        TransportFades::decode(self.settings.load(SeqCst))
    }

    pub(crate) fn begin_play(&self) {
        self.play_generation.fetch_add(1, SeqCst);
    }

    pub(crate) fn begin_seek(&self) {
        self.seeking.store(true, SeqCst);
    }

    pub(crate) fn complete_seek(&self) {
        self.seek_generation.fetch_add(1, SeqCst);
        self.seeking.store(false, SeqCst);
    }
}

#[derive(Default)]
pub(crate) struct Envelope {
    level: f32,
    seek_generation: u64,
    play_generation: u64,
    remaining: u64,
    ramp: (bool, u32),
}

impl Envelope {
    pub(crate) fn update(&mut self, transport: &Transport, paused: bool, rate: u32) {
        let seeking = transport.seeking.load(SeqCst);
        let generation = transport.seek_generation.load(SeqCst);
        let play = transport.play_generation.load(SeqCst);
        let fresh = play != self.play_generation && !seeking && !paused;
        let settings = transport.settings();
        let ramp = if seeking {
            (false, settings.seek_ms)
        } else if paused {
            (false, settings.pause_ms)
        } else if generation != self.seek_generation {
            (true, settings.seek_ms)
        } else if fresh || !self.ramp.0 {
            (true, settings.play_ms)
        } else {
            self.ramp
        };
        let target = f32::from(ramp.0);
        if fresh {
            self.level = 0.0;
            self.play_generation = play;
        }
        if fresh || ramp != self.ramp || generation != self.seek_generation {
            self.remaining = frames(ramp.1, rate);
        }
        self.ramp = ramp;
        self.seek_generation = generation;
        if self.remaining == 0 {
            self.level = target;
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        !self.ramp.0 && self.level == 0.0
    }

    pub(crate) fn silence(&mut self) {
        if !self.ramp.0 {
            self.next();
        }
    }

    pub(crate) fn next(&mut self) -> f32 {
        if self.remaining != 0 {
            self.level += (f32::from(self.ramp.0) - self.level) / self.remaining as f32;
            self.remaining -= 1;
        }
        self.level
    }
}

/// Holds a bounded tail on the producer, then merges it with the next
/// track's independently converted head. The realtime ring still holds plain PCM.
#[derive(Default)]
pub(crate) struct Overlap {
    pub(crate) ready: VecDeque<Frame>,
    tail: VecDeque<Frame>,
    outgoing: VecDeque<Frame>,
    incoming: VecDeque<Frame>,
    streaming: Option<(usize, Option<Frame>)>,
}

impl Overlap {
    pub(crate) fn is_empty(&self) -> bool {
        self.ready.is_empty() && self.tail.is_empty() && self.outgoing.is_empty()
    }

    pub(crate) fn is_mixing(&self) -> bool {
        !self.outgoing.is_empty()
    }

    pub(crate) fn begin_track(&mut self, frames: Option<u64>) {
        // A known, sufficiently long head can mix as packets arrive. For
        // short or unknown heads, collect enough to determine the overlap.
        let len = self.outgoing.len();
        if len >= 2 && frames.is_some_and(|frames| frames > len as u64) {
            self.streaming = Some((len, None));
        }
    }

    pub(crate) fn route(
        &mut self,
        frame: Frame,
        holding: bool,
        limit: usize,
        curve: CrossfadeCurve,
    ) -> Option<Frame> {
        if let Some((total, last)) = &mut self.streaming {
            let index = *total - self.outgoing.len();
            let old = self
                .outgoing
                .pop_front()
                .expect("streaming overlap has a tail");
            let mixed = blend(old, frame, curve.weights(index, *total));
            *last = Some(mixed);
            if self.outgoing.is_empty() {
                self.streaming = None;
            }
            Some(mixed)
        } else if self.is_mixing() {
            self.incoming.push_back(frame);
            if self.incoming.len() == self.outgoing.len() {
                self.mix(curve);
            }
            None
        } else if holding {
            self.tail.push_back(frame);
            if self.tail.len() > limit {
                self.tail.pop_front()
            } else {
                None
            }
        } else {
            Some(frame)
        }
    }

    pub(crate) fn end_track(&mut self, curve: CrossfadeCurve) {
        self.mix(curve);
        std::mem::swap(&mut self.tail, &mut self.outgoing);
    }

    fn mix(&mut self, curve: CrossfadeCurve) {
        if let Some((total, Some(mut silence))) = self.streaming.take() {
            // A shorter-than-advertised head can end mid-overlap. Fade the
            // residual outgoing audio while keeping the incoming position.
            silence.pcm.fill(0.0);
            let start = total - self.outgoing.len();
            self.ready.extend(
                self.outgoing
                    .drain(..)
                    .enumerate()
                    .map(|(i, old)| blend(old, silence, curve.weights(start + i, total))),
            );
            return;
        }
        let count = self.incoming.len();
        if count < 2 {
            self.ready.append(&mut self.outgoing);
            self.ready.append(&mut self.incoming);
            return;
        }
        let lead = self.outgoing.len() - count;
        self.ready.extend(self.outgoing.drain(..lead));
        self.ready.extend(
            self.outgoing
                .drain(..)
                .zip(self.incoming.drain(..))
                .enumerate()
                .map(|(i, (old, new))| blend(old, new, curve.weights(i, count))),
        );
    }

    pub(crate) fn finish(&mut self, curve: CrossfadeCurve) {
        self.mix(curve);
        self.ready.append(&mut self.tail);
    }
}

fn blend(old: Frame, mut new: Frame, (outgoing, incoming): (f32, f32)) -> Frame {
    for (new, old) in new.pcm.iter_mut().zip(old.pcm) {
        *new = old * outgoing + *new * incoming;
    }
    new
}
