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
use futures_util::{SinkExt, StreamExt};
use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde_json::{Value, json};
use snow::{Builder, TransportState};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{
    Device, Error, Input, Media, PCM_CHANNELS, PCM_RATE, Playback, Protocol, Renderer, Result,
    Status,
};

const SERVICE: &str = "_sendspin-server._tcp.local.";
const CLIENT_NAME: &str = "Patina Player";
const MAX_PCM_CHUNK_FRAMES: usize = PCM_RATE as usize / 10; // 100 ms; spec allows 5–150 ms.
const PCM_QUEUE_CHUNKS: usize = 16; // bounded to 1.6 s of queued audio.
const SENTINEL_PSK: [u8; 32] = [
    0x1b, 0x5e, 0x24, 0xdb, 0xc1, 0xae, 0xd9, 0x5f, 0xc2, 0xa5, 0xa3, 0x38, 0xa9, 0x0c, 0x05, 0xdf,
    0x44, 0xbd, 0x10, 0xf5, 0xec, 0x1f, 0x4c, 0xd6, 0x6c, 0xbf, 0x86, 0x27, 0x27, 0x67, 0xb9, 0xd3,
];
const SENTINEL_PSK_ID: &str = "GFsV9tLaSQm9HcFWpKsgYQOr7wFTvNUtkmFwuVz3zoo";
const NOISE_NAME: &str = "Noise_KKpsk2_25519_ChaChaPoly_SHA256";

#[derive(Clone, Debug)]
struct ServerRecord {
    id: String,
    path: String,
    name: String,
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
                    let name = info
                        .get_property_val_str("name")
                        .unwrap_or_else(|| info.get_fullname());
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
                                name: name.to_owned(),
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
                address: server.address,
            })
            .collect())
    }

    fn connect(device: &Device) -> Result<Self> {
        if device.protocol != Protocol::Sendspin {
            return Err(Error("device is not a Sendspin server".into()));
        }
        let record = records()
            .lock()
            .map_err(err)?
            .get(&device.id)
            .filter(|server| server.address == device.address)
            .cloned()
            .ok_or_else(|| Error("Sendspin discovery record expired; discover again".into()))?;
        let identity = load_identity()?;
        let (tx, rx) = mpsc::sync_channel(PCM_QUEUE_CHUNKS + 8);
        let (event_tx, events) = mpsc::channel();
        let desired_playing = Arc::new(AtomicBool::new(false));
        let worker_playing = Arc::clone(&desired_playing);
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shutdown = Arc::clone(&shutdown);
        let clock_origin = Instant::now();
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
                runtime.block_on(run_session(
                    record,
                    identity,
                    rx,
                    worker_playing,
                    worker_shutdown,
                    clock_origin,
                    event_tx,
                ));
            })
            .map_err(err)?;
        Ok(Self {
            tx,
            events,
            worker: Some(worker),
            desired_playing,
            shutdown,
            queue_id: None,
        })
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
        if !self.desired_playing.load(Ordering::SeqCst) {
            return Ok(());
        }
        let chunk_samples = MAX_PCM_CHUNK_FRAMES * PCM_CHANNELS;
        for chunk in samples.chunks(chunk_samples) {
            self.tx
                .try_send(Command::Pcm(chunk.to_vec(), Instant::now()))
                .map_err(|error| match error {
                    TrySendError::Full(_) => Error("Sendspin PCM queue is full".into()),
                    TrySendError::Disconnected(_) => Error("Sendspin connection closed".into()),
                })?;
        }
        Ok(())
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
    private: Vec<u8>,
    public_id: String,
}

fn identity_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("PATINA_SENDSPIN_IDENTITY") {
        return Ok(PathBuf::from(path));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| Error("XDG_CONFIG_HOME or HOME is required for Sendspin identity".into()))?;
    Ok(config.join("patina-player").join("sendspin-identity"))
}

fn load_identity() -> Result<Identity> {
    let path = identity_path()?;
    let private = match fs::read(&path) {
        Ok(bytes) if bytes.len() == 32 => bytes,
        Ok(_) => {
            return Err(Error(
                "Sendspin identity file must contain exactly 32 bytes".into(),
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let params = NOISE_NAME.parse().map_err(err)?;
            let pair = Builder::new(params).generate_keypair().map_err(err)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(err)?;
            }
            write_identity(&path, &pair.private)?;
            pair.private
        }
        Err(error) => return Err(err(error)),
    };
    let secret: [u8; 32] = private
        .as_slice()
        .try_into()
        .map_err(|_| Error("Sendspin identity file must contain exactly 32 bytes".into()))?;
    let public = PublicKey::from(&StaticSecret::from(secret))
        .to_bytes()
        .to_vec();
    Ok(Identity {
        private,
        public_id: URL_SAFE_NO_PAD.encode(&public),
    })
}

#[cfg(unix)]
fn write_identity(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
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
fn write_identity(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes).map_err(err)
}

async fn run_session(
    server: ServerRecord,
    identity: Identity,
    commands: Receiver<Command>,
    desired_playing: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    clock_origin: Instant,
    events: mpsc::Sender<Result<Option<Status>>>,
) {
    let result = session_loop(
        server,
        identity,
        commands,
        desired_playing,
        shutdown,
        clock_origin,
        &events,
    )
    .await;
    if let Err(error) = result {
        let _ = events.send(Err(error));
    }
}

async fn session_loop(
    server: ServerRecord,
    identity: Identity,
    commands: Receiver<Command>,
    desired_playing: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    clock_origin: Instant,
    events: &mpsc::Sender<Result<Option<Status>>>,
) -> Result<()> {
    let mut retry = Duration::from_millis(500);
    loop {
        if shutdown.load(Ordering::SeqCst) {
            return Ok(());
        }
        let url = format!("ws://{}{}", server.address, server.path);
        match connect_async(&url).await {
            Ok((socket, _)) => {
                retry = Duration::from_millis(500);
                if let Err(error) = connected(
                    socket,
                    &identity,
                    &commands,
                    &desired_playing,
                    &shutdown,
                    clock_origin,
                    events,
                )
                .await
                {
                    let _ = events.send(Err(error));
                }
            }
            Err(error) => {
                let _ = events.send(Err(Error(format!(
                    "Sendspin connect to {} failed: {error}",
                    server.name
                ))));
            }
        }
        let wake_at = Instant::now() + retry;
        while Instant::now() < wake_at && !shutdown.load(Ordering::SeqCst) {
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
    desired_playing: &AtomicBool,
    shutdown: &AtomicBool,
    clock_origin: Instant,
    events: &mpsc::Sender<Result<Option<Status>>>,
) -> Result<()> {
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
        return Err(Error(format!(
            "Sendspin server rejected client init: {}",
            payload(&server_init)
        )));
    }
    if msg_type(&server_init) != Some("server/init")
        || server_init["payload"]["version"].as_u64() != Some(1)
    {
        return Err(Error("invalid Sendspin server/init".into()));
    }
    let server_id = server_init["payload"]["server_id"]
        .as_str()
        .ok_or_else(|| Error("Sendspin server/init omitted server_id".into()))?;
    let server_static = URL_SAFE_NO_PAD.decode(server_id).map_err(err)?;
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
    let noise_params = NOISE_NAME.parse().map_err(err)?;
    let mut handshake = Builder::new(noise_params)
        .local_private_key(&identity.private)
        .map_err(err)?
        .remote_public_key(&server_static)
        .map_err(err)?
        .prologue(&prologue)
        .map_err(err)?
        .psk(2, &SENTINEL_PSK)
        .map_err(err)?
        .build_responder()
        .map_err(err)?;
    let mut inner = vec![0; 1024];
    let inner_len = handshake
        .read_message(&handshake_data, &mut inner)
        .map_err(err)?;
    let server_psk: Value = serde_json::from_slice(&inner[..inner_len]).map_err(err)?;
    if server_psk["psk_category"].as_str() != Some("sn")
        || server_psk["psk_id"].as_str() != Some(SENTINEL_PSK_ID)
    {
        return Err(Error(
            "Sendspin server requires pairing; this backend currently accepts unpaired Sentinel sessions only".into(),
        ));
    }
    let mut response = vec![0; 1024];
    let response_len = handshake.write_message(b"{}", &mut response).map_err(err)?;
    response.truncate(response_len);
    let response_json =
        json!({"type":"noise/handshake", "payload":{"data":URL_SAFE_NO_PAD.encode(response)}});
    send_text(&mut sink, &response_json).await?;
    let mut transport = handshake.into_transport_mode().map_err(err)?;
    let server_hello = recv_encrypted_json(&mut stream, &mut transport).await?;
    if msg_type(&server_hello) != Some("server/hello") {
        return Err(Error("expected Sendspin server/hello".into()));
    }
    let client_hello = json!({
        "type":"client/hello",
        "payload": {
            "name": CLIENT_NAME,
            "device_info": {"product_name":"Patina Player", "manufacturer":"Patina", "software_version":env!("CARGO_PKG_VERSION")},
            "supported_roles":["source@v1"],
            "supported_pair_methods":{"pairing_psk":{}},
            "unpaired_access":{"enabled":true}
        }
    });
    send_encrypted_json(&mut sink, &mut transport, &client_hello).await?;
    let activation = recv_encrypted_json(&mut stream, &mut transport).await?;
    if msg_type(&activation) != Some("server/activate") {
        return Err(Error("expected Sendspin server/activate".into()));
    }
    let roles = activation["payload"]["active_roles"].as_array();
    let active =
        roles.is_some_and(|roles| roles.iter().any(|role| role.as_str() == Some("source@v1")));
    if !active {
        return Err(Error(
            "Sendspin server did not activate source@v1; approve this Patina source in the server"
                .into(),
        ));
    }
    let mut playing = desired_playing.load(Ordering::SeqCst);
    send_encrypted_json(
        &mut sink,
        &mut transport,
        &json!({"type":"client/state","payload":{"available":true,"source":{"signal":if playing {"present"} else {"absent"}}}}),
    )
    .await?;

    let mut server_offset_us = 0i64;
    let mut next_time = Instant::now();
    let mut queue_id: Option<String> = None;
    let mut opened = false;
    let mut source_active = active;
    let mut volume = 1.0;
    let mut muted = false;
    let mut pending = VecDeque::<(Vec<i16>, Instant)>::new();
    loop {
        if shutdown.load(Ordering::SeqCst) {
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
                    }
                    return Ok(());
                }
                Command::Load(id) => queue_id = Some(id),
                Command::Play => {
                    playing = true;
                    send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client/state","payload":{"available":true,"source":{"signal":"present"}}})).await?;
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
                        opened = false;
                    }
                    if is_stop {
                        queue_id = None;
                    }
                    send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client/state","payload":{"available":true,"source":{"signal":"absent"}}})).await?;
                    if playing {
                        send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client/state","payload":{"available":true,"source":{"signal":"present"}}})).await?;
                    }
                }
                Command::Volume(value) => volume = value,
                Command::Mute(value) => muted = value,
                Command::Pcm(mut samples, captured_at) if playing => {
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
        if Instant::now() >= next_time {
            let sent = clock_origin.elapsed().as_micros() as i64;
            send_encrypted_json(
                &mut sink,
                &mut transport,
                &json!({"type":"client/time","payload":{"client_transmitted":sent}}),
            )
            .await?;
            next_time = Instant::now() + Duration::from_secs(1);
        }
        tokio::select! {
            incoming = stream.next() => {
                let Some(incoming) = incoming else { return Err(Error("Sendspin websocket closed".into())); };
                match incoming.map_err(err)? {
                    Message::Binary(bytes) => {
                        let plaintext = decrypt(&mut transport, bytes.as_ref())?;
                        if plaintext.first() == Some(&0) {
                            let message: Value = serde_json::from_slice(&plaintext[1..]).map_err(err)?;
                            match msg_type(&message) {
                                Some("server/time") => {
                                    let now = clock_origin.elapsed().as_micros() as i64;
                                    let payload = &message["payload"];
                                    if let (Some(client_sent), Some(server_recv), Some(server_sent)) = (payload["client_transmitted"].as_i64(), payload["server_received"].as_i64(), payload["server_transmitted"].as_i64()) {
                                        server_offset_us = ((server_recv + server_sent) - (client_sent + now)) / 2;
                                    }
                                }
                                Some("server/command") => {
                                    if source_active && message["payload"]["source"]["command"].as_str() == Some("start") && playing && !opened {
                                        send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client-stream/start","payload":{"source":{"codec":"pcm","sample_rate":PCM_RATE,"channels":PCM_CHANNELS,"bit_depth":16}}})).await?;
                                        opened = true;
                                    } else if message["payload"]["source"]["command"].as_str() == Some("stop") && opened {
                                        send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client-stream/end","payload":{"roles":["source"]}})).await?;
                                        opened = false;
                                    }
                                }
                                Some("server/activate") => {
                                    let roles = message["payload"]["active_roles"].as_array();
                                    if let Some(roles) = roles {
                                        source_active = roles.iter().any(|role| role.as_str() == Some("source@v1"));
                                    }
                                    if !source_active && opened {
                                        send_encrypted_json(&mut sink, &mut transport, &json!({"type":"client-stream/end","payload":{"roles":["source"]}})).await?;
                                        opened = false;
                                    }
                                }
                                Some("server/state") | Some("group/update") => {
                                    let playback = message["payload"]["group"]["playback_state"].as_str();
                                    let position = message["payload"]["group"]["position_ms"].as_u64().unwrap_or(0);
                                    let state = match playback { Some("playing") => Playback::Playing, Some("paused") => Playback::Paused, _ => Playback::Buffering };
                                    let _ = events.send(Ok(Some(Status { queue_id: queue_id.clone(), playback: state, position: Duration::from_millis(position), volume: Some(volume), muted: Some(muted) })));
                                }
                                _ => {}
                            }
                        }
                    }
                    Message::Close(_) => return Err(Error("Sendspin websocket closed by server".into())),
                    Message::Ping(bytes) => sink.send(Message::Pong(bytes)).await.map_err(err)?,
                    _ => {}
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(10)) => {
                if opened && !pending.is_empty() {
                    let (chunk, captured_at) = pending.pop_front().expect("pending PCM item exists");
                    let timestamp = (captured_at.saturating_duration_since(clock_origin).as_micros() as i64 + server_offset_us).max(0);
                    let payload = encode_pcm_chunk(timestamp, &chunk);
                    let mut encrypted = vec![0; payload.len() + 64];
                    let length = transport.write_message(&payload, &mut encrypted).map_err(err)?;
                    encrypted.truncate(length);
                    sink.send(Message::Binary(encrypted.into())).await.map_err(err)?;
                }
            }
        }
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
    sink.send(Message::Binary(encrypted.into()))
        .await
        .map_err(|error| Error(error.to_string()))
}

async fn recv_encrypted_json<S>(stream: &mut S, transport: &mut TransportState) -> Result<Value>
where
    S: StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    loop {
        match stream
            .next()
            .await
            .ok_or_else(|| Error("Sendspin websocket closed".into()))?
            .map_err(err)?
        {
            Message::Binary(bytes) => {
                let plain = decrypt(transport, bytes.as_ref())?;
                if plain.first() != Some(&0) {
                    return Err(Error("expected encrypted Sendspin JSON message".into()));
                }
                return serde_json::from_slice(&plain[1..]).map_err(err);
            }
            Message::Ping(_) | Message::Pong(_) => {}
            _ => {
                return Err(Error(
                    "unexpected websocket message during Sendspin handshake".into(),
                ));
            }
        }
    }
}

async fn recv_text<S>(stream: &mut S) -> Result<Vec<u8>>
where
    S: StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    loop {
        match stream
            .next()
            .await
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

fn payload(message: &Value) -> String {
    message
        .get("payload")
        .map(Value::to_string)
        .unwrap_or_default()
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
}
