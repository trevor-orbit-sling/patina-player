//! Route selection and the network side of the playback worker.
use crate::{App, CastApi, Core, Failure, library::Track, theme::FontChoice};
use pp_cast::{Input, Media, Renderer, Status};
use std::{
    sync::{Arc, Weak, mpsc},
    thread,
    time::Duration,
};

pub use pp_cast::{Device, DeviceKind, Protocol, TvScreen};

mod settings;
pub use pp_cast::Pairing;
pub use settings::{CastingSettings, SnapcastSettings, device_key};

type Discover = fn(Duration) -> pp_cast::Result<Vec<Device>>;

const DISCOVERY: &[(Protocol, Discover)] = &[
    (Protocol::GoogleCast, pp_cast::GoogleCast::discover),
    (Protocol::Sendspin, pp_cast::Sendspin::discover),
    (Protocol::Snapcast, pp_cast::Snapcast::discover),
];

fn failed(message: &'static str) -> Failure {
    Failure::new("play-on", message)
}

pub(crate) fn local_cast_unavailable() -> Failure {
    failed("Casting music from this computer is coming soon")
}

const TV_SCREEN: &str = "cast.tvScreen";

fn tv_screen_for_server(preferred: TvScreen, address: Option<&str>) -> TvScreen {
    // The Patina receiver is hosted over HTTPS, and can't load HTTP media or art.
    if address.is_some_and(|address| !address.starts_with("https://")) {
        TvScreen::Google
    } else {
        preferred
    }
}

#[cfg(test)]
#[test]
fn http_library_uses_google_standard_even_with_a_patina_screen_preference() {
    for screen in [TvScreen::Patina, TvScreen::Lyrics, TvScreen::Google] {
        assert_eq!(
            tv_screen_for_server(screen, Some("http://music.example.test:4533/subsonic/")),
            TvScreen::Google
        );
        assert_eq!(
            tv_screen_for_server(screen, Some("https://music.example.test/subsonic/")),
            screen
        );
        assert_eq!(tv_screen_for_server(screen, None), screen);
    }
}

pub(crate) struct CastTrack {
    pub track: Track,
    pub source: crate::player::Media,
}

struct CastScreen {
    app: Weak<Core>,
    runtime: tokio::runtime::Handle,
    show_lyrics: bool,
}

impl CastScreen {
    fn decorate(&self, media: &mut Media, cast_track: &CastTrack) {
        // This is a bounded, cache-only read. A miss uses the receiver's plain
        // progress bar and never requests analysis or waits for it to finish.
        if let Some(cached) = cast_track.source.cached_waveform() {
            let peaks = crate::player::Waveform::from(cached).peaks;
            let count = peaks.len().min(200);
            media.tv.waveform = (0..count)
                .map(|index| {
                    let span =
                        &peaks[index * peaks.len() / count..(index + 1) * peaks.len() / count];
                    span.iter().sum::<f32>() / span.len() as f32
                })
                .collect();
        }
        let track = &cast_track.track;
        let Some(core) = self.app.upgrade() else {
            return;
        };
        let app = App { core };
        let (appearance, lyrics) = self.runtime.block_on(async {
            tokio::join!(
                tokio::time::timeout(Duration::from_secs(3), async {
                    let cover = match track.cover_id.as_deref() {
                        Some(id) => crate::covers::get(&app, id, crate::covers::SIZE).await.ok(),
                        None => None,
                    };
                    let app = app.clone();
                    tokio::task::spawn_blocking(move || {
                        app.core
                            .theme
                            .payload_for_cover(cover.map(|cover| cover.bytes))
                    })
                    .await
                    .ok()
                }),
                tokio::time::timeout(Duration::from_secs(3), async {
                    if self.show_lyrics {
                        app.lyrics()
                            .for_track(track)
                            .await
                            .ok()
                            .flatten()
                            .filter(|lyrics| lyrics.synced)
                    } else {
                        None
                    }
                }),
            )
        });
        if let Some(appearance) = appearance.ok().flatten() {
            let role = |name: &str| {
                appearance
                    .tokens
                    .get(&format!("--md-sys-color-{name}"))
                    .cloned()
            };
            let palette = || {
                Some(pp_cast::TvTheme {
                    surface: role("surface")?,
                    on_surface: role("on-surface")?,
                    on_surface_variant: role("on-surface-variant")?,
                    primary: role("primary")?,
                })
            };
            media.tv.accent = role("primary");
            media.tv.theme = palette();
            media.tv.radius = Some(12.0 * appearance.settings.radius);
            media.tv.font = match appearance.settings.font {
                FontChoice::System | FontChoice::Noto | FontChoice::NotoSans => Some("Noto Sans"),
                FontChoice::Inter => Some("Inter"),
                FontChoice::JetbrainsMono | FontChoice::Mono => Some("JetBrains Mono"),
                _ => None,
            }
            .map(str::to_owned);
        }
        if let Some(lyrics) = lyrics.ok().flatten() {
            let offset = lyrics.offset_ms.saturating_add(lyrics.adjustment_ms);
            media.tv.lyrics = lyrics
                .lines
                .into_iter()
                .filter_map(|line| {
                    Some(pp_cast::TimedLine {
                        t_ms: line.start?.saturating_sub(offset).max(0),
                        line: line.value,
                    })
                })
                .collect();
        }
    }
}

impl CastApi<'_> {
    /// Discovery runs in parallel and is bounded by the individual protocols' deadlines.
    pub async fn discover(&self) -> Vec<Device> {
        let sendspin = self.settings().sendspin_experimental;
        // Headless proof profiles must stay off the LAN.
        if cfg!(debug_assertions) && std::env::var("PP_HEADLESS").as_deref() == Ok("1") {
            let socket = |name| {
                std::env::var(name)
                    .ok()?
                    .parse::<std::net::SocketAddr>()
                    .ok()
                    .filter(|address| address.ip().is_loopback())
            };
            let (Some(address), Some(_)) = (
                socket("PATINA_SNAPCAST_SERVER"),
                socket("PATINA_SNAPCAST_SOURCE"),
            ) else {
                return Vec::new();
            };
            let mut devices = vec![Device {
                id: format!("proof:{address}"),
                name: "Proof receiver".into(),
                protocol: Protocol::Snapcast,
                kind: DeviceKind::Multiroom,
                address,
            }];
            if std::env::var("PP_PLAY_ON_FIXTURES").as_deref() == Ok("1") {
                devices.extend(
                    [
                        ("Living Room TV", Protocol::GoogleCast, DeviceKind::Tv),
                        ("Office Speaker", Protocol::GoogleCast, DeviceKind::Speaker),
                        ("Downstairs", Protocol::GoogleCast, DeviceKind::SpeakerGroup),
                        (
                            "Music Assistant (d5369777-music-assistant)",
                            Protocol::Sendspin,
                            DeviceKind::MusicAssistant,
                        ),
                    ]
                    .into_iter()
                    .map(|(name, protocol, kind)| Device {
                        id: format!("proof:{name}"),
                        name: pp_cast::friendly_name(name, "Receiver"),
                        protocol,
                        kind,
                        address: "127.0.0.1:0".parse().expect("loopback fixture"),
                    }),
                );
            }
            devices.retain(|device| sendspin || device.protocol != Protocol::Sendspin);
            return devices;
        }
        let tasks: Vec<_> = DISCOVERY
            .iter()
            .filter(|(protocol, _)| sendspin || *protocol != Protocol::Sendspin)
            .map(|&(_, discover)| {
                tokio::task::spawn_blocking(move || discover(Duration::from_millis(1200)))
            })
            .collect();
        let mut devices = Vec::new();
        for task in tasks {
            if let Ok(Ok(found)) = task.await {
                devices.extend(found);
            }
        }
        let mut known = std::collections::HashSet::new();
        devices.retain(|device| known.insert((device.protocol, device.id.clone())));
        devices.sort_by_cached_key(|device| device.name.to_lowercase());
        devices
    }

    pub fn tv_screen(&self) -> TvScreen {
        match self
            .0
            .core
            .settings
            .get(TV_SCREEN)
            .as_ref()
            .and_then(serde_json::Value::as_str)
        {
            Some("lyrics") => TvScreen::Lyrics,
            Some("google") => TvScreen::Google,
            _ => TvScreen::Patina,
        }
    }

    pub fn requires_google_standard(&self) -> bool {
        let address = self.0.core.accounts.active_server_address();
        tv_screen_for_server(TvScreen::Patina, address.as_deref()) == TvScreen::Google
    }

    pub async fn set_tv_screen(&self, screen: TvScreen) -> Result<(), Failure> {
        let value = match screen {
            TvScreen::Patina => "patina",
            TvScreen::Lyrics => "lyrics",
            TvScreen::Google => "google",
        };
        self.0.settings().set(TV_SCREEN.into(), value.into()).await
    }

    pub async fn select(&self, device: Device) -> Result<(), Failure> {
        let _selection = self.0.core.cast_selection.lock().await;
        self.allow_protocol(device.protocol)?;
        if self.0.core.accounts.is_local() {
            return Err(local_cast_unavailable());
        }
        if self
            .current()
            .is_some_and(|current| current.id == device.id && current.protocol == device.protocol)
        {
            return Ok(());
        }
        let snapcast = self.settings().snapcast;
        let snap_source = if device.protocol == Protocol::Snapcast {
            self.snapcast_source().await?
        } else {
            None
        };
        let profile = self.0.core.settings.directory().to_owned();
        let remembered = device.clone();
        let preferred_screen = self.tv_screen();
        let address = self.0.core.accounts.active_server_address();
        let screen = tv_screen_for_server(preferred_screen, address.as_deref());
        if device.protocol == Protocol::GoogleCast && screen != preferred_screen {
            tracing::info!("Using Google standard because the music server is not on HTTPS");
        }
        let app = Arc::downgrade(&self.0.core);
        let runtime = self.0.core.runtime.clone();
        let session = tokio::task::spawn_blocking(move || {
            let connect_error =
                |_| failed("Could not connect. Check that the receiver is still online.");
            let (renderer, screen): (Box<dyn Renderer>, _) = match device.protocol {
                Protocol::GoogleCast => {
                    let renderer = pp_cast::GoogleCast::connect_with_screen(&device, screen)
                        .map_err(connect_error)?;
                    let presentation = renderer.uses_patina_screen().then_some(CastScreen {
                        app,
                        runtime,
                        show_lyrics: screen == TvScreen::Lyrics,
                    });
                    (Box::new(renderer), presentation)
                }
                Protocol::Sendspin => (
                    Box::new(
                        pp_cast::Sendspin::connect_with_profile(&device, &profile)
                            .map_err(connect_error)?,
                    ),
                    None,
                ),
                Protocol::Snapcast => (
                    Box::new(
                        pp_cast::Snapcast::connect_configured(
                            &device,
                            snap_source,
                            &snapcast.stream,
                            snapcast.rate,
                            snapcast.channels,
                        )
                        .map_err(connect_error)?,
                    ),
                    None,
                ),
            };
            Remote::start_with_screen(device, renderer, screen)
        })
        .await
        .map_err(|_| failed("Could not start the receiver connection."))??;
        self.0.core.control.route(Some(session)).await?;
        if let Err(error) = self.remember(remembered).await {
            tracing::warn!(message = %error.message, "Could not remember casting output");
        }
        Ok(())
    }

    pub async fn local(&self) -> Result<(), Failure> {
        let _selection = self.0.core.cast_selection.lock().await;
        self.0.core.control.route(None).await
    }

    pub async fn stop_casting(&self) -> Result<(), Failure> {
        let _selection = self.0.core.cast_selection.lock().await;
        self.0.core.control.stop_casting().await
    }

    pub fn current(&self) -> Option<Device> {
        self.0.core.control.view().borrow().state.renderer.clone()
    }
}

pub(crate) enum Command {
    Load {
        media: Box<Media>,
        next: Option<Box<Media>>,
        track: Option<Box<CastTrack>>,
        position: Duration,
        autoplay: bool,
    },
    Play,
    Pause,
    Seek(Duration),
    Stop,
    Volume(f32),
    Mute(bool),
    Disconnect(mpsc::Sender<pp_cast::Result<Option<Duration>>>),
}

impl Command {
    fn execute(
        self,
        renderer: &mut dyn Renderer,
        screen: Option<&CastScreen>,
    ) -> pp_cast::Result<()> {
        match self {
            Self::Load {
                mut media,
                next,
                track,
                position,
                autoplay,
            } => {
                if let (Some(screen), Some(track)) = (screen, track) {
                    screen.decorate(&mut media, &track);
                }
                renderer.load_with_next(&media, next.as_deref(), position, autoplay)
            }
            Self::Play => renderer.play(),
            Self::Pause => renderer.pause(),
            Self::Seek(position) => renderer.seek(position),
            Self::Stop => renderer.stop(),
            Self::Volume(volume) => renderer.set_volume(volume),
            Self::Mute(muted) => renderer.set_muted(muted),
            Self::Disconnect(_) => unreachable!("handled by the worker"),
        }
    }
}

const CAST_LOAD_DELAY: Duration = Duration::from_millis(250);

pub(crate) const RECONNECTING: &str = "receiver-reconnecting";

enum Update {
    State(u64, Status),
    Waiting(bool),
    Pairing(Option<Pairing>),
    Failed(bool),
}

pub(crate) struct Remote {
    pub device: Device,
    pub input: Input,
    pub loaded: Option<String>,
    pub patina_screen: bool,
    pub waiting: bool,
    pub pairing: Option<Pairing>,
    pub format: pp_audio::AudioSpec,
    pub local_volume: f32,
    pub local_muted: bool,
    pub output: Option<pp_audio::StreamOutput>,
    pub render_at: std::time::Instant,
    commands: mpsc::Sender<(u64, u64, Command)>,
    pcm: mpsc::SyncSender<(u64, Vec<i16>)>,
    events: mpsc::Receiver<Update>,
    serial: u64,
    pcm_epoch: u64,
}

impl Remote {
    #[cfg(test)]
    pub(crate) fn start(device: Device, renderer: Box<dyn Renderer>) -> Result<Self, Failure> {
        Self::start_with_screen(device, renderer, None)
    }

    #[cfg(test)]
    pub(crate) fn start_patina_test(
        device: Device,
        renderer: Box<dyn Renderer>,
        app: &App,
    ) -> Result<Self, Failure> {
        Self::start_with_screen(
            device,
            renderer,
            Some(CastScreen {
                app: Arc::downgrade(&app.core),
                runtime: app.core.runtime.clone(),
                show_lyrics: false,
            }),
        )
    }

    fn start_with_screen(
        device: Device,
        mut renderer: Box<dyn Renderer>,
        screen: Option<CastScreen>,
    ) -> Result<Self, Failure> {
        let patina_screen = screen.is_some();
        let cast_v2 = device.protocol == Protocol::GoogleCast;
        let input = renderer.input();
        let waiting = renderer.waiting_for_approval();
        let pairing = renderer.pairing();
        let (rate, channels) = renderer.pcm_format();
        let format = pp_audio::AudioSpec { rate, channels };
        let mut last_pairing = pairing.clone();
        let poll_every = match input {
            Input::MediaUrl => Duration::from_millis(400),
            Input::Pcm => Duration::from_millis(100),
        };
        let (commands, requests) = mpsc::channel();
        let (pcm, samples) = mpsc::sync_channel::<(u64, Vec<i16>)>(16);
        let (updates, events) = mpsc::channel();
        thread::Builder::new()
            .name("patina-renderer".into())
            .spawn(move || {
                let mut serial = 0;
                let mut pcm_epoch = 0;
                let mut next_poll = std::time::Instant::now();
                let mut waiting = waiting;
                let mut stopped = false;
                let mut failed_route = false;
                let mut reported_loss = false;
                let mut pending_load: Option<(std::time::Instant, Command)> = None;
                let execute = |command: Command, renderer: &mut dyn Renderer| {
                    match command.execute(renderer, screen.as_ref()) {
                        Err(error) if cast_v2 => {
                            // The command deadline and the transport heartbeat
                            // are independent. Let polling decide reachability.
                            tracing::warn!(%error, "Cast command did not complete");
                            Ok(())
                        }
                        result => result,
                    }
                };
                loop {
                    let action = requests.recv_timeout(Duration::from_millis(5));
                    let result = match action {
                        Ok((_, _, Command::Disconnect(done))) => {
                            let pending = pending_load.take().is_some();
                            let outcome = if stopped {
                                Ok(None)
                            } else {
                                renderer
                                    .disconnect_with_position()
                                    .map(|position| if pending { None } else { position })
                            };
                            stopped = outcome.is_ok();
                            let _ = done.send(outcome);
                            continue;
                        }
                        Ok((revision, epoch, command)) if !stopped && !failed_route => {
                            serial = revision;
                            pcm_epoch = epoch;
                            match command {
                                Command::Load { .. } if cast_v2 => {
                                    pending_load = Some((
                                        std::time::Instant::now() + CAST_LOAD_DELAY,
                                        command,
                                    ));
                                    continue;
                                }
                                Command::Stop => pending_load = None,
                                _ => {}
                            }
                            if let Some((
                                _,
                                Command::Load {
                                    autoplay, position, ..
                                },
                            )) = &mut pending_load
                            {
                                match command {
                                    Command::Play => {
                                        *autoplay = true;
                                        continue;
                                    }
                                    Command::Pause => {
                                        *autoplay = false;
                                        continue;
                                    }
                                    Command::Seek(time) => {
                                        *position = time;
                                        continue;
                                    }
                                    _ => {}
                                }
                            }
                            execute(command, &mut *renderer)
                        }
                        Ok(_) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) if stopped || failed_route => continue,
                        Err(mpsc::RecvTimeoutError::Timeout) if pending_load.is_some() => {
                            if pending_load
                                .as_ref()
                                .is_some_and(|(when, _)| std::time::Instant::now() >= *when)
                            {
                                let (_, load) = pending_load.take().expect("pending Cast load");
                                execute(load, &mut *renderer)
                            } else {
                                // The application's selected track is already ahead of the receiver.
                                continue;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            let approval = renderer.waiting_for_approval();
                            if waiting != approval {
                                waiting = approval;
                                let _ = updates.send(Update::Waiting(approval));
                            }
                            let mut result = Ok(());
                            if input == Input::Pcm {
                                for (revision, block) in samples.try_iter().take(4) {
                                    if revision == pcm_epoch && !waiting {
                                        result = renderer.push_pcm(&block);
                                        if result.is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                            if result.is_ok() && std::time::Instant::now() >= next_poll {
                                next_poll = std::time::Instant::now() + poll_every;
                                let pairing = renderer.pairing();
                                if pairing != last_pairing {
                                    last_pairing.clone_from(&pairing);
                                    let _ = updates.send(Update::Pairing(pairing));
                                }
                                match renderer.poll() {
                                    Ok(Some(status)) => {
                                        reported_loss = false;
                                        let _ = updates.send(Update::State(serial, status));
                                    }
                                    Ok(None) => {}
                                    Err(error) => result = Err(error),
                                }
                            }
                            result
                        }
                    };
                    if result.is_err() {
                        // An unreachable URL receiver can still be audible. Keep its worker
                        // alive to reattach, and let a confirmed stop release the output.
                        let independent =
                            renderer.may_play_independently() || renderer.waiting_for_approval();
                        if !reported_loss || !independent {
                            let _ = updates.send(Update::Failed(independent));
                        }
                        reported_loss = independent;
                        failed_route = !independent;
                    }
                }
                if !stopped {
                    let _ = renderer.disconnect();
                }
            })
            .map_err(|_| failed("Could not start the receiver worker."))?;
        Ok(Self {
            device,
            input,
            commands,
            pcm,
            events,
            serial: 0,
            pcm_epoch: 0,
            loaded: None,
            patina_screen,
            waiting,
            pairing,
            format,
            local_volume: 1.0,
            local_muted: false,
            output: None,
            render_at: std::time::Instant::now(),
        })
    }

    pub fn send(&mut self, command: Command) -> Result<(), Failure> {
        self.serial += 1;
        if matches!(command, Command::Pause | Command::Seek(_) | Command::Stop) {
            self.pcm_epoch += 1;
        }
        self.commands
            .send((self.serial, self.pcm_epoch, command))
            .map_err(|_| failed("The receiver connection ended."))
    }

    pub fn audio(&self, pcm: Vec<i16>) -> Result<(), Failure> {
        match self.pcm.try_send((self.pcm_epoch, pcm)) {
            Ok(()) | Err(mpsc::TrySendError::Full(_)) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                Err(failed("The receiver stopped accepting audio."))
            }
        }
    }

    pub fn poll(&mut self) -> Result<Option<Status>, Failure> {
        let mut latest = None;
        loop {
            match self.events.try_recv() {
                Ok(Update::Failed(true)) => {
                    return Err(Failure::new(
                        RECONNECTING,
                        "Receiver unreachable. Waiting to reconnect before changing output.",
                    ));
                }
                Ok(Update::Failed(false)) | Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(failed("The receiver connection ended."));
                }
                Ok(Update::Waiting(waiting)) => self.waiting = waiting,
                Ok(Update::Pairing(pairing)) => self.pairing = pairing,
                Ok(Update::State(serial, status)) if serial == self.serial => latest = Some(status),
                Ok(Update::State(..)) => {}
                Err(mpsc::TryRecvError::Empty) => return Ok(latest),
            }
        }
    }

    pub fn disconnect(&mut self) -> Result<Option<Duration>, Failure> {
        let (done, reply) = mpsc::channel();
        self.send(Command::Disconnect(done))?;
        let timeout = match self.device.protocol {
            Protocol::GoogleCast => Duration::from_secs(55),
            _ => Duration::from_secs(20),
        };
        match reply.recv_timeout(timeout) {
            Ok(Ok(position)) => Ok(position),
            _ => Err(failed(
                "Could not confirm that the receiver stopped. Try switching output again when it is reachable.",
            )),
        }
    }
}
