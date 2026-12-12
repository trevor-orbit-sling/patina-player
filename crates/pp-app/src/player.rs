//! One worker pumps pp-audio and serializes playback intents from the shell and MPRIS.
use crate::{App, Event};
use crate::{
    library::{self, Browse, Track, tracks_for_queue},
    prefs::{ShuffleSettings, Transcode},
    server::{Failure, blocking},
};
use pp_audio::{
    DeviceOutput, DeviceSelection, Player as Audio, PlayerEvent, Spectrum, StreamCache,
    StreamRequest,
};
use pp_library::local::SOURCE_ID;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, watch};

mod network;
mod undo;

const BUFFER_FRAMES: usize = 8192;
const MAX_SESSION_TRACKS: usize = 5_000;
const SESSION_CHECKPOINT: Duration = Duration::from_secs(10);
const WAVEFORM_TRACK_CACHE: usize = 128;

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub queue_id: String,
    pub track: Track,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl From<Repeat> for pp_audio::Repeat {
    fn from(repeat: Repeat) -> Self {
        match repeat {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    #[serde(skip)]
    pub renderer: Option<crate::cast::Device>,
    #[serde(skip)]
    pub receiver_buffering: bool,
    #[serde(skip)]
    pub receiver_needs_reload: bool,
    #[serde(skip)]
    pub status: Status,
    pub current: Option<QueueItem>,
    pub index: i64,
    pub position_secs: f64,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub queue_revision: u64,
    pub revision: u64,
    pub seek_revision: u64,
    pub stream: Option<pp_audio::StreamInfo>,
    pub seek_pending: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            renderer: None,
            receiver_buffering: false,
            receiver_needs_reload: false,
            status: Status::Stopped,
            current: None,
            index: -1,
            position_secs: 0.0,
            volume: 1.0,
            muted: false,
            shuffle: false,
            repeat: Repeat::Off,
            queue_revision: 0,
            revision: 0,
            seek_revision: 0,
            stream: None,
            seek_pending: false,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackPosition {
    pub queue_id: Option<String>,
    pub position_secs: f64,
    pub seek_revision: u64,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Snapshot {
    pub state: PlayerState,
    pub queue_len: usize,
    pub next_cover: Option<String>,
    pub output: Option<String>,
    pub stream_spec: Option<pp_audio::AudioSpec>,
    session_ids: Option<Arc<[String]>>,
}

impl Snapshot {
    fn checkpoint(&self, settings: &crate::settings::Settings) {
        let Some(ids) = self.session_ids.as_deref() else {
            return;
        };
        let index = self.state.index.max(0) as usize;
        let start = (index + 1).saturating_sub(MAX_SESSION_TRACKS);
        let end = (start + MAX_SESSION_TRACKS).min(ids.len());
        let _ = settings.set(
            "session.queue".into(),
            serde_json::json!({
                "ids": &ids[start..end],
                "index": index - start,
                "positionSecs": self.state.position_secs,
            }),
        );
    }
}

#[derive(Clone)]
pub(crate) struct PreparedTrack<M = Option<Media>> {
    audio: pp_audio::QueueItem,
    track: Track,
    media: M,
}

#[cfg(test)]
type Prepared = PreparedTrack<Media>;

// Only server entries carry URLs or credentials. The casting module looks up
// that projection, while the engine works with either kind of queue entry.
#[derive(Clone)]
struct Entry {
    playback: EntryData,
    media: Box<Media>,
}

impl std::ops::Deref for Entry {
    type Target = EntryData;

    fn deref(&self) -> &Self::Target {
        &self.playback
    }
}

#[derive(Clone)]
struct EntryData {
    public: QueueItem,
    audio: pp_audio::QueueItem,
}

#[derive(Clone)]
enum PlaybackEntry {
    Server(Entry),
    Local(EntryData),
}

impl PlaybackEntry {
    fn data_mut(&mut self) -> &mut EntryData {
        match self {
            Self::Server(entry) => &mut entry.playback,
            Self::Local(entry) => entry,
        }
    }
}

impl std::ops::Deref for PlaybackEntry {
    type Target = EntryData;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Server(entry) => &entry.playback,
            Self::Local(entry) => entry,
        }
    }
}

#[derive(Default)]
struct Entries(HashMap<pp_audio::TrackId, PlaybackEntry>);

impl Entries {
    fn get(&self, id: &pp_audio::TrackId) -> Option<&Entry> {
        match self.0.get(id)? {
            PlaybackEntry::Server(entry) => Some(entry),
            PlaybackEntry::Local(_) => None,
        }
    }
}

impl std::ops::Index<&pp_audio::TrackId> for Entries {
    type Output = EntryData;

    fn index(&self, id: &pp_audio::TrackId) -> &Self::Output {
        &self.0[id]
    }
}

#[derive(Clone)]
pub(crate) struct Media {
    server: String,
    client: pp_subsonic::Client,
    track_id: String,
    cache: StreamCache,
    original: StreamRequest,
    quality: Transcode,
}

impl Media {
    fn waveform_key(&self) -> String {
        if let Some(format) = self.quality.format.as_deref() {
            format!(
                "{}:{format}:{}",
                self.original.cache_key.trim_end_matches(":raw"),
                self.quality.max_bit_rate.unwrap_or_default()
            )
        } else {
            self.original.cache_key.clone()
        }
    }

    pub(crate) fn cached_waveform(&self) -> Option<pp_audio::Waveform> {
        self.cache.waveform(&self.waveform_key()).ok().flatten()
    }

    fn source(&self) -> pp_audio::StreamSource {
        let mut request = self.original.clone();
        if let Some(format) = self.quality.format.as_deref() {
            request.url = self
                .client
                .stream_url(&self.track_id, self.quality.max_bit_rate, Some(format))
                .as_url()
                .clone();
            request.cache_key = format!(
                "{}:{format}:{}",
                request.cache_key.trim_end_matches(":raw"),
                self.quality.max_bit_rate.unwrap_or_default()
            );
            request.extension = Some(format.into());
        }
        let activity = self.client.activity();
        let source = self
            .cache
            .source(request)
            .observe_requests(move |ok, elapsed| activity.record_stream(ok, elapsed));
        if self.quality.format.is_some() {
            source.without_ranges()
        } else {
            source
        }
    }
}

pub(crate) enum Intent {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
    Seek(f64),
    SetPosition(String, f64),
    Volume(f32),
    Mute(bool),
    Shuffle(bool),
    ApplyShuffle(Vec<String>, u64, Option<String>),
    Repeat(Repeat),
    #[cfg(test)]
    Replace(Vec<Prepared>, usize, bool),
    ReplaceTracks(Vec<PreparedTrack>, usize, bool),
    StartShuffle(Vec<PreparedTrack>, u64),
    InsertNext(Vec<PreparedTrack>),
    Append(Vec<PreparedTrack>, Option<String>),
    SessionAppend(Vec<PreparedTrack>, u64),
    GoTo(String),
    Move(String, Option<String>),
    Remove(String),
    QueueEdit(Option<String>, u64),
    UndoQueueEdit(u64),
    Clear,
    Output(DeviceSelection),
    Favourite(String, bool),
    /// ReplayGain mode, preamp and the fallback for untagged audio (Settings > Playback).
    Gain(pp_audio::ReplayGainSettings),
    /// Whether any progress bar is drawn as a waveform. When none is, analysis is skipped.
    WaveformAnalysis(bool),
    Quality(String, Transcode),
    ReloadQuality(String),
    /// Put last session's queue back, paused, at a row and a position (Settings > General).
    Restore(Vec<PreparedTrack>, usize, f64),
}

enum Request {
    WarmOutput,
    Route(
        Option<Box<crate::cast::Remote>>,
        oneshot::Sender<Result<(), Failure>>,
    ),
    StopCasting(oneshot::Sender<Result<(), Failure>>),
    Command(Intent, Option<oneshot::Sender<Result<(), Failure>>>),
    SaveProfile(
        String,
        pp_audio::DeviceProfile,
        oneshot::Sender<Result<(), Failure>>,
    ),
    Queue(oneshot::Sender<Vec<QueueItem>>),
    Waveform(String, oneshot::Sender<Option<Waveform>>),
}

#[derive(Clone)]
pub(crate) struct Control {
    tx: mpsc::Sender<Request>,
    view: watch::Receiver<Snapshot>,
    generation: Arc<AtomicU64>,
}

impl Control {
    pub fn start(
        spectrum: Spectrum,
        settings: Arc<crate::settings::Settings>,
        events: tokio::sync::broadcast::Sender<Event>,
        mirror: pp_library::Library,
    ) -> std::io::Result<Self> {
        let (history, plays) = mpsc::channel::<(String, String, bool)>();
        std::thread::Builder::new()
            .name("patina-play-history".into())
            .spawn(move || {
                while let Ok((server, track, qualified)) = plays.recv() {
                    let result = if qualified {
                        mirror.record_play(&server, &track)
                    } else {
                        mirror.record_start(&server, &track)
                    };
                    if let Err(error) = result {
                        tracing::warn!("could not record play: {error}");
                    }
                }
            })?;
        let (tx, rx) = mpsc::channel();
        let generation = Arc::new(AtomicU64::new(0));
        let worker_generation = generation.clone();
        let (view, snapshot) = watch::channel(Snapshot::default());
        std::thread::Builder::new()
            .name("patina-playback".into())
            .spawn(move || {
                let mut player = Playback {
                    profiles: read_profiles(&settings),
                    preferred_device: settings
                        .get("ui")
                        .and_then(|v| v["output"]["id"].as_str()?.parse().ok()),
                    spectrum,
                    history: Some(history),
                    ..Playback::default()
                };
                loop {
                    match rx.recv_timeout(Duration::from_millis(5)) {
                        Ok(Request::Route(remote, reply)) => {
                            player.undo = None;
                            let result = if remote.is_some()
                                && player.engine.as_ref().is_some_and(|engine| {
                                    engine
                                        .entries
                                        .0
                                        .values()
                                        .any(|entry| matches!(entry, PlaybackEntry::Local(_)))
                                }) {
                                Err(crate::cast::local_cast_unavailable())
                            } else {
                                player.route(remote.map(|remote| *remote))
                            };
                            player.publish(&settings, &events, &view);
                            let _ = reply.send(result);
                        }
                        Ok(Request::WarmOutput) => {
                            let _ = player.engine();
                        }
                        Ok(Request::Command(intent, reply)) => {
                            let stale = match &intent {
                                Intent::SessionAppend(_, expected)
                                | Intent::StartShuffle(_, expected) => {
                                    worker_generation.load(Ordering::SeqCst) != *expected
                                }
                                _ => false,
                            };
                            let result = if stale {
                                Err(Failure::new("queue", "The shuffle session changed."))
                            } else {
                                player.apply(intent)
                            };
                            player.publish(&settings, &events, &view);
                            if let Some(reply) = reply {
                                let _ = reply.send(result);
                            } else if let Err(error) = result {
                                let _ = events.send(Event::PlayerError(error));
                            }
                        }
                        Ok(Request::StopCasting(reply)) => {
                            player.undo = None;
                            let result = player.restore_local(true);
                            player.publish(&settings, &events, &view);
                            let _ = reply.send(result);
                        }
                        Ok(Request::SaveProfile(id, profile, reply)) => {
                            let result = player.save_profile(&settings, id, profile);
                            let _ = reply.send(result);
                        }
                        Ok(Request::Queue(reply)) => {
                            let _ = reply.send(player.queue());
                        }
                        Ok(Request::Waveform(queue_id, reply)) => {
                            let _ = reply.send(player.waveform(&queue_id));
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    if let Some(error) = player.pump() {
                        let _ = events.send(Event::PlayerError(error));
                    }
                    if player.dirty {
                        player.publish(&settings, &events, &view);
                    }
                    player.poll_waveform(&events);
                }
            })?;
        Ok(Self {
            tx,
            view: snapshot,
            generation,
        })
    }

    pub(crate) async fn route(&self, remote: Option<crate::cast::Remote>) -> Result<(), Failure> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(Request::Route(remote.map(Box::new), reply))
            .map_err(|_| stopped())?;
        receiver.await.map_err(|_| stopped())?
    }

    pub(crate) async fn stop_casting(&self) -> Result<(), Failure> {
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(Request::StopCasting(reply))
            .map_err(|_| stopped())?;
        receiver.await.map_err(|_| stopped())?
    }

    pub fn view(&self) -> watch::Receiver<Snapshot> {
        self.view.clone()
    }

    pub fn checkpoint(&self, settings: &crate::settings::Settings) {
        self.view.borrow().checkpoint(settings);
    }

    pub async fn clear(&self) -> Result<(), Failure> {
        self.request(Intent::Clear).await
    }

    pub fn post(&self, intent: Intent) {
        let _ = self.tx.send(Request::Command(intent, None));
    }

    pub(crate) async fn request(&self, intent: Intent) -> Result<(), Failure> {
        if matches!(
            intent,
            Intent::ReplaceTracks(..)
                | Intent::Restore(..)
                | Intent::Clear
                | Intent::QueueEdit(None, _)
                | Intent::Shuffle(..)
                | Intent::ApplyShuffle(..)
        ) {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        let (reply, receiver) = oneshot::channel();
        self.tx
            .send(Request::Command(intent, Some(reply)))
            .map_err(|_| stopped())?;
        receiver.await.map_err(|_| stopped())?
    }

    async fn queue(&self) -> Result<Vec<QueueItem>, Failure> {
        let (reply, receiver) = oneshot::channel();
        self.tx.send(Request::Queue(reply)).map_err(|_| stopped())?;
        receiver.await.map_err(|_| stopped())
    }
}

/// Open the audio backend and range cache off the UI thread while the user browses.
pub(crate) fn warm(app: &App) {
    let _ = app.core.control.tx.send(Request::WarmOutput);
    let app = app.clone();
    tokio::spawn(async move {
        let _ = app.core.audio_cache.get().await;
    });
}

fn stopped() -> Failure {
    Failure::new("player", "The playback worker stopped.")
}

pub(crate) struct AudioCache {
    directory: PathBuf,
    limit: u64,
    cache: tokio::sync::OnceCell<StreamCache>,
}

impl AudioCache {
    /// `limit_mb` comes from Settings > General.
    pub fn new(directory: PathBuf, limit_mb: u32) -> Self {
        Self {
            limit: u64::from(limit_mb) * 1024 * 1024,
            directory: directory.join("audio"),
            cache: tokio::sync::OnceCell::new(),
        }
    }

    pub(crate) async fn get(&self) -> Result<&StreamCache, Failure> {
        self.cache
            .get_or_try_init(|| {
                let dir = self.directory.clone();
                let limit = self.limit;
                blocking(move || {
                    StreamCache::new(dir, limit)
                        .map_err(|_| Failure::new("audio-cache", "Could not open the audio cache."))
                })
            })
            .await
    }
}

struct Engine {
    audio: Audio,
    output: Option<DeviceOutput>,
    events: mpsc::Receiver<PlayerEvent>,
    state: pp_audio::PlayerState,
    entries: Entries,
    history: Option<mpsc::Sender<(String, String, bool)>>,
}

impl Engine {
    fn open(selection: DeviceSelection, spectrum: Spectrum) -> Result<Self, Failure> {
        let (audio, output) = DeviceOutput::open_with_spectrum(BUFFER_FRAMES, selection, spectrum)
            .map_err(output_error)?;
        output.play().map_err(output_error)?;
        Ok(Self::new(audio, Some(output)))
    }

    fn new(mut audio: Audio, output: Option<DeviceOutput>) -> Self {
        audio.set_transport_fades(pp_audio::TransportFades {
            seek_ms: 12,
            ..Default::default()
        });
        let events = audio.events();
        Self {
            audio,
            output,
            events,
            state: pp_audio::PlayerState::Idle,
            entries: Entries::default(),
            history: None,
        }
    }

    fn id_for(&self, queue_id: &str) -> Option<pp_audio::TrackId> {
        self.entries
            .0
            .iter()
            .find_map(|(&id, entry)| (entry.public.queue_id == queue_id).then_some(id))
    }

    fn map_entries(&mut self, ids: Vec<pp_audio::TrackId>, entries: Vec<PlaybackEntry>) {
        self.entries.0.extend(ids.into_iter().zip(entries));
    }

    // pp-audio starts replacements at the first item. Rebind its IDs and move the selected row
    // back into place while the decoder's restart is still pending. Queue IDs exposed to the UI
    // stay stable, including duplicate songs and rows before the playhead.
    fn restart(&mut self, mut entries: Vec<PlaybackEntry>, index: usize, paused: bool) {
        if index > 0 {
            let selected = entries.remove(index);
            entries.insert(0, selected);
        }
        let ids = self
            .audio
            .play_now(entries.iter().map(|entry| entry.audio.clone()));
        self.entries.0.clear();
        self.map_entries(ids, entries);
        if index > 0 {
            self.audio.move_track(0, index);
        }
        self.audio.set_paused(paused);
    }

    fn ordered(&self) -> Vec<PlaybackEntry> {
        self.audio
            .queue()
            .tracks
            .into_iter()
            .filter_map(|id| self.entries.0.get(&id).cloned())
            .collect()
    }

    fn drain(&mut self) -> (bool, Option<Failure>) {
        let mut changed = false;
        let mut error = None;
        for event in self.events.try_iter() {
            match event {
                PlayerEvent::State(state) => {
                    tracing::info!(?state, "playback state changed");
                    self.state = state;
                    changed = true;
                }
                PlayerEvent::Position(_)
                | PlayerEvent::QueueChanged(_)
                | PlayerEvent::TrackChanged(_)
                | PlayerEvent::OutputChanged(_) => changed = true,
                PlayerEvent::SeekFailed(_) => {
                    error = Some(Failure::new(
                        "seek",
                        "Could not open audio at that position.",
                    ));
                }
                PlayerEvent::Error(_) if error.is_none() => {
                    error = Some(Failure::new(
                        "audio",
                        "Playback encountered an audio error.",
                    ))
                }
                PlayerEvent::Played(id) | PlayerEvent::NowPlaying(id) => {
                    if let (Some(history), Some(entry)) = (&self.history, self.entries.0.get(&id)) {
                        let _ = history.send((
                            match entry {
                                PlaybackEntry::Server(entry) => entry.media.server.clone(),
                                PlaybackEntry::Local(_) => SOURCE_ID.into(),
                            },
                            entry.public.track.id.clone(),
                            matches!(event, PlayerEvent::Played(_)),
                        ));
                    }
                }
                // Server writes are never dispatched.
                _ => {}
            }
        }
        (changed, error)
    }
}

#[derive(Default)]
struct Playback {
    history: Option<mpsc::Sender<(String, String, bool)>>,
    profiles: HashMap<String, pp_audio::DeviceProfile>,
    preferred_device: Option<pp_audio::DeviceId>,
    engine: Option<Engine>,
    remote: Option<crate::cast::Remote>,
    remote_status: Status,
    spectrum: Spectrum,
    view: PlayerState,
    order: Vec<String>,
    // Kept only during shuffle so the original order survives a manual track jump.
    unshuffled: Option<Vec<String>>,
    undo: Option<undo::QueueEdit>,
    serial: u64,
    dirty: bool,
    stopped: bool,
    gain: pp_audio::ReplayGainSettings,
    /// Off when every progress bar is drawn plainly (Settings > Appearance): nothing is analysed.
    no_waveform: bool,
    last_checkpoint: Option<Instant>,
    waveform_track: Option<pp_audio::TrackId>,
    waveform_source: Option<Arc<dyn pp_audio::Source>>,
    waveform_ready: bool,
    waveform_checked: Option<Instant>,
    waveform_by_track: HashMap<String, Waveform>,
    waveform_order: VecDeque<String>,
}

const PROFILES: &str = "audio.deviceProfiles";

fn read_profiles(settings: &crate::settings::Settings) -> HashMap<String, pp_audio::DeviceProfile> {
    let mut profiles = HashMap::new();
    if let Some(serde_json::Value::Object(values)) = settings.get(PROFILES) {
        for (id, value) in values {
            if (id.is_empty() || id.parse::<pp_audio::DeviceId>().is_ok())
                && let Ok(profile) = serde_json::from_value::<pp_audio::DeviceProfile>(value)
                && profile.dsp.validate().is_ok()
            {
                profiles.insert(id, profile);
            }
        }
    }
    profiles
}

fn base_profile() -> pp_audio::DeviceProfile {
    let mut p = pp_audio::DeviceProfile::default();
    p.transport_fades.seek_ms = 12;
    p
}

fn apply_profile(
    audio: &mut Audio,
    id: &str,
    mut profile: pp_audio::DeviceProfile,
    gain: pp_audio::ReplayGainMode,
) -> Result<(), Failure> {
    let result = if id.is_empty() {
        profile.replay_gain = gain;
        audio.set_default_profile(profile)
    } else {
        let id = id
            .parse()
            .map_err(|_| Failure::new("output", "Invalid output device ID."))?;
        audio.set_device_profile(id, profile)
    };
    result.map_err(|e| Failure::new("profile", e.to_string()))
}

impl Playback {
    fn save_profile(
        &mut self,
        settings: &crate::settings::Settings,
        id: String,
        profile: pp_audio::DeviceProfile,
    ) -> Result<(), Failure> {
        profile
            .dsp
            .validate()
            .map_err(|e| Failure::new("profile", e.to_string()))?;
        if !id.is_empty() && id.parse::<pp_audio::DeviceId>().is_err() {
            return Err(Failure::new("output", "Invalid output device ID."));
        }
        let mut next = self.profiles.clone();
        next.insert(id.clone(), profile.clone());
        settings.set(
            PROFILES.into(),
            serde_json::to_value(&next).map_err(|e| Failure::new("profile", e.to_string()))?,
        )?;
        self.profiles = next;
        if let Some(engine) = &mut self.engine {
            apply_profile(&mut engine.audio, &id, profile, self.gain.mode)?;
        }
        Ok(())
    }
    fn open_engine(&self, selection: DeviceSelection) -> Result<Engine, Failure> {
        let mut engine = Engine::open(selection, self.spectrum.clone())?;
        self.configure_engine(&mut engine)?;
        Ok(engine)
    }

    fn configure_engine(&self, engine: &mut Engine) -> Result<(), Failure> {
        engine.history = self.history.clone();
        engine.audio.set_paused(true);
        engine.audio.set_volume(self.view.volume);
        engine.audio.set_muted(self.view.muted);
        engine.audio.set_repeat(self.view.repeat.into());
        for (id, profile) in &self.profiles {
            apply_profile(&mut engine.audio, id, profile.clone(), self.gain.mode)?;
        }
        engine.audio.set_replay_gain(self.gain);
        engine.audio.set_waveform_analysis(!self.no_waveform);
        Ok(())
    }

    fn engine(&mut self) -> Result<&mut Engine, Failure> {
        if self.engine.is_none() {
            self.engine = Some(match self.preferred_device.as_ref() {
                Some(id) => self
                    .open_engine(DeviceSelection::Device(id.clone()))
                    .or_else(|_| self.open_engine(DeviceSelection::SystemDefault))?,
                None => self.open_engine(DeviceSelection::SystemDefault)?,
            });
        }
        Ok(self.engine.as_mut().expect("opened engine"))
    }

    fn entries(&mut self, tracks: Vec<PreparedTrack>) -> Vec<PlaybackEntry> {
        tracks
            .into_iter()
            .map(|prepared| {
                self.serial += 1;
                let playback = EntryData {
                    public: QueueItem {
                        queue_id: self.serial.to_string(),
                        track: prepared.track,
                    },
                    audio: prepared.audio,
                };
                match prepared.media {
                    Some(media) => PlaybackEntry::Server(Entry {
                        playback,
                        media: Box::new(media),
                    }),
                    None => PlaybackEntry::Local(playback),
                }
            })
            .collect()
    }

    fn queue(&self) -> Vec<QueueItem> {
        self.engine.as_ref().map_or_else(Vec::new, |engine| {
            engine
                .audio
                .queue()
                .tracks
                .iter()
                .map(|id| engine.entries[id].public.clone())
                .collect()
        })
    }

    fn apply(&mut self, intent: Intent) -> Result<(), Failure> {
        if let Some(result) = self.apply_remote(&intent) {
            return result;
        }
        use Intent::*;
        match intent {
            Play => self.resume()?,
            Pause => {
                if let Some(engine) = &mut self.engine {
                    engine.audio.set_paused(true);
                }
            }
            Toggle => {
                if self.view.status == Status::Playing {
                    self.apply(Pause)?;
                } else {
                    self.resume()?;
                }
            }
            Stop => {
                self.stopped = true;
                if let Some(engine) = &mut self.engine {
                    let entries = engine.ordered();
                    if !entries.is_empty() {
                        let index = self.view.index.max(0) as usize;
                        engine.restart(entries, index, true);
                        self.view.position_secs = 0.0;
                    }
                }
            }
            Next => self.step(1),
            Previous if self.view.position_secs > 3.0 => self.seek(0.0)?,
            Previous => self.step(-1),
            Seek(secs) => self.seek(secs)?,
            SetPosition(queue_id, secs) => {
                if self.engine.as_ref().is_some_and(|engine| {
                    engine
                        .audio
                        .queue()
                        .current
                        .and_then(|id| engine.entries.0.get(&id))
                        .is_some_and(|row| row.public.queue_id == queue_id)
                }) {
                    self.seek(secs)?;
                }
            }
            Volume(volume) => {
                if !volume.is_finite() {
                    return Err(Failure::new("volume", "Volume must be a finite number."));
                }
                self.view.volume = volume.clamp(0.0, 1.0);
                if let Some(engine) = &self.engine {
                    engine.audio.set_volume(self.view.volume);
                }
            }
            Mute(muted) => {
                self.view.muted = muted;
                if let Some(engine) = &self.engine {
                    engine.audio.set_muted(muted);
                }
            }
            Shuffle(shuffle) => self.shuffle(shuffle),
            ApplyShuffle(order, revision, current) => {
                if revision != self.view.queue_revision
                    || self.view.current.as_ref().map(|row| &row.queue_id) != current.as_ref()
                {
                    return Err(Failure::new(
                        "queue",
                        "The queue changed. Try shuffle again.",
                    ));
                }
                self.apply_shuffle_order(order)?;
            }
            Repeat(repeat) => {
                self.view.repeat = repeat;
                if let Some(engine) = &mut self.engine {
                    engine.audio.set_repeat(repeat.into());
                }
            }
            #[cfg(test)]
            Replace(tracks, index, shuffled) => {
                return self.apply(ReplaceTracks(
                    tracks
                        .into_iter()
                        .map(
                            |PreparedTrack {
                                 audio,
                                 track,
                                 media,
                             }| PreparedTrack {
                                audio,
                                track,
                                media: Some(media),
                            },
                        )
                        .collect(),
                    index,
                    shuffled,
                ));
            }
            ReplaceTracks(tracks, index, already_shuffled) => {
                if tracks.is_empty() {
                    return self.apply(Clear);
                }
                if index >= tracks.len() {
                    return Err(Failure::new(
                        "queue",
                        "Select a track within the new queue.",
                    ));
                }
                let entries = self.entries(tracks);
                let original = self.view.shuffle.then(|| queue_ids(&entries));
                let shuffle = self.view.shuffle && !already_shuffled;
                let engine = self.engine()?;
                engine.audio.set_shuffle(pp_audio::Shuffle::Off);
                engine.restart(entries, index, false);
                if shuffle {
                    engine.audio.set_shuffle(pp_audio::Shuffle::AvoidSameArtist);
                }
                self.unshuffled = original;
                self.stopped = false;
                self.remote_play_on_change()?;
            }
            StartShuffle(tracks, _) => return self.apply(ReplaceTracks(tracks, 0, true)),
            InsertNext(tracks) => self.insert(tracks, true, None)?,
            Append(tracks, before) => self.insert(tracks, false, before.as_deref())?,
            SessionAppend(tracks, _) => self.insert(tracks, false, None)?,
            GoTo(queue_id) => {
                if let Some(index) = self.order.iter().position(|id| id == &queue_id) {
                    self.restart_at(index, false);
                    self.stopped = false;
                    self.remote_play_on_change()?;
                } else {
                    return Err(missing());
                }
            }
            Move(queue_id, before) => {
                let Some(from) = self.order.iter().position(|id| id == &queue_id) else {
                    return Err(missing());
                };
                let Some(engine) = &mut self.engine else {
                    return Err(missing());
                };
                let target = before
                    .as_ref()
                    .and_then(|before| self.order.iter().position(|id| id == before))
                    .unwrap_or(self.order.len());
                let to = target - usize::from(target > from);
                if engine.audio.move_track(from, to)
                    && let Some(original) = &mut self.unshuffled
                {
                    let order = engine.ordered();
                    original.retain(|id| id != &queue_id);
                    let before = order.get(to + 1).map(|entry| &entry.public.queue_id);
                    insert_before(original, [queue_id], before);
                }
            }
            QueueEdit(id, revision) => self.edit_queue(id, revision)?,
            UndoQueueEdit(revision) => self.undo_queue_edit(revision)?,
            Remove(queue_id) => {
                let Some(engine) = &mut self.engine else {
                    return Err(missing());
                };
                let id = engine.id_for(&queue_id).ok_or_else(missing)?;
                engine.audio.remove(id);
                engine.entries.0.remove(&id);
                if let Some(original) = &mut self.unshuffled {
                    original.retain(|id| id != &queue_id);
                }
            }
            Clear => {
                self.undo = None;
                self.remote_status = Status::Stopped;
                self.view.position_secs = 0.0;
                if let Some(engine) = &mut self.engine {
                    engine.audio.clear();
                    engine.audio.set_paused(true);
                    engine.entries.0.clear();
                }
                self.unshuffled = None;
                self.stopped = false;
            }
            Gain(settings) => {
                self.gain = settings;
                if let Some(engine) = &mut self.engine {
                    engine.audio.set_replay_gain(settings);
                }
            }
            WaveformAnalysis(enabled) => {
                self.no_waveform = !enabled;
                // Look again: a waveform that was not wanted a moment ago is now.
                self.waveform_ready = false;
                if let Some(engine) = &mut self.engine {
                    // The stream cache starts analysis by itself when a download completes: tell it
                    // first, so the player's request for the current track is not refused.
                    if let Some(PlaybackEntry::Server(entry)) = engine.entries.0.values().next() {
                        entry.media.cache.set_waveform_analysis(enabled);
                    }
                    engine.audio.set_waveform_analysis(enabled);
                }
            }
            Quality(server, quality) => {
                if let Some(engine) = &mut self.engine {
                    let mut sources = HashMap::new();
                    for (&id, entry) in &mut engine.entries.0 {
                        if let PlaybackEntry::Server(entry) = entry
                            && entry.media.server == server
                            && entry.media.quality != quality
                        {
                            entry.media.quality = quality.clone();
                            entry.playback.audio.source = Arc::new(entry.media.source());
                            sources.insert(id, Arc::clone(&entry.audio.source));
                        }
                    }
                    if !sources.is_empty() {
                        engine.audio.update_sources(sources);
                    }
                }
            }
            ReloadQuality(queue_id) => {
                if self.remote_reload_quality(&queue_id)? {
                    return Ok(());
                }
                if let Some(engine) = &mut self.engine
                    && engine
                        .audio
                        .current_track()
                        .and_then(|id| engine.entries.0.get(&id))
                        .is_some_and(|entry| entry.public.queue_id == queue_id)
                    && let Some(position) = engine.audio.reload_source().map_err(|_| {
                        Failure::new("quality", "Could not switch the playing track’s quality.")
                    })?
                {
                    self.view.position_secs = position.as_secs_f64();
                    self.view.seek_revision += 1;
                }
            }
            Restore(tracks, index, position) => {
                if tracks.is_empty() || index >= tracks.len() {
                    return Ok(());
                }
                let entries = self.entries(tracks);
                let engine = self.engine()?;
                engine.audio.set_shuffle(pp_audio::Shuffle::Off);
                engine.restart(entries, index, true);
                self.unshuffled = None;
                self.stopped = false;
                self.pump();
                if position > 0.0 {
                    self.seek(position)?;
                }
            }
            Output(selection) => {
                let preferred_device = match &selection {
                    DeviceSelection::Device(id) => Some(id.clone()),
                    DeviceSelection::SystemDefault => None,
                };
                if let Some(engine) = &mut self.engine {
                    if let Some(output) = &mut engine.output {
                        output
                            .select(&mut engine.audio, selection)
                            .map_err(output_error)?;
                    } else if self.remote.is_none() {
                        engine.output = Some(
                            DeviceOutput::attach(
                                &mut engine.audio,
                                selection,
                                self.spectrum.clone(),
                            )
                            .map_err(output_error)?,
                        );
                    }
                } else {
                    self.engine = Some(self.open_engine(selection)?);
                }
                self.preferred_device = preferred_device;
            }
            Favourite(track_id, favourite) => {
                if let Some(engine) = &mut self.engine {
                    let mut changed = false;
                    for entry in engine
                        .entries
                        .0
                        .values_mut()
                        .filter(|entry| entry.public.track.id == track_id)
                    {
                        changed |= entry.public.track.favourite != favourite;
                        entry.data_mut().public.track.favourite = favourite;
                    }
                    self.view.queue_revision += u64::from(changed);
                }
            }
        }
        Ok(())
    }

    fn insert(
        &mut self,
        tracks: Vec<PreparedTrack>,
        next: bool,
        before: Option<&str>,
    ) -> Result<(), Failure> {
        if tracks.is_empty() {
            return Ok(());
        }
        let entries = self.entries(tracks);
        let new_keys = queue_ids(&entries);
        let shuffle = self.view.shuffle;
        let empty = self.order.is_empty();
        let index = before
            .and_then(|row| self.order.iter().position(|id| id == row))
            .unwrap_or(self.order.len());
        let engine = self.engine()?;
        if empty {
            engine.audio.set_paused(true);
        }
        let ids = if next {
            engine
                .audio
                .play_next(entries.iter().map(|entry| entry.audio.clone()))
        } else {
            entries
                .iter()
                .enumerate()
                .map(|(offset, entry)| engine.audio.insert(index + offset, entry.audio.clone()))
                .collect()
        };
        engine.map_entries(ids, entries);
        let order = engine.ordered();
        if let Some(original) = &mut self.unshuffled {
            let before = order
                .iter()
                .skip_while(|entry| entry.public.queue_id != new_keys[0])
                .nth(new_keys.len())
                .map(|entry| &entry.public.queue_id);
            insert_before(original, new_keys, before);
        } else if shuffle {
            self.unshuffled = Some(queue_ids(&order));
        }
        Ok(())
    }

    fn apply_shuffle_order(&mut self, selected: Vec<String>) -> Result<(), Failure> {
        let Some(engine) = &mut self.engine else {
            self.view.shuffle = true;
            return Ok(());
        };
        let snapshot = engine.audio.queue();
        let start = snapshot
            .current
            .and_then(|id| snapshot.tracks.iter().position(|v| *v == id))
            .map_or(0, |i| i + 1);
        let mut ids = queue_ids(&engine.ordered());
        self.unshuffled = Some(ids.clone());
        engine.audio.set_shuffle(pp_audio::Shuffle::Off);
        // Remove filtered upcoming rows, retaining the current track and anything already played.
        for id in ids[start..]
            .iter()
            .filter(|id| !selected.contains(id))
            .cloned()
            .collect::<Vec<_>>()
        {
            if let Some(track) = engine.id_for(&id) {
                engine.audio.remove(track);
                engine.entries.0.remove(&track);
            }
        }
        ids.retain(|id| engine.id_for(id).is_some());
        for (offset, id) in selected.iter().enumerate() {
            let target = start + offset;
            if let Some(from) = ids.iter().position(|v| v == id)
                && from != target
            {
                engine.audio.move_track(from, target);
                let row = ids.remove(from);
                ids.insert(target, row);
            }
        }
        self.view.shuffle = true;
        Ok(())
    }

    fn shuffle(&mut self, shuffle: bool) {
        if self.view.shuffle == shuffle {
            return;
        }
        self.view.shuffle = shuffle;
        let Some(engine) = &mut self.engine else {
            return;
        };
        if shuffle {
            self.unshuffled = Some(queue_ids(&engine.ordered()));
            engine.audio.set_shuffle(pp_audio::Shuffle::AvoidSameArtist);
        } else {
            engine.audio.set_shuffle(pp_audio::Shuffle::Off);
            if let Some(original) = self.unshuffled.take() {
                let mut current = queue_ids(&engine.ordered());
                let surviving: Vec<_> = original.iter().filter(|id| current.contains(id)).collect();
                for (index, id) in surviving.into_iter().enumerate() {
                    if current.get(index) != Some(id)
                        && let Some(from) = current.iter().position(|key| key == id)
                    {
                        engine.audio.move_track(from, index);
                        current.remove(from);
                        current.insert(index, id.clone());
                    }
                }
            }
        }
    }

    fn resume(&mut self) -> Result<(), Failure> {
        self.stopped = false;
        if self.remote.is_none() {
            self.attach_hardware()?;
        }
        let Some(engine) = &mut self.engine else {
            return Ok(());
        };
        if matches!(
            engine.state,
            pp_audio::PlayerState::Ended | pp_audio::PlayerState::Failed
        ) {
            self.restart_at(self.view.index.max(0) as usize, false);
        } else {
            engine.audio.set_paused(false);
        }
        Ok(())
    }

    fn seek(&mut self, seconds: f64) -> Result<(), Failure> {
        if let Some(engine) = &mut self.engine {
            let duration = engine
                .audio
                .queue()
                .current
                .and_then(|id| engine.entries.0.get(&id))
                .map_or(0.0, |entry| entry.public.track.duration_secs as f64);
            if !seconds.is_finite() {
                return Err(Failure::new("seek", "Choose a finite playback position."));
            }
            let seconds = seconds.max(0.0);
            let target = if duration > 0.0 {
                seconds.min(duration - 0.001)
            } else {
                seconds
            };
            let time = Duration::try_from_secs_f64(target)
                .map_err(|_| Failure::new("seek", "The playback position is out of range."))?;
            engine
                .audio
                .seek(time)
                .map_err(|_| Failure::new("seek", "That position is not available yet."))?;
            self.view.position_secs = target;
            self.view.seek_revision += 1;
        }
        Ok(())
    }

    fn step(&mut self, delta: i64) {
        let count = self.order.len() as i64;
        if count == 0 {
            return;
        }
        let to = self.view.index.max(0) + delta;
        let paused = self.view.status != Status::Playing;
        if (0..count).contains(&to) {
            self.restart_at(to as usize, paused);
            self.flush_remote_pcm();
        } else if self.view.repeat == Repeat::All {
            self.restart_at(to.rem_euclid(count) as usize, paused);
            self.flush_remote_pcm();
        }
    }

    fn restart_at(&mut self, index: usize, paused: bool) {
        if let Some(engine) = &mut self.engine {
            let entries = engine.ordered();
            if index < entries.len() {
                engine.restart(entries, index, paused);
                self.view.position_secs = 0.0;
                if let Some(remote) = &mut self.remote {
                    remote.loaded = None;
                }
            }
        }
    }

    fn waveform(&mut self, queue_id: &str) -> Option<Waveform> {
        if self.no_waveform {
            return None;
        }
        let (cache_key, waveform) = {
            let engine = self.engine.as_ref()?;
            let id = engine.audio.current_track().or_else(|| {
                self.view
                    .current
                    .as_ref()
                    .and_then(|row| engine.id_for(&row.queue_id))
            })?;
            let entry = engine.entries.0.get(&id)?;
            if entry.public.queue_id != queue_id {
                return None;
            }
            let cache_key = match entry {
                PlaybackEntry::Server(entry) => {
                    format!("{}\0{}", entry.media.server, entry.public.track.id)
                }
                PlaybackEntry::Local(entry) => format!("local\0{}", entry.public.track.id),
            };
            if let Some(waveform) = self.waveform_by_track.get(&cache_key).cloned() {
                self.waveform_order.retain(|key| key != &cache_key);
                self.waveform_order.push_back(cache_key);
                return Some(waveform);
            }
            let waveform = match entry {
                PlaybackEntry::Server(entry) if self.remote.is_some() => {
                    entry.media.cached_waveform().map(Waveform::from)
                }
                _ => engine.audio.waveform(id).ok().flatten().map(Waveform::from),
            };
            (cache_key, waveform)
        };
        if let Some(waveform) = &waveform {
            self.waveform_by_track
                .insert(cache_key.clone(), waveform.clone());
            self.waveform_order.retain(|key| key != &cache_key);
            self.waveform_order.push_back(cache_key);
            while self.waveform_order.len() > WAVEFORM_TRACK_CACHE {
                if let Some(expired) = self.waveform_order.pop_front() {
                    self.waveform_by_track.remove(&expired);
                }
            }
        }
        waveform
    }

    fn poll_waveform(&mut self, events: &tokio::sync::broadcast::Sender<Event>) {
        if self
            .waveform_checked
            .is_some_and(|since| since.elapsed() < Duration::from_millis(120))
        {
            return;
        }
        self.waveform_checked = Some(Instant::now());
        let Some(engine) = &self.engine else { return };
        let id = engine.audio.current_track().or_else(|| {
            self.view
                .current
                .as_ref()
                .and_then(|row| engine.id_for(&row.queue_id))
        });
        let source = engine.audio.current_source();
        let changed = self.waveform_track != id
            || matches!((&self.waveform_source, source), (Some(old), Some(new)) if !Arc::ptr_eq(old, new));
        self.waveform_track = id;
        if changed {
            self.waveform_source = source.cloned();
        }
        if changed {
            self.waveform_ready = false;
        }
        let Some(queue_id) = id
            .and_then(|id| engine.entries.0.get(&id))
            .map(|entry| entry.public.queue_id.clone())
        else {
            return;
        };
        if !self.waveform_ready {
            let waveform = self.waveform(&queue_id);
            self.waveform_ready = waveform.is_some();
            if changed || self.waveform_ready {
                let _ = events.send(Event::PlayerWaveform(WaveformUpdate { queue_id, waveform }));
            }
        }
    }

    fn pump(&mut self) -> Option<Failure> {
        if self.undo.as_ref().is_some_and(undo::QueueEdit::expired) {
            self.undo = None;
        }
        if self.remote.is_some() {
            if let Err(error) = self.pump_remote() {
                return Some(self.recover_local(error));
            }
            if self
                .remote
                .as_ref()
                .is_some_and(|remote| remote.input == pp_cast::Input::MediaUrl)
            {
                return None;
            }
        }
        let engine = self.engine.as_mut()?;
        // The decoder reports a failure once through its event stream.
        if let Some(output) = &mut engine.output {
            let _ = output.pump(&mut engine.audio);
        } else if self.remote.is_some() {
            let _ = engine.audio.pump();
        }
        let (changed, error) = engine.drain();
        self.dirty |= changed || engine.audio.seek_pending() != self.view.seek_pending;
        error
    }

    fn publish(
        &mut self,
        settings: &crate::settings::Settings,
        events: &tokio::sync::broadcast::Sender<Event>,
        sender: &watch::Sender<Snapshot>,
    ) {
        self.dirty = false;
        if let Err(error) = self.load_remote() {
            let _ = events.send(Event::PlayerError(self.recover_local(error)));
        }
        let cast_url = self
            .remote
            .as_ref()
            .is_some_and(|remote| remote.input == pp_cast::Input::MediaUrl);
        let mut next_cover = None;
        if let Some(engine) = &mut self.engine {
            let (_, error) = engine.drain();
            if let Some(error) = error {
                let _ = events.send(Event::PlayerError(error));
            }
            let queue = engine.audio.queue();
            let order: Vec<_> = queue
                .tracks
                .iter()
                .map(|id| engine.entries[id].public.queue_id.clone())
                .collect();
            if order != self.order {
                self.view.queue_revision += 1;
                if self
                    .undo
                    .as_ref()
                    .is_some_and(|edit| edit.revision != self.view.queue_revision)
                {
                    self.undo = None;
                }
                self.order = order;
            }
            self.view.index = queue
                .current
                .and_then(|id| queue.tracks.iter().position(|track| *track == id))
                .map_or(-1, |i| i as i64);
            let current = queue
                .current
                .and_then(|id| engine.entries.0.get(&id).map(|entry| entry.public.clone()));
            if !cast_url {
                if let Some(position) = engine
                    .audio
                    .position()
                    .filter(|pos| Some(pos.track) == queue.current)
                {
                    self.view.position_secs = position.time().as_secs_f64();
                } else if sender.borrow().state.seek_revision == self.view.seek_revision
                    && current.as_ref().map(|row| &row.queue_id)
                        != self.view.current.as_ref().map(|row| &row.queue_id)
                {
                    self.view.position_secs = 0.0;
                }
            }
            self.view.current = current;
            self.view.stream = (!cast_url).then(|| engine.audio.stream_info()).flatten();
            self.view.seek_pending = !cast_url && engine.audio.seek_pending();
            self.view.status = match engine.state {
                _ if cast_url => self.remote_status,
                _ if self.stopped => Status::Stopped,
                pp_audio::PlayerState::Playing | pp_audio::PlayerState::Buffering => {
                    Status::Playing
                }
                pp_audio::PlayerState::Paused => Status::Paused,
                _ => Status::Stopped,
            };
            let next_index = self.view.index + 1;
            let next_id = match self.view.repeat {
                Repeat::One => queue.current,
                Repeat::All if next_index as usize == queue.tracks.len() => {
                    queue.tracks.first().copied()
                }
                _ => queue.tracks.get(next_index as usize).copied(),
            };
            next_cover = next_id.and_then(|id| engine.entries[&id].public.track.cover_id.clone());
        }
        let old = sender.borrow();
        if old.state.status != self.view.status {
            self.spectrum
                .set_playing(self.view.status == Status::Playing);
        }
        let queue_changed = old.state.queue_revision != self.view.queue_revision;
        let session_ids = if queue_changed {
            Some(self.queue().into_iter().map(|row| row.track.id).collect())
        } else {
            old.session_ids.clone()
        };
        let mut snapshot = Snapshot {
            state: self.view.clone(),
            queue_len: self.order.len(),
            next_cover,
            stream_spec: self
                .engine
                .as_ref()
                .and_then(|engine| engine.audio.stream_spec()),
            output: self
                .view
                .renderer
                .as_ref()
                .map(|device| device.name.clone())
                .or_else(|| {
                    self.engine
                        .as_ref()?
                        .output
                        .as_ref()
                        .map(|output| output.description().to_owned())
                }),
            session_ids,
        };
        if *old == snapshot {
            return;
        }
        let queue_id = self.view.current.as_ref().map(|row| &row.queue_id);
        let track_changed = old.state.current.as_ref().map(|row| &row.queue_id) != queue_id;
        let seek_changed = old.state.seek_revision != self.view.seek_revision;
        let position_changed =
            old.state.position_secs != self.view.position_secs || track_changed || seek_changed;
        let checkpoint = queue_changed
            || track_changed
            || seek_changed
            || old.state.status != self.view.status
            || (position_changed
                && self
                    .last_checkpoint
                    .is_none_or(|at| at.elapsed() >= SESSION_CHECKPOINT));
        drop(old);
        self.view.revision += 1;
        snapshot.state.revision = self.view.revision;
        sender.send_replace(snapshot);
        if checkpoint {
            sender.borrow().checkpoint(settings);
            self.last_checkpoint = Some(Instant::now());
        }
        if queue_changed {
            let _ = events.send(Event::PlayerQueue(self.view.queue_revision));
        }
        if position_changed {
            let _ = events.send(Event::PlayerPosition(PlaybackPosition {
                queue_id: queue_id.cloned(),
                position_secs: self.view.position_secs,
                seek_revision: self.view.seek_revision,
            }));
        }
        let _ = events.send(Event::PlayerState(Arc::new(self.view.clone())));
    }
}

fn queue_ids(entries: &[PlaybackEntry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| entry.public.queue_id.clone())
        .collect()
}

fn insert_before(
    ids: &mut Vec<String>,
    inserted: impl IntoIterator<Item = String>,
    before: Option<&String>,
) {
    let index = before
        .and_then(|key| ids.iter().position(|id| id == key))
        .unwrap_or(ids.len());
    ids.splice(index..index, inserted);
}

fn missing() -> Failure {
    Failure::new("queue", "That row is no longer in the queue.")
}

fn output_error(_: pp_audio::Error) -> Failure {
    Failure::new("output", "Could not open the selected audio output.")
}

async fn prepare(app: &App, track_ids: Vec<String>) -> Result<Vec<PreparedTrack>, Failure> {
    prepare_rows(app, track_ids)
        .await?
        .into_iter()
        .map(|row| {
            row.ok_or_else(|| {
                Failure::new(
                    "track-missing",
                    "A selected track is no longer in the library.",
                )
            })
        })
        .collect()
}

pub(crate) fn original_stream(
    server: &str,
    client: &pp_subsonic::Client,
    track: &pp_subsonic::Track,
) -> StreamRequest {
    StreamRequest {
        url: client
            .stream_url(&track.id, None, Some("raw"))
            .as_url()
            .clone(),
        headers: Default::default(),
        cache_key: format!(
            "{server}/{}:{:?}:{:?}:raw",
            track.id, track.size, track.created
        ),
        extension: track.suffix.clone(),
    }
}

async fn prepare_rows(
    app: &App,
    track_ids: Vec<String>,
) -> Result<Vec<Option<PreparedTrack>>, Failure> {
    if track_ids.is_empty() {
        return Ok(vec![]);
    }
    let accounts = &app.core.accounts;
    let id = accounts
        .id()
        .ok_or_else(|| Failure::new("signed-out", "Choose a music source first."))?;
    let client = if id == SOURCE_ID {
        None
    } else {
        Some(accounts.client().await?.1)
    };
    let search = app.clone();
    let account = id.clone();
    let tracks = blocking(move || {
        let db = search.core.mirror.open()?;
        let tx = db.unchecked_transaction()?;
        let tracks = tracks_for_queue(&tx, &account, track_ids)?;
        let reader = search.core.accounts.library.reader()?;
        tracks
            .into_iter()
            .map(|row| {
                let Some((track, raw)) = row else {
                    return Ok(None);
                };
                let file = if account == SOURCE_ID {
                    let Some(file) = reader.local_file(&track.id)? else {
                        return Ok(None);
                    };
                    Some(file)
                } else {
                    None
                };
                Ok(Some((track, raw, file)))
            })
            .collect::<Result<Vec<_>, Failure>>()
    })
    .await?;
    let cache = app.core.audio_cache.get().await?;
    let prefs = &app.core.prefs;
    cache.set_waveform_analysis(prefs.wants_waveform());
    let quality = prefs.transcode(&id);
    Ok(tracks
        .into_iter()
        .map(|row| {
            row.map(|(track, raw, file)| {
                let (mut audio, media) = if let Some(file) = file {
                    (
                        pp_audio::QueueItem::new(cache.local_file(file.path, file.revision)),
                        None,
                    )
                } else {
                    let client = client.as_ref().expect("server tracks have an account");
                    let media = Media {
                        server: id.clone(),
                        client: client.clone(),
                        track_id: track.id.clone(),
                        cache: cache.clone(),
                        original: original_stream(&id, client, &raw),
                        quality: quality.clone(),
                    };
                    (pp_audio::QueueItem::new(media.source()), Some(media))
                };
                audio.artist = Some(if track.artist_id.is_empty() {
                    track.artist.clone()
                } else {
                    track.artist_id.clone()
                });
                audio.album = Some(track.album_id.clone());
                audio.track_number = track
                    .track_number
                    .and_then(|number| u32::try_from(number).ok());
                // The decoder provides the exact duration for local files.
                audio.duration = (media.is_some() && track.duration_secs > 0)
                    .then(|| Duration::from_secs(track.duration_secs as u64));
                if let Some(gain) = raw.replay_gain {
                    audio.replay_gain = pp_audio::ReplayGain {
                        track_gain_db: gain.track_gain,
                        track_peak: gain.track_peak,
                        album_gain_db: gain.album_gain,
                        album_peak: gain.album_peak,
                    };
                }
                PreparedTrack {
                    audio,
                    track,
                    media,
                }
            })
        })
        .collect())
}

impl AudioCache {
    /// Bytes on disk and the limit, without opening the cache if nothing has used it yet.
    pub async fn usage(&self) -> Result<u64, Failure> {
        Ok(self.get().await?.stored_bytes())
    }

    /// Change the limit. The cache trims its own oldest range files to fit; nothing else is touched.
    pub async fn set_limit(&self, bytes: u64) -> Result<(), Failure> {
        self.get()
            .await?
            .set_limit(bytes)
            .map_err(|_| Failure::new("audio-cache", "Could not resize the audio cache."))
    }
}

macro_rules! action {
    ($name:ident($($param:ident: $ty:ty),*) => $intent:expr) => {
        pub async fn $name(&self, $($param: $ty),*) -> Result<(), Failure> {
            self.0.core.control.request($intent).await
        }
    };
}

async fn replace(app: &App, track_ids: Vec<String>, index: usize) -> Result<(), Failure> {
    let entries = prepare(app, track_ids).await?;
    let was_shuffled = app.core.control.view.borrow().state.shuffle;
    if was_shuffled {
        app.core.control.request(Intent::Shuffle(false)).await?;
    }
    app.core
        .control
        .request(Intent::ReplaceTracks(entries, index, false))
        .await?;
    if was_shuffled {
        app.player().set_shuffle(true).await?;
    }
    Ok(())
}

fn refill_end(remaining: usize, next: usize, total: usize) -> Option<usize> {
    (remaining <= 20 && next < total).then_some((next + PLAY_LIST_LIMIT as usize).min(total))
}

/// Move the previous pass's tail behind the fresh material at the start of the next pass.
/// In album mode, move whole albums so their tracks remain contiguous and in order.
fn defer_seam(
    ids: Vec<String>,
    previous: &[String],
    rows: &[crate::shuffle::Candidate],
    album_shuffle: bool,
) -> Vec<String> {
    let keep_back = ids.len().div_ceil(10).clamp(20, 200).min(previous.len());
    let recent: HashSet<&str> = previous[previous.len() - keep_back..]
        .iter()
        .map(String::as_str)
        .collect();
    if !album_shuffle {
        let (mut fresh, deferred): (Vec<_>, Vec<_>) = ids
            .into_iter()
            .partition(|id| !recent.contains(id.as_str()));
        fresh.extend(deferred);
        return fresh;
    }
    let albums: HashMap<&str, &str> = rows
        .iter()
        .map(|row| (row.id.as_str(), row.album.as_str()))
        .collect();
    let deferred_albums: HashSet<&str> = recent
        .iter()
        .filter_map(|id| albums.get(id).copied())
        .filter(|album| !album.is_empty())
        .collect();
    let (mut fresh, deferred): (Vec<_>, Vec<_>) = ids.into_iter().partition(|id| {
        !recent.contains(id.as_str())
            && albums
                .get(id.as_str())
                .is_none_or(|album| album.is_empty() || !deferred_albums.contains(album))
    });
    fresh.extend(deferred);
    fresh
}

/// Append one unique pass at a time, then reshuffle the captured eligible pool.
async fn refill_shuffle(
    app: App,
    mut ids: Vec<String>,
    mut rows: Vec<crate::shuffle::Candidate>,
    settings: ShuffleSettings,
    mut next: usize,
    generation: u64,
) {
    let control = &app.core.control;
    let mut view = control.view();
    let mut heard = VecDeque::<String>::new();
    let mut last_queue_id = None;
    loop {
        let snapshot = view.borrow_and_update().clone();
        if let Some(current) = &snapshot.state.current
            && last_queue_id.as_deref() != Some(current.queue_id.as_str())
        {
            last_queue_id = Some(current.queue_id.clone());
            heard.push_back(current.track.id.clone());
            if heard.len() > 200 {
                heard.pop_front();
            }
        }
        if control.generation.load(Ordering::SeqCst) != generation || snapshot.queue_len == 0 {
            return;
        }
        let remaining = snapshot
            .queue_len
            .saturating_sub((snapshot.state.index.max(0) as usize) + 1);
        if remaining <= 20 && next == ids.len() {
            if rows.is_empty() {
                return;
            }
            let fresh = crate::shuffle::select(rows.clone(), &settings, &mut fastrand::Rng::new());
            if fresh.is_empty() {
                return;
            }
            // Include queued tracks that will play before the seam, and prefer actual
            // playback history over the old planned order if the user jumped around.
            let mut near: Vec<String> = ids.iter().rev().take(200).rev().cloned().collect();
            near.extend(heard.iter().cloned());
            if let Some(queue) = snapshot.session_ids.as_deref() {
                near.extend(
                    queue
                        .iter()
                        .skip((snapshot.state.index.max(0) as usize) + 1)
                        .cloned(),
                );
            }
            let mut unique = HashSet::new();
            near = near
                .into_iter()
                .rev()
                .filter(|id| unique.insert(id.clone()))
                .take(200)
                .collect();
            near.reverse();
            ids = defer_seam(fresh, &near, &rows, settings.album_shuffle);
            next = 0;
        }
        if let Some(end) = refill_end(remaining, next, ids.len()) {
            let _ops = app.core.accounts.operations.lock().await;
            if control.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            let entries = match prepare_rows(&app, ids[next..end].to_vec()).await {
                Ok(prepared) => {
                    let missing: HashSet<_> = prepared
                        .iter()
                        .zip(&ids[next..end])
                        .filter_map(|(row, id)| row.is_none().then_some(id.as_str()))
                        .collect();
                    if !missing.is_empty() {
                        rows.retain(|row| !missing.contains(row.id.as_str()));
                    }
                    prepared.into_iter().flatten().collect()
                }
                Err(error) => {
                    tracing::warn!("could not refill shuffle: {error}");
                    return;
                }
            };
            if control.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            if control
                .request(Intent::SessionAppend(entries, generation))
                .await
                .is_err()
            {
                return;
            }
            next = end;
            continue;
        }
        if view.changed().await.is_err() {
            return;
        }
    }
}

#[derive(Serialize)]
pub struct Device {
    pub id: Option<String>,
    pub name: String,
}

const PLAY_LIST_LIMIT: u32 = 500;

#[derive(Clone, Serialize)]
pub struct Waveform {
    pub peaks: Vec<f32>,
}

impl From<pp_audio::Waveform> for Waveform {
    /// Bars follow loudness (RMS), not sample peaks: mastered tracks hit near full scale on
    /// almost every beat, so peaks draw a flat block. Each track is scaled so its loud
    /// passages (98th percentile RMS) reach full height, which keeps quiet intros,
    /// breakdowns and choruses visibly different.
    fn from(waveform: pp_audio::Waveform) -> Self {
        let rms: Vec<f32> = waveform
            .buckets
            .iter()
            .map(|bucket| f32::from(bucket.rms) / 255.0)
            .collect();
        let mut sorted = rms.clone();
        sorted.sort_by(f32::total_cmp);
        let reference = sorted
            .get(sorted.len().saturating_sub(1) * 98 / 100)
            .copied()
            .filter(|level| *level > 0.0)
            .unwrap_or(1.0);
        Self {
            peaks: rms
                .into_iter()
                .map(|level| (level / reference).clamp(0.0, 1.0).powf(1.5))
                .collect(),
        }
    }
}

#[cfg(test)]
mod waveform_tests {
    use super::*;

    #[test]
    fn loud_master_still_shows_shape() {
        // A loud track: peaks pinned near full scale, RMS varying between sections.
        let buckets = [40u8, 120, 200, 210, 205, 150, 90, 200]
            .into_iter()
            .map(|rms| pp_audio::WaveformBucket { peak: 254, rms })
            .collect();
        let shown = Waveform::from(pp_audio::Waveform { buckets }).peaks;
        assert!(shown[0] < 0.2, "quiet intro stays low: {}", shown[0]);
        assert!(shown[6] < shown[2], "breakdown lower than chorus");
        assert!(shown.iter().all(|h| (0.0..=1.0).contains(h)));
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveformUpdate {
    pub queue_id: String,
    pub waveform: Option<Waveform>,
}

impl crate::QueueApi<'_> {
    action!(clear() => Intent::Clear);
    action!(remove_item(queue_id: String) => Intent::Remove(queue_id));
    action!(move_item(queue_id: String, before_queue_id: Option<String>) => Intent::Move(queue_id, before_queue_id));
    action!(play_item(queue_id: String) => Intent::GoTo(queue_id));
    /// Put a saved queue back without starting playback. Tracks that have left the library are skipped.
    pub async fn restore(
        &self,
        track_ids: Vec<String>,
        index: usize,
        position_secs: f64,
    ) -> Result<(), Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        if track_ids.len() > MAX_SESSION_TRACKS || !position_secs.is_finite() {
            return Err(Failure::new(
                "queue",
                "That saved queue cannot be restored.",
            ));
        }
        let rows = prepare_rows(app, track_ids).await?;
        let keep_position = rows.get(index).is_some_and(Option::is_some);
        let surviving_before = rows.iter().take(index).flatten().count();
        let entries: Vec<_> = rows.into_iter().flatten().collect();
        let index = surviving_before.min(entries.len().saturating_sub(1));
        let position = if keep_position {
            position_secs.max(0.0)
        } else {
            0.0
        };
        app.core
            .control
            .request(Intent::Restore(entries, index, position))
            .await
    }

    pub async fn items(&self) -> Result<Vec<QueueItem>, Failure> {
        let control = &self.0.core.control;
        control.queue().await
    }

    pub async fn play_next(&self, track_ids: Vec<String>) -> Result<(), Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        let entries = prepare(app, track_ids).await?;
        app.core.control.request(Intent::InsertNext(entries)).await
    }

    pub async fn add(
        &self,
        track_ids: Vec<String>,
        before_queue_id: Option<String>,
    ) -> Result<(), Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        let entries = prepare(app, track_ids).await?;
        app.core
            .control
            .request(Intent::Append(entries, before_queue_id))
            .await
    }
}

pub enum ShelfAction {
    Play,
    Shuffle,
    Append,
}

impl crate::PlayerApi<'_> {
    action!(set_repeat(repeat: Repeat) => Intent::Repeat(repeat));
    pub async fn set_shuffle(&self, shuffle: bool) -> Result<(), Failure> {
        let app = self.0;
        if !shuffle {
            return app.core.control.request(Intent::Shuffle(false)).await;
        }
        if app.core.control.view.borrow().state.shuffle {
            return Ok(());
        }
        let state = app.core.control.view.borrow().state.clone();
        let queue = app.core.control.queue().await?;
        let start = (state.index + 1).max(0) as usize;
        let upcoming = queue.get(start..).unwrap_or_default();
        let mut settings = app.core.prefs.get().shuffle;
        settings.exclude_genres.clear(); // Genre exclusion is specific to Shuffle all.
        let mut rows = library::shuffle_candidates(app.clone(), settings.avoid_recent_days).await?;
        let ids: HashSet<_> = upcoming.iter().map(|item| item.track.id.as_str()).collect();
        rows.retain(|row| ids.contains(row.id.as_str()));
        if settings.skip_duplicates
            && let Some(current) = state.current.as_ref()
        {
            let title = crate::shuffle::key(&current.track.title);
            let artist = crate::shuffle::key(&current.track.artist);
            rows.retain(|row| {
                crate::shuffle::key(&row.title) != title
                    || crate::shuffle::key(&row.artist) != artist
            });
        }
        let selected = crate::shuffle::select_after(
            rows,
            &settings,
            &mut fastrand::Rng::new(),
            state
                .current
                .as_ref()
                .map(|item| item.track.artist.as_str()),
        );
        let mut order = Vec::new();
        for id in selected {
            if settings.skip_duplicates {
                if let Some(item) = upcoming.iter().find(|item| item.track.id == id) {
                    order.push(item.queue_id.clone());
                }
            } else {
                order.extend(
                    upcoming
                        .iter()
                        .filter(|item| item.track.id == id)
                        .map(|item| item.queue_id.clone()),
                );
            }
        }
        app.core
            .control
            .request(Intent::ApplyShuffle(
                order,
                state.queue_revision,
                state.current.as_ref().map(|row| row.queue_id.clone()),
            ))
            .await
    }
    action!(set_muted(muted: bool) => Intent::Mute(muted));
    action!(set_volume(volume: f32) => Intent::Volume(volume));
    action!(previous() => Intent::Previous);
    action!(next() => Intent::Next);
    action!(pause() => Intent::Pause);
    action!(play() => Intent::Play);
    pub fn state(&self) -> PlayerState {
        let control = &self.0.core.control;
        control.view.borrow().state.clone()
    }

    pub async fn seek(
        &self,
        position_secs: f64,
        queue_id: Option<String>,
    ) -> Result<PlayerState, Failure> {
        let control = &self.0.core.control;
        let intent = match queue_id {
            Some(queue_id) => Intent::SetPosition(queue_id, position_secs),
            None => Intent::Seek(position_secs),
        };
        control.request(intent).await?;
        Ok(control.view.borrow().state.clone())
    }

    pub async fn apply_quality(&self, queue_id: String) -> Result<PlayerState, Failure> {
        let control = &self.0.core.control;
        control.request(Intent::ReloadQuality(queue_id)).await?;
        Ok(control.view.borrow().state.clone())
    }

    /// Expand exactly the displayed shelf, in display and disc order, under the account lock.
    pub async fn play_shelf(
        &self,
        server: String,
        ids: Vec<String>,
        albums: bool,
        action: ShelfAction,
    ) -> Result<(), Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        if accounts.id().as_deref() != Some(&server) {
            return Ok(());
        }
        let mut tracks = if albums {
            let mirror = app.core.mirror.clone();
            blocking(move || {
                let conn = mirror.open()?;
                let tx = conn.unchecked_transaction()?;
                let mut query = tx.prepare("SELECT id FROM items WHERE server=? AND kind='track' AND parent=? ORDER BY disc,number,id")?;
                let mut tracks = Vec::new();
                for id in ids {
                    for row in query.query_map([&server, &id], |r| r.get::<_, String>(0))? {
                        tracks.push(row?);
                    }
                }
                Ok(tracks)
            }).await?
        } else {
            ids
        };
        if tracks.is_empty() {
            return Ok(());
        }
        if matches!(action, ShelfAction::Shuffle) {
            fastrand::shuffle(&mut tracks);
        }
        match action {
            ShelfAction::Append => {
                app.core
                    .control
                    .request(Intent::Append(prepare(app, tracks).await?, None))
                    .await
            }
            _ => replace(app, tracks, 0).await,
        }
    }

    pub async fn play_now(
        &self,
        track_ids: Vec<String>,
        start_index: Option<usize>,
    ) -> Result<(), Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        replace(app, track_ids, start_index.unwrap_or(0)).await
    }

    pub async fn set_favourite(&self, track_id: String, favourite: bool) -> Result<(), Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        let id = accounts
            .id()
            .ok_or_else(|| Failure::new("signed-out", "Connect a music server first."))?;
        let changed_id = track_id.clone();
        let handle = app.clone();
        blocking(move || handle.core.mirror.favourite(&id, &changed_id, favourite)).await?;
        app.core
            .control
            .request(Intent::Favourite(track_id.clone(), favourite))
            .await?;
        // The favourite is kept here either way. It reaches the server only when this server's
        // "stars" permission is on (Settings > Server), and a failure there is reported, not hidden.
        if !accounts.is_local() && accounts.writes().await?.favourites {
            let client = accounts.write_client().await?;
            let target = pp_subsonic::StarTarget::Track(&track_id);
            if favourite {
                client.star(target).await?;
            } else {
                client.unstar(target).await?;
            }
        }
        Ok(())
    }

    /// Device IDs are the stable IDs returned by output_devices. None edits the fallback.
    pub fn sound_profile(&self, device: Option<&str>) -> pp_audio::DeviceProfile {
        let profiles = read_profiles(&self.0.core.settings);
        if let Some(override_profile) = device.and_then(|id| profiles.get(id)) {
            return override_profile.clone();
        }
        let mut profile = profiles.get("").cloned().unwrap_or_else(base_profile);
        profile.replay_gain = self.0.core.prefs.get().gain().mode;
        profile
    }

    pub async fn set_sound_profile(
        &self,
        device: Option<String>,
        profile: pp_audio::DeviceProfile,
    ) -> Result<(), Failure> {
        let (reply, rx) = oneshot::channel();
        self.0
            .core
            .control
            .tx
            .send(Request::SaveProfile(
                device.unwrap_or_default(),
                profile,
                reply,
            ))
            .map_err(|_| stopped())?;
        rx.await.map_err(|_| stopped())?
    }

    pub async fn output_devices(&self) -> Result<Vec<Device>, Failure> {
        blocking(|| {
            let mut devices = vec![Device {
                id: None,
                name: "System default".into(),
            }];
            devices.extend(
                DeviceOutput::list_devices()
                    .map_err(output_error)?
                    .into_iter()
                    .map(|device| Device {
                        id: Some(device.id.to_string()),
                        name: device.name,
                    }),
            );
            Ok(devices)
        })
        .await
    }

    pub async fn set_output_device(&self, device_id: Option<String>) -> Result<(), Failure> {
        let control = &self.0.core.control;
        let selection = match device_id {
            Some(id) => id
                .parse()
                .map(DeviceSelection::Device)
                .map_err(|_| Failure::new("output", "Choose an available audio output."))?,
            None => DeviceSelection::SystemDefault,
        };
        let result = control.request(Intent::Output(selection)).await;
        if result.is_ok() {
            tracing::info!("audio output changed");
        }
        result
    }

    pub async fn play_list(&self, mut request: Browse, start_index: u32) -> Result<(), Failure> {
        let app = self.0;
        let absolute = request.offset.saturating_add(start_index);
        request.offset = absolute.saturating_sub(20);
        request.limit = Some(PLAY_LIST_LIMIT);
        let index = (absolute - request.offset) as usize;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        let ids = app.library().track_ids(Some(request)).await?;
        replace(app, ids, index).await
    }

    pub async fn shuffle_all(&self) -> Result<(), Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        let _ops = accounts.operations.lock().await;
        let settings = app.core.prefs.get().shuffle;
        let rows = library::shuffle_candidates(app.clone(), settings.avoid_recent_days).await?;
        let ids = crate::shuffle::select(rows.clone(), &settings, &mut fastrand::Rng::new());
        let initial = if settings.endless {
            ids.len().min(PLAY_LIST_LIMIT as usize)
        } else {
            ids.len()
        };
        let entries = prepare(app, ids[..initial].to_vec()).await?;
        let generation = app.core.control.generation.fetch_add(1, Ordering::SeqCst) + 1;
        app.core
            .control
            .request(Intent::StartShuffle(entries, generation))
            .await?;
        if settings.endless && !ids.is_empty() {
            let selected: HashSet<_> = ids.iter().map(String::as_str).collect();
            let rows = rows
                .into_iter()
                .filter(|row| selected.contains(row.id.as_str()))
                .collect();
            let app = app.clone();
            tokio::spawn(async move {
                refill_shuffle(app, ids, rows, settings, initial, generation).await;
            });
        }
        Ok(())
    }

    pub async fn waveform(&self, queue_id: String) -> Result<Option<Waveform>, Failure> {
        let control = &self.0.core.control;
        let (reply, receiver) = oneshot::channel();
        control
            .tx
            .send(Request::Waveform(queue_id, reply))
            .map_err(|_| stopped())?;
        receiver.await.map_err(|_| stopped())
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn profiles_survive_restart_and_rejected_edits_preserve_last_good_sound() {
        let dir = tempfile::tempdir().unwrap();
        let settings = crate::settings::Settings::load(dir.path());
        let mut worker = Playback::default();
        let mut profile = base_profile();
        profile.crossfade.duration_ms = 3200;
        profile.dsp =
            pp_audio::DspSettings::from_autoeq("Filter 1: ON PK Fc 240 Hz Gain -3 dB Q 1.5")
                .unwrap();
        worker
            .save_profile(&settings, String::new(), profile.clone())
            .unwrap();
        let mut invalid = profile.clone();
        invalid.dsp.eq[0].q = 0.;
        assert!(
            worker
                .save_profile(&settings, String::new(), invalid)
                .is_err()
        );
        let reopened = crate::settings::Settings::load(dir.path());
        assert_eq!(read_profiles(&reopened).get(""), Some(&profile));
    }
}

#[cfg(test)]
mod refill_tests {
    use super::{Control, Intent, defer_seam, refill_end};
    use std::sync::Arc;

    #[test]
    fn refill_starts_with_twenty_left_and_never_reuses_session_ids() {
        let ids: Vec<_> = (0..1201).collect();
        let mut queued = ids[..500].to_vec();
        let mut next = queued.len();
        assert_eq!(refill_end(21, next, ids.len()), None);
        for remaining in [20, 19] {
            let end = refill_end(remaining, next, ids.len()).unwrap();
            queued.extend_from_slice(&ids[next..end]);
            next = end;
        }
        assert_eq!(queued, ids);
        assert_eq!(refill_end(0, next, ids.len()), None);
    }

    #[test]
    fn fresh_pass_holds_recent_tail_out_of_the_opening() {
        for size in [1_usize, 19, 40, 100, 500, 4000] {
            let previous: Vec<_> = (0..size).map(|id| id.to_string()).collect();
            let proposed: Vec<_> = previous.iter().rev().cloned().collect();
            let fresh = defer_seam(proposed, &previous, &[], false);
            let recent_count = size.div_ceil(10).clamp(20, 200).min(size);
            let recent: std::collections::HashSet<_> =
                previous[size - recent_count..].iter().collect();
            let available = size - recent_count;
            assert!(
                fresh[..available].iter().all(|id| !recent.contains(id)),
                "size {size}"
            );
            let mut sorted = fresh;
            sorted.sort();
            let mut expected = previous;
            expected.sort();
            assert_eq!(sorted, expected);
        }
    }

    #[test]
    fn fresh_pass_keeps_complete_albums_together_at_the_seam() {
        use crate::shuffle::Candidate;
        let rows: Vec<_> = (0..60)
            .map(|id| Candidate {
                id: id.to_string(),
                title: id.to_string(),
                artist: "artist".into(),
                album: format!("album{}", id / 5),
                disc: 1,
                number: id % 5,
                quality: (true, 16, 44100, 0),
                favourite: false,
                rating: 0,
                plays: 0,
                recent: false,
                genres: vec![],
                order: 0,
            })
            .collect();
        let previous: Vec<_> = rows.iter().map(|row| row.id.clone()).collect();
        let proposed: Vec<_> = (0..12)
            .rev()
            .flat_map(|album| (album * 5..album * 5 + 5).map(|id| id.to_string()))
            .collect();
        let fresh = defer_seam(proposed, &previous, &rows, true);
        assert!(
            fresh[..40]
                .iter()
                .all(|id| id.parse::<usize>().unwrap() < 40)
        );
        for album in fresh.as_chunks::<5>().0 {
            let n: Vec<usize> = album.iter().map(|id| id.parse().unwrap()).collect();
            assert_eq!(n, (n[0]..n[0] + 5).collect::<Vec<_>>());
        }
    }

    #[tokio::test]
    async fn stale_refills_are_rejected_after_queue_replacement() {
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let mirror = pp_library::Library::open(dir.path().join("library.sqlite")).unwrap();
        let settings = Arc::new(crate::settings::Settings::load(dir.path()));
        let (events, _) = tokio::sync::broadcast::channel(16);
        let control = Control::start(Default::default(), settings, events, mirror).unwrap();
        control.clear().await.unwrap();
        assert!(
            control
                .request(Intent::SessionAppend(vec![], 0))
                .await
                .is_err()
        );
        assert!(
            control
                .request(Intent::SessionAppend(vec![], 1))
                .await
                .is_ok()
        );
    }
}
