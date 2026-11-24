use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::decoder::frames_to_duration;
use crate::queue::Queue;
use crate::resample::{Converter, scale_frames};
use crate::track::OpenTrack;
use crate::{
    AudioSpec, Error, PlayerEvent, PlayerState, QueueItem, QueueSnapshot, Repeat,
    ReplayGainSettings, Result, ScrobbleSettings, Shuffle, Source, TrackId,
};

const MAX_CHANNELS: usize = 8;
const POSITION_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    /// Stable index returned by Player::enqueue.
    pub track: usize,
    /// Number of output frames consumed for this track, including the seek offset.
    pub frame: u64,
    pub rate: u32,
}

impl Position {
    pub fn time(&self) -> Duration {
        frames_to_duration(self.frame, self.rate)
    }
}

#[derive(Clone, Copy)]
struct Frame {
    pcm: [f32; MAX_CHANNELS],
    epoch: u64,
    track: TrackId,
    playback: u64,
    end_frame: u64,
}

#[derive(Default)]
struct Clock {
    epoch: AtomicU64,
    sequence: AtomicU64,
    rendered_epoch: AtomicU64,
    track: AtomicU64,
    frame: AtomicU64,
    underrun: AtomicBool,
}

impl Clock {
    fn position(&self, rate: u32) -> Option<Position> {
        // A single callback writer publishes one snapshot per render. Only
        // the control thread retries when it races the writer.
        loop {
            let seq = self.sequence.load(SeqCst);
            let epoch = self.rendered_epoch.load(SeqCst);
            let track = self.track.load(SeqCst) as usize;
            let frame = self.frame.load(SeqCst);
            if seq & 1 == 0 && seq == self.sequence.load(SeqCst) {
                return (epoch != 0 && epoch == self.epoch.load(SeqCst)).then_some(Position {
                    track,
                    frame,
                    rate,
                });
            }
        }
    }

    fn publish(&self, frame: Frame) {
        self.sequence.fetch_add(1, SeqCst);
        self.track.store(frame.track as u64, SeqCst);
        self.frame.store(frame.end_frame, SeqCst);
        self.rendered_epoch.store(frame.epoch, SeqCst);
        self.sequence.fetch_add(1, SeqCst);
    }
}

struct Controls {
    paused: AtomicBool,
    muted: AtomicBool,
    volume: AtomicU32,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            paused: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            volume: AtomicU32::new(1_f32.to_bits()),
        }
    }
}

#[derive(Clone, Copy)]
struct Rendered {
    playback: u64,
    frames: u64,
    end_frame: u64,
}

pub(crate) struct Pipeline {
    spec: AudioSpec,
    producer: Producer<Frame>,
    feedback: Consumer<Rendered>,
    clock: Arc<Clock>,
}

/// The realtime end of the queue. Own it on one audio thread or use it as a capture sink.
pub struct Output {
    consumer: Consumer<Frame>,
    feedback: Producer<Rendered>,
    clock: Arc<Clock>,
    controls: Arc<Controls>,
    spec: AudioSpec,
}

impl Output {
    pub fn spec(&self) -> AudioSpec {
        self.spec
    }

    /// Fills a device buffer with interleaved frames and silence on underrun.
    /// Returns the number of PCM frames consumed. Never allocates, waits or locks.
    pub fn render(&mut self, output: &mut [f32]) -> usize {
        self.render_as(output, |sample| sample)
    }

    pub(crate) fn render_as<T: Copy>(
        &mut self,
        output: &mut [T],
        convert: impl Fn(f32) -> T,
    ) -> usize {
        let silence = convert(0.0);
        if self.controls.paused.load(SeqCst) {
            output.fill(silence);
            return 0;
        }
        let gain = if self.controls.muted.load(SeqCst) {
            0.0
        } else {
            f32::from_bits(self.controls.volume.load(SeqCst)).powi(3)
        };
        // Observe the producer's tail before loading the epoch. Any new
        // epoch present in this snapshot was published before its first frame.
        let mut available = self.consumer.slots();
        let epoch = self.clock.epoch.load(SeqCst);
        let channels = self.spec.channels;
        let mut chunks = output.chunks_exact_mut(channels);
        let mut written = 0;
        let mut last = None;
        let mut batch: Option<Rendered> = None;

        // Bound discard work even when a producer is refilling after a seek.
        for dest in chunks.by_ref() {
            let frame = loop {
                if available == 0 {
                    break None;
                }
                available -= 1;
                let frame = self
                    .consumer
                    .pop()
                    .expect("snapshot counts readable frames");
                if frame.epoch == epoch {
                    break Some(frame);
                }
            };
            if let Some(frame) = frame {
                if batch.is_some_and(|previous| previous.playback != frame.playback) {
                    self.record(batch.take().expect("playback batch exists"));
                }
                let batch = batch.get_or_insert(Rendered {
                    playback: frame.playback,
                    frames: 0,
                    end_frame: frame.end_frame,
                });
                batch.frames += 1;
                batch.end_frame = frame.end_frame;
                dest.iter_mut().zip(frame.pcm).for_each(|(sample, pcm)| {
                    *sample = convert(if gain == 0.0 { 0.0 } else { pcm * gain })
                });
                written += 1;
                last = Some(frame);
            } else {
                dest.fill(silence);
            }
        }
        chunks.into_remainder().fill(silence);
        if let Some(batch) = batch {
            self.record(batch);
        }
        if let Some(frame) = last {
            self.clock.publish(frame);
        }
        self.clock
            .underrun
            .store(written < output.len() / channels, SeqCst);
        written
    }

    fn record(&mut self, batch: Rendered) {
        // Each report accounts for at least one PCM frame. The producer drains feedback
        // before each fill, so there can be at most two ring capacities of reports outstanding.
        let _ = self.feedback.push(batch);
    }
}

struct Span {
    track: TrackId,
    playback: u64,
    next_frame: u64,
    remaining: u64,
}

#[derive(Clone, Copy)]
struct Playback {
    id: u64,
    track: TrackId,
    duration: Option<Duration>,
    heard: u64,
    end_frame: u64,
    now_playing: bool,
    played: bool,
}

struct Restart {
    track: TrackId,
    time: Duration,
    playback: Option<Playback>,
}

impl Restart {
    fn reached_end(&self) -> bool {
        self.playback
            .and_then(|p| p.duration)
            .is_some_and(|duration| self.time >= duration)
    }
}

/// Drives decoding and queueing on a control or worker thread. Pump regularly
/// (every few milliseconds during playback). Source I/O may block this thread.
/// Output runs independently and publishes rendered progress without locking.
pub struct Player {
    pipeline: Pipeline,
    controls: Arc<Controls>,
    epoch: u64,
    queue: Queue,
    next: Option<TrackId>,
    restart: Option<Restart>,
    current: Option<(TrackId, OpenTrack)>,
    prefetch: Option<(TrackId, JoinHandle<Result<OpenTrack>>)>,
    loading: Option<(TrackId, JoinHandle<Result<OpenTrack>>)>,
    converter: Option<Converter>,
    spans: VecDeque<Span>,
    timeline: VecDeque<Playback>,
    next_playback: u64,
    decoded: Vec<f32>,
    ready: Vec<f32>,
    ready_cursor: usize,
    listeners: Vec<mpsc::Sender<PlayerEvent>>,
    state: PlayerState,
    last_position_event: Option<Instant>,
    gain: ReplayGainSettings,
    scrobble: ScrobbleSettings,
    failed: bool,
}

impl Player {
    pub fn new(spec: AudioSpec, buffer_frames: usize) -> Result<(Self, Output)> {
        let controls = Arc::new(Controls::default());
        let (pipeline, output) = Self::output_pair(spec, buffer_frames, Arc::clone(&controls))?;
        let player = Self {
            pipeline,
            controls,
            epoch: 1,
            queue: Queue::default(),
            next: None,
            restart: None,
            current: None,
            prefetch: None,
            loading: None,
            converter: None,
            spans: VecDeque::new(),
            timeline: VecDeque::new(),
            next_playback: 0,
            decoded: Vec::new(),
            ready: Vec::new(),
            ready_cursor: 0,
            listeners: Vec::new(),
            state: PlayerState::Idle,
            last_position_event: None,
            gain: ReplayGainSettings::default(),
            scrobble: ScrobbleSettings::default(),
            failed: false,
        };
        Ok((player, output))
    }

    fn output_pair(
        spec: AudioSpec,
        buffer_frames: usize,
        controls: Arc<Controls>,
    ) -> Result<(Pipeline, Output)> {
        if spec.rate == 0 || !(1..=MAX_CHANNELS).contains(&spec.channels) {
            return Err(Error::Layout(spec));
        }
        let feedback_capacity = buffer_frames
            .checked_mul(2)
            .filter(|&n| n > 0)
            .ok_or(Error::EmptyRing)?;
        let (producer, consumer) = RingBuffer::new(buffer_frames);
        let (feedback_sender, feedback) = RingBuffer::new(feedback_capacity);
        let clock = Arc::new(Clock::default());
        clock.epoch.store(1, SeqCst);
        let output = Output {
            consumer,
            feedback: feedback_sender,
            clock: Arc::clone(&clock),
            controls,
            spec,
        };
        Ok((
            Pipeline {
                spec,
                producer,
                feedback,
                clock,
            },
            output,
        ))
    }

    pub(crate) fn replacement_output(&self, spec: AudioSpec) -> Result<(Pipeline, Output)> {
        Self::output_pair(
            spec,
            self.pipeline.producer.buffer().capacity(),
            Arc::clone(&self.controls),
        )
    }

    pub(crate) fn attach_output(&mut self, pipeline: Pipeline) {
        self.observe();
        let restart = if self.is_finished() {
            None
        } else {
            self.resume_point()
        };
        let old_rate = self.pipeline.spec.rate;
        self.pipeline = pipeline;
        self.pipeline.clock.epoch.store(self.epoch, SeqCst);
        self.cancel_opens();
        let restart = restart.map(|mut restart| {
            if let Some(playback) = &mut restart.playback {
                playback.heard = scale_frames(playback.heard, old_rate, self.pipeline.spec.rate);
            }
            restart
        });
        if restart.is_some() {
            self.reset(restart);
        } else {
            // Keep the ended queue position and scrobble bookkeeping until an edit
            // or explicit playback command changes it.
            self.converter = None;
        }
    }

    /// Subscribes to ordered engine events. Subscribe before starting playback to
    /// receive the first TrackChanged and NowPlaying events.
    pub fn events(&mut self) -> mpsc::Receiver<PlayerEvent> {
        let (sender, receiver) = mpsc::channel();
        let _ = sender.send(PlayerEvent::State(self.state));
        let _ = sender.send(PlayerEvent::QueueChanged(self.queue()));
        self.listeners.push(sender);
        receiver
    }

    pub(crate) fn emit(&mut self, event: PlayerEvent) {
        self.listeners
            .retain(|sender| sender.send(event.clone()).is_ok());
    }

    pub fn queue(&self) -> QueueSnapshot {
        self.queue.snapshot(self.selected())
    }

    fn selected(&self) -> Option<TrackId> {
        self.timeline
            .front()
            .map(|playback| playback.track)
            .or(self.next)
    }

    pub fn enqueue(&mut self, source: impl Source + 'static) -> TrackId {
        self.add(QueueItem::new(source))
    }

    pub fn add(&mut self, item: QueueItem) -> TrackId {
        self.insert(self.queue.len(), item)
    }

    pub fn insert(&mut self, index: usize, item: QueueItem) -> TrackId {
        self.observe();
        let id = self.queue.insert(index, item);
        self.reconcile();
        id
    }

    /// Replaces the queue and starts the given items in order.
    pub fn play_now(&mut self, items: impl IntoIterator<Item = QueueItem>) -> Vec<TrackId> {
        self.observe();
        self.queue.clear();
        let ids: Vec<_> = items
            .into_iter()
            .map(|item| self.queue.insert(self.queue.len(), item))
            .collect();
        self.start_at(ids.first().copied());
        self.set_paused(false);
        self.queue_changed();
        ids
    }

    /// Inserts after the selected track and earlier Play Next requests for it.
    pub fn play_next(&mut self, items: impl IntoIterator<Item = QueueItem>) -> Vec<TrackId> {
        self.observe();
        let ids = self.queue.play_next(self.selected(), items);
        if !ids.is_empty() {
            self.reconcile();
        }
        ids
    }

    pub fn move_track(&mut self, from: usize, to: usize) -> bool {
        self.observe();
        let moved = self.queue.move_track(from, to);
        if moved {
            self.reconcile();
        }
        moved
    }

    pub fn remove(&mut self, id: TrackId) -> bool {
        self.observe();
        let was_selected = self.selected() == Some(id);
        let Some(successor) = self.queue.remove(id) else {
            return false;
        };
        if was_selected {
            self.start_at(successor);
            self.queue_changed();
        } else {
            self.reconcile();
        }
        true
    }

    pub fn clear(&mut self) {
        self.observe();
        self.queue.clear();
        self.start_at(None);
        self.queue_changed();
    }

    pub fn set_shuffle(&mut self, shuffle: Shuffle) {
        self.observe();
        if self.queue.set_shuffle(shuffle, self.selected()) {
            self.reconcile();
        }
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.observe();
        if self.queue.repeat != repeat {
            self.queue.repeat = repeat;
            self.reconcile();
        }
    }

    pub fn set_replay_gain(&mut self, settings: ReplayGainSettings) {
        self.observe();
        if self.gain != settings {
            self.gain = settings;
            if !self.is_finished() {
                let restart = self.resume_point();
                self.reset(restart);
            }
        }
    }

    pub fn set_scrobble(&mut self, settings: ScrobbleSettings) {
        self.observe();
        self.scrobble = settings;
    }

    pub fn set_volume(&self, volume: f32) {
        if volume.is_finite() {
            self.controls
                .volume
                .store(volume.clamp(0.0, 1.0).to_bits(), SeqCst);
        }
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.controls.volume.load(SeqCst))
    }

    pub fn set_muted(&self, muted: bool) {
        self.controls.muted.store(muted, SeqCst);
    }

    pub fn is_muted(&self) -> bool {
        self.controls.muted.load(SeqCst)
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.controls.paused.store(paused, SeqCst);
        self.refresh_state();
    }

    pub fn position(&self) -> Option<Position> {
        self.pipeline.clock.position(self.pipeline.spec.rate)
    }

    pub fn buffered_frames(&self) -> usize {
        self.pipeline.producer.buffer().capacity() - self.pipeline.producer.slots()
    }

    /// The last track has been decoded and all its frames have reached the ring.
    pub fn input_finished(&self) -> bool {
        self.current.is_none()
            && self.next.is_none()
            && self.converter.is_none()
            && self.ready_cursor == self.ready.len()
    }

    pub fn is_finished(&self) -> bool {
        self.input_finished() && self.buffered_frames() == 0
    }

    /// Seek on the item last rendered, even when the producer has moved on.
    /// A successful seek invalidates old PCM still in the ring. The device may
    /// already have submitted one or more buffers for playback.
    pub fn seek(&mut self, time: Duration) -> Result<()> {
        self.observe();
        let mut restart = self.resume_point().ok_or(Error::Seek)?;
        let track = restart.track;
        let result = OpenTrack::open(&*self.queue.items[&track].source, self.pipeline.spec, time);
        let replacement = match result {
            Ok(open) => open,
            Err(error) => {
                self.emit(PlayerEvent::Error(error.to_string()));
                return Err(error);
            }
        };
        restart.time = time;
        self.reset(Some(restart));
        self.activate(track, replacement);
        self.refresh_state();
        Ok(())
    }

    /// Publish feedback and refresh state without decoding. Useful while paused
    /// or when a caller wants to drain the final device buffer.
    pub fn poll(&mut self) {
        self.observe();
        self.refresh_state();
        if let Some(position) = self.position() {
            let now = Instant::now();
            if self
                .last_position_event
                .is_none_or(|last| now - last >= POSITION_INTERVAL)
            {
                self.last_position_event = Some(now);
                self.emit(PlayerEvent::Position(position));
            }
        }
    }

    pub fn pump(&mut self) -> Result<()> {
        self.poll();
        if self.failed || self.controls.paused.load(SeqCst) {
            return Ok(());
        }
        let result = self.fill();
        if let Err(error) = &result {
            self.failed = true;
            self.emit(PlayerEvent::Error(error.to_string()));
        }
        self.poll();
        result
    }

    fn observe(&mut self) {
        while let Ok(report) = self.pipeline.feedback.pop() {
            while self
                .timeline
                .front()
                .is_some_and(|playback| playback.id < report.playback)
            {
                self.timeline.pop_front();
            }
            let Some(playback) = self
                .timeline
                .front_mut()
                .filter(|playback| playback.id == report.playback)
            else {
                // The output can finish a buffer from the previous epoch during a reset.
                continue;
            };
            let start = !playback.now_playing;
            playback.now_playing = true;
            playback.heard += report.frames;
            playback.end_frame = report.end_frame;
            let play = !playback.played
                && playback.heard
                    >= self
                        .scrobble
                        .frames(playback.duration, self.pipeline.spec.rate);
            playback.played |= play;
            let track = playback.track;
            if start {
                self.last_position_event = None;
                self.emit(PlayerEvent::TrackChanged(track));
                self.emit(PlayerEvent::NowPlaying(track));
            }
            if play {
                self.emit(PlayerEvent::Played(track));
            }
        }
    }

    fn refresh_state(&mut self) {
        let new = if self.failed {
            PlayerState::Failed
        } else if self.selected().is_none() {
            PlayerState::Idle
        } else if self.controls.paused.load(SeqCst) {
            PlayerState::Paused
        } else if self.is_finished() {
            PlayerState::Ended
        } else if self.position().is_none()
            || (self.buffered_frames() == 0 && self.pipeline.clock.underrun.load(SeqCst))
        {
            PlayerState::Buffering
        } else {
            PlayerState::Playing
        };
        if self.state != new {
            let was_buffering = self.state == PlayerState::Buffering;
            self.state = new;
            self.emit(PlayerEvent::State(new));
            if was_buffering != (new == PlayerState::Buffering) {
                self.emit(PlayerEvent::Buffering(!was_buffering));
            }
        }
    }

    fn queue_changed(&mut self) {
        self.emit(PlayerEvent::QueueChanged(self.queue()));
        self.refresh_state();
    }

    fn reconcile(&mut self) {
        if let Some(first) = self.timeline.front() {
            let mut expected = self.queue.successor(first.track);
            let mut consistent = true;
            for playback in self.timeline.iter().skip(1) {
                if expected != Some(playback.track) {
                    consistent = false;
                    break;
                }
                expected = self.queue.successor(playback.track);
            }
            if consistent {
                self.next = expected;
                if self
                    .prefetch
                    .as_ref()
                    .is_some_and(|(id, _)| Some(*id) != expected)
                {
                    self.prefetch = None;
                }
            } else {
                let restart = self.resume_point();
                self.reset(restart);
            }
        } else if self.restart.is_none() {
            self.next = self.queue.first();
        }
        self.queue_changed();
    }

    fn resume_point(&self) -> Option<Restart> {
        let track = self.selected()?;
        if let Some(restart) = &self.restart {
            return Some(Restart {
                track,
                time: restart.time,
                playback: restart.playback,
            });
        }
        let playback = self.timeline.front().copied();
        let time = playback.map_or(Duration::ZERO, |playback| {
            let elapsed = frames_to_duration(playback.end_frame, self.pipeline.spec.rate);
            // Round back to the consumed frame on a same-rate restart.
            elapsed + Duration::from_nanos(u64::from(playback.end_frame != 0))
        });
        Some(Restart {
            track,
            time,
            playback,
        })
    }

    fn start_at(&mut self, track: Option<TrackId>) {
        self.reset(track.map(|track| Restart {
            track,
            time: Duration::ZERO,
            playback: None,
        }));
    }

    fn reset(&mut self, restart: Option<Restart>) {
        self.epoch += 1;
        self.pipeline.clock.epoch.store(self.epoch, SeqCst);
        self.next = restart.as_ref().map(|restart| restart.track);
        self.restart = restart;
        self.current = None;
        self.cancel_opens();
        self.converter = None;
        self.spans.clear();
        self.timeline.clear();
        self.ready.clear();
        self.ready_cursor = 0;
        self.last_position_event = None;
        self.failed = false;
    }

    fn cancel_opens(&mut self) {
        self.loading = None;
        self.prefetch = None;
    }

    fn activate(&mut self, index: TrackId, mut track: OpenTrack) {
        let item = &self.queue.items[&index];
        let consecutive_album = item
            .album
            .as_ref()
            .filter(|album| !album.is_empty())
            .is_some_and(|album| {
                let previous = self
                    .timeline
                    .back()
                    .map(|playback| playback.track)
                    .filter(|&previous| previous != index)
                    .or_else(|| self.queue.previous(index));
                [
                    previous,
                    self.queue.successor(index).filter(|&next| next != index),
                ]
                .into_iter()
                .flatten()
                .any(|id| self.queue.items[&id].album.as_ref() == Some(album))
            });
        track.gain = self.gain.multiplier(
            item.replay_gain.fill_missing(track.replay_gain),
            consecutive_album,
        );
        let duration = item.duration.or(track.duration);
        self.next_playback += 1;
        track.playback = self.next_playback;
        let mut playback = self
            .restart
            .take()
            .and_then(|restart| restart.playback)
            .unwrap_or(Playback {
                track: index,
                id: track.playback,
                duration,
                heard: 0,
                end_frame: track.next_frame,
                now_playing: false,
                played: false,
            });
        playback.id = track.playback;
        playback.end_frame = track.next_frame;
        self.timeline.push_back(playback);
        self.current = Some((index, track));
        self.next = self.queue.successor(index);
    }

    fn fill(&mut self) -> Result<()> {
        let mut slots = self.pipeline.producer.slots();
        while slots > 0 {
            self.write_ready(&mut slots);
            if slots == 0 {
                break;
            }
            self.ready.clear();
            self.ready_cursor = 0;

            if self.current.is_none() {
                let Some(index) = self.next else {
                    if let Some(mut converter) = self.converter.take() {
                        converter.finish(&mut self.ready)?;
                        continue;
                    }
                    break;
                };
                match self.open_current(index) {
                    Ok(Some(track)) => self.activate(index, track),
                    Ok(None) => break,
                    Err(Error::Seek) if self.restart.as_ref().is_some_and(Restart::reached_end) => {
                        self.restart = None;
                        self.next = self.queue.successor(index);
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }

            self.prefetch_next()?;
            let (index, track) = self.current.as_mut().expect("current track open");
            let source_spec = track.spec;
            if self
                .converter
                .as_ref()
                .is_some_and(|converter| converter.source_rate != source_spec.rate)
            {
                let mut converter = self.converter.take().expect("previous converter");
                converter.finish(&mut self.ready)?;
                continue;
            }
            match track.decode(&mut self.decoded)? {
                Some(true) => (),
                Some(false) => {
                    self.current = None;
                    continue;
                }
                None => break,
            }
            if track.gain != 1.0 {
                self.decoded
                    .iter_mut()
                    .for_each(|sample| *sample *= track.gain);
            }

            if self.converter.is_none() {
                self.converter = Some(Converter::new(source_spec.rate, self.pipeline.spec)?);
            }
            let converter = self
                .converter
                .as_mut()
                .expect("converter for current track");
            let first = converter.output_frames();
            converter.push(&self.decoded, source_spec.channels, &mut self.ready)?;
            let count = converter.output_frames() - first;
            if count > 0 {
                if let Some(span) = self
                    .spans
                    .back_mut()
                    .filter(|span| span.playback == track.playback)
                {
                    span.remaining += count;
                } else {
                    self.spans.push_back(Span {
                        track: *index,
                        playback: track.playback,
                        next_frame: track.next_frame,
                        remaining: count,
                    });
                }
                track.next_frame += count;
            }
        }
        Ok(())
    }

    fn write_ready(&mut self, slots: &mut usize) {
        let channels = self.pipeline.spec.channels;
        for samples in self.ready[self.ready_cursor..]
            .chunks_exact(channels)
            .take(*slots)
        {
            let span = self
                .spans
                .front_mut()
                .expect("converted PCM has a timeline span");
            let mut pcm = [0.0; MAX_CHANNELS];
            pcm[..channels].copy_from_slice(samples);
            span.next_frame += 1;
            self.pipeline
                .producer
                .push(Frame {
                    pcm,
                    epoch: self.epoch,
                    track: span.track,
                    playback: span.playback,
                    end_frame: span.next_frame,
                })
                .expect("snapshot counts writable frames");
            span.remaining -= 1;
            if span.remaining == 0 {
                self.spans.pop_front();
            }
            self.ready_cursor += channels;
            *slots -= 1;
        }
    }

    fn open_current(&mut self, index: TrackId) -> Result<Option<OpenTrack>> {
        let seek = self
            .restart
            .as_ref()
            .map_or(Duration::ZERO, |restart| restart.time);
        if seek == Duration::ZERO && self.prefetch.as_ref().is_some_and(|(id, _)| *id == index) {
            return take_open(&mut self.prefetch);
        }

        let source = &self.queue.items[&index].source;
        if source.background_io() {
            if self.loading.as_ref().is_none_or(|(id, _)| *id != index) {
                self.loading = Some((
                    index,
                    spawn_open(Arc::clone(source), self.pipeline.spec, seek)?,
                ));
            }
            return take_open(&mut self.loading);
        }
        OpenTrack::open(&**source, self.pipeline.spec, seek).map(Some)
    }

    fn prefetch_next(&mut self) -> Result<()> {
        let Some(index) = self.next else {
            return Ok(());
        };
        if let Some((id, job)) = &self.prefetch {
            if *id == index || !job.is_finished() {
                return Ok(());
            }
            let (_, job) = self.prefetch.take().expect("prefetch exists");
            let _ = job.join();
        }

        let source = Arc::clone(&self.queue.items[&index].source);
        self.prefetch = Some((
            index,
            spawn_open(source, self.pipeline.spec, Duration::ZERO)?,
        ));
        Ok(())
    }
}

fn spawn_open(
    source: Arc<dyn Source>,
    spec: AudioSpec,
    seek: Duration,
) -> Result<JoinHandle<Result<OpenTrack>>> {
    Ok(thread::Builder::new()
        .name("pp-audio-open".into())
        .spawn(move || OpenTrack::open(&*source, spec, seek))?)
}

fn take_open(
    job: &mut Option<(TrackId, JoinHandle<Result<OpenTrack>>)>,
) -> Result<Option<OpenTrack>> {
    if !job.as_ref().is_some_and(|(_, job)| job.is_finished()) {
        return Ok(None);
    }
    let (_, finished) = job.take().expect("finished decoder open");
    finished.join().map_err(|_| Error::Prefetch)?.map(Some)
}
