//! Sendspin 1.0 source backend.
//!
//! Patina is a source in this protocol: it streams the post-DSP PCM it receives
//! from pp-app to a Sendspin server. The server, not this renderer, selects
//! downstream speakers. Queue and track policy therefore remain in pp-app.
//!
//! The upstream `sendspin` Rust crate (0.4.0) is currently WIP and documents
//! player/receiver sessions. It does not implement the source role or the
//! current Noise KKpsk2 handshake. This backend implements the narrow source
//! path against the normative Sendspin spec instead of pulling that crate's
//! unrelated cpal output stack into pp-cast.

#![forbid(unsafe_code)]

use std::{
    collections::{HashMap, VecDeque},
    fs, io,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use snow::{Builder, TransportState};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{
    Device, DeviceKind, Error, Input, Media, PCM_CHANNELS, PCM_RATE, Pairing, Playback, Protocol,
    Renderer, Result, Status,
};

const SERVICE: &str = "_sendspin-server._tcp.local.";
const CLIENT_NAME: &str = "Patina Player";
const SOURCE_ROLE: &str = "source@v1";
const MAX_PCM_CHUNK_FRAMES: usize = PCM_RATE as usize / 10; // 100 ms; spec allows 5–150 ms.
const PCM_QUEUE_CHUNKS: usize = 16; // bounded to 1.6 s of queued audio.
const SENTINEL_PSK: [u8; 32] = [
    0x1b, 0x5e, 0x24, 0xdb, 0xc1, 0xae, 0xd9, 0x5f, 0xc2, 0xa5, 0xa3, 0x38, 0xa9, 0x0c, 0x05, 0xdf,
    0x44, 0xbd, 0x10, 0xf5, 0xec, 0x1f, 0x4c, 0xd6, 0x6c, 0xbf, 0x86, 0x27, 0x27, 0x67, 0xb9, 0xd3,
];
const NOISE_NAME: &str = "Noise_KKpsk2_25519_ChaChaPoly_SHA256";

#[derive(Clone, Debug)]
struct ServerRecord {
    id: String,
    path: String,
    name: String,
    kind: DeviceKind,
    address: SocketAddr,
}

fn records() -> &'static Mutex<HashMap<String, ServerRecord>> {
    static RECORDS: OnceLock<Mutex<HashMap<String, ServerRecord>>> = OnceLock::new();
    RECORDS.get_or_init(|| Mutex::new(HashMap::new()))
}

enum Command {
    Load(String),
    Play,
    Pause,
    Seek,
    Stop,
    Volume(f32),
    Mute(bool),
    Pcm(Vec<i16>, Instant),
    Disconnect,
}

/// Sendspin source renderer. Pairing and speaker selection are managed by the
/// Sendspin server; pp-app remains the owner of the playback queue.
pub struct Sendspin {
    tx: SyncSender<Command>,
    events: Receiver<Result<Option<Status>>>,
    worker: Option<JoinHandle<()>>,
    desired_playing: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    waiting: Arc<AtomicBool>,
    paired: Arc<AtomicBool>,
    approved: Arc<AtomicBool>,
    code: String,
    queue_id: Option<String>,
}

impl Renderer for Sendspin {
    fn discover(timeout: Duration) -> Result<Vec<Device>> {
        let daemon = ServiceDaemon::new().map_err(err)?;
        let receiver = daemon.browse(SERVICE).map_err(err)?;
        let deadline = Instant::now() + timeout;
        let mut found = HashMap::<String, ServerRecord>::new();
        while Instant::now() < deadline {
            match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(ServiceEvent::ServiceResolved(info)) => {
                    let Some(path) = info.get_property_val_str("path") else {
                        continue;
                    };
                    if !is_absolute_path(path) {
                        continue;
                    }
                    let port = info.get_port();
                    let advertised = info.get_property_val_str("name").unwrap_or_default();
                    let instance = info
                        .get_fullname()
                        .trim_end_matches(SERVICE)
                        .trim_end_matches('.');
                    let music_assistant = [advertised, instance].iter().any(|name| {
                        let words = name.to_ascii_lowercase().replace(['-', '_'], " ");
                        words.contains("music assistant")
                    });
                    let kind = if music_assistant {
                        DeviceKind::MusicAssistant
                    } else {
                        DeviceKind::SendspinServer
                    };
                    let fallback = if music_assistant {
                        "Music Assistant"
                    } else {
                        "Sendspin server"
                    };
                    let name = crate::friendly_name(
                        if advertised.is_empty() && !music_assistant {
                            instance
                        } else {
                            advertised
                        },
                        fallback,
                    );
                    for scoped_ip in info.get_addresses() {
                        let ip = scoped_ip.to_ip_addr();
                        if ip.is_loopback() || ip.is_unspecified() {
                            continue;
                        }
                        let address = SocketAddr::new(ip, port);
                        let id = info.get_fullname().to_string();
                        found.insert(
                            id.clone(),
                            ServerRecord {
                                id,
                                path: path.to_owned(),
                                name: name.clone(),
                                kind,
                                address,
                            },
                        );
                    }
                }
                Ok(ServiceEvent::SearchStopped(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
        let _ = daemon.stop_browse(SERVICE);
        let _ = daemon.shutdown();
        let mut catalog = records().lock().map_err(err)?;
        catalog.clear();
        catalog.extend(found.clone());
        Ok(found
            .into_values()
            .map(|server| Device {
                id: server.id,
                name: server.name,
                protocol: Protocol::Sendspin,
                kind: server.kind,
                address: server.address,
            })
            .collect())
    }

    fn connect(device: &Device) -> Result<Self> {
        Self::connect_from(device, identity_path(None)?)
    }

    fn input(&self) -> Input {
        Input::Pcm
    }

    fn load(&mut self, media: &Media, _position: Duration, _autoplay: bool) -> Result<()> {
        // Natural track changes do not interrupt the source stream or discard
        // queued PCM. The server sees one continuous source timeline.
        self.queue_id = Some(media.queue_id.clone());
        self.send(Command::Load(media.queue_id.clone()))
    }

    fn play(&mut self) -> Result<()> {
        self.desired_playing.store(true, Ordering::SeqCst);
        self.send(Command::Play)
    }

    fn pause(&mut self) -> Result<()> {
        self.desired_playing.store(false, Ordering::SeqCst);
        self.send(Command::Pause)
    }

    fn seek(&mut self, _position: Duration) -> Result<()> {
        // A seek is a source discontinuity. Drop queued source samples and
        // close the current source stream; the server must authorize a fresh
        // start before further audio can be sent.
        self.send(Command::Seek)
    }

    fn stop(&mut self) -> Result<()> {
        self.desired_playing.store(false, Ordering::SeqCst);
        self.queue_id = None;
        self.send(Command::Stop)
    }

    fn set_volume(&mut self, volume: f32) -> Result<()> {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err(Error("volume must be finite and between 0 and 1".into()));
        }
        self.send(Command::Volume(volume))
    }

    fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.send(Command::Mute(muted))
    }

    fn poll(&mut self) -> Result<Option<Status>> {
        match self.events.try_recv() {
            Ok(Ok(status)) => Ok(status),
            Ok(Err(error)) => Err(error),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Error("Sendspin connection closed".into())),
        }
    }

    fn push_pcm(&mut self, samples: &[i16]) -> Result<()> {
        if !samples.len().is_multiple_of(PCM_CHANNELS) {
            return Err(Error(
                "Sendspin PCM must contain complete stereo frames".into(),
            ));
        }
        if self.waiting_for_approval() || !self.desired_playing.load(Ordering::SeqCst) {
            return Ok(());
        }
        let chunk_samples = MAX_PCM_CHUNK_FRAMES * PCM_CHANNELS;
        for chunk in samples.chunks(chunk_samples) {
            self.tx
                .try_send(Command::Pcm(chunk.to_vec(), Instant::now()))
                .or_else(|error| match error {
                    // A slow socket may drop samples, but the selected route must survive.
                    TrySendError::Full(_) => Ok(()),
                    TrySendError::Disconnected(_) => {
                        Err(Error("Sendspin connection closed".into()))
                    }
                })?;
        }
        Ok(())
    }

    fn waiting_for_approval(&self) -> bool {
        self.waiting.load(Ordering::SeqCst)
    }

    fn pairing(&self) -> Option<Pairing> {
        Some(if self.approved.load(Ordering::Acquire) {
            Pairing::Connected
        } else if self.paired.load(Ordering::Acquire) {
            Pairing::Paired
        } else {
            Pairing::Code(self.code.clone())
        })
    }

    fn disconnect(&mut self) -> Result<()> {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.send(Command::Disconnect);
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| Error("Sendspin worker panicked".into()))?;
        }
        Ok(())
    }
}

impl Sendspin {
    pub fn connect_with_profile(device: &Device, profile: &std::path::Path) -> Result<Self> {
        Self::connect_from(device, identity_path(Some(profile))?)
    }

    pub fn is_paired(device: &Device, profile: &std::path::Path) -> Result<bool> {
        Self::is_paired_at(device, &identity_path(Some(profile))?)
    }

    fn is_paired_at(device: &Device, path: &std::path::Path) -> Result<bool> {
        let peers = read_records(&path.with_extension("pairing-peers.json"))?;
        match peers.get(&device.id) {
            Some(server_id) => Ok(load_long_term_psk(path, server_id)?.is_some()),
            None => Ok(false),
        }
    }

    pub fn forget(device: &Device, profile: &std::path::Path) -> Result<()> {
        let path = identity_path(Some(profile))?;
        let peers = read_records(&path.with_extension("pairing-peers.json"))?;
        if let Some(server_id) = peers.get(&device.id) {
            remove_long_term_psk(&path, server_id)?;
        }
        Ok(())
    }

    fn connect_from(device: &Device, identity_file: PathBuf) -> Result<Self> {
        if device.protocol != Protocol::Sendspin {
            return Err(Error("device is not a Sendspin server".into()));
        }
        let record = records()
            .lock()
            .map_err(err)?
            .get(&device.id)
            .filter(|server| server.address == device.address)
            .cloned()
            .or_else(|| {
                device.id.starts_with("manual:").then(|| ServerRecord {
                    id: device.id.clone(),
                    path: "/sendspin".into(),
                    name: device.name.clone(),
                    kind: device.kind,
                    address: device.address,
                })
            })
            .ok_or_else(|| Error("Sendspin discovery record expired; discover again".into()))?;
        let identity = load_identity(&identity_file)?;
        let code = pairing_token(&identity.public, &identity.pairing_psk);
        let paired = Arc::new(AtomicBool::new(Self::is_paired_at(device, &identity_file)?));
        let approved = Arc::new(AtomicBool::new(false));
        let worker_paired = paired.clone();
        let worker_approved = approved.clone();
        let (tx, rx) = mpsc::sync_channel(PCM_QUEUE_CHUNKS + 8);
        let (event_tx, events) = mpsc::channel();
        let desired_playing = Arc::new(AtomicBool::new(false));
        let worker_playing = Arc::clone(&desired_playing);
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shutdown = Arc::clone(&shutdown);
        let waiting = Arc::new(AtomicBool::new(true));
        let worker_waiting = Arc::clone(&waiting);
        let clock_origin = Instant::now();
        let device_id = device.id.clone();
        let worker = thread::Builder::new()
            .name("patina-sendspin".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = event_tx.send(Err(Error(format!("Sendspin runtime: {error}"))));
                        return;
                    }
                };
                runtime.block_on(session_loop(
                    record,
                    identity,
                    rx,
                    &Session {
                        desired_playing: &worker_playing,
                        shutdown: &worker_shutdown,
                        waiting: &worker_waiting,
                        clock_origin,
                        events: &event_tx,
                        paired: &worker_paired,
                        approved: &worker_approved,
                        identity_file: &identity_file,
                        device_id: &device_id,
                    },
                ));
            })
            .map_err(err)?;
        Ok(Self {
            tx,
            events,
            worker: Some(worker),
            desired_playing,
            shutdown,
            waiting,
            paired,
            approved,
            code,
            queue_id: None,
        })
    }

    fn send(&self, command: Command) -> Result<()> {
        self.tx.try_send(command).map_err(|error| match error {
            TrySendError::Full(_) => Error("Sendspin command queue is full".into()),
            TrySendError::Disconnected(_) => Error("Sendspin connection closed".into()),
        })
    }
}

impl Drop for Sendspin {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.tx.try_send(Command::Disconnect);
    }
}

#[derive(Clone)]
struct Identity {
    public: Vec<u8>,
    private: Vec<u8>,
    public_id: String,
    pairing_psk: Vec<u8>,
}

#[derive(Clone, Debug)]
struct TimeFilter {
    offset_us: f64,
    drift: f64,
    p_oo: f64,
    p_od: f64,
    p_dd: f64,
    last_update_us: i64,
    count: usize,
    use_drift: bool,
}

impl Default for TimeFilter {
    fn default() -> Self {
        Self {
            offset_us: 0.0,
            drift: 0.0,
            p_oo: f64::INFINITY,
            p_od: 0.0,
            p_dd: 0.0,
            last_update_us: 0,
            count: 0,
            use_drift: false,
        }
    }
}

impl TimeFilter {
    fn update(&mut self, time_added_us: i64, measurement_us: f64, max_error_us: f64) {
        if time_added_us <= self.last_update_us || max_error_us <= 0.0 {
            return;
        }
        let dt = (time_added_us - self.last_update_us) as f64;
        self.last_update_us = time_added_us;
        let variance = (0.5 * max_error_us).powi(2);
        if self.count == 0 {
            self.offset_us = measurement_us;
            self.p_oo = variance;
            self.drift = 0.0;
            self.count = 1;
            return;
        }
        if self.count == 1 {
            self.drift = (measurement_us - self.offset_us) / dt;
            self.p_dd = (self.p_oo + variance) / dt.powi(2);
            self.offset_us = measurement_us;
            self.p_oo = variance;
            self.count = 2;
            return;
        }

        let predicted_offset = self.offset_us + self.drift * dt;
        let mut p_oo = self.p_oo + 2.0 * self.p_od * dt + self.p_dd * dt.powi(2);
        let mut p_od = self.p_od + self.p_dd * dt;
        let mut p_dd = self.p_dd + 1e-22 * dt;
        let residual = measurement_us - predicted_offset;
        if self.count < 100 {
            self.count += 1;
        } else if residual.abs() > 3.0 * max_error_us {
            p_oo *= 4.0;
            p_od *= 4.0;
            p_dd *= 4.0;
        }
        let innovation = p_oo + variance;
        let k_o = p_oo / innovation;
        let k_d = p_od / innovation;
        self.offset_us = predicted_offset + k_o * residual;
        self.drift += k_d * residual;
        self.p_oo = p_oo - k_o * p_oo;
        self.p_od = p_od - k_d * p_oo;
        self.p_dd = p_dd - k_d * p_od;
        self.use_drift = self.drift.powi(2) > 4.0 * self.p_dd;
    }

    fn server_time(&self, client_us: i64) -> i64 {
        let drift = if self.use_drift { self.drift } else { 0.0 };
        round_away(self.offset_us + drift * (client_us - self.last_update_us) as f64)
            .saturating_add(client_us)
    }
}

fn round_away(value: f64) -> i64 {
    if value >= 0.0 {
        (value + 0.5).floor() as i64
    } else {
        (value - 0.5).ceil() as i64
    }
}

fn identity_path(profile: Option<&std::path::Path>) -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("PATINA_SENDSPIN_IDENTITY") {
        return Ok(PathBuf::from(path));
    }
    if let Some(profile) = profile {
        return Ok(profile.join("sendspin-identity"));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| Error("XDG_CONFIG_HOME or HOME is required for Sendspin identity".into()))?;
    Ok(config.join("patina-player").join("sendspin-identity"))
}

fn load_identity(path: &std::path::Path) -> Result<Identity> {
    let private = load_or_create_secret(path)?;
    let secret: [u8; 32] = private
        .as_slice()
        .try_into()
        .map_err(|_| Error("Sendspin identity file must contain exactly 32 bytes".into()))?;
    let public = PublicKey::from(&StaticSecret::from(secret))
        .to_bytes()
        .to_vec();
    let pairing_path = path.with_extension("pairing-psk");
    let pairing_psk = load_or_create_secret(&pairing_path)?;
    Ok(Identity {
        public: public.clone(),
        private,
        public_id: URL_SAFE_NO_PAD.encode(&public),
        pairing_psk,
    })
}

fn load_or_create_secret(path: &std::path::Path) -> Result<Vec<u8>> {
    match fs::read(path) {
        Ok(secret) if secret.len() == 32 => Ok(secret),
        Ok(_) => Err(Error(format!(
            "{} must contain exactly 32 bytes",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let params = NOISE_NAME.parse().map_err(err)?;
            let pair = Builder::new(params).generate_keypair().map_err(err)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(err)?;
            }
            write_secret(path, &pair.private)?;
            Ok(pair.private)
        }
        Err(error) => Err(err(error)),
    }
}

fn psk_id(psk: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(b"sendspin-psk-id-v1");
    digest.update(psk);
    URL_SAFE_NO_PAD.encode(digest.finalize())
}

fn pairing_token(public: &[u8], pairing_psk: &[u8]) -> String {
    let mut payload = Vec::with_capacity(public.len() + pairing_psk.len());
    payload.extend_from_slice(public);
    payload.extend_from_slice(pairing_psk);
    let body = data_encoding::BASE32_NOPAD
        .encode(&payload)
        .replace('2', "9");
    format!("SP:0{body}")
}

fn make_responder(
    identity: &Identity,
    server_static: &[u8],
    prologue: &[u8],
    psk: &[u8],
) -> Result<snow::HandshakeState> {
    let psk: &[u8; 32] = psk
        .try_into()
        .map_err(|_| Error("Sendspin PSK must contain exactly 32 bytes".into()))?;
    let params = NOISE_NAME.parse().map_err(err)?;
    Builder::new(params)
        .local_private_key(&identity.private)
        .map_err(err)?
        .remote_public_key(server_static)
        .map_err(err)?
        .prologue(prologue)
        .map_err(err)?
        .psk(2, psk)
        .map_err(err)?
        .build_responder()
        .map_err(err)
}

static PAIRING_STORE: Mutex<()> = Mutex::new(());

fn read_records(path: &std::path::Path) -> Result<HashMap<String, String>> {
    match fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents).map_err(err),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(error) => Err(err(error)),
    }
}

fn remember_pairing_peer(path: &std::path::Path, device_id: &str, server_id: &str) -> Result<()> {
    let _store = PAIRING_STORE.lock().map_err(err)?;
    let path = path.with_extension("pairing-peers.json");
    let mut peers = read_records(&path)?;
    if peers.get(device_id).is_none_or(|value| value != server_id) {
        peers.insert(device_id.to_owned(), server_id.to_owned());
        write_private_file(&path, &serde_json::to_vec(&peers).map_err(err)?)?;
    }
    Ok(())
}

fn load_long_term_psk(path: &std::path::Path, server_id: &str) -> Result<Option<Vec<u8>>> {
    let records = read_records(&path.with_extension("pairings.json"))?;
    records
        .get(server_id)
        .map(|encoded| {
            let psk = URL_SAFE_NO_PAD.decode(encoded).map_err(err)?;
            if psk.len() != 32 {
                return Err(Error(
                    "stored Sendspin long-term PSK must contain 32 bytes".into(),
                ));
            }
            Ok(psk)
        })
        .transpose()
}

fn save_long_term_psk(identity_file: &std::path::Path, server_id: &str, psk: &[u8]) -> Result<()> {
    let _store = PAIRING_STORE.lock().map_err(err)?;
    let path = identity_file.with_extension("pairings.json");
    let mut records = read_records(&path)?;
    records.insert(server_id.to_owned(), URL_SAFE_NO_PAD.encode(psk));
    write_private_file(&path, &serde_json::to_vec(&records).map_err(err)?)
}

fn remove_long_term_psk(identity_file: &std::path::Path, server_id: &str) -> Result<()> {
    let _store = PAIRING_STORE.lock().map_err(err)?;
    let path = identity_file.with_extension("pairings.json");
    let mut records = read_records(&path)?;
    if records.remove(server_id).is_some() {
        write_private_file(&path, &serde_json::to_vec(&records).map_err(err)?)?;
    }
    Ok(())
}

#[cfg(unix)]
fn write_secret(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(err)?;
    file.write_all(bytes).map_err(err)
}

#[cfg(not(unix))]
fn write_secret(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes).map_err(err)
}

fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    let _ = fs::remove_file(&temporary);
    write_secret(&temporary, bytes)?;
    fs::rename(temporary, path).map_err(err)
}

struct Session<'a> {
    desired_playing: &'a AtomicBool,
    shutdown: &'a AtomicBool,
    waiting: &'a AtomicBool,
    clock_origin: Instant,
    events: &'a mpsc::Sender<Result<Option<Status>>>,
    paired: &'a AtomicBool,
    approved: &'a AtomicBool,
    identity_file: &'a std::path::Path,
    device_id: &'a str,
}

async fn session_loop(
    server: ServerRecord,
    identity: Identity,
    commands: Receiver<Command>,
    session: &Session<'_>,
) {
    let mut retry = Duration::from_millis(500);
    // Both generations report the same protocol version. 10.2 silently drops
    // the source role without the support object; strict 11 rejects it up front.
    let mut legacy_source_hello = true;
    let url = format!("ws://{}{}", server.address, server.path);
    while !session.shutdown.load(Ordering::SeqCst) {
        session.waiting.store(true, Ordering::SeqCst);
        let started = Instant::now();
        tracing::info!(address = %server.address, "Connecting to Sendspin server");
        match tokio::time::timeout(Duration::from_secs(5), connect_async(&url)).await {
            Ok(Ok((socket, _))) => {
                tracing::info!(address = %server.address, "Sendspin WebSocket connected");
                // Reconnect with the same identity and retain output ownership during setup.
                match connected(
                    socket,
                    &identity,
                    &commands,
                    session,
                    &mut legacy_source_hello,
                )
                .await
                {
                    Ok(()) => tracing::info!("Sendspin connection closed"),
                    Err(error) => tracing::info!(%error, "Sendspin session ended with an error"),
                }
            }
            Ok(Err(error)) => tracing::info!(%error, "Sendspin WebSocket connection failed"),
            Err(_) => tracing::info!("Sendspin WebSocket connection timed out"),
        }
        if started.elapsed() >= Duration::from_secs(10) {
            retry = Duration::from_millis(500);
        }
        session.waiting.store(true, Ordering::SeqCst);
        session.approved.store(false, Ordering::Release);
        let wake_at = Instant::now() + retry;
        while Instant::now() < wake_at && !session.shutdown.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        retry = (retry * 2).min(Duration::from_secs(10));
    }
}

async fn connected(
    socket: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    identity: &Identity,
    commands: &Receiver<Command>,
    session: &Session<'_>,
    legacy_source_hello: &mut bool,
) -> Result<()> {
    let Session {
        desired_playing,
        shutdown,
        waiting,
        clock_origin,
        events,
        ..
    } = session;
    let clock_origin = *clock_origin;
    let (mut sink, mut stream) = socket.split();
    let client_init = json!({
        "type": "client/init",
        "payload": {"client_id": identity.public_id, "version": 1, "suite": "25519_ChaChaPoly_SHA256"}
    });
    let init_bytes = serde_json::to_vec(&client_init).map_err(err)?;
    sink.send(Message::Text(
        String::from_utf8(init_bytes.clone()).map_err(err)?.into(),
    ))
    .await
    .map_err(err)?;
    let server_init_bytes = recv_text(&mut stream).await?;
    let server_init: Value = serde_json::from_slice(&server_init_bytes).map_err(err)?;
    if msg_type(&server_init) == Some("server/error") {
        let reason = match server_init["payload"]["reason"].as_str() {
            Some("unsupported_version") => "unsupported version",
            Some("unsupported_suite") => "unsupported cipher suite",
            Some("malformed") => "malformed request",
            _ => "unknown reason",
        };
        return Err(Error(format!(
            "Sendspin server rejected client/init: {reason}"
        )));
    }
    if msg_type(&server_init) != Some("server/init")
        || server_init["payload"]["version"].as_u64() != Some(1)
    {
        return Err(Error("invalid Sendspin server/init".into()));
    }
    let server_id = server_init["payload"]["server_id"]
        .as_str()
        .ok_or_else(|| Error("Sendspin server/init omitted server_id".into()))?
        .to_owned();
    let server_static = URL_SAFE_NO_PAD.decode(&server_id).map_err(err)?;
    if server_static.len() != 32 {
        return Err(Error("Sendspin server_id must decode to 32 bytes".into()));
    }
    let noise_json = recv_text(&mut stream).await?;
    let noise_envelope: Value = serde_json::from_slice(&noise_json).map_err(err)?;
    if msg_type(&noise_envelope) != Some("noise/handshake") {
        return Err(Error("expected Sendspin noise/handshake".into()));
    }
    let handshake_data = URL_SAFE_NO_PAD
        .decode(
            noise_envelope["payload"]["data"]
                .as_str()
                .ok_or_else(|| Error("missing Noise data".into()))?,
        )
        .map_err(err)?;
    let prologue = [init_bytes.as_slice(), server_init_bytes.as_slice()].concat();
    let mut probe = make_responder(identity, &server_static, &prologue, &SENTINEL_PSK)?;
    let mut inner = vec![0; 1024];
    let inner_len = probe
        .read_message(&handshake_data, &mut inner)
        .map_err(err)?;
    let server_psk: Value = serde_json::from_slice(&inner[..inner_len]).map_err(err)?;
    let category = server_psk["psk_category"]
        .as_str()
        .ok_or_else(|| Error("Sendspin Noise challenge omitted psk_category".into()))?;
    let claimed_psk_id = server_psk["psk_id"]
        .as_str()
        .ok_or_else(|| Error("Sendspin Noise challenge omitted psk_id".into()))?;
    let candidate = match category {
        "sn" => Some(SENTINEL_PSK.to_vec()),
        "pr" => Some(identity.pairing_psk.clone()),
        "lt" => load_long_term_psk(session.identity_file, &server_id)?,
        _ => {
            return Err(Error(
                "Sendspin Noise challenge has unknown PSK category".into(),
            ));
        }
    };
    let selected = candidate
        .filter(|candidate| psk_id(candidate) == claimed_psk_id)
        .unwrap_or_else(|| SENTINEL_PSK.to_vec());
    let matched_category = if selected == SENTINEL_PSK {
        "sn"
    } else {
        category
    };
    let (mut handshake, inner_len) = if selected == SENTINEL_PSK {
        (probe, inner_len)
    } else {
        let mut handshake = make_responder(identity, &server_static, &prologue, &selected)?;
        let inner_len = handshake
            .read_message(&handshake_data, &mut inner)
            .map_err(err)?;
        (handshake, inner_len)
    };
    let matched_payload: Value = serde_json::from_slice(&inner[..inner_len]).map_err(err)?;
    if matched_payload["psk_id"].as_str() != Some(claimed_psk_id) {
        return Err(Error(
            "Sendspin Noise PSK challenge did not validate".into(),
        ));
    }
    let mut response = vec![0; 1024];
    let response_len = handshake.write_message(b"{}", &mut response).map_err(err)?;
    response.truncate(response_len);
    let response_json =
        json!({"type":"noise/handshake", "payload":{"data":URL_SAFE_NO_PAD.encode(response)}});
    send_text(&mut sink, &response_json).await?;
    let mut handshake_hash = handshake.get_handshake_hash().to_vec();
    let mut transport = handshake.into_transport_mode().map_err(err)?;
    let server_hello = recv_encrypted_json(&mut stream, &mut transport).await?;
    if msg_type(&server_hello) != Some("server/hello") {
        return Err(Error("expected Sendspin server/hello".into()));
    }
    let codecs = server_hello["payload"]["source@v1_support"]["supported_codecs"].as_array();
    let pcm = codecs.is_some_and(|codecs| codecs.iter().any(|codec| codec == "pcm"));
    tracing::info!(
        source_role = codecs.is_some(),
        pcm,
        "Received Sendspin server/hello"
    );
    if !pcm {
        let reason = if codecs.is_none() {
            "Sendspin server does not advertise source@v1 support"
        } else {
            "Sendspin server does not advertise the required PCM source codec"
        };
        return Err(Error(reason.into()));
    }
    let legacy = *legacy_source_hello;
    send_encrypted_json(&mut sink, &mut transport, &client_hello(legacy)).await?;
    tracing::info!(
        role = SOURCE_ROLE,
        legacy_source_support = legacy,
        "Sent Sendspin client/hello"
    );
    let Some(mut activation) = recv_encrypted_json_or_close(&mut stream, &mut transport).await?
    else {
        if legacy {
            *legacy_source_hello = false;
            tracing::info!(
                "Sendspin server closed after legacy hello; retrying with the current hello"
            );
        }
        return Err(Error(
            "Sendspin server closed before activating the source".into(),
        ));
    };
    if msg_type(&activation) != Some("server/activate") {
        return Err(Error("expected Sendspin server/activate".into()));
    }
    let pairing = PairingContext {
        identity,
        server_static: &server_static,
        server_id: &server_id,
        session,
    };
    log_activation(
        &activation,
        activation_has_source(&activation),
        has_activity(&activation, "playback"),
    );
    if has_activity(&activation, "pairing") {
        if matched_category != "pr" {
            return Err(Error(
                "Sendspin pairing did not authenticate with the pairing token".into(),
            ));
        }
        (transport, handshake_hash, activation) = pairing
            .finish(
                &mut sink,
                &mut stream,
                transport,
                &handshake_hash,
                &activation,
            )
            .await?;
    } else {
        session
            .paired
            .store(matched_category == "lt", Ordering::Release);
        if matched_category == "lt" {
            tracing::info!("Sendspin paired connection authenticated");
            remember_pairing_peer(session.identity_file, session.device_id, &server_id)?;
        }
    }
    // An admitted connection can stay idle without any source role. Handle
    // subsequent activations in the normal loop, with time sync and pings live.
    let active = activation_has_source(&activation);
    let mut time_filter = TimeFilter::default();
    let mut deferred = VecDeque::new();
    let mut next_time_burst = Instant::now();
    let mut announced = false;
    let mut playing = desired_playing.load(Ordering::SeqCst);
    let mut queue_id: Option<String> = None;
    let mut opened = false;
    let mut source_active = active;
    set_source_approved(session, source_active);
    let mut playback_active = has_activity(&activation, "playback");
    let mut volume = 1.0;
    let mut muted = false;
    let mut pending = VecDeque::<(Vec<i16>, Instant)>::new();
    let mut next_pcm_send = Instant::now();
    let mut next_ping = Instant::now() + Duration::from_secs(10);
    loop {
        if shutdown.load(Ordering::SeqCst) {
            if opened {
                send_encrypted_json(
                    &mut sink,
                    &mut transport,
                    &json!({"type":"client-stream/end","payload":{"roles":["source"]}}),
                )
                .await?;
                tracing::info!("Sendspin source stream stopped for disconnect");
            }
            if session.paired.load(Ordering::Acquire)
                && load_long_term_psk(session.identity_file, &server_id)?.is_none()
            {
                send_encrypted_json(
                    &mut sink,
                    &mut transport,
                    &json!({"type":"client/goodbye","payload":{"reason":"unpaired"}}),
                )
                .await?;
            }
            return Ok(());
        }
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Disconnect => {
                    if opened {
                        send_encrypted_json(
                            &mut sink,
                            &mut transport,
                            &json!({"type":"client-stream/end","payload":{"roles":["source"]}}),
                        )
                        .await?;
                        tracing::info!("Sendspin source stream stopped for disconnect");
                    }
                    return Ok(());
                }
                Command::Load(id) => queue_id = Some(id),
                Command::Play => {
                    playing = true;
                    if announced && source_active && !opened {
                        send_encrypted_json(&mut sink, &mut transport,
                            &json!({"type":"client/state","payload":{"available":true,"source":{"signal":"present"}}})).await?;
                    }
                }
                action @ (Command::Pause | Command::Seek | Command::Stop) => {
                    let was_playing = playing;
                    let is_stop = matches!(&action, Command::Stop);
                    playing = matches!(&action, Command::Seek) && was_playing;
                    pending.clear();
                    if opened {
                        send_encrypted_json(
                            &mut sink,
                            &mut transport,
                            &json!({"type":"client-stream/end","payload":{"roles":["source"]}}),
                        )
                        .await?;
                        tracing::info!("Sendspin source stream stopped by Patina");
                        opened = false;
                    }
                    if is_stop {
                        queue_id = None;
                    }
                }
                Command::Volume(value) => volume = value,
                Command::Mute(value) => muted = value,
                Command::Pcm(mut samples, captured_at) if playing => {
                    if captured_at.elapsed() > Duration::from_millis(250) {
                        continue;
                    }
                    let gain = if muted { 0.0 } else { volume };
                    for sample in &mut samples {
                        *sample = (*sample as f32 * gain)
                            .round()
                            .clamp(i16::MIN as f32, i16::MAX as f32)
                            as i16;
                    }
                    pending.push_back((samples, captured_at));
                }
                Command::Pcm(_, _) => {}
            }
        }
        if Instant::now() >= next_ping {
            tokio::time::timeout(
                Duration::from_secs(3),
                sink.send(Message::Ping(Vec::new().into())),
            )
            .await
            .map_err(err)?
            .map_err(err)?;
            next_ping = Instant::now() + Duration::from_secs(10);
        }
        if Instant::now() >= next_time_burst {
            let burst_started = Instant::now();
            let synced = sync_clock_burst(
                &mut sink,
                &mut stream,
                &mut transport,
                clock_origin,
                &mut time_filter,
                &mut deferred,
            )
            .await
            .is_ok();
            if synced && !announced {
                let state = if source_active {
                    json!({"available":true,"source":{"signal":"present"}})
                } else {
                    json!({"available":true})
                };
                send_encrypted_json(
                    &mut sink,
                    &mut transport,
                    &json!({"type":"client/state","payload":state}),
                )
                .await?;
                announced = true;
            }
            next_time_burst = (burst_started + Duration::from_secs(10))
                .max(Instant::now() + Duration::from_secs(1));
        }
        tokio::select! {
            incoming = async {
                if let Some(message) = deferred.pop_front() {
                    return Ok::<_, Error>(Some(message));
                }
                let incoming = stream.next().await.ok_or_else(|| Error("Sendspin websocket closed".into()))?;
                match incoming.map_err(err)? {
                    Message::Binary(bytes) => {
                        let plain = decrypt(&mut transport, bytes.as_ref())?;
                        if plain.first() == Some(&0) {
                            return Ok(Some(serde_json::from_slice(&plain[1..]).map_err(err)?));
                        }
                    }
                    Message::Close(_) => return Err(Error("Sendspin websocket closed by server".into())),
                    Message::Ping(bytes) => sink.send(Message::Pong(bytes)).await.map_err(err)?,
                    _ => {}
                }
                Ok(None)
            } => {
                let Some(message) = incoming? else { continue; };
                match msg_type(&message) {
                    Some("server/time") => {}
                    Some("server/command") => {
                        // aiosendspin 10.2 (MA 2.10) uses playback activity for
                        // output groups. It can start a capture-only role without it.
                        if source_active && (playback_active || legacy) && message["payload"]["source"]["command"].as_str() == Some("start") && !opened {
                            send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client-stream/start","payload":{"source":{"codec":"pcm","sample_rate":PCM_RATE,"channels":PCM_CHANNELS,"bit_depth":16}}})).await?;
                            tracing::info!(sample_rate = PCM_RATE, channels = PCM_CHANNELS, "Sendspin source stream started");
                            opened = true;
                            waiting.store(false, Ordering::SeqCst);
                        } else if message["payload"]["source"]["command"].as_str() == Some("stop") && opened {
                            send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client-stream/end","payload":{"roles":["source"]}})).await?;
                            tracing::info!("Sendspin source stream stopped");
                            opened = false;
                            pending.clear();
                            waiting.store(true, Ordering::SeqCst);
                        }
                    }
                    Some("noise/handshake") => {
                        let (next_transport, next_hash, pairing_activation) = pairing.rehandshake(
                            &mut sink, &mut stream, transport, &handshake_hash,
                            &message, ("pr", &identity.pairing_psk)
                        ).await?;
                        (transport, handshake_hash, activation) = pairing.finish(
                            &mut sink, &mut stream, next_transport, &next_hash, &pairing_activation
                        ).await?;
                        source_active = activation_has_source(&activation);
                        playback_active = has_activity(&activation, "playback");
                        log_activation(&activation, source_active, playback_active);
                        set_source_approved(session, source_active);
                        if source_active && announced {
                            send_encrypted_json(&mut sink, &mut transport,
                                &json!({"type":"client/state","payload":{"available":true,"source":{"signal":"present"}}})).await?;
                        }
                        next_time_burst = Instant::now();
                    }
                    Some("server/activate") => {
                        let had_source = source_active;
                        let had_playback = playback_active;
                        let roles = message["payload"]["active_roles"].as_array();
                        if let Some(roles) = roles {
                            source_active = roles.iter().any(|role| role.as_str() == Some(SOURCE_ROLE));
                        }
                        if let Some(activities) = message["payload"]["activities"].as_array() {
                            playback_active = activities.iter().any(|activity| activity.as_str() == Some("playback"));
                        }
                        log_activation(&message, source_active, playback_active);
                        set_source_approved(session, source_active);
                        if announced && !had_source && source_active {
                            send_encrypted_json(&mut sink, &mut transport,
                                &json!({"type":"client/state","payload":{"available":true,"source":{"signal":"present"}}})).await?;
                        }
                        let source_revoked = !source_active || (had_playback && !playback_active);
                        if source_revoked {
                            waiting.store(true, Ordering::SeqCst);
                        }
                        if source_revoked && opened {
                            send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client-stream/end","payload":{"roles":["source"]}})).await?;
                            tracing::info!("Sendspin source stream stopped");
                            opened = false;
                            pending.clear();
                        }
                    }
                    Some("server/unpair") => {
                        tracing::info!("Sendspin server removed the pairing");
                        remove_long_term_psk(session.identity_file, &server_id)?;
                        session.paired.store(false, Ordering::Release);
                        send_encrypted_json(
                            &mut sink,
                            &mut transport,
                            &json!({"type":"client/goodbye","payload":{"reason":"unpaired"}}),
                        )
                        .await?;
                        return Err(Error("Sendspin server removed this pairing".into()));
                    }
                    Some("server/state") | Some("group/update") => {
                        let playback = message["payload"]["playback_state"].as_str();
                        let state = match playback {
                            Some("playing") => Playback::Playing,
                            Some("stopped") if queue_id.is_some() => Playback::Paused,
                            Some("stopped") => Playback::Ended,
                            _ => Playback::Buffering,
                        };
                        let _ = events.send(Ok(Some(Status { queue_id: queue_id.clone(), playback: state, position: Duration::ZERO, volume: Some(volume), muted: Some(muted) })));
                    }
                    _ => {}
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(10)) => {
                if opened && !pending.is_empty() && Instant::now() >= next_pcm_send {
                    let (chunk, captured_at) = pending.pop_front().expect("pending PCM item exists");
                    if captured_at.elapsed() > Duration::from_millis(150) {
                        continue;
                    }
                    let client_timestamp = captured_at.saturating_duration_since(clock_origin).as_micros() as i64;
                    let timestamp = time_filter.server_time(client_timestamp).max(0);
                    let payload = encode_pcm_chunk(timestamp, &chunk);
                    let mut encrypted = vec![0; payload.len() + 64];
                    let length = transport.write_message(&payload, &mut encrypted).map_err(err)?;
                    encrypted.truncate(length);
                    tokio::time::timeout(
                        Duration::from_secs(3),
                        sink.send(Message::Binary(encrypted.into())),
                    ).await.map_err(err)?.map_err(err)?;
                    let frames = chunk.len() / PCM_CHANNELS;
                    next_pcm_send += Duration::from_micros((frames as u64 * 1_000_000) / PCM_RATE as u64);
                    next_pcm_send = next_pcm_send.max(Instant::now());
                }
            }
        }
    }
}

fn random_secret() -> Result<Vec<u8>> {
    let params = NOISE_NAME.parse().map_err(err)?;
    Builder::new(params)
        .generate_keypair()
        .map(|keypair| keypair.private)
        .map_err(err)
}

struct PairingContext<'a> {
    identity: &'a Identity,
    server_static: &'a [u8],
    server_id: &'a str,
    session: &'a Session<'a>,
}

impl PairingContext<'_> {
    async fn finish<S, R>(
        &self,
        sink: &mut S,
        stream: &mut R,
        mut transport: TransportState,
        hash: &[u8],
        activation: &Value,
    ) -> Result<(TransportState, Vec<u8>, Value)>
    where
        S: Sink<Message> + Unpin,
        S::Error: std::fmt::Display,
        R: Stream<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
            + Unpin,
    {
        if !has_activity(activation, "pairing")
            || activation["payload"]["pairing"]["method"].as_str() != Some("pairing_psk")
        {
            return Err(Error(
                "The Sendspin server did not offer token pairing".into(),
            ));
        }
        tracing::info!("Sendspin token pairing started");
        let long_term_psk = random_secret()?;
        send_encrypted_json(
            sink,
            &mut transport,
            &json!({"type":"client/pair-init","payload":{"pairing_index":1}}),
        )
        .await?;
        send_encrypted_json(sink, &mut transport,
            &json!({"type":"client/pair-finalize","payload":{"long_term_psk":URL_SAFE_NO_PAD.encode(&long_term_psk)}})).await?;
        let finalized = recv_encrypted_json(stream, &mut transport).await?;
        if msg_type(&finalized) != Some("server/pair-finalize") {
            return Err(Error("Sendspin pairing did not finalize".into()));
        }
        save_long_term_psk(self.session.identity_file, self.server_id, &long_term_psk)?;
        remember_pairing_peer(
            self.session.identity_file,
            self.session.device_id,
            self.server_id,
        )?;
        let request = recv_encrypted_json(stream, &mut transport).await?;
        let result = self
            .rehandshake(
                sink,
                stream,
                transport,
                hash,
                &request,
                ("lt", &long_term_psk),
            )
            .await?;
        self.session.paired.store(true, Ordering::Release);
        tracing::info!("Sendspin token pairing complete; saved long-term credential");
        Ok(result)
    }

    async fn rehandshake<S, R>(
        &self,
        sink: &mut S,
        stream: &mut R,
        mut old: TransportState,
        hash: &[u8],
        request: &Value,
        (category, key): (&str, &[u8]),
    ) -> Result<(TransportState, Vec<u8>, Value)>
    where
        S: Sink<Message> + Unpin,
        S::Error: std::fmt::Display,
        R: Stream<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
            + Unpin,
    {
        if msg_type(request) != Some("noise/handshake") {
            return Err(Error("Expected Sendspin Noise re-handshake".into()));
        }
        let encoded = request["payload"]["data"]
            .as_str()
            .ok_or_else(|| Error("Sendspin re-handshake omitted Noise data".into()))?;
        let handshake_data = URL_SAFE_NO_PAD.decode(encoded).map_err(err)?;
        let mut handshake = make_responder(self.identity, self.server_static, hash, key)?;
        let mut inner = vec![0; 1024];
        let len = handshake
            .read_message(&handshake_data, &mut inner)
            .map_err(err)?;
        let payload: Value = serde_json::from_slice(&inner[..len]).map_err(err)?;
        if payload["psk_category"].as_str() != Some(category)
            || payload["psk_id"].as_str() != Some(psk_id(key).as_str())
        {
            return Err(Error(
                "Sendspin re-handshake selected a different credential".into(),
            ));
        }
        let mut response = vec![0; 1024];
        let len = handshake.write_message(b"{}", &mut response).map_err(err)?;
        response.truncate(len);
        send_encrypted_json(
            sink,
            &mut old,
            &json!({"type":"noise/handshake","payload":{"data":URL_SAFE_NO_PAD.encode(response)}}),
        )
        .await?;
        let new_hash = handshake.get_handshake_hash().to_vec();
        let mut new_transport = handshake.into_transport_mode().map_err(err)?;
        let activation = recv_encrypted_json(stream, &mut new_transport).await?;
        if msg_type(&activation) != Some("server/activate") {
            return Err(Error(
                "Sendspin re-handshake did not restore activation".into(),
            ));
        }
        Ok((new_transport, new_hash, activation))
    }
}

fn encode_pcm_chunk(timestamp_us: i64, samples: &[i16]) -> Vec<u8> {
    let mut output = Vec::with_capacity(9 + samples.len() * 2);
    output.push(12);
    output.extend_from_slice(&timestamp_us.to_be_bytes());
    output.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    output
}

fn decrypt(transport: &mut TransportState, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut plain = vec![0; bytes.len()];
    let len = transport.read_message(bytes, &mut plain).map_err(err)?;
    plain.truncate(len);
    Ok(plain)
}

async fn send_encrypted_json<S>(
    sink: &mut S,
    transport: &mut TransportState,
    json: &Value,
) -> Result<()>
where
    S: SinkExt<Message> + Unpin,
    S::Error: std::fmt::Display,
{
    let mut plain = vec![0];
    plain.extend(serde_json::to_vec(json).map_err(err)?);
    let mut encrypted = vec![0; plain.len() + 64];
    let length = transport
        .write_message(&plain, &mut encrypted)
        .map_err(err)?;
    encrypted.truncate(length);
    tokio::time::timeout(
        Duration::from_secs(3),
        sink.send(Message::Binary(encrypted.into())),
    )
    .await
    .map_err(err)?
    .map_err(|error| Error(error.to_string()))
}

async fn recv_encrypted_json<S>(stream: &mut S, transport: &mut TransportState) -> Result<Value>
where
    S: StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    recv_encrypted_json_or_close(stream, transport)
        .await?
        .ok_or_else(|| Error("Sendspin websocket closed".into()))
}

async fn recv_encrypted_json_or_close<S>(
    stream: &mut S,
    transport: &mut TransportState,
) -> Result<Option<Value>>
where
    S: StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .map_err(err)?
            .ok_or_else(|| Error("Sendspin websocket closed".into()))?
            .map_err(err)?
        {
            Message::Binary(bytes) => {
                let plain = decrypt(transport, bytes.as_ref())?;
                if plain.first() != Some(&0) {
                    return Err(Error("expected encrypted Sendspin JSON message".into()));
                }
                return serde_json::from_slice(&plain[1..]).map(Some).map_err(err);
            }
            Message::Close(_) => return Ok(None),
            Message::Ping(_) | Message::Pong(_) => {}
            _ => {
                return Err(Error(
                    "unexpected websocket message during Sendspin handshake".into(),
                ));
            }
        }
    }
}

fn has_activity(activation: &Value, activity: &str) -> bool {
    activation["payload"]["activities"]
        .as_array()
        .is_some_and(|activities| activities.iter().any(|value| value == activity))
}

fn client_hello(legacy: bool) -> Value {
    let mut hello = json!({
        "type": "client/hello",
        "payload": {
            "name": CLIENT_NAME,
            "device_info": {"product_name":"Patina Player", "manufacturer":"Patina", "software_version":env!("CARGO_PKG_VERSION")},
            "supported_roles": [SOURCE_ROLE],
            "supported_pair_methods": {"pairing_psk":{"locations":["operator"]}},
            "unpaired_access": {"enabled":true}
        }
    });
    if legacy {
        hello["payload"]["source@v1_support"] = json!({"features": {"line_sense": true}});
    }
    hello
}

fn log_activation(activation: &Value, source_active: bool, playback_active: bool) {
    tracing::info!(
        source_active,
        playback_active,
        pairing = has_activity(activation, "pairing"),
        "Received Sendspin server/activate"
    );
}

fn set_source_approved(session: &Session<'_>, approved: bool) {
    let previously_approved = session.approved.swap(approved, Ordering::AcqRel);
    if approved && !previously_approved {
        tracing::info!("Sendspin source approved; waiting for the server to select the input");
    } else if !approved && previously_approved {
        tracing::info!("Sendspin source approval revoked");
    }
}

fn activation_has_source(activation: &Value) -> bool {
    activation["payload"]["active_roles"]
        .as_array()
        .is_some_and(|roles| roles.iter().any(|role| role.as_str() == Some(SOURCE_ROLE)))
}

async fn sync_clock_burst<S, R>(
    sink: &mut S,
    stream: &mut R,
    transport: &mut TransportState,
    clock_origin: Instant,
    filter: &mut TimeFilter,
    deferred: &mut VecDeque<Value>,
) -> Result<()>
where
    S: Sink<Message> + Unpin,
    S::Error: std::fmt::Display,
    R: Stream<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let mut best: Option<(f64, f64, i64)> = None;
    for _ in 0..8 {
        let sent_at = clock_origin.elapsed().as_micros() as i64;
        let request = json!({
            "type": "client/time",
            "payload": {"client_transmitted": sent_at}
        });
        send_encrypted_json(sink, transport, &request).await?;
        let response = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let message = stream
                    .next()
                    .await
                    .ok_or_else(|| Error("Sendspin websocket closed during time sync".into()))?
                    .map_err(err)?;
                match message {
                    Message::Binary(bytes) => {
                        let plain = decrypt(transport, bytes.as_ref())?;
                        if plain.first() != Some(&0) {
                            continue;
                        }
                        let message: Value = serde_json::from_slice(&plain[1..]).map_err(err)?;
                        if msg_type(&message) == Some("server/time")
                            && message["payload"]["client_transmitted"].as_i64() == Some(sent_at)
                        {
                            break Ok(message);
                        }
                        if msg_type(&message) == Some("noise/handshake") {
                            deferred.push_back(message);
                            return Err(Error("Clock sync interrupted by Sendspin pairing".into()));
                        }
                        if matches!(
                            msg_type(&message),
                            Some("server/activate" | "server/command" | "server/unpair")
                        ) {
                            if deferred.len() >= 64 {
                                return Err(Error(
                                    "Too many Sendspin control messages during time sync".into(),
                                ));
                            }
                            deferred.push_back(message);
                        }
                    }
                    Message::Ping(bytes) => sink.send(Message::Pong(bytes)).await.map_err(err)?,
                    Message::Close(_) => {
                        break Err(Error("Sendspin server closed during time sync".into()));
                    }
                    _ => {}
                }
            }
        })
        .await;
        let reply = match response {
            Ok(result) => result?,
            Err(_) => break,
        };
        let received_at = clock_origin.elapsed().as_micros() as i64;
        let payload = &reply["payload"];
        let (Some(server_received), Some(server_transmitted)) = (
            payload["server_received"].as_i64(),
            payload["server_transmitted"].as_i64(),
        ) else {
            continue;
        };
        let round_trip = (received_at - sent_at).max(0);
        let server_work = (server_transmitted - server_received).max(0);
        let max_error = (round_trip - server_work) / 2;
        if max_error <= 0 {
            continue;
        }
        let offset = ((server_received - sent_at) + (server_transmitted - received_at)) / 2;
        let offset = offset as f64;
        if best.is_none_or(|(best_error, _, _)| (max_error as f64) < best_error) {
            best = Some((max_error as f64, offset, received_at));
        }
    }
    let Some((max_error, offset, received_at)) = best else {
        return Err(Error(
            "Sendspin server did not complete clock synchronization".into(),
        ));
    };
    filter.update(received_at, offset, max_error);
    Ok(())
}

async fn recv_text<S>(stream: &mut S) -> Result<Vec<u8>>
where
    S: StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .map_err(err)?
            .ok_or_else(|| Error("Sendspin websocket closed".into()))?
            .map_err(err)?
        {
            Message::Text(text) => return Ok(text.as_bytes().to_vec()),
            Message::Ping(_) | Message::Pong(_) => {}
            _ => return Err(Error("expected Sendspin cleartext JSON".into())),
        }
    }
}

async fn send_text<S>(sink: &mut S, json: &Value) -> Result<()>
where
    S: SinkExt<Message> + Unpin,
    S::Error: std::fmt::Display,
{
    sink.send(Message::Text(
        serde_json::to_string(json).map_err(err)?.into(),
    ))
    .await
    .map_err(|error| Error(error.to_string()))
}

fn msg_type(message: &Value) -> Option<&str> {
    message.get("type")?.as_str()
}

fn is_absolute_path(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && !path.contains(['?', '#', '\\'])
}

fn err(error: impl std::fmt::Display) -> Error {
    Error(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn advertises_a_capture_only_source_with_support_fields() {
        let hello = client_hello(true);
        assert_eq!(hello["payload"]["supported_roles"], json!(["source@v1"]));
        assert_eq!(
            hello["payload"]["source@v1_support"],
            json!({"features": {"line_sense": true}})
        );
        assert!(hello["payload"].get("player@v1_support").is_none());
        let current = client_hello(false);
        assert_eq!(current["payload"]["supported_roles"], json!(["source@v1"]));
        assert!(current["payload"].get("source@v1_support").is_none());
    }

    #[test]
    fn source_audio_is_big_endian_timestamp_and_little_endian_i16_stereo() {
        let encoded = encode_pcm_chunk(0x0102_0304_0506_0708, &[-2, 0x1234]);
        assert_eq!(&encoded[..9], &[12, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&encoded[9..], &[0xfe, 0xff, 0x34, 0x12]);
    }

    #[test]
    fn rejects_non_absolute_discovery_paths() {
        assert!(is_absolute_path("/sendspin"));
        assert!(!is_absolute_path("sendspin"));
        assert!(!is_absolute_path("//host/path"));
        assert!(!is_absolute_path("/sendspin?x=1"));
    }

    #[test]
    fn sentinel_constant_matches_spec() {
        let hash = Sha256::digest(b"sendspin-sentinel-psk-v1");
        assert_eq!(hash.as_slice(), SENTINEL_PSK);
    }

    #[test]
    fn pairing_token_round_trips_reference_encoding_without_printing_key_material() {
        let client_key: Vec<u8> = (0..32).collect();
        let pairing_psk: Vec<u8> = (0xe0..=0xff).collect();
        let token = pairing_token(&client_key, &pairing_psk);
        assert_eq!(
            token,
            "SP:0AAAQEAYEAUDAOCAJBIFQYDIOB4IBCEQTCQKRMFYYDENBWHA5DYP6BYPC4PSOLZXH5DU6V97M5XXO74HR6LZ7J5PW674PT6X37T6757Y"
        );
        assert!(token.starts_with("SP:0"));
        assert!(!token.contains('='));
        assert!(!token[4..].contains('2'));
        let body = token[4..].replace('9', "2");
        let decoded = data_encoding::BASE32_NOPAD.decode(body.as_bytes()).unwrap();
        assert_eq!(&decoded[..32], client_key);
        assert_eq!(&decoded[32..], pairing_psk);
    }

    #[test]
    fn clock_filter_maps_captured_samples_into_the_server_time_domain() {
        let mut filter = TimeFilter::default();
        filter.update(1_000_000, 25_000.0, 100.0);
        assert_eq!(filter.count, 1);
        assert_eq!(filter.server_time(2_000_000), 2_025_000);
        filter.update(2_000_000, 25_000.0, 100.0);
        assert_eq!(filter.server_time(2_000_000), 2_025_000);
    }
}
