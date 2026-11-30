use super::*;
use crate::cast::{CastTrack, Command, Remote};
use pp_cast::{Input, PCM_CHANNELS, PCM_RATE, Playback as ReceiverState};

const FORMAT: pp_audio::AudioSpec = pp_audio::AudioSpec {
    channels: PCM_CHANNELS,
    rate: PCM_RATE,
};
const PCM_BLOCK: Duration = Duration::from_millis(10);

impl Entry {
    fn receiver_media(&self, input: Input) -> pp_cast::Media {
        let track = &self.public.track;
        let media = &self.media;
        let mut url = String::new();
        let mut mime_type = "application/octet-stream";
        let mut mp3_url = None;
        let mut cover_url = None;
        if input == Input::MediaUrl {
            let format = media.quality.format.as_deref();
            url = media
                .client
                .stream_url(
                    &media.track_id,
                    media.quality.max_bit_rate,
                    Some(format.unwrap_or("raw")),
                )
                .as_url()
                .to_string();
            mime_type = match format.or(media.original.extension.as_deref()) {
                Some("mp3") => "audio/mpeg",
                Some("aac") => "audio/aac",
                Some("m4a" | "mp4") => "audio/mp4",
                Some("flac") => "audio/flac",
                Some("wav") => "audio/wav",
                Some("opus" | "ogg" | "oga") => "audio/ogg",
                Some("webm") => "audio/webm",
                _ => mime_type,
            };
            if mime_type != "audio/mpeg" {
                mp3_url = Some(
                    media
                        .client
                        .stream_url(
                            &media.track_id,
                            Some(media.quality.max_bit_rate.unwrap_or(320)),
                            Some("mp3"),
                        )
                        .as_url()
                        .to_string(),
                );
            }
            cover_url = track
                .cover_id
                .as_deref()
                .map(|id| media.client.cover_art_url(id, 512).as_url().to_string());
        }
        let quality = media.quality.format.as_deref().map_or_else(
            || track.quality.clone(),
            |codec| {
                let codec = if codec == "opus" {
                    "Opus".into()
                } else {
                    codec.to_ascii_uppercase()
                };
                Some(
                    media
                        .quality
                        .max_bit_rate
                        .map_or_else(|| codec.clone(), |rate| format!("{codec} {rate}")),
                )
            },
        );
        let fallback_quality = mp3_url
            .as_ref()
            .map(|_| format!("MP3 {}", media.quality.max_bit_rate.unwrap_or(320)));
        pp_cast::Media {
            queue_id: self.public.queue_id.clone(),
            url,
            mime_type: mime_type.into(),
            mp3_url,
            cover_url,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            duration: self.audio.duration,
            tv: pp_cast::TvMetadata {
                quality,
                fallback_quality,
                ..Default::default()
            },
        }
    }
}

impl Playback {
    pub(super) fn route(&mut self, remote: Option<Remote>) -> Result<(), Failure> {
        let Some(mut remote) = remote else {
            return self.restore_local(false);
        };
        let status = if self.view.receiver_waiting {
            self.remote_status
        } else {
            self.view.status
        };
        let position = self.view.position_secs;
        if self.engine.is_none() {
            let (audio, _) = Audio::new(FORMAT, BUFFER_FRAMES).map_err(output_error)?;
            let mut engine = Engine::new(audio, None);
            self.configure_engine(&mut engine)?;
            self.engine = Some(engine);
        }
        let mut previous_input = None;
        let engine = self.engine.as_mut().expect("engine prepared");
        if let Some(previous) = &mut self.remote {
            previous.disconnect()?;
            previous_input = Some(previous.input);
            remote.local_volume = previous.local_volume;
            remote.local_muted = previous.local_muted;
        } else {
            remote.local_volume = self.view.volume;
            remote.local_muted = self.view.muted;
        }
        engine.output = None;
        let sink = engine
            .audio
            .stream_output(remote.format, &self.spectrum)
            .map_err(output_error)?;
        if remote.input == Input::Pcm {
            remote.output = Some(sink);
        }
        self.remote_status = status;
        self.view.renderer = Some(remote.device.clone());
        self.view.receiver_waiting = remote.waiting;
        self.view.receiver_buffering = false;
        self.view.receiver_needs_reload = false;
        self.view.receiver_pairing.clone_from(&remote.pairing);
        self.remote = Some(remote);
        // The next snapshot publishes the same public queue and the new output together.
        self.view.seek_revision += 1;
        let configured = self.start_remote(position, status, previous_input);
        configured.map_err(|error| self.recover_local(error))
    }

    fn start_remote(
        &mut self,
        position: f64,
        status: Status,
        previous_input: Option<Input>,
    ) -> Result<(), Failure> {
        if self.is_url_receiver() {
            engine_pause(&mut self.engine, true);
        } else {
            if previous_input == Some(Input::MediaUrl) {
                self.position_engine(position)?;
            }
            engine_pause(
                &mut self.engine,
                self.view.receiver_waiting || status != Status::Playing,
            );
            self.remote_command(if status == Status::Playing {
                Command::Play
            } else {
                Command::Pause
            })?;
        }
        self.load_remote()
    }

    pub(super) fn restore_local(&mut self, pause: bool) -> Result<(), Failure> {
        let Some(remote) = &mut self.remote else {
            return Ok(());
        };
        let final_position = remote.disconnect()?;
        let position = if pause
            && remote.loaded.as_ref() == self.view.current.as_ref().map(|row| &row.queue_id)
        {
            final_position.map_or(self.view.position_secs, |time| time.as_secs_f64())
        } else {
            self.view.position_secs
        };
        self.view.position_secs = position;
        let status = if self.view.receiver_waiting {
            self.remote_status
        } else {
            self.view.status
        };
        let was_playing = !pause && status == Status::Playing;
        let was_stopped = if pause {
            self.view.current.is_none()
        } else {
            status == Status::Stopped
        };
        let original_volume = remote.local_volume;
        let original_muted = remote.local_muted;
        let previous_input = remote.input;
        self.remote = None;
        self.view.renderer = None;
        self.view.receiver_waiting = false;
        self.view.receiver_buffering = false;
        self.view.receiver_needs_reload = false;
        self.view.receiver_pairing = None;
        self.view.volume = original_volume;
        self.view.muted = original_muted;
        self.stopped = was_stopped;
        if pause {
            self.view.status = if was_stopped {
                Status::Stopped
            } else {
                Status::Paused
            };
        }
        self.dirty = true;
        self.view.seek_revision += 1;
        if let Some(engine) = &mut self.engine {
            engine.audio.set_paused(true);
            engine.audio.set_volume(original_volume);
            engine.audio.set_muted(original_muted);
            if let Err(error) = self.attach_hardware() {
                self.stopped = true;
                return Err(error);
            }
            if previous_input == Input::MediaUrl {
                self.position_engine(position)?;
            }
            engine_pause(&mut self.engine, !was_playing);
        }
        Ok(())
    }

    pub(super) fn attach_hardware(&mut self) -> Result<(), Failure> {
        let Some(engine) = &mut self.engine else {
            return Ok(());
        };
        if engine.output.is_some() {
            return Ok(());
        }
        let selection = self
            .preferred_device
            .clone()
            .map_or(DeviceSelection::SystemDefault, DeviceSelection::Device);
        engine.output = Some(
            DeviceOutput::attach(&mut engine.audio, selection, self.spectrum.clone())
                .or_else(|_| {
                    DeviceOutput::attach(
                        &mut engine.audio,
                        DeviceSelection::SystemDefault,
                        self.spectrum.clone(),
                    )
                })
                .map_err(output_error)?,
        );
        Ok(())
    }

    fn position_engine(&mut self, position: f64) -> Result<(), Failure> {
        let Some(engine) = &mut self.engine else {
            return Ok(());
        };
        if let Some(current) = engine.audio.current_track() {
            let duration = engine.entries[&current].audio.duration;
            let time = Duration::from_secs_f64(position);
            let time = duration.map_or(time, |end| {
                time.min(end.saturating_sub(Duration::from_millis(1)))
            });
            engine
                .audio
                .seek(time)
                .map_err(|_| Failure::new("seek", "Could not resume at that position."))?;
        }
        Ok(())
    }

    pub(super) fn recover_local(&mut self, error: Failure) -> Failure {
        if error.code == crate::cast::RECONNECTING {
            return error;
        }
        match self.restore_local(false) {
            Ok(()) => Failure::new(
                "play-on",
                format!("{} Playback returned to This computer.", error.message),
            ),
            Err(error) => error,
        }
    }

    fn is_url_receiver(&self) -> bool {
        self.remote
            .as_ref()
            .is_some_and(|remote| remote.input == Input::MediaUrl)
    }

    fn remote_command(&mut self, command: Command) -> Result<(), Failure> {
        let remote = self.remote.as_mut().expect("remote transport");
        remote.send(command)
    }

    pub(super) fn remote_play_on_change(&mut self) -> Result<(), Failure> {
        if self.is_url_receiver() {
            self.remote_status = Status::Playing;
        } else if let Some(remote) = &mut self.remote {
            remote.send(Command::Seek(Duration::ZERO))?;
            remote.send(Command::Play)?;
            self.remote_status = Status::Playing;
            if remote.waiting {
                engine_pause(&mut self.engine, true);
            }
        }
        Ok(())
    }

    pub(super) fn flush_remote_pcm(&mut self) {
        if let Some(remote) = &mut self.remote
            && remote.input == Input::Pcm
        {
            let _ = remote.send(Command::Seek(Duration::ZERO));
        }
    }

    pub(super) fn apply_remote(&mut self, intent: &Intent) -> Option<Result<(), Failure>> {
        self.remote.as_ref()?;
        self.apply_remote_intent(intent).transpose()
    }

    fn apply_remote_intent(&mut self, intent: &Intent) -> Result<Option<()>, Failure> {
        use Intent::*;
        if matches!(intent, Toggle) {
            let command = if self.view.status == Status::Playing {
                Pause
            } else {
                Play
            };
            return self.apply_remote_intent(&command);
        }
        let cast_url = self.is_url_receiver();
        if self.view.current.is_none() && matches!(intent, Play | Pause | Stop) {
            return Ok(Some(()));
        }
        let command = match intent {
            Volume(value) => {
                if !value.is_finite() {
                    return Err(Failure::new("volume", "Volume must be a finite number."));
                }
                self.view.volume = value.clamp(0.0, 1.0);
                Command::Volume(self.view.volume)
            }
            Mute(muted) => {
                self.view.muted = *muted;
                Command::Mute(*muted)
            }
            Play => {
                self.stopped = false;
                if cast_url && self.view.receiver_needs_reload {
                    self.remote_status = Status::Playing;
                    self.remote.as_mut().expect("Cast route").loaded = None;
                    return self.load_remote().map(Some);
                }
                if !cast_url && !self.view.receiver_waiting {
                    self.resume()?;
                } else if self.remote_status == Status::Stopped && self.view.current.is_some() {
                    self.remote_status = Status::Playing;
                    self.restart_at(self.view.index.max(0) as usize, false);
                    return self.load_remote().map(Some);
                }
                self.remote_status = Status::Playing;
                Command::Play
            }
            Pause => {
                if !cast_url {
                    engine_pause(&mut self.engine, true);
                }
                self.remote_status = Status::Paused;
                Command::Pause
            }
            Stop => {
                self.stopped = true;
                if !cast_url {
                    self.restart_at(self.view.index.max(0) as usize, true);
                }
                self.remote_status = Status::Stopped;
                self.view.receiver_buffering = false;
                self.view.receiver_needs_reload = false;
                self.view.position_secs = 0.0;
                Command::Stop
            }
            Seek(seconds) => return self.remote_seek(*seconds).map(Some),
            Previous if self.view.position_secs > 3.0 => return self.remote_seek(0.0).map(Some),
            SetPosition(id, seconds) => {
                if self
                    .view
                    .current
                    .as_ref()
                    .is_some_and(|entry| entry.queue_id == *id)
                {
                    self.remote_seek(*seconds)?;
                }
                return Ok(Some(()));
            }
            _ => return Ok(None),
        };
        self.remote_command(command)?;
        Ok(Some(()))
    }

    fn remote_seek(&mut self, seconds: f64) -> Result<(), Failure> {
        if !seconds.is_finite() {
            return Err(Failure::new("seek", "Choose a finite playback position."));
        }
        let Some(entry) = &self.view.current else {
            return Ok(());
        };
        if self.is_url_receiver() {
            let end = entry.track.duration_secs as f64;
            let position = seconds.clamp(0.0, if end > 0.0 { end - 0.001 } else { f64::MAX });
            let time = Duration::try_from_secs_f64(position)
                .map_err(|_| Failure::new("seek", "The playback position is out of range."))?;
            self.remote_command(Command::Seek(time))?;
            self.view.position_secs = position;
            self.view.seek_revision += 1;
        } else {
            self.seek(seconds)?;
            self.remote_command(Command::Seek(Duration::from_secs_f64(
                self.view.position_secs,
            )))?;
        }
        Ok(())
    }

    pub(super) fn remote_reload_quality(&mut self, id: &str) -> Result<bool, Failure> {
        if !self.is_url_receiver() {
            return Ok(false);
        }
        if self
            .view
            .current
            .as_ref()
            .is_some_and(|entry| entry.queue_id == id)
            && let Some(remote) = &mut self.remote
        {
            remote.loaded = None;
            self.load_remote()?;
        }
        Ok(true)
    }

    pub(super) fn load_remote(&mut self) -> Result<(), Failure> {
        let Some(remote) = &mut self.remote else {
            return Ok(());
        };
        // The Cast queue is mirrored locally for navigation. Keep its engine
        // paused, so its audio clock and crossfade cannot change the playhead.
        if remote.input == Input::MediaUrl {
            engine_pause(&mut self.engine, true);
        }
        let (current, next) = self.engine.as_ref().map_or((None, None), |engine| {
            let queue = engine.audio.queue();
            let current = queue.current.and_then(|id| engine.entries.get(&id));
            let next = if remote.patina_screen && self.view.repeat != Repeat::One {
                queue
                    .current
                    .and_then(|current| queue.tracks.iter().position(|id| *id == current))
                    .and_then(|index| {
                        queue.tracks.get(index + 1).or_else(|| {
                            (self.view.repeat == Repeat::All && queue.tracks.len() > 1)
                                .then(|| queue.tracks.first())
                                .flatten()
                        })
                    })
                    .and_then(|id| engine.entries.get(id))
            } else {
                None
            };
            (current, next)
        });
        let id = current.map(|entry| &entry.public.queue_id);
        if id == remote.loaded.as_ref() {
            return Ok(());
        }
        if let Some(entry) = current {
            let position = if self
                .view
                .current
                .as_ref()
                .is_some_and(|row| row.queue_id == entry.public.queue_id)
            {
                self.view.position_secs
            } else {
                0.0
            };
            let playing = match remote.input {
                Input::MediaUrl => self.remote_status == Status::Playing,
                Input::Pcm => self
                    .engine
                    .as_ref()
                    .is_some_and(|engine| !engine.audio.is_paused()),
            };
            remote.send(Command::Load {
                media: Box::new(entry.receiver_media(remote.input)),
                next: next.map(|entry| Box::new(entry.receiver_media(remote.input))),
                track: remote.patina_screen.then(|| {
                    Box::new(CastTrack {
                        track: entry.public.track.clone(),
                        source: entry.media.as_ref().clone(),
                    })
                }),
                position: Duration::from_secs_f64(position),
                autoplay: playing,
            })?;
            if remote.input == Input::MediaUrl {
                self.view.receiver_buffering = true;
                self.view.receiver_needs_reload = false;
                self.view.position_secs = position;
            }
        } else {
            remote.send(Command::Stop)?;
            self.view.receiver_buffering = false;
            self.view.receiver_needs_reload = false;
            self.remote_status = Status::Stopped;
        }
        remote.loaded = id.cloned();
        Ok(())
    }

    fn advance_receiver(&mut self) -> Result<(), Failure> {
        let next = self.view.index + 1;
        let index = match self.view.repeat {
            Repeat::One => Some(self.view.index),
            _ if next < self.order.len() as i64 => Some(next),
            Repeat::All if !self.order.is_empty() => Some(0),
            _ => None,
        };
        if let Some(index) = index {
            if index == self.view.index
                && let Some(remote) = &mut self.remote
            {
                remote.loaded = None;
            }
            self.restart_at(index as usize, false);
            self.load_remote()?;
        } else {
            self.remote_status = Status::Stopped;
        }
        self.dirty = true;
        Ok(())
    }

    pub(super) fn pump_remote(&mut self) -> Result<(), Failure> {
        let remote = self.remote.as_mut().expect("remote route");
        let status = remote.poll()?;
        if self.view.receiver_pairing != remote.pairing {
            self.view.receiver_pairing.clone_from(&remote.pairing);
            self.dirty = true;
        }
        if remote.waiting != self.view.receiver_waiting {
            self.view.receiver_waiting = remote.waiting;
            engine_pause(
                &mut self.engine,
                remote.waiting || self.remote_status != Status::Playing,
            );
            self.dirty = true;
        }
        if let Some(status) = status {
            if let Some(volume) = status.volume.filter(|volume| (0.0..=1.0).contains(volume)) {
                self.dirty |= self.view.volume != volume;
                self.view.volume = volume;
            }
            if let Some(muted) = status.muted {
                self.dirty |= self.view.muted != muted;
                self.view.muted = muted;
            }
            // Next-up is a display/preload hint. Only FINISHED from the
            // renderer's current media session can move the application queue.
            if remote.input == Input::MediaUrl
                && !self.stopped
                && status.queue_id.is_some()
                && status.queue_id == remote.loaded
            {
                let buffering = status.playback == ReceiverState::Buffering;
                self.dirty |= self.view.receiver_buffering != buffering;
                self.view.receiver_buffering = buffering;
                let needs_reload = status.playback == ReceiverState::NeedsReload;
                self.dirty |= self.view.receiver_needs_reload != needs_reload;
                self.view.receiver_needs_reload = needs_reload;
                let position = status.position.as_secs_f64();
                self.dirty |= self.view.position_secs != position;
                self.view.position_secs = position;
                match status.playback {
                    ReceiverState::Ended if self.remote_status == Status::Playing => {
                        self.advance_receiver()?;
                    }
                    ReceiverState::Ended | ReceiverState::Buffering => {}
                    ReceiverState::Playing | ReceiverState::Paused | ReceiverState::NeedsReload => {
                        let state = if status.playback == ReceiverState::Playing {
                            Status::Playing
                        } else {
                            Status::Paused
                        };
                        self.dirty |= state != self.remote_status;
                        self.remote_status = state;
                    }
                }
            }
        }
        let remote = self.remote.as_mut().expect("remote route");
        if !remote.waiting
            && let Some(sink) = &mut remote.output
        {
            let now = Instant::now();
            if now >= remote.render_at {
                remote.render_at = (remote.render_at + PCM_BLOCK).max(now - PCM_BLOCK);
                let frames_per_block = remote.format.rate as usize / 100;
                let mut samples = vec![0; frames_per_block * remote.format.channels];
                let frames = sink.render(&mut samples);
                if frames > 0 || self.view.status == Status::Playing {
                    remote.audio(samples)?;
                }
            }
        }
        Ok(())
    }
}

fn engine_pause(engine: &mut Option<Engine>, paused: bool) {
    if let Some(engine) = engine {
        engine.audio.set_paused(paused);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cast::{Device, DeviceKind, Protocol};
    use pp_cast::{Error, Media as ReceiverMedia, Renderer};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Receiver {
        input: Input,
        actions: mpsc::Sender<String>,
        updates: mpsc::Receiver<pp_cast::Status>,
        stop_allowed: Arc<AtomicBool>,
        waiting: Arc<AtomicBool>,
        volume_times_out: bool,
    }

    impl Receiver {
        fn record(&self, message: impl Into<String>) -> pp_cast::Result<()> {
            self.actions
                .send(message.into())
                .map_err(|_| Error("closed".into()))
        }
    }

    impl Renderer for Receiver {
        fn discover(_: Duration) -> pp_cast::Result<Vec<Device>> {
            unreachable!()
        }

        fn connect(_: &Device) -> pp_cast::Result<Self> {
            unreachable!()
        }

        fn input(&self) -> Input {
            self.input
        }

        fn load(
            &mut self,
            media: &ReceiverMedia,
            position: Duration,
            play: bool,
        ) -> pp_cast::Result<()> {
            let url = pp_audio::Url::parse(&media.url).unwrap();
            assert_eq!(url.host_str(), Some("127.0.0.1"));
            let params: HashMap<_, _> = url.query_pairs().into_owned().collect();
            assert!(params.contains_key("t") && params.contains_key("s"));
            assert!(!params.contains_key("p"));
            assert!(media.mp3_url.is_some() && media.cover_url.is_some());
            if self.input == Input::MediaUrl {
                if media.title == "First" {
                    assert!(!media.tv.waveform.is_empty() && media.tv.waveform.len() <= 200);
                    assert!(
                        media
                            .tv
                            .waveform
                            .iter()
                            .all(|sample| (0.0..=1.0).contains(sample))
                    );
                } else {
                    assert!(
                        media.tv.waveform.is_empty(),
                        "uncached track got a waveform"
                    );
                }
                assert_eq!(media.tv.font.as_deref(), Some("Inter"));
                assert_eq!(media.tv.radius, Some(18.0));
                let theme = media.tv.theme.as_ref().unwrap();
                assert_eq!(Some(theme.primary.as_str()), media.tv.accent.as_deref());
            }
            self.record(format!("load {} {position:?} {play}", media.title))
        }

        fn play(&mut self) -> pp_cast::Result<()> {
            self.record("play")
        }

        fn pause(&mut self) -> pp_cast::Result<()> {
            self.record("pause")
        }

        fn seek(&mut self, position: Duration) -> pp_cast::Result<()> {
            self.record(format!("seek {position:?}"))
        }

        fn stop(&mut self) -> pp_cast::Result<()> {
            self.record("stop")
        }

        fn set_volume(&mut self, volume: f32) -> pp_cast::Result<()> {
            self.record(format!("volume {volume}"))?;
            if self.volume_times_out {
                return Err(Error("Volume acknowledgement timed out".into()));
            }
            Ok(())
        }

        fn set_muted(&mut self, muted: bool) -> pp_cast::Result<()> {
            self.record(format!("mute {muted}"))
        }

        fn poll(&mut self) -> pp_cast::Result<Option<pp_cast::Status>> {
            Ok(self.updates.try_recv().ok())
        }

        fn waiting_for_approval(&self) -> bool {
            self.waiting.load(Ordering::Relaxed)
        }

        fn disconnect_with_position(&mut self) -> pp_cast::Result<Option<Duration>> {
            self.disconnect()?;
            Ok((self.input == Input::MediaUrl).then_some(Duration::from_millis(21_500)))
        }

        fn disconnect(&mut self) -> pp_cast::Result<()> {
            self.record("disconnect")?;
            if self.stop_allowed.load(Ordering::Relaxed) {
                Ok(())
            } else {
                Err(Error("Receiver still playing".into()))
            }
        }
    }

    fn track(id: &str, cache: StreamCache, client: pp_subsonic::Client) -> Prepared {
        let audio = pp_audio::QueueItem::new(pp_audio::LocalFile::new("unused-by-cast.flac"));
        Prepared {
            audio,
            track: Track {
                id: id.into(),
                title: id.into(),
                artist: "Artist".into(),
                artist_id: "artist".into(),
                album: "Album".into(),
                album_id: "album".into(),
                cover_id: Some("cover".into()),
                year: None,
                duration_secs: 120,
                play_count: 0,
                track_number: None,
                disc_number: None,
                favourite: false,
                quality: None,
            },
            media: Media {
                server: "local-fixture".into(),
                track_id: id.into(),
                cache,
                original: StreamRequest {
                    url: client.stream_url(id, None, Some("raw")).as_url().clone(),
                    headers: Default::default(),
                    cache_key: id.into(),
                    extension: Some("flac".into()),
                },
                client,
                quality: Transcode::default(),
            },
        }
    }

    #[test]
    fn url_receiver_uses_normal_transport_intents_and_advances_the_application_queue() {
        let profile = tempfile::tempdir().unwrap();
        let cache_dir = profile.path().join("cache");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let app = runtime.block_on(async {
            let app = crate::App::open(
                profile.path(),
                &cache_dir,
                tokio::runtime::Handle::current(),
                crate::BuildInfo::default(),
            )
            .unwrap();
            app.theme()
                .set(crate::theme::ThemeSettings {
                    font: crate::theme::FontChoice::Inter,
                    radius: 1.5,
                    ..Default::default()
                })
                .await
                .unwrap();
            app
        });
        let client = pp_subsonic::Client::new(
            "http://127.0.0.1:1",
            "test",
            pp_subsonic::AuthMode::SaltedToken,
            pp_subsonic::Secret::new("fake"),
            pp_subsonic::ConnectionOptions {
                allow_plain_http: true,
                ..Default::default()
            },
        )
        .unwrap();
        let cache = StreamCache::new(&cache_dir, 1024).unwrap();
        let waveform_cache = pp_audio::WaveformCache::new(cache_dir.join("waveforms")).unwrap();
        let cached_audio = profile.path().join("fixture.mp3");
        std::fs::write(
            &cached_audio,
            include_bytes!("../../../pp-audio/tests/fixtures/short-silence.mp3"),
        )
        .unwrap();
        assert!(waveform_cache.request("First", Arc::new(pp_audio::LocalFile::new(cached_audio))));
        let deadline = Instant::now() + Duration::from_secs(2);
        while cache.waveform("First").unwrap().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cache.waveform("First").unwrap().is_some());
        assert!(cache.waveform("Second").unwrap().is_none());
        let tracks = vec![
            track("First", cache.clone(), client.clone()),
            track("Second", cache.clone(), client.clone()),
            track("Third", cache.clone(), client.clone()),
            track("Fourth", cache.clone(), client.clone()),
            track("Fifth", cache, client),
        ];
        let (actions, seen) = mpsc::channel();
        let (updates, statuses) = mpsc::channel();
        let device = Device {
            id: "fake".into(),
            name: "Test receiver".into(),
            protocol: Protocol::GoogleCast,
            kind: DeviceKind::Tv,
            address: "127.0.0.1:1".parse().unwrap(),
        };
        let remote = Remote::start_patina_test(
            device,
            Box::new(Receiver {
                input: Input::MediaUrl,
                actions,
                updates: statuses,
                stop_allowed: Arc::new(AtomicBool::new(true)),
                waiting: Arc::new(AtomicBool::new(false)),
                volume_times_out: true,
            }),
            &app,
        )
        .unwrap();
        let settings = crate::settings::Settings::load(profile.path());
        let (state, view) = watch::channel(Snapshot::default());
        let (events, _) = tokio::sync::broadcast::channel(16);
        let mut player = Playback::default();
        let expect = |command| {
            assert_eq!(seen.recv_timeout(Duration::from_secs(2)).unwrap(), command);
        };
        player.route(Some(remote)).unwrap();
        player.apply(Intent::Replace(tracks, 0, false)).unwrap();
        player.publish(&settings, &events, &state);
        assert!(view.borrow().state.receiver_buffering);
        assert!(player.engine.as_ref().unwrap().audio.is_paused());
        expect("load First 0ns true");

        player.apply(Intent::Pause).unwrap();
        player.apply(Intent::Seek(8.0)).unwrap();
        player.apply(Intent::Volume(0.4)).unwrap();
        player.apply(Intent::Play).unwrap();
        player.publish(&settings, &events, &state);
        expect("pause");
        expect("seek 8s");
        expect("volume 0.4");
        expect("play");
        let first = view
            .borrow()
            .state
            .current
            .as_ref()
            .unwrap()
            .queue_id
            .clone();
        assert_eq!(view.borrow().state.position_secs, 8.0);

        // A preview item from CAF is only a hint, even if reported as PLAYING.
        updates
            .send(pp_cast::Status {
                queue_id: Some(player.order[1].clone()),
                playback: ReceiverState::Playing,
                position: Duration::ZERO,
                volume: Some(0.55),
                muted: None,
            })
            .unwrap();
        updates
            .send(pp_cast::Status {
                queue_id: Some(first.clone()),
                playback: ReceiverState::Buffering,
                position: Duration::from_secs(120),
                volume: None,
                muted: None,
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while view.borrow().state.position_secs != 120.0 && Instant::now() < deadline {
            player.pump_remote().unwrap();
            if player.dirty {
                player.publish(&settings, &events, &state);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(view.borrow().state.position_secs, 120.0);
        println!("A volume command timeout left Cast playback and status polling on the receiver.");
        assert_eq!(view.borrow().state.index, 0);
        assert!(view.borrow().state.receiver_buffering);
        assert!(
            seen.try_recv().is_err(),
            "preview or buffering advanced the queue"
        );
        println!(
            "Preview PLAYING and a current BUFFERING timestamp at track duration produced no LOAD."
        );

        updates
            .send(pp_cast::Status {
                queue_id: Some(first),
                playback: ReceiverState::Ended,
                position: Duration::from_secs(120),
                volume: Some(0.6),
                muted: None,
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while view.borrow().state.index == 0 && Instant::now() < deadline {
            player.pump_remote().unwrap();
            if player.dirty {
                player.publish(&settings, &events, &state);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        expect("load Second 0ns true");
        println!("Cached LOAD carried a waveform; the uncached LOAD was sent with no analysis.");
        assert_eq!(view.borrow().state.index, 1);
        assert_eq!(view.borrow().state.volume, 0.6);
        assert_eq!(view.borrow().state.position_secs, 0.0);
        let second = view
            .borrow()
            .state
            .current
            .as_ref()
            .unwrap()
            .queue_id
            .clone();
        for _ in 0..3 {
            player.apply(Intent::Next).unwrap();
            player.publish(&settings, &events, &state);
        }
        updates
            .send(pp_cast::Status {
                queue_id: Some(second),
                playback: ReceiverState::Ended,
                position: Duration::from_secs(120),
                volume: None,
                muted: None,
            })
            .unwrap();
        expect("load Fifth 0ns true");
        assert_eq!(view.borrow().state.index, 4);
        assert!(player.engine.as_ref().unwrap().audio.is_paused());
        let deadline = Instant::now() + Duration::from_millis(550);
        while Instant::now() < deadline {
            player.pump_remote().unwrap();
            if player.dirty {
                player.publish(&settings, &events, &state);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(view.borrow().state.index, 4);
        assert!(
            seen.try_recv().is_err(),
            "extra receiver load from rapid skips"
        );
        println!(
            "Three Next intents produced only the final LOAD; the superseded end did not advance."
        );
        let fifth = view
            .borrow()
            .state
            .current
            .as_ref()
            .unwrap()
            .queue_id
            .clone();
        updates
            .send(pp_cast::Status {
                queue_id: Some(fifth),
                playback: ReceiverState::NeedsReload,
                position: Duration::from_secs(18),
                volume: None,
                muted: None,
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while !player.view.receiver_needs_reload && Instant::now() < deadline {
            player.pump_remote().unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(player.view.receiver_needs_reload);
        assert!(
            seen.try_recv().is_err(),
            "retry requires the user's Play action"
        );
        player.apply(Intent::Play).unwrap();
        player.publish(&settings, &events, &state);
        expect("load Fifth 18s true");
        assert!(!player.view.receiver_needs_reload);
        println!("The available Cast app offered Retry track at the saved position.");
        assert_eq!(player.view.status, Status::Playing);
        player.engine = None;
        player.restore_local(true).unwrap();
        expect("disconnect");
        assert_eq!(player.view.status, Status::Paused);
        assert_eq!(player.view.position_secs, 21.5);
        assert!(player.view.renderer.is_none());
        println!("Stop casting returned to This computer paused at the receiver's final position.");
    }
    #[test]
    fn output_stays_remote_during_approval_or_unconfirmed_stop() {
        fn remote(
            id: &str,
            protocol: Protocol,
            stop_allowed: Arc<AtomicBool>,
            waiting: bool,
        ) -> (Remote, mpsc::Receiver<String>) {
            let (actions, seen) = mpsc::channel();
            let (_, updates) = mpsc::channel();
            let device = Device {
                id: id.into(),
                name: id.into(),
                protocol,
                kind: DeviceKind::Speaker,
                address: "127.0.0.1:1".parse().unwrap(),
            };
            let remote = Remote::start(
                device,
                Box::new(Receiver {
                    input: if protocol == Protocol::Sendspin {
                        Input::Pcm
                    } else {
                        Input::MediaUrl
                    },
                    actions,
                    updates,
                    stop_allowed,
                    waiting: Arc::new(AtomicBool::new(waiting)),
                    volume_times_out: false,
                }),
            )
            .unwrap();
            (remote, seen)
        }

        let mut player = Playback::default();
        let allowed = Arc::new(AtomicBool::new(false));
        let (current, actions) = remote("pending", Protocol::Sendspin, allowed.clone(), true);
        player.route(Some(current)).unwrap();
        player.pump_remote().unwrap();
        assert!(player.view.receiver_waiting);
        assert!(player.engine.as_ref().unwrap().audio.is_paused());
        assert_eq!(
            actions.recv_timeout(Duration::from_secs(2)).unwrap(),
            "pause"
        );

        player.recover_local(Failure::new(crate::cast::RECONNECTING, "test loss"));
        assert!(actions.try_recv().is_err());
        assert!(player.route(None).is_err());
        assert_eq!(
            actions.recv_timeout(Duration::from_secs(2)).unwrap(),
            "disconnect"
        );
        assert_eq!(player.view.renderer.as_ref().unwrap().id, "pending");
        assert!(player.engine.as_ref().unwrap().output.is_none());

        let (next, next_actions) = remote(
            "new",
            Protocol::GoogleCast,
            Arc::new(AtomicBool::new(true)),
            false,
        );
        allowed.store(true, Ordering::Relaxed);
        player.route(Some(next)).unwrap();
        assert_eq!(
            actions.recv_timeout(Duration::from_secs(2)).unwrap(),
            "disconnect"
        );
        assert_eq!(player.view.renderer.as_ref().unwrap().id, "new");
        assert!(!player.view.receiver_waiting);
        assert!(player.engine.as_ref().unwrap().output.is_none());
        player.remote.take().unwrap().disconnect().unwrap();
        assert_eq!(
            next_actions.recv_timeout(Duration::from_secs(2)).unwrap(),
            "disconnect"
        );
    }
}
