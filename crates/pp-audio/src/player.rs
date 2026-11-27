use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::decoder::frames_to_duration;
use crate::dsp::{Dsp, Parameters, Prepared};
use crate::queue::Queue;
use crate::resample::{Converter, scale_frames};
use crate::stream_info::StreamMeasurement;
use crate::track::OpenTrack;
use crate::transition::{Envelope, Overlap, Transport};
use crate::{
    AudioSpec, CrossfadeSettings, DeviceId, DeviceProfile, Download, DspSettings, Error,
    PlayerEvent, PlayerState, QueueItem, QueueSnapshot, Repeat, ReplayGainSettings, Result,
    ScrobbleSettings, Shuffle, Source, Spectrum, TrackId, TransportFades, Waveform, WaveformCache,
};

pub(crate) const MAX_CHANNELS: usize = 8;
const POSITION_INTERVAL: Duration = Duration::from_millis(50);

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
pub(crate) struct Frame {
    pub(crate) pcm: [f32; MAX_CHANNELS],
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
    dsp: Arc<Parameters>,
    transport: Arc<Transport>,
}

/// The realtime end of the queue. Own it on one audio thread or use it as a capture sink.
pub struct Output {
    consumer: Consumer<Frame>,
    feedback: Producer<Rendered>,
    clock: Arc<Clock>,
    controls: Arc<Controls>,
    parameters: Arc<Parameters>,
    dsp: Dsp,
    envelope: Envelope,
    transport: Arc<Transport>,
    last_epoch: u64,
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
        self.render_with_tap(output, convert, |_, _, _| {})
    }

    pub(crate) fn render_with_tap<T: Copy>(
        &mut self,
        output: &mut [T],
        convert: impl Fn(f32) -> T,
        tap: impl FnMut(&[f32], f32, u64),
    ) -> usize {
        self.render_with_level(output, true, convert, tap)
    }

    pub(crate) fn render_with_level<T: Copy>(
        &mut self,
        output: &mut [T],
        local_volume: bool,
        convert: impl Fn(f32) -> T,
        mut tap: impl FnMut(&[f32], f32, u64),
    ) -> usize {
        let silence = convert(0.0);
        self.envelope.update(
            &self.transport,
            self.controls.paused.load(SeqCst),
            self.spec.rate,
        );
        if self.envelope.stopped() {
            self.transport.silent.store(true, SeqCst);
            output.fill(silence);
            return 0;
        }
        self.dsp.update(&self.parameters);
        let gain = if !local_volume {
            1.0
        } else if self.controls.muted.load(SeqCst) {
            0.0
        } else {
            f32::from_bits(self.controls.volume.load(SeqCst)).powi(3)
        };
        // Observe the producer's tail before loading the epoch. Any new
        // epoch present in this snapshot was published before its first frame.
        let mut available = self.consumer.slots();
        let epoch = self.clock.epoch.load(SeqCst);
        if self.last_epoch != epoch {
            self.dsp.reset();
            self.last_epoch = epoch;
        }
        let channels = self.spec.channels;
        let mut chunks = output.chunks_exact_mut(channels);
        let mut written = 0;
        let mut last = None;
        let mut batch: Option<Rendered> = None;

        // Bound discard work even when a producer is refilling after a seek.
        for dest in chunks.by_ref() {
            let frame = loop {
                if available == 0 || self.envelope.stopped() {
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
                let mut pcm = frame.pcm;
                self.dsp.process(&mut pcm[..channels]);
                let transport = self.envelope.next();
                tap(&pcm[..channels], transport, epoch);
                let level = gain * transport;
                dest.iter_mut().zip(pcm).for_each(|(sample, pcm)| {
                    *sample = convert(if level == 0.0 { 0.0 } else { pcm * level })
                });
                written += 1;
                last = Some(frame);
            } else {
                self.envelope.silence();
                dest.fill(silence);
                tap(&[], 0.0, epoch);
            }
        }
        chunks.into_remainder().fill(silence);
        if let Some(batch) = batch {
            self.record(batch);
        }
        if let Some(frame) = last {
            self.clock.publish(frame);
        }
        self.transport.silent.store(self.envelope.stopped(), SeqCst);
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

#[derive(Clone)]
struct Playback {
    id: u64,
    track: TrackId,
    source: Arc<dyn Source>,
    spec: AudioSpec,
    stream: StreamMeasurement,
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
            .as_ref()
            .and_then(|p| p.duration)
            .is_some_and(|duration| self.time >= duration)
    }
}

struct PendingSeek {
    restart: Restart,
    source: Arc<dyn Source>,
    open: SeekOpen,
}

enum SeekOpen {
    Loading(Duration, JoinHandle<Result<OpenTrack>>),
    Ready(Box<OpenTrack>),
}

struct DownloadSlot {
    track: TrackId,
    source: Arc<dyn Source>,
    download: Option<Download>,
}

impl DownloadSlot {
    fn matches(&self, track: TrackId, source: &Arc<dyn Source>) -> bool {
        self.track == track && Arc::ptr_eq(&self.source, source)
    }

    fn start(track: TrackId, source: Arc<dyn Source>) -> Self {
        let download = source.start_download().unwrap_or_else(|error| {
            tracing::debug!(%error, "could not start audio background download");
            None
        });
        Self {
            track,
            source,
            download,
        }
    }

    fn finished(&self) -> bool {
        self.download.as_ref().is_none_or(Download::is_finished)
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
    current_download: Option<DownloadSlot>,
    next_download: Option<DownloadSlot>,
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
    default_gain: ReplayGainSettings,
    default_profile: DeviceProfile,
    active_device: Option<DeviceId>,
    profiles: HashMap<DeviceId, DeviceProfile>,
    crossfade: CrossfadeSettings,
    overlap: Overlap,
    overlap_start: Option<u64>,
    overlap_frames: usize,
    pending_seek: Option<PendingSeek>,
    waveform_cache: Option<WaveformCache>,
    waveform_analysis: bool,
    scrobble: ScrobbleSettings,
    failed: bool,
}

impl Player {
    pub fn new(spec: AudioSpec, buffer_frames: usize) -> Result<(Self, Output)> {
        let controls = Arc::new(Controls::default());
        let default_profile = DeviceProfile::default();
        let (pipeline, output) =
            Self::output_pair(spec, buffer_frames, Arc::clone(&controls), &default_profile)?;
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
            current_download: None,
            next_download: None,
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
            default_gain: ReplayGainSettings::default(),
            default_profile,
            active_device: None,
            profiles: HashMap::new(),
            crossfade: CrossfadeSettings::default(),
            overlap: Overlap::default(),
            overlap_start: None,
            overlap_frames: 0,
            pending_seek: None,
            waveform_cache: None,
            waveform_analysis: true,
            scrobble: ScrobbleSettings::default(),
            failed: false,
        };
        Ok((player, output))
    }

    fn output_pair(
        spec: AudioSpec,
        buffer_frames: usize,
        controls: Arc<Controls>,
        profile: &DeviceProfile,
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
        let prepared = Prepared::new(&profile.dsp, spec.rate);
        let dsp = Arc::new(Parameters::new(prepared));
        let transport = Arc::new(Transport::default());
        transport.configure(profile.transport_fades);
        let output = Output {
            consumer,
            feedback: feedback_sender,
            clock: Arc::clone(&clock),
            controls,
            parameters: Arc::clone(&dsp),
            dsp: Dsp::new(prepared),
            transport: Arc::clone(&transport),
            envelope: Envelope::default(),
            last_epoch: 0,
            spec,
        };
        Ok((
            Pipeline {
                spec,
                producer,
                feedback,
                clock,
                dsp,
                transport,
            },
            output,
        ))
    }

    pub(crate) fn replacement_output(
        &self,
        spec: AudioSpec,
        device: &DeviceId,
    ) -> Result<(Pipeline, Output)> {
        Self::output_pair(
            spec,
            self.pipeline.producer.buffer().capacity(),
            Arc::clone(&self.controls),
            self.profiles.get(device).unwrap_or(&self.default_profile),
        )
    }

    pub(crate) fn attach_output(&mut self, pipeline: Pipeline, device: Option<DeviceId>) {
        self.observe();
        let pending_seek = self.pending_seek.take();
        let pending_source = pending_seek
            .as_ref()
            .map(|pending| Arc::clone(&pending.source));
        let restart = pending_seek.map(|pending| pending.restart).or_else(|| {
            if self.is_finished() {
                None
            } else {
                self.resume_point()
            }
        });
        let old_rate = self.pipeline.spec.rate;
        self.pipeline = pipeline;
        self.active_device = device;
        let profile = self.active_profile();
        self.pipeline.transport.configure(profile.transport_fades);
        self.gain.mode = profile.replay_gain;
        self.crossfade = self.active_profile().crossfade;
        self.publish_dsp();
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
            if let Some(source) = pending_source
                && let Some(restart) = self.resume_point()
                && let Err(error) = self.open_seek(restart, source)
            {
                self.emit(PlayerEvent::Error(error.to_string()));
            }
        } else {
            // Keep the ended queue position and scrobble bookkeeping until an edit
            // or explicit playback command changes it.
            self.converter = None;
        }
    }

    /// Move the existing queue and DSP profile to a caller-driven PCM sink.
    pub fn stream_output(
        &mut self,
        spec: AudioSpec,
        spectrum: &Spectrum,
    ) -> Result<crate::StreamOutput> {
        let (pipeline, output) = Self::output_pair(
            spec,
            self.pipeline.producer.buffer().capacity(),
            Arc::clone(&self.controls),
            self.active_profile(),
        )?;
        self.attach_output(pipeline, self.active_device.clone());
        Ok(crate::StreamOutput::new(output, spectrum))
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

    pub fn stream_spec(&self) -> Option<AudioSpec> {
        self.timeline.front().map(|playback| playback.spec)
    }

    pub fn queue(&self) -> QueueSnapshot {
        self.queue.snapshot(self.current_track())
    }

    pub fn current_track(&self) -> Option<TrackId> {
        self.pending_seek
            .as_ref()
            .map(|pending| pending.restart.track)
            .or_else(|| {
                self.timeline
                    .front()
                    .map(|playback| playback.track)
                    .or(self.next)
            })
    }

    pub fn enqueue(&mut self, source: impl Source + 'static) -> TrackId {
        self.add(QueueItem::new(source))
    }

    pub fn add(&mut self, item: QueueItem) -> TrackId {
        self.insert(self.queue.len(), item)
    }

    pub fn insert(&mut self, index: usize, item: QueueItem) -> TrackId {
        self.observe();
        let was_empty = self.current_track().is_none();
        let id = self.queue.insert(index, item);
        if was_empty {
            self.pipeline.transport.begin_play();
        }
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
        let ids = self.queue.play_next(self.current_track(), items);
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
        let was_selected = self.current_track() == Some(id);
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
        if self.queue.set_shuffle(shuffle, self.current_track()) {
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
        self.default_gain = settings;
        self.default_profile.replay_gain = settings.mode;
        self.apply_profile();
    }

    /// Used whenever there is no override for the active device.
    pub fn set_default_profile(&mut self, profile: DeviceProfile) -> Result<()> {
        profile.dsp.validate()?;
        self.default_profile = profile;
        self.apply_profile();
        Ok(())
    }

    pub fn set_dsp(&mut self, settings: DspSettings) -> Result<()> {
        settings.validate()?;
        self.default_profile.dsp = settings;
        if !self.has_active_override() {
            self.publish_dsp();
        }
        Ok(())
    }

    pub fn set_crossfade(&mut self, settings: CrossfadeSettings) {
        self.default_profile.crossfade = settings;
        self.apply_profile();
    }

    pub fn set_transport_fades(&mut self, settings: TransportFades) {
        self.default_profile.transport_fades = settings;
        if !self.has_active_override() {
            self.pipeline.transport.configure(settings);
        }
    }

    /// Overrides the default profile for a specific output, including when a
    /// system-default selection currently resolves to this device.
    pub fn set_device_profile(&mut self, device: DeviceId, profile: DeviceProfile) -> Result<()> {
        profile.dsp.validate()?;
        let active = self.active_device.as_ref() == Some(&device);
        self.profiles.insert(device, profile);
        if active {
            self.apply_profile();
        }
        Ok(())
    }

    pub fn device_profile(&self, device: &DeviceId) -> Option<&DeviceProfile> {
        self.profiles.get(device)
    }

    pub fn remove_device_profile(&mut self, device: &DeviceId) -> Option<DeviceProfile> {
        let profile = self.profiles.remove(device)?;
        if self.active_device.as_ref() == Some(device) {
            self.apply_profile();
        }
        Some(profile)
    }

    pub fn active_profile(&self) -> &DeviceProfile {
        self.active_device
            .as_ref()
            .and_then(|device| self.profiles.get(device))
            .unwrap_or(&self.default_profile)
    }

    pub(crate) fn bind_device(&mut self, device: DeviceId) {
        self.active_device = Some(device);
        self.apply_profile();
    }

    fn has_active_override(&self) -> bool {
        self.active_device
            .as_ref()
            .is_some_and(|device| self.profiles.contains_key(device))
    }

    fn publish_dsp(&self) {
        self.pipeline.dsp.publish(Prepared::new(
            &self.active_profile().dsp,
            self.pipeline.spec.rate,
        ));
    }

    fn apply_profile(&mut self) {
        let profile = self.active_profile();
        let gain = ReplayGainSettings {
            mode: profile.replay_gain,
            ..self.default_gain
        };
        let crossfade = profile.crossfade;
        self.pipeline.transport.configure(profile.transport_fades);
        self.publish_dsp();
        if self.gain != gain || self.crossfade != crossfade {
            self.gain = gain;
            self.crossfade = crossfade;
            self.observe();
            if self.pending_seek.is_none() && !self.is_finished() {
                let restart = self.resume_point();
                self.reset(restart);
            }
        }
    }

    /// Install a waveform cache for sources with a caller-supplied track key.
    /// Stream sources already provide a cache and a media key.
    pub fn set_waveform_cache(&mut self, cache: WaveformCache) {
        self.waveform_cache = Some(cache);
        if let Some(track) = self.current_track() {
            self.request_waveform(track);
        }
    }

    /// Turn waveform analysis off (nothing is decoded for it and no cache file is written) or back
    /// on, which analyses the current track at once. On by default.
    pub fn set_waveform_analysis(&mut self, enabled: bool) {
        let was = std::mem::replace(&mut self.waveform_analysis, enabled);
        if enabled
            && !was
            && let Some(track) = self.current_track()
        {
            self.request_waveform(track);
        }
    }

    pub fn waveform(&self, track: TrackId) -> std::io::Result<Option<Waveform>> {
        match self.waveform_target(track) {
            Some((cache, key, _)) => cache.get(key),
            None => Ok(None),
        }
    }

    fn waveform_target(&self, track: TrackId) -> Option<(&WaveformCache, &str, &Arc<dyn Source>)> {
        let item = self.queue.items.get(&track)?;
        let active = self.active_source(track).unwrap_or(&item.source);
        let source = active.waveform_target();
        let cache = self
            .waveform_cache
            .as_ref()
            .or_else(|| source.map(|(cache, _)| cache))?;
        let key = item
            .waveform_key
            .as_deref()
            .or_else(|| source.map(|(_, key)| key))?;
        Some((cache, key, active))
    }

    fn request_waveform(&self, track: TrackId) {
        if self.waveform_analysis
            && let Some((cache, key, source)) = self.waveform_target(track)
        {
            cache.request(key, Arc::clone(source));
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

    pub fn is_paused(&self) -> bool {
        self.controls.paused.load(SeqCst)
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.controls.paused.store(paused, SeqCst);
        self.refresh_state();
    }

    pub fn seek_pending(&self) -> bool {
        self.pending_seek.is_some()
    }

    pub fn position(&self) -> Option<Position> {
        if self.pending_seek.is_some() {
            return None;
        }
        self.pipeline.clock.position(self.pipeline.spec.rate)
    }

    fn active_source(&self, id: TrackId) -> Option<&Arc<dyn Source>> {
        self.timeline
            .iter()
            .find(|playback| playback.track == id)
            .map(|playback| &playback.source)
            .or_else(|| {
                self.restart
                    .as_ref()
                    .and_then(|restart| restart.playback.as_ref())
                    .filter(|playback| playback.track == id)
                    .map(|playback| &playback.source)
            })
    }

    pub fn current_source(&self) -> Option<&Arc<dyn Source>> {
        let id = self.current_track()?;
        self.active_source(id)
            .or_else(|| self.queue.items.get(&id).map(|item| &item.source))
    }

    pub fn stream_info(&self) -> Option<crate::StreamInfo> {
        self.timeline.front().map(|playback| playback.stream.info())
    }

    /// Update sources used for future opens, including items already in the queue.
    pub fn update_sources(&mut self, sources: HashMap<TrackId, Arc<dyn Source>>) {
        self.observe();
        if self
            .prefetch
            .as_ref()
            .is_some_and(|(id, _)| sources.contains_key(id))
        {
            self.prefetch = None;
        }
        if self
            .loading
            .as_ref()
            .is_some_and(|(id, _)| sources.contains_key(id))
        {
            self.loading = None;
        }
        let buffered_old_next = self
            .timeline
            .iter()
            .skip(1)
            .any(|p| sources.contains_key(&p.track));
        for (id, source) in sources {
            if let Some(item) = self.queue.items.get_mut(&id) {
                item.source = source;
            }
        }
        if buffered_old_next && self.pending_seek.is_none() {
            self.reset(self.resume_point());
        }
    }

    /// Reopen the currently selected row with its new source and keep its rendered position.
    pub fn reload_source(&mut self) -> Result<Option<Duration>> {
        self.observe();
        let Some(restart) = self.resume_point() else {
            return Ok(None);
        };
        let source = Arc::clone(&self.queue.items[&restart.track].source);
        if self
            .current_source()
            .is_some_and(|current| Arc::ptr_eq(current, &source))
        {
            return Ok(None);
        }
        let time = restart.time;
        self.open_seek(restart, source)?;
        Ok(Some(time))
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
            && self.overlap.is_empty()
            && self.pending_seek.is_none()
    }

    pub fn is_finished(&self) -> bool {
        self.input_finished() && self.buffered_frames() == 0
    }

    /// Seek on the item last rendered, even when the producer has moved on.
    /// Slow sources prepare on one worker. A newer target supersedes its result
    /// before any replacement PCM can reach the output.
    pub fn seek(&mut self, time: Duration) -> Result<()> {
        self.observe();
        if let Some(PendingSeek {
            restart,
            open: SeekOpen::Loading(..),
            ..
        }) = &mut self.pending_seek
        {
            restart.time = time;
            return Ok(());
        }
        let mut restart = self.resume_point().ok_or(Error::Seek)?;
        restart.time = time;
        let source = self.current_source().cloned().ok_or(Error::Seek)?;
        self.open_seek(restart, source)
    }

    fn open_seek(&mut self, restart: Restart, source: Arc<dyn Source>) -> Result<()> {
        let time = restart.time;
        let open = if source.background_io() {
            SeekOpen::Loading(
                time,
                spawn_open(Arc::clone(&source), self.pipeline.spec, time)?,
            )
        } else {
            let replacement = OpenTrack::open(Arc::clone(&source), self.pipeline.spec, time)?;
            if self.pipeline.transport.settings().seek_ms == 0
                || self.position().is_none()
                || self.pipeline.transport.silent.load(SeqCst)
            {
                self.apply_seek(restart, replacement);
                self.refresh_state();
                return Ok(());
            }
            SeekOpen::Ready(Box::new(replacement))
        };
        self.pending_seek = Some(PendingSeek {
            restart,
            source,
            open,
        });
        self.pipeline.transport.begin_seek();
        self.refresh_state();
        Ok(())
    }

    fn finish_seek(&mut self) -> Result<()> {
        let Some(pending) = &self.pending_seek else {
            return Ok(());
        };
        if (self.pipeline.transport.settings().seek_ms != 0
            && !self.pipeline.transport.silent.load(SeqCst))
            || matches!(&pending.open, SeekOpen::Loading(_, job) if !job.is_finished())
        {
            return Ok(());
        }
        let PendingSeek {
            mut restart,
            source,
            open,
        } = self.pending_seek.take().expect("pending seek");
        let replacement = match open {
            SeekOpen::Ready(track) => *track,
            SeekOpen::Loading(at, job) => {
                let result = job.join().map_err(|_| Error::Prefetch);
                if at != restart.time {
                    let job = spawn_open(Arc::clone(&source), self.pipeline.spec, restart.time)?;
                    self.pending_seek = Some(PendingSeek {
                        open: SeekOpen::Loading(restart.time, job),
                        restart,
                        source,
                    });
                    return Ok(());
                }
                result??
            }
        };
        restart.playback = self
            .timeline
            .front()
            .filter(|playback| playback.track == restart.track)
            .cloned()
            .or(restart.playback);
        self.apply_seek(restart, replacement);
        Ok(())
    }

    fn apply_seek(&mut self, restart: Restart, replacement: OpenTrack) {
        let track = restart.track;
        self.reset(Some(restart));
        self.activate(track, replacement);
        self.pipeline.transport.complete_seek();
    }

    /// Publish feedback and refresh state without decoding. Useful while paused
    /// or when a caller wants to drain the final device buffer.
    pub fn poll(&mut self) {
        self.observe();
        if let Err(error) = self.finish_seek() {
            self.pipeline.transport.complete_seek();
            self.last_position_event = None;
            self.emit(PlayerEvent::SeekFailed(error.to_string()));
        }
        self.sync_downloads();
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
        if self.failed || self.pending_seek.is_some() || self.controls.paused.load(SeqCst) {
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
                self.request_waveform(track);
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
        } else if self.current_track().is_none() {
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
            if consistent && (self.overlap_frames == 0 || self.next == expected) {
                let successor_changed = self.next != expected;
                self.next = expected;
                if successor_changed {
                    self.plan_overlap();
                }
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
        let track = self.current_track()?;
        if let Some(restart) = &self.restart {
            return Some(Restart {
                track,
                time: restart.time,
                playback: restart.playback.clone(),
            });
        }
        let playback = self.timeline.front().cloned();
        let time = playback.as_ref().map_or(Duration::ZERO, |playback| {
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
        // Preserve an in-flight prefetch if the user skips directly to it.
        self.current_download = self.next_download.take().filter(|slot| {
            track == Some(slot.track)
                && self
                    .queue
                    .items
                    .get(&slot.track)
                    .is_some_and(|item| slot.matches(slot.track, &item.source))
        });
        self.reset(track.map(|track| Restart {
            track,
            time: Duration::ZERO,
            playback: None,
        }));
        if track.is_some() {
            self.pipeline.transport.begin_play();
        }
    }

    fn reset(&mut self, restart: Option<Restart>) {
        self.epoch += 1;
        self.pipeline.clock.epoch.store(self.epoch, SeqCst);
        self.next = restart.as_ref().map(|restart| restart.track);
        self.restart = restart;
        self.current = None;
        self.cancel_opens();
        self.converter = None;
        self.pending_seek = None;
        self.pipeline.transport.seeking.store(false, SeqCst);
        self.overlap = Overlap::default();
        self.overlap_start = None;
        self.overlap_frames = 0;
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
                source: Arc::clone(&track.source),
                spec: track.spec,
                stream: track.stream.clone(),
                duration,
                heard: 0,
                end_frame: track.next_frame,
                now_playing: false,
                played: false,
            });
        playback.id = track.playback;
        playback.source = Arc::clone(&track.source);
        playback.spec = track.spec;
        playback.stream = track.stream.clone();
        playback.end_frame = track.next_frame;
        self.timeline.push_back(playback);
        self.next = self.queue.successor(index);
        self.overlap.begin_track(track.duration.map(|duration| {
            duration_frames(duration, self.pipeline.spec.rate).saturating_sub(track.next_frame)
        }));
        self.current = Some((index, track));
        self.plan_overlap();
    }

    fn plan_overlap(&mut self) {
        let Some((index, track)) = &self.current else {
            return;
        };
        let item = &self.queue.items[index];
        let rate = self.pipeline.spec.rate;
        self.overlap_frames = self
            .next
            .filter(|next| !self.crossfade.smart || !contiguous(item, &self.queue.items[next]))
            .map_or(0, |_| self.crossfade.frames(rate));
        // Hold exactly the requested tail for known lengths. If duration is
        // unavailable, the same bounded queue keeps a rolling tail from the start.
        self.overlap_start = (self.overlap_frames >= 2).then(|| {
            let frames = track
                .duration
                .or(item.duration)
                .map_or(0, |duration| duration_frames(duration, rate));
            frames.saturating_sub(self.overlap_frames as u64)
        });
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
                    if !self.overlap.is_empty() {
                        self.overlap.finish(self.crossfade.curve);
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

            if self.current.as_ref().is_some_and(|(_, track)| track.eof) {
                self.overlap.end_track(self.crossfade.curve);
                self.current = None;
                continue;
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
                    let ended = *index;
                    if self.overlap_start.is_some() || self.overlap.is_mixing() {
                        track.eof = true;
                        if let Some(mut converter) = self.converter.take() {
                            converter.finish(&mut self.ready)?;
                        }
                    } else {
                        self.current = None;
                    }
                    self.request_waveform(ended);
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
        while *slots != 0 {
            if let Some(frame) = self.overlap.ready.pop_front() {
                self.write_frame(slots, frame);
                continue;
            }
            let Some(samples) = self
                .ready
                .get(self.ready_cursor..self.ready_cursor + channels)
            else {
                break;
            };
            let span = self
                .spans
                .front_mut()
                .expect("converted PCM has a timeline span");
            let mut pcm = [0.0; MAX_CHANNELS];
            pcm[..channels].copy_from_slice(samples);
            let holding = self
                .overlap_start
                .is_some_and(|start| span.next_frame >= start)
                && self
                    .current
                    .as_ref()
                    .is_some_and(|(_, track)| span.playback == track.playback);
            span.next_frame += 1;
            let frame = Frame {
                pcm,
                epoch: self.epoch,
                track: span.track,
                playback: span.playback,
                end_frame: span.next_frame,
            };
            span.remaining -= 1;
            if span.remaining == 0 {
                self.spans.pop_front();
            }
            self.ready_cursor += channels;
            if let Some(frame) =
                self.overlap
                    .route(frame, holding, self.overlap_frames, self.crossfade.curve)
            {
                self.write_frame(slots, frame);
            }
        }
    }

    fn write_frame(&mut self, slots: &mut usize, frame: Frame) {
        self.pipeline
            .producer
            .push(frame)
            .expect("snapshot counts writable frames");
        *slots -= 1;
    }

    fn open_current(&mut self, index: TrackId) -> Result<Option<OpenTrack>> {
        let seek = self
            .restart
            .as_ref()
            .map_or(Duration::ZERO, |restart| restart.time);
        if seek == Duration::ZERO && self.prefetch.as_ref().is_some_and(|(id, _)| *id == index) {
            match take_open(&mut self.prefetch) {
                Ok(open) => return Ok(open),
                Err(error) => tracing::debug!(%error, "opening the upcoming track during playback"),
            }
        }

        let source = self
            .restart
            .as_ref()
            .and_then(|restart| restart.playback.as_ref())
            .map_or(&self.queue.items[&index].source, |playback| {
                &playback.source
            });
        if source.background_io() {
            if self.loading.as_ref().is_none_or(|(id, _)| *id != index) {
                self.loading = Some((
                    index,
                    spawn_open(Arc::clone(source), self.pipeline.spec, seek)?,
                ));
            }
            return take_open(&mut self.loading);
        }
        OpenTrack::open(Arc::clone(source), self.pipeline.spec, seek).map(Some)
    }

    fn sync_downloads(&mut self) {
        let Some(track) = self.current_track().filter(|_| !self.failed) else {
            self.current_download = None;
            self.next_download = None;
            return;
        };
        let active = self.active_source(track).cloned();
        if let Some(source) = active
            && !self
                .current_download
                .as_ref()
                .is_some_and(|slot| slot.matches(track, &source))
        {
            self.current_download = self
                .next_download
                .take()
                .filter(|slot| slot.matches(track, &source))
                .or_else(|| Some(DownloadSlot::start(track, source)));
        }
        let next = self.queue.successor(track).filter(|&next| next != track);
        if self.next_download.as_ref().is_some_and(|slot| {
            Some(slot.track) != next
                || !slot.matches(slot.track, &self.queue.items[&slot.track].source)
        }) {
            self.next_download = None;
        }
        // Keep the decoder warm-up for gapless playback. Bulk prefetch gets the
        // connection only after the current bulk transfer has finished.
        if self.next_download.is_none()
            && self
                .current_download
                .as_ref()
                .is_some_and(DownloadSlot::finished)
            && let Some(next) = next
            && self
                .prefetch
                .as_ref()
                .is_some_and(|(id, job)| *id == next && job.is_finished())
        {
            let source = Arc::clone(&self.queue.items[&next].source);
            self.next_download = Some(DownloadSlot::start(next, source));
        }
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

fn duration_frames(duration: Duration, rate: u32) -> u64 {
    ((duration.as_nanos() * u128::from(rate) + 500_000_000) / 1_000_000_000)
        .try_into()
        .unwrap_or(u64::MAX)
}

fn contiguous(first: &QueueItem, second: &QueueItem) -> bool {
    first
        .album
        .as_ref()
        .is_some_and(|album| !album.is_empty() && second.album.as_ref() == Some(album))
        && first
            .track_number
            .filter(|&number| number != 0)
            .and_then(|number| number.checked_add(1))
            .is_some_and(|number| second.track_number == Some(number))
}

fn spawn_open(
    source: Arc<dyn Source>,
    spec: AudioSpec,
    seek: Duration,
) -> Result<JoinHandle<Result<OpenTrack>>> {
    Ok(thread::Builder::new()
        .name("pp-audio-open".into())
        .spawn(move || OpenTrack::open(source, spec, seek))?)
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
