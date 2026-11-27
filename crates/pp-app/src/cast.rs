//! Route selection and the network side of the playback worker.
use crate::{CastApi, Failure};
use pp_cast::{Input, Media, Renderer, Status};
use std::{sync::mpsc, thread, time::Duration};

pub use pp_cast::{Device, Protocol};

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

pub(crate) fn local_cast_unavailable() -> Failure {
    failed("Casting music from this computer is coming soon")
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
            return match (
                socket("PATINA_SNAPCAST_SERVER"),
                socket("PATINA_SNAPCAST_SOURCE"),
            ) {
                (Some(address), Some(_)) => vec![Device {
                    id: format!("proof:{address}"),
                    name: "Proof receiver".into(),
                    protocol: Protocol::Snapcast,
                    address,
                }],
                _ => Vec::new(),
            };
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
        if self.0.core.accounts.is_local() {
            return Err(local_cast_unavailable());
        }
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
    Disconnect(mpsc::Sender<()>),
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

pub(crate) struct Remote {
    pub device: Device,
    pub input: Input,
    pub loaded: Option<String>,
    pub local_volume: f32,
    pub local_muted: bool,
    pub output: Option<pp_audio::StreamOutput>,
    pub render_at: std::time::Instant,
    commands: mpsc::Sender<(u64, u64, Command)>,
    pcm: mpsc::SyncSender<(u64, Vec<i16>)>,
    events: mpsc::Receiver<(u64, pp_cast::Result<Status>)>,
    serial: u64,
    pcm_epoch: u64,
}

impl Remote {
    pub(crate) fn start(device: Device, mut renderer: Box<dyn Renderer>) -> Result<Self, Failure> {
        let input = renderer.input();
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
                loop {
                    let action = requests.recv_timeout(Duration::from_millis(5));
                    match action {
                        Ok((_, _, Command::Disconnect(done))) => {
                            let _ = renderer.disconnect();
                            let _ = done.send(());
                            return;
                        }
                        Ok((revision, epoch, command)) => {
                            serial = revision;
                            pcm_epoch = epoch;
                            if let Err(error) = command.execute(&mut *renderer) {
                                let _ = updates.send((serial, Err(error)));
                                break;
                            }
                            // Apply any newer transport edits before moving more audio.
                            continue;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if input == Input::Pcm {
                        // Only matching chunks belong to the current transport epoch.
                        for (revision, block) in samples.try_iter().take(4) {
                            if revision == pcm_epoch
                                && let Err(error) = renderer.push_pcm(&block)
                            {
                                let _ = updates.send((serial, Err(error)));
                                let _ = renderer.disconnect();
                                return;
                            }
                        }
                    }
                    if std::time::Instant::now() >= next_poll {
                        next_poll = std::time::Instant::now() + poll_every;
                        match renderer.poll() {
                            Ok(Some(status)) => {
                                if updates.send((serial, Ok(status))).is_err() {
                                    break;
                                }
                            }
                            Ok(None) => {}
                            Err(error) => {
                                let _ = updates.send((serial, Err(error)));
                                break;
                            }
                        }
                    }
                }
                let _ = renderer.disconnect();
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
        self.pcm
            .try_send((self.pcm_epoch, pcm))
            .map_err(|_| failed("The receiver stopped accepting audio."))
    }

    pub fn poll(&self) -> Result<Option<Status>, Failure> {
        let mut latest = None;
        loop {
            match self.events.try_recv() {
                Ok((_, Err(_))) | Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(failed("The receiver connection ended."));
                }
                Ok((serial, Ok(status))) if serial == self.serial => latest = Some(status),
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => return Ok(latest),
            }
        }
    }

    pub fn disconnect(mut self) {
        let (done, reply) = mpsc::channel();
        if self.send(Command::Disconnect(done)).is_ok() {
            let _ = reply.recv_timeout(Duration::from_millis(500));
        }
    }
}
