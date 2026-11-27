//! Route selection and the network side of the playback worker.
use crate::{CastApi, Failure};
use pp_cast::{Input, Media, Renderer, Status};
use std::{sync::mpsc, thread, time::Duration};

pub use pp_cast::{Device, DeviceKind, Protocol};

struct Backend {
    discover: fn(Duration) -> pp_cast::Result<Vec<Device>>,
    connect: fn(&Device) -> pp_cast::Result<Box<dyn Renderer>>,
}

impl Backend {
    const fn new<R: Renderer + 'static>() -> Self {
        Self {
            discover: R::discover,
            connect: |device| {
                R::connect(device).map(|renderer| Box::new(renderer) as Box<dyn Renderer>)
            },
        }
    }
}

// One list drives discovery and connection.
const BACKENDS: &[(Protocol, Backend)] = &[
    (Protocol::GoogleCast, Backend::new::<pp_cast::GoogleCast>()),
    (Protocol::Sendspin, Backend::new::<pp_cast::Sendspin>()),
    (Protocol::Snapcast, Backend::new::<pp_cast::Snapcast>()),
];

fn failed(message: &'static str) -> Failure {
    Failure::new("play-on", message)
}

impl CastApi<'_> {
    /// Discovery runs in parallel and is bounded by the individual protocols' deadlines.
    pub async fn discover(&self) -> Vec<Device> {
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
            return devices;
        }
        let tasks: Vec<_> = BACKENDS
            .iter()
            .map(|(_, backend)| {
                tokio::task::spawn_blocking(|| (backend.discover)(Duration::from_millis(1200)))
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

    pub async fn select(&self, device: Device) -> Result<(), Failure> {
        let _selection = self.0.core.cast_selection.lock().await;
        if self
            .current()
            .is_some_and(|current| current.id == device.id && current.protocol == device.protocol)
        {
            return Ok(());
        }
        let backend = BACKENDS
            .iter()
            .find(|(protocol, _)| *protocol == device.protocol)
            .ok_or_else(|| failed("This receiver type is unavailable."))?;
        let session = tokio::task::spawn_blocking(move || {
            let renderer = (backend.1.connect)(&device).map_err(|_| {
                failed("Could not connect. Check that the receiver is still online.")
            })?;
            Remote::start(device, renderer)
        })
        .await
        .map_err(|_| failed("Could not start the receiver connection."))??;
        self.0.core.control.route(Some(session)).await
    }

    pub async fn local(&self) -> Result<(), Failure> {
        let _selection = self.0.core.cast_selection.lock().await;
        self.0.core.control.route(None).await
    }

    pub fn current(&self) -> Option<Device> {
        self.0.core.control.view().borrow().state.renderer.clone()
    }
}

pub(crate) enum Command {
    Load(Box<Media>, Duration, bool),
    Play,
    Pause,
    Seek(Duration),
    Stop,
    Volume(f32),
    Mute(bool),
    Disconnect(mpsc::Sender<bool>),
}

impl Command {
    fn execute(self, renderer: &mut dyn Renderer) -> pp_cast::Result<()> {
        match self {
            Self::Load(media, position, autoplay) => renderer.load(&media, position, autoplay),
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

pub(crate) const RECONNECTING: &str = "receiver-reconnecting";

enum Update {
    State(u64, Status),
    Waiting(bool),
    Failed(bool),
}

pub(crate) struct Remote {
    pub device: Device,
    pub input: Input,
    pub loaded: Option<String>,
    pub waiting: bool,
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
    pub(crate) fn start(device: Device, mut renderer: Box<dyn Renderer>) -> Result<Self, Failure> {
        let input = renderer.input();
        let waiting = renderer.waiting_for_approval();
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
                loop {
                    let action = requests.recv_timeout(Duration::from_millis(5));
                    let result = match action {
                        Ok((_, _, Command::Disconnect(done))) => {
                            if !stopped {
                                stopped = renderer.disconnect().is_ok();
                            }
                            let _ = done.send(stopped);
                            continue;
                        }
                        Ok((revision, epoch, command)) if !stopped && !failed_route => {
                            serial = revision;
                            pcm_epoch = epoch;
                            command.execute(&mut *renderer)
                        }
                        Ok(_) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) if stopped || failed_route => continue,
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
            waiting,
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
                Ok(Update::State(serial, status)) if serial == self.serial => latest = Some(status),
                Ok(Update::State(..)) => {}
                Err(mpsc::TryRecvError::Empty) => return Ok(latest),
            }
        }
    }

    pub fn disconnect(&mut self) -> Result<(), Failure> {
        let (done, reply) = mpsc::channel();
        self.send(Command::Disconnect(done))?;
        match reply.recv_timeout(Duration::from_secs(20)) {
            Ok(true) => Ok(()),
            _ => Err(failed(
                "Could not confirm that the receiver stopped. Try switching output again when it is reachable.",
            )),
        }
    }
}
