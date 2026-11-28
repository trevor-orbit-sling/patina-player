//! CastV2 sender. Receiver certificates are self-signed; TLS encrypts the channel
//! but does not authenticate the device. Only connect to devices on a trusted LAN.
use crate::{
    Device, DeviceKind, Error, Input, Media, Playback, Protocol, Renderer, Result, Status, TvScreen,
};
use rustls::{
    DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const PATINA_APP: &str = "A9E4F378";
const DEFAULT_APP: &str = "CC1AD845";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const LIMIT: usize = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(3);
const LOAD_TIMEOUT: Duration = Duration::from_secs(35);
const CUSTOM_LAUNCH_TIMEOUT: Duration = Duration::from_secs(10);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(5);
const HEARTBEAT_TIMEOUT: Duration = HEARTBEAT_INTERVAL.saturating_mul(3);
const MISSED_PROBES: u8 = 3;
type CastWire = rustls::StreamOwned<rustls::ClientConnection, TcpStream>;
fn err(e: impl std::fmt::Display) -> Error {
    Error(e.to_string())
}

#[derive(Debug)]
struct CastVerifier;
impl ServerCertVerifier for CastVerifier {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            sig,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            sig,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

enum Reply {
    Command,
    ReceiverStatus,
    MediaStatus,
}

/// One CastV2 receiver session, including any transport reconnects.
pub struct GoogleCast {
    wire: Option<CastWire>,
    incoming: Vec<u8>,
    address: SocketAddr,
    timeout: Duration,
    next_heartbeat: Instant,
    last_received: Instant,
    wire_opened: Instant,
    missing_app: u8,
    missing_media: u8,
    app_link_closed: bool,
    session_ended: bool,
    transport: String,
    session: String,
    app_id: &'static str,
    screen: TvScreen,
    media_session: Option<i64>,
    previous_media_session: Option<i64>,
    load_request: Option<u64>,
    content_id: Option<String>,
    request: u64,
    queue_id: Option<String>,
    current_item: Option<u64>,
    status: Option<Status>,
    fallback_load: Option<Value>,
    media_failed: bool,
    volume: Option<f32>,
    muted: Option<bool>,
    closed: bool,
}
impl GoogleCast {
    fn send(&mut self, dest: &str, namespace: &str, payload: Value) -> Result<()> {
        let mut data = Vec::new();
        field(&mut data, 1, 0, &[0]);
        field(&mut data, 2, 2, b"sender-0");
        field(&mut data, 3, 2, dest.as_bytes());
        field(&mut data, 4, 2, namespace.as_bytes());
        field(&mut data, 5, 0, &[0]);
        field(&mut data, 6, 2, payload.to_string().as_bytes());
        let len = u32::try_from(data.len()).map_err(err)?;
        let wire = self
            .wire
            .as_mut()
            .ok_or_else(|| err("Cast socket unavailable"))?;
        let result = wire
            .write_all(&len.to_be_bytes())
            .and_then(|()| wire.write_all(&data))
            .and_then(|()| wire.flush());
        if result.is_err() {
            self.wire = None;
        }
        result.map_err(err)
    }
    fn command(&mut self, dest: &str, namespace: &str, mut payload: Value) -> Result<()> {
        self.request += 1;
        payload["requestId"] = json!(self.request);
        self.send(dest, namespace, payload)
    }
    fn receive(&mut self) -> Result<Option<Value>> {
        let mut chunk = [0; 8192];
        let (namespace, payload, source) = loop {
            if let Some(header) = self.incoming.first_chunk::<4>() {
                let len = u32::from_be_bytes(*header) as usize;
                if len > LIMIT {
                    self.wire = None;
                    return Err(err("Cast frame exceeds limit"));
                }
                if self.incoming.len() >= len + 4 {
                    let frame = decode_frame(&self.incoming[4..len + 4]);
                    self.incoming.drain(..len + 4);
                    break frame?;
                }
            }
            let wire = self
                .wire
                .as_mut()
                .ok_or_else(|| err("Cast socket unavailable"))?;
            match wire.read(&mut chunk) {
                Ok(0) => {
                    self.wire = None;
                    return Err(err("Cast socket closed"));
                }
                Ok(bytes) => self.incoming.extend_from_slice(&chunk[..bytes]),
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    return Ok(None);
                }
                Err(error) => {
                    self.wire = None;
                    return Err(err(error));
                }
            }
        };
        self.last_received = Instant::now();
        // Unknown namespaces can carry binary or non-JSON messages. They still
        // prove that the receiver is alive.
        let value: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
        if namespace == HEARTBEAT && value["type"] == "PING" {
            self.send(
                source.as_deref().unwrap_or("receiver-0"),
                HEARTBEAT,
                json!({"type":"PONG"}),
            )?;
        }
        if namespace == CONNECTION && value["type"] == "CLOSE" {
            if source.as_deref() == Some(self.transport.as_str()) {
                self.app_link_closed = true;
            } else if source
                .as_deref()
                .is_none_or(|source| source == "receiver-0")
            {
                self.wire = None;
                return Err(err("Cast platform closed the channel"));
            }
        }
        if namespace == MEDIA || namespace == RECEIVER {
            self.update(&value);
        }
        Ok(Some(value))
    }
    fn update(&mut self, value: &Value) {
        if value["type"] == "RECEIVER_STATUS" {
            if let Some(v) = value["status"]["volume"]["level"].as_f64() {
                self.volume = Some(v as f32);
            }
            if let Some(v) = value["status"]["volume"]["muted"].as_bool() {
                self.muted = Some(v);
            }
        }
        let Some(load_request) = self.load_request else {
            return;
        };
        let load_reply = value["requestId"].as_u64() == Some(load_request);
        if load_reply && matches!(value["type"].as_str(), Some("LOAD_FAILED" | "ERROR")) {
            self.media_failed = true;
            return;
        }
        if value["type"] != "MEDIA_STATUS" {
            return;
        }
        let Some(s) = value["status"].as_array().and_then(|items| items.first()) else {
            return;
        };
        let idle = s["playerState"] == "IDLE";
        if idle && s["idleReason"] == "INTERRUPTED" {
            return;
        }
        let session = s["mediaSessionId"].as_i64();
        let content = s["media"]["contentId"].as_str();
        let expected_content = content.is_some() && content == self.content_id.as_deref();
        if let Some(active_session) = self.media_session {
            if session != Some(active_session) {
                return;
            }
        } else if (!load_reply && !expected_content)
            || session.is_some_and(|id| Some(id) == self.previous_media_session)
        {
            // GET_STATUS and unsolicited broadcasts can still describe the old LOAD.
            return;
        }
        let item = s["currentItemId"].as_u64();
        let reported_queue = s["media"]["customData"]["patinaQueueId"].as_str();
        if matches!((self.current_item, item), (Some(current), Some(item)) if current != item)
            || reported_queue.is_some_and(|id| Some(id) != self.queue_id.as_deref())
            || (content.is_some() && !expected_content)
        {
            // CAF may report the preloaded queue item before the active one has ended.
            return;
        }
        if idle && s["idleReason"] == "ERROR" {
            self.media_failed = true;
            return;
        }
        let playback = match s["playerState"].as_str() {
            Some("PLAYING") => Playback::Playing,
            Some("PAUSED") => Playback::Paused,
            Some("BUFFERING" | "LOADING") => Playback::Buffering,
            Some("IDLE") if self.media_session.is_none() => return,
            Some("IDLE") if s["idleReason"] == "FINISHED" => Playback::Ended,
            Some("IDLE") => return,
            _ => return,
        };
        self.media_session = session.or(self.media_session);
        if self.current_item.is_none() {
            self.current_item = item;
        }
        let position = s["currentTime"]
            .as_f64()
            .and_then(|v| Duration::try_from_secs_f64(v).ok())
            .or_else(|| self.status.as_ref().map(|status| status.position))
            .unwrap_or_default();
        if !self.media_failed
            && matches!(playback, Playback::Playing | Playback::Paused)
            && let Some(fallback) = &mut self.fallback_load
        {
            fallback["currentTime"] = json!(position.as_secs_f64());
            fallback["autoplay"] = json!(playback == Playback::Playing);
            if fallback["queueData"].is_object() {
                fallback["queueData"]["startTime"] = fallback["currentTime"].clone();
                fallback["queueData"]["items"][0]["autoplay"] = fallback["autoplay"].clone();
            }
        }
        self.status = Some(Status {
            queue_id: self.queue_id.clone(),
            playback,
            position,
            volume: self.volume,
            muted: self.muted,
        });
    }
    fn wait_for(&mut self, request: u64) -> Result<Value> {
        self.wait_for_timeout(request, self.timeout)
    }

    fn heartbeat(&mut self, now: Instant) -> Result<()> {
        if now >= self.heartbeat_deadline() {
            self.wire = None;
            tracing::info!("Cast transport received no messages for three heartbeats");
            return Err(err("Cast heartbeat timed out"));
        }
        if now >= self.next_heartbeat {
            self.send("receiver-0", HEARTBEAT, json!({"type":"PING"}))?;
            self.next_heartbeat = now + HEARTBEAT_INTERVAL;
        }
        Ok(())
    }

    fn heartbeat_deadline(&self) -> Instant {
        self.last_received.max(self.wire_opened) + HEARTBEAT_TIMEOUT
    }

    fn wait_for_timeout(&mut self, request: u64, timeout: Duration) -> Result<Value> {
        let reply = self
            .wait_for_reply(request, timeout, Reply::Command)?
            .ok_or_else(|| err("Cast receiver did not respond in time"))?;
        if matches!(
            reply["type"].as_str(),
            Some("INVALID_REQUEST" | "LAUNCH_ERROR")
        ) {
            return Err(err(format!("Cast receiver error: {}", reply["type"])));
        }
        Ok(reply)
    }

    fn wait_for_reply(
        &mut self,
        request: u64,
        timeout: Duration,
        expected: Reply,
    ) -> Result<Option<Value>> {
        let deadline = Instant::now() + timeout;
        for _ in 0..128 {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            self.heartbeat(now)?;
            let wake = deadline
                .min(self.next_heartbeat)
                .min(self.heartbeat_deadline());
            if let Some(wire) = &self.wire {
                wire.sock
                    .set_read_timeout(Some(
                        wake.saturating_duration_since(now)
                            .max(Duration::from_millis(1)),
                    ))
                    .map_err(err)?;
            }
            let Some(value) = self.receive()? else {
                // Preserve a partial frame across heartbeat wakeups.
                continue;
            };
            if self.app_link_closed
                && (matches!(expected, Reply::MediaStatus) || self.load_request == Some(request))
            {
                return Ok(None);
            }
            let id = value["requestId"].as_u64();
            let broadcast = id.unwrap_or(0) == 0
                && match expected {
                    Reply::ReceiverStatus => {
                        receiver_apps(&value).is_ok_and(|apps| self.find_app(apps).is_some())
                    }
                    Reply::MediaStatus => {
                        value["type"] == "MEDIA_STATUS"
                            && value["status"].as_array().is_some_and(|statuses| {
                                statuses.is_empty()
                                    || statuses.iter().any(|status| {
                                        self.media_session.is_some_and(|session| {
                                            status["mediaSessionId"].as_i64() == Some(session)
                                        })
                                    })
                            })
                    }
                    Reply::Command => false,
                };
            if id == Some(request) || broadcast {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// A LOAD may be acknowledged while still starting up. Only an explicit
    /// failure for this request or its media session authorizes the MP3 retry.
    fn load_item(&mut self, payload: Value) -> Result<bool> {
        if let Some(session) = self.media_session.take() {
            self.previous_media_session = Some(session);
        }
        self.status = Some(Status {
            queue_id: self.queue_id.clone(),
            playback: Playback::Buffering,
            position: payload["currentTime"]
                .as_f64()
                .and_then(|time| Duration::try_from_secs_f64(time).ok())
                .unwrap_or_default(),
            volume: self.volume,
            muted: self.muted,
        });
        self.current_item = None;
        self.media_failed = false;
        self.missing_media = 0;
        self.content_id = payload["media"]["contentId"].as_str().map(str::to_owned);
        let request = self.request + 1;
        self.load_request = Some(request);
        self.command(&self.transport.clone(), MEDIA, payload)?;
        let reply = self.wait_for_reply(request, LOAD_TIMEOUT, Reply::Command)?;
        match reply.as_ref().and_then(|reply| reply["type"].as_str()) {
            Some("MEDIA_STATUS" | "LOAD_FAILED" | "ERROR") => Ok(!self.media_failed),
            Some(_) | None => {
                self.offer_reload("LOAD did not start");
                Ok(true)
            }
        }
    }

    fn load_mp3(&mut self) -> Result<()> {
        if let Some(payload) = self.fallback_load.take() {
            tracing::info!("Cast rejected the active LOAD; trying MP3");
            if self.load_item(payload)? {
                return Ok(());
            }
        }
        self.offer_reload("receiver rejected media");
        Ok(())
    }

    fn offer_reload(&mut self, reason: &'static str) {
        self.media_failed = false;
        self.fallback_load = None;
        if let Some(status) = &mut self.status
            && !matches!(status.playback, Playback::NeedsReload | Playback::Ended)
        {
            tracing::info!(reason, "Cast app is reachable but needs a new LOAD");
            status.playback = Playback::NeedsReload;
        }
    }

    fn open_wire(&mut self) -> Result<()> {
        let tcp = TcpStream::connect_timeout(&self.address, self.timeout).map_err(err)?;
        tcp.set_read_timeout(Some(self.timeout)).map_err(err)?;
        tcp.set_write_timeout(Some(self.timeout)).map_err(err)?;
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(err)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(CastVerifier))
        .with_no_client_auth();
        let conn = rustls::ClientConnection::new(
            Arc::new(config),
            ServerName::try_from("cast.local").map_err(err)?.to_owned(),
        )
        .map_err(err)?;
        self.incoming.clear();
        self.wire = Some(rustls::StreamOwned::new(conn, tcp));
        self.wire_opened = Instant::now();
        self.app_link_closed = !self.session.is_empty();
        self.send("receiver-0", CONNECTION, json!({"type":"CONNECT"}))?;
        self.next_heartbeat = Instant::now();
        Ok(())
    }

    fn connect_at(
        address: SocketAddr,
        timeout: Duration,
        launch_timeout: Duration,
        screen: TvScreen,
    ) -> Result<Self> {
        let now = Instant::now();
        let mut cast = Self {
            wire: None,
            incoming: Vec::new(),
            address,
            timeout,
            next_heartbeat: now,
            last_received: now,
            wire_opened: now,
            missing_app: 0,
            missing_media: 0,
            app_link_closed: false,
            session_ended: false,
            transport: String::new(),
            session: String::new(),
            app_id: DEFAULT_APP,
            screen,
            media_session: None,
            previous_media_session: None,
            load_request: None,
            content_id: None,
            request: 0,
            queue_id: None,
            current_item: None,
            status: None,
            fallback_load: None,
            media_failed: false,
            volume: None,
            muted: None,
            closed: false,
        };
        cast.open_wire()?;
        if screen != TvScreen::Google {
            match cast.launch(PATINA_APP, launch_timeout) {
                Ok(()) => return Ok(cast),
                Err(error) => {
                    tracing::warn!(%error, "Patina Cast receiver unavailable; using Google standard")
                }
            }
        }
        if cast.wire.is_none() {
            cast.open_wire()?;
        }
        cast.launch(DEFAULT_APP, timeout)?;
        Ok(cast)
    }

    pub fn connect_with_screen(device: &Device, screen: TvScreen) -> Result<Self> {
        if device.protocol != Protocol::GoogleCast {
            return Err(err("Not a Google Cast device"));
        }
        Self::connect_at(device.address, IO_TIMEOUT, CUSTOM_LAUNCH_TIMEOUT, screen)
    }

    pub fn uses_patina_screen(&self) -> bool {
        self.app_id == PATINA_APP
    }

    fn launch(&mut self, app_id: &'static str, timeout: Duration) -> Result<()> {
        self.command(
            "receiver-0",
            RECEIVER,
            json!({"type":"LAUNCH","appId":app_id}),
        )?;
        let Some(reply) = self.wait_for_reply(self.request, timeout, Reply::Command)? else {
            self.wire = None;
            return Err(err("Cast receiver launch did not respond in time"));
        };
        if reply["type"] == "LAUNCH_ERROR" || reply["type"] == "INVALID_REQUEST" {
            return Err(err(format!("Cast receiver error: {}", reply["type"])));
        }
        let app = receiver_apps(&reply)?
            .iter()
            .find(|app| app["appId"] == app_id)
            .ok_or_else(|| err(format!("Cast receiver {app_id} did not launch")))?;
        let transport = app["transportId"]
            .as_str()
            .ok_or_else(|| err("Missing Cast transport"))?;
        let session = app["sessionId"]
            .as_str()
            .ok_or_else(|| err("Missing Cast session"))?;
        self.send(transport, CONNECTION, json!({"type":"CONNECT"}))?;
        self.transport = transport.into();
        self.session = session.into();
        self.app_id = app_id;
        self.app_link_closed = false;
        Ok(())
    }

    fn find_app<'a>(&self, apps: &'a [Value]) -> Option<&'a Value> {
        apps.iter()
            .find(|app| app["appId"] == self.app_id && app["sessionId"] == self.session)
            .or_else(|| {
                (self.app_id == PATINA_APP)
                    .then(|| apps.iter().find(|app| app["appId"] == PATINA_APP))
                    .flatten()
            })
    }

    /// Query the platform before linking a new TLS socket to the existing app.
    /// A missing reply says nothing about the running app or transport.
    fn probe_app(&mut self) -> Result<Option<bool>> {
        if self.wire.is_none() {
            self.open_wire()?;
            tracing::info!("Reopened Cast transport to rejoin the existing session");
        }
        self.command("receiver-0", RECEIVER, json!({"type":"GET_STATUS"}))?;
        let Some(reply) = self.wait_for_reply(self.request, self.timeout, Reply::ReceiverStatus)?
        else {
            return Ok(None);
        };
        let Ok(apps) = receiver_apps(&reply) else {
            return Ok(None);
        };
        let Some(app) = self.find_app(apps) else {
            return Ok(Some(false));
        };
        let Some((transport, session)) = app["transportId"].as_str().zip(app["sessionId"].as_str())
        else {
            return Ok(None);
        };
        let restarted = session != self.session;
        if restarted {
            self.session = session.into();
            self.media_session = None;
            self.previous_media_session = None;
            self.current_item = None;
            tracing::info!("Reattached to the restarted Patina receiver app");
        }
        if self.app_link_closed || restarted || transport != self.transport {
            self.transport = transport.into();
            self.send(
                &self.transport.clone(),
                CONNECTION,
                json!({"type":"CONNECT"}),
            )?;
            self.app_link_closed = false;
        }
        Ok(Some(true))
    }

    fn query_media(&mut self) -> Result<Option<Value>> {
        self.command(&self.transport.clone(), MEDIA, json!({"type":"GET_STATUS"}))?;
        Ok(self
            .wait_for_reply(self.request, self.timeout, Reply::MediaStatus)?
            .filter(|reply| reply["type"] == "MEDIA_STATUS" && reply["status"].is_array()))
    }

    fn media_command(&mut self, kind: &str, extra: Value) -> Result<Value> {
        let id = self
            .media_session
            .ok_or_else(|| err("No Cast media session"))?;
        let mut value = json!({"type":kind,"mediaSessionId":id});
        if let Some(map) = extra.as_object() {
            for (k, v) in map {
                value[k] = v.clone();
            }
        }
        let dest = self.transport.clone();
        self.command(&dest, MEDIA, value)?;
        self.wait_for(self.request)
    }

    fn poll_session(&mut self) -> Result<Option<Status>> {
        if self.session_ended {
            return Err(err("Cast receiver app session ended"));
        }
        match self.probe_app()? {
            Some(true) => self.missing_app = 0,
            Some(false) => {
                self.missing_app += 1;
                self.session_ended = self.missing_app >= MISSED_PROBES;
                return if self.session_ended {
                    Err(err("Cast receiver app session ended"))
                } else {
                    Ok(None)
                };
            }
            None if self.app_link_closed => return Ok(None),
            None => {}
        }
        let reply = self.query_media()?;
        let statuses = reply.as_ref().and_then(|reply| reply["status"].as_array());
        let idle = statuses.is_some_and(|statuses| {
            statuses.iter().all(|status| {
                status["playerState"] == "IDLE"
                    && status["idleReason"] != "INTERRUPTED"
                    && status["extendedStatus"]["playerState"] != "LOADING"
            })
        });
        // Silence alone cannot retire a media session that is known to be playing.
        if idle || (statuses.is_none() && self.media_session.is_none()) {
            self.missing_media = self.missing_media.saturating_add(1);
            if !self.media_failed
                && ((idle && self.media_session.is_some()) || self.missing_media >= MISSED_PROBES)
            {
                self.offer_reload(if idle {
                    "receiver is idle"
                } else {
                    "media status is unavailable"
                });
            }
        } else {
            self.missing_media = 0;
        }
        if self.media_failed {
            self.load_mp3()?;
        }
        let mut status = self.status.clone().unwrap_or(Status {
            queue_id: None,
            playback: Playback::Paused,
            position: Duration::ZERO,
            volume: None,
            muted: None,
        });
        status.volume = self.volume;
        status.muted = self.muted;
        Ok(Some(status))
    }
}

fn receiver_apps(reply: &Value) -> Result<&[Value]> {
    const NO_APPS: &[Value] = &[];
    if reply["type"] != "RECEIVER_STATUS" || !reply["status"].is_object() {
        return Err(err("Expected Cast receiver status"));
    }
    match reply["status"].get("applications") {
        None => Ok(NO_APPS),
        Some(apps) => apps
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| err("Invalid Cast application status")),
    }
}

fn media_stopped(reply: &Value) -> bool {
    reply["type"] == "MEDIA_STATUS"
        && reply["status"]
            .as_array()
            .is_some_and(|media| media.iter().all(|item| item["playerState"] == "IDLE"))
}

fn media_item(media: &Media, screen: TvScreen, mp3: bool) -> Result<Value> {
    let (url, mime) = if mp3 {
        (
            media
                .mp3_url
                .as_ref()
                .ok_or_else(|| err("Cast media failed and no MP3 fallback URL is available"))?,
            "audio/mpeg",
        )
    } else {
        (&media.url, media.mime_type.as_str())
    };
    let mut metadata = json!({
        "metadataType":3,"title":media.title,"artist":media.artist,"albumName":media.album
    });
    if let Some(cover) = &media.cover_url {
        metadata["images"] = json!([{"url":cover}]);
    }
    let mut item =
        json!({"contentId":url,"contentType":mime,"streamType":"BUFFERED","metadata":metadata});
    if let Some(duration) = media.duration {
        item["duration"] = json!(duration.as_secs_f64());
    }
    if screen != TvScreen::Google {
        let mut data = json!({"patinaQueueId":media.queue_id});
        if let Some(accent) = &media.tv.accent {
            data["accent"] = json!(accent);
        }
        let quality = if mp3 {
            &media.tv.fallback_quality
        } else {
            &media.tv.quality
        };
        if let Some(quality) = quality {
            data["quality"] = json!(quality);
        } else if let Some(codec) = mime.strip_prefix("audio/") {
            data["quality"] = json!(match codec {
                "mpeg" => "MP3".to_owned(),
                "mp4" => "AAC".to_owned(),
                codec => codec.to_ascii_uppercase(),
            });
        }
        if !media.tv.waveform.is_empty() && media.tv.waveform.iter().all(|value| value.is_finite())
        {
            data["waveform"] = json!(
                media
                    .tv
                    .waveform
                    .iter()
                    .map(|value| (f64::from(*value).clamp(0.0, 1.0) * 100.0).round() / 100.0)
                    .collect::<Vec<_>>()
            );
        }
        if let Some(font) = &media.tv.font {
            data["font"] = json!(font);
        }
        if let Some(radius) = media.tv.radius.filter(|value| value.is_finite()) {
            data["radius"] = json!(radius.clamp(0.0, 24.0));
        }
        if let Some(theme) = &media.tv.theme {
            data["theme"] = json!(theme);
        }
        if screen == TvScreen::Lyrics && !media.tv.lyrics.is_empty() {
            let lyrics = Value::Array(
                media
                    .tv
                    .lyrics
                    .iter()
                    .map(|cue| json!({"t_ms":cue.t_ms,"line":cue.line}))
                    .collect(),
            );
            // A queue LOAD carries the current item twice. Leave room for the
            // rest of the request within the receiver's message budget.
            if lyrics.to_string().len() <= 24 * 1024 {
                data["lyrics"] = lyrics;
            }
        }
        item["customData"] = data;
    }
    Ok(item)
}

impl Renderer for GoogleCast {
    fn discover(timeout: Duration) -> Result<Vec<Device>> {
        discover(timeout)
    }
    fn connect(device: &Device) -> Result<Self> {
        Self::connect_with_screen(device, TvScreen::default())
    }
    fn input(&self) -> Input {
        Input::MediaUrl
    }
    fn load(&mut self, media: &Media, position: Duration, autoplay: bool) -> Result<()> {
        self.load_with_next(media, None, position, autoplay)
    }

    fn load_with_next(
        &mut self,
        media: &Media,
        next: Option<&Media>,
        position: Duration,
        autoplay: bool,
    ) -> Result<()> {
        // The library can change after the sender connects. Keep HTTP streams
        // inside Google standard, even when the session started with Patina.
        if self.uses_patina_screen() && !media.url.starts_with("https://") {
            tracing::info!("Switching to Google standard for a stream without HTTPS");
            let _ = self.stop();
            if self.wire.is_none() {
                self.open_wire()?;
            }
            self.launch(DEFAULT_APP, self.timeout)?;
            self.media_session = None;
            self.previous_media_session = None;
        }
        let screen = if self.uses_patina_screen() {
            self.screen
        } else {
            TvScreen::Google
        };
        let item = media_item(media, screen, false)?;
        let preview = next
            .filter(|_| screen != TvScreen::Google)
            .and_then(|next| media_item(next, TvScreen::Patina, false).ok());
        let load = |item: Value| {
            let mut result = json!({
                "type":"LOAD","sessionId":self.session,"media":item,
                "autoplay":autoplay,"currentTime":position.as_secs_f64()
            });
            if let Some(preview) = &preview {
                result["queueData"] = json!({
                    "queueType":"PLAYLIST","repeatMode":"REPEAT_OFF","startIndex":0,
                    "startTime":position.as_secs_f64(),
                    "items":[{"media":item,"autoplay":autoplay},{"media":preview,"autoplay":false,"preloadTime":10}]
                });
            }
            result
        };
        let have_fallback = media.mp3_url.is_some()
            && !matches!(
                item["contentType"].as_str(),
                Some("audio/mpeg" | "audio/mp3")
            );
        let payload = load(item);
        self.fallback_load = if have_fallback {
            Some(load(media_item(media, screen, true)?))
        } else {
            None
        };
        self.queue_id = Some(media.queue_id.clone());
        if !self.load_item(payload)? {
            self.load_mp3()?;
        }
        Ok(())
    }
    fn play(&mut self) -> Result<()> {
        self.media_command("PLAY", json!({})).map(|_| ())
    }
    fn pause(&mut self) -> Result<()> {
        self.media_command("PAUSE", json!({})).map(|_| ())
    }
    fn seek(&mut self, position: Duration) -> Result<()> {
        self.media_command("SEEK", json!({"currentTime":position.as_secs_f64()}))
            .map(|_| ())
    }
    fn stop(&mut self) -> Result<()> {
        if self.media_session.is_some() {
            self.media_command("STOP", json!({}))?;
        }
        if let Some(session) = self.media_session.take() {
            self.previous_media_session = Some(session);
        }
        self.load_request = None;
        self.content_id = None;
        self.queue_id = None;
        self.status = None;
        self.fallback_load = None;
        self.media_failed = false;
        Ok(())
    }
    fn set_volume(&mut self, volume: f32) -> Result<()> {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err(err("Volume must be between 0 and 1"));
        }
        self.command(
            "receiver-0",
            RECEIVER,
            json!({"type":"SET_VOLUME","volume":{"level":volume}}),
        )?;
        self.wait_for(self.request)?;
        Ok(())
    }
    fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.command(
            "receiver-0",
            RECEIVER,
            json!({"type":"SET_VOLUME","volume":{"muted":muted}}),
        )?;
        self.wait_for(self.request)?;
        Ok(())
    }
    fn poll(&mut self) -> Result<Option<Status>> {
        match self.poll_session() {
            Err(error)
                if !self.session_ended && self.last_received.elapsed() < HEARTBEAT_TIMEOUT =>
            {
                tracing::debug!(%error, "Cast poll failed within the heartbeat window");
                Ok(None)
            }
            outcome => outcome,
        }
    }

    fn may_play_independently(&self) -> bool {
        !self.closed && !self.session_ended && !self.session.is_empty()
    }

    fn disconnect(&mut self) -> Result<()> {
        self.disconnect_with_position().map(|_| ())
    }

    fn disconnect_with_position(&mut self) -> Result<Option<Duration>> {
        if !self.may_play_independently() {
            self.closed = true;
            self.wire = None;
            return Ok(None);
        }
        // Reattach without LAUNCH if a read or write already broke the original socket.
        if self.probe_app()? == Some(false) {
            self.closed = true;
            self.wire = None;
            return Ok(None);
        }
        let mut stopped = false;
        if let Ok(Some(reply)) = self.query_media() {
            stopped = media_stopped(&reply);
            if let Some(session_id) = reply["status"][0]["mediaSessionId"].as_i64() {
                self.media_session = Some(session_id);
            }
        }
        // The status updater only records time for the LOAD we own.
        let position = self.status.as_ref().map(|status| status.position);
        if self.media_session.is_some()
            && (self.wire.is_some() || matches!(self.probe_app(), Ok(Some(true))))
        {
            stopped |= self
                .media_command("STOP", json!({}))
                .is_ok_and(|reply| media_stopped(&reply));
        }
        let app_stopped = (|| {
            if self.wire.is_none() && self.probe_app()? == Some(false) {
                return Ok::<_, Error>(true);
            }
            self.command(
                "receiver-0",
                RECEIVER,
                json!({"type":"STOP","sessionId":self.session}),
            )?;
            let reply = self.wait_for(self.request)?;
            Ok(!receiver_apps(&reply)?
                .iter()
                .any(|app| app["sessionId"] == self.session))
        })()
        .unwrap_or(false);
        if !stopped && !app_stopped {
            self.wire = None;
            return Err(err("Could not confirm that Cast playback stopped"));
        }
        let _ = self.send(&self.transport.clone(), CONNECTION, json!({"type":"CLOSE"}));
        let _ = self.send("receiver-0", CONNECTION, json!({"type":"CLOSE"}));
        self.closed = true;
        self.wire = None;
        Ok(position)
    }
}

impl Drop for GoogleCast {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.disconnect();
        }
    }
}

fn varint(out: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        out.push((n as u8) | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn field(out: &mut Vec<u8>, id: usize, wire: usize, data: &[u8]) {
    varint(out, id << 3 | wire);
    if wire == 2 {
        varint(out, data.len());
    }
    out.extend_from_slice(data);
}
fn read_varint(data: &[u8], pos: &mut usize) -> Result<usize> {
    let mut n = 0usize;
    for shift in (0..usize::BITS).step_by(7) {
        let b = *data.get(*pos).ok_or_else(|| err("Truncated protobuf"))?;
        *pos += 1;
        n |= ((b & 127) as usize)
            .checked_shl(shift)
            .ok_or_else(|| err("Invalid protobuf"))?;
        if b & 128 == 0 {
            return Ok(n);
        }
    }
    Err(err("Invalid protobuf varint"))
}
fn decode_frame(data: &[u8]) -> Result<(String, Vec<u8>, Option<String>)> {
    let mut p = 0;
    let mut namespace = None;
    let mut source = None;
    let mut payload = None;
    let mut binary_payload = false;
    while p < data.len() {
        let tag = read_varint(data, &mut p)?;
        match tag & 7 {
            0 => {
                read_varint(data, &mut p)?;
            }
            2 => {
                let len = read_varint(data, &mut p)?;
                let end = p
                    .checked_add(len)
                    .filter(|n| *n <= data.len())
                    .ok_or_else(|| err("Invalid protobuf length"))?;
                if tag >> 3 == 2 {
                    source = Some(String::from_utf8(data[p..end].to_vec()).map_err(err)?);
                }
                if tag >> 3 == 4 {
                    namespace = Some(String::from_utf8(data[p..end].to_vec()).map_err(err)?);
                }
                if tag >> 3 == 6 {
                    payload = Some(data[p..end].to_vec());
                }
                binary_payload |= tag >> 3 == 7;
                p = end;
            }
            _ => return Err(err("Unsupported protobuf field")),
        }
    }
    Ok((
        namespace.ok_or_else(|| err("Missing namespace"))?,
        payload
            .or_else(|| binary_payload.then(Vec::new))
            .ok_or_else(|| err("Missing Cast payload"))?,
        source,
    ))
}

#[derive(Debug, Default)]
struct Advertisement {
    host: String,
    port: u16,
    id: String,
    name: String,
    model: String,
    capabilities: Option<u32>,
}

impl Advertisement {
    fn kind(&self) -> DeviceKind {
        let model = self.model.to_ascii_lowercase();
        if model.contains("group") {
            DeviceKind::SpeakerGroup
        } else if self.capabilities.is_some_and(|bits| bits & 1 != 0)
            || ((model.contains("chromecast") || model.contains("tv")) && !model.contains("audio"))
        {
            DeviceKind::Tv
        } else {
            DeviceKind::Speaker
        }
    }
}

#[derive(Default)]
struct Discovery {
    instances: HashMap<String, Advertisement>,
    addresses: HashMap<String, Ipv4Addr>,
}
fn dns_name(data: &[u8], pos: &mut usize) -> Result<String> {
    let mut cursor = *pos;
    let mut next = None;
    let mut labels = Vec::new();
    for _ in 0..128 {
        let n = *data.get(cursor).ok_or_else(|| err("Truncated DNS name"))?;
        if n & 0xc0 == 0xc0 {
            let b = *data
                .get(cursor + 1)
                .ok_or_else(|| err("Truncated DNS pointer"))?;
            next.get_or_insert(cursor + 2);
            cursor = (((n & 0x3f) as usize) << 8) | b as usize;
            continue;
        }
        if n & 0xc0 != 0 {
            return Err(err("Invalid DNS label"));
        }
        cursor += 1;
        if n == 0 {
            *pos = next.unwrap_or(cursor);
            return Ok(labels.join("."));
        }
        let end = cursor + n as usize;
        let label = data
            .get(cursor..end)
            .ok_or_else(|| err("Truncated DNS label"))?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        cursor = end;
    }
    Err(err("DNS pointer loop"))
}
fn read_u16(data: &[u8], p: usize) -> Result<u16> {
    Ok(u16::from_be_bytes(
        data.get(p..p + 2)
            .ok_or_else(|| err("Truncated DNS record"))?
            .try_into()
            .map_err(err)?,
    ))
}
fn parse_dns(data: &[u8], found: &mut Discovery) -> Result<()> {
    if data.len() < 12 {
        return Err(err("Truncated DNS header"));
    }
    let questions = read_u16(data, 4)?;
    let records = usize::from(read_u16(data, 6)?)
        + usize::from(read_u16(data, 8)?)
        + usize::from(read_u16(data, 10)?);
    let mut p = 12;
    for _ in 0..questions {
        dns_name(data, &mut p)?;
        p = p
            .checked_add(4)
            .filter(|n| *n <= data.len())
            .ok_or_else(|| err("Truncated DNS question"))?;
    }
    for _ in 0..records {
        let name = dns_name(data, &mut p)?.to_ascii_lowercase();
        let kind = read_u16(data, p)?;
        let len = usize::from(read_u16(data, p + 8)?);
        p += 10;
        let end = p
            .checked_add(len)
            .filter(|n| *n <= data.len())
            .ok_or_else(|| err("Truncated DNS data"))?;
        match kind {
            1 if len == 4 => {
                found.addresses.insert(
                    name,
                    Ipv4Addr::new(data[p], data[p + 1], data[p + 2], data[p + 3]),
                );
            }
            12 if name == "_googlecast._tcp.local" => {
                let mut target = p;
                let instance = dns_name(data, &mut target)?.to_ascii_lowercase();
                if instance.ends_with("._googlecast._tcp.local") {
                    found.instances.entry(instance).or_default();
                }
            }
            33 if len >= 7 && name.ends_with("._googlecast._tcp.local") => {
                let port = read_u16(data, p + 4)?;
                let mut target = p + 6;
                let host = dns_name(data, &mut target)?.to_ascii_lowercase();
                let entry = found.instances.entry(name).or_default();
                entry.host = host;
                entry.port = port;
            }
            16 if name.ends_with("._googlecast._tcp.local") => {
                let entry = found.instances.entry(name).or_default();
                let mut q = p;
                while q < end {
                    let size = data[q] as usize;
                    q += 1;
                    if q + size > end {
                        return Err(err("Truncated DNS TXT"));
                    }
                    let txt = String::from_utf8_lossy(&data[q..q + size]);
                    if let Some(v) = txt.strip_prefix("id=") {
                        entry.id = v.into();
                    }
                    if let Some(v) = txt.strip_prefix("fn=") {
                        entry.name = v.into();
                    }
                    if let Some(v) = txt.strip_prefix("md=") {
                        entry.model = v.into();
                    }
                    if let Some(v) = txt.strip_prefix("ca=") {
                        entry.capabilities = v.parse().ok();
                    }
                    q += size;
                }
            }
            _ => {}
        }
        p = end;
    }
    Ok(())
}
fn query(socket: &UdpSocket, name: &str, kind: u16) -> Result<()> {
    let mut packet = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in name.split('.') {
        if label.len() > 63 {
            return Err(err("Invalid DNS label"));
        }
        packet.push(label.len() as u8);
        packet.extend_from_slice(label.as_bytes());
    }
    packet.push(0);
    packet.extend_from_slice(&kind.to_be_bytes());
    packet.extend_from_slice(&[0x80, 1]);
    socket
        .send_to(&packet, (Ipv4Addr::new(224, 0, 0, 251), 5353))
        .map_err(err)?;
    Ok(())
}
fn discover(timeout: Duration) -> Result<Vec<Device>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(err)?;
    socket.set_multicast_ttl_v4(255).map_err(err)?;
    query(&socket, "_googlecast._tcp.local", 12)?;
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| err("Discovery timeout too large"))?;
    let mut found = Discovery::default();
    let mut queried = HashSet::new();
    let mut buf = [0; 9000];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        if left.is_zero() {
            break;
        }
        socket.set_read_timeout(Some(left)).map_err(err)?;
        match socket.recv_from(&mut buf) {
            Ok((n, _)) => {
                if parse_dns(&buf[..n], &mut found).is_ok() {
                    for (instance, device) in &found.instances {
                        let host = &device.host;
                        for kind in [33, 16] {
                            if queried.insert((instance.clone(), kind)) {
                                query(&socket, instance, kind)?;
                            }
                        }
                        if !host.is_empty() && queried.insert((host.clone(), 1)) {
                            query(&socket, host, 1)?;
                        }
                    }
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                break;
            }
            Err(e) => return Err(err(e)),
        }
    }
    let mut devices = Vec::new();
    for advertised in found.instances.into_values() {
        if let Some(ip) = found.addresses.get(&advertised.host)
            && advertised.port != 0
            && !advertised.id.is_empty()
        {
            let model = crate::friendly_name(&advertised.model, "Google Cast");
            devices.push(Device {
                name: crate::friendly_name(&advertised.name, &model),
                kind: advertised.kind(),
                id: advertised.id,
                protocol: Protocol::GoogleCast,
                address: SocketAddr::from((*ip, advertised.port)),
            });
        }
    }
    devices.sort_by(|a, b| a.id.cmp(&b.id));
    devices.dedup_by(|a, b| a.id == b.id);
    Ok(devices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::PrivateKeyDer;
    use std::{net::TcpListener, thread};

    fn response(wire: &mut impl Write, namespace: &str, value: Value) {
        mock_frame(wire, namespace, 6, value.to_string().as_bytes());
    }

    fn mock_frame(wire: &mut impl Write, namespace: &str, field_number: usize, payload: &[u8]) {
        let mut frame = Vec::new();
        field(&mut frame, 4, 2, namespace.as_bytes());
        field(&mut frame, field_number, 2, payload);
        wire.write_all(&(frame.len() as u32).to_be_bytes()).unwrap();
        wire.write_all(&frame).unwrap();
        wire.flush().unwrap();
    }
    fn mock_config() -> Arc<rustls::ServerConfig> {
        Arc::new({
            let cert = CertificateDer::from(
                include_bytes!("../tests/fixtures/google-mock-cert.der").to_vec(),
            );
            let key = PrivateKeyDer::try_from(
                include_bytes!("../tests/fixtures/google-mock-key.der").to_vec(),
            )
            .unwrap();
            rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .unwrap()
        })
    }

    fn request(wire: &mut impl Read) -> Option<(String, Value)> {
        let mut len = [0; 4];
        wire.read_exact(&mut len).ok()?;
        let mut bytes = vec![0; u32::from_be_bytes(len) as usize];
        wire.read_exact(&mut bytes).unwrap();
        let (namespace, payload, _) = decode_frame(&bytes).unwrap();
        Some((namespace, serde_json::from_slice(&payload).unwrap()))
    }

    #[test]
    fn patina_receiver_loads_lyrics_accent_quality_and_next_up() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
            let mut wire = rustls::StreamOwned::new(
                rustls::ServerConnection::new(mock_config()).unwrap(),
                socket,
            );
            let mut loads = Vec::new();
            let mut stopped = false;
            while let Some((namespace, message)) = request(&mut wire) {
                let Some(id) = message["requestId"].as_u64() else {
                    continue;
                };
                match message["type"].as_str() {
                    Some("LAUNCH" | "GET_STATUS") if namespace == RECEIVER => {
                        let (app, session, channel) = if stopped {
                            (DEFAULT_APP, "standard-session", "standard-channel")
                        } else {
                            (PATINA_APP, "custom-session", "custom-channel")
                        };
                        if message["type"] == "LAUNCH" {
                            assert_eq!(message["appId"], app);
                        }
                        response(
                            &mut wire,
                            RECEIVER,
                            json!({
                                "type":"RECEIVER_STATUS","requestId":id,"status":{"applications":[
                                    {"appId":app,"sessionId":session,"transportId":channel}
                                ]}
                            }),
                        );
                    }
                    Some("LOAD") => {
                        let rejected = message["media"]["contentType"] == "audio/flac";
                        let reply = if rejected {
                            json!({"type":"LOAD_FAILED","requestId":id})
                        } else {
                            json!({"type":"MEDIA_STATUS","requestId":id,"status":[
                                {"mediaSessionId":42,"playerState":"PLAYING","currentItemId":1,"media":message["media"]}
                            ]})
                        };
                        loads.push(message);
                        response(&mut wire, MEDIA, reply);
                    }
                    Some("STOP") if namespace == MEDIA => {
                        assert_eq!(loads.len(), 2);
                        assert_eq!(message["mediaSessionId"], 42);
                        stopped = true;
                        response(
                            &mut wire,
                            MEDIA,
                            json!({
                                "type":"MEDIA_STATUS", "requestId":id, "status":[]
                            }),
                        );
                    }
                    Some("GET_STATUS") if namespace == MEDIA => response(
                        &mut wire,
                        MEDIA,
                        json!({
                             "type":"MEDIA_STATUS","requestId":id,"status":[{"mediaSessionId":42,"playerState":"PAUSED","currentItemId":2}]
                        }),
                    ),
                    _ => panic!("unexpected mock request"),
                }
            }
            loads
        });
        let mut cast =
            GoogleCast::connect_at(address, IO_TIMEOUT, IO_TIMEOUT, TvScreen::Lyrics).unwrap();
        assert!(cast.uses_patina_screen());
        let current = Media {
            queue_id: "current".into(),
            url: "https://fixture/a.flac".into(),
            mime_type: "audio/flac".into(),
            mp3_url: Some("https://fixture/a.mp3".into()),
            cover_url: Some("https://fixture/cover".into()),
            title: "Current".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            duration: Some(Duration::from_secs(27)),
            tv: crate::TvMetadata {
                accent: Some("#83d5c6".into()),
                quality: Some("FLAC 24/44.1".into()),
                fallback_quality: Some("MP3 320".into()),
                lyrics: vec![crate::TimedLine {
                    t_ms: 1200,
                    line: "A timed line".into(),
                }],
                waveform: vec![0.123, 0.876],
                font: Some("Inter".into()),
                radius: Some(18.0),
                theme: Some(crate::TvTheme {
                    surface: "#182120".into(),
                    on_surface: "#edf1ef".into(),
                    on_surface_variant: "#bec9c5".into(),
                    primary: "#83d5c6".into(),
                }),
            },
        };
        let next = Media {
            queue_id: "next".into(),
            title: "Next".into(),
            cover_url: Some("https://fixture/next-cover".into()),
            url: "https://fixture/b.mp3".into(),
            mime_type: "audio/mpeg".into(),
            tv: Default::default(),
            ..current.clone()
        };
        assert!(
            media_item(&current, TvScreen::Patina, false).unwrap()["customData"]["lyrics"]
                .is_null()
        );
        assert!(media_item(&current, TvScreen::Google, false).unwrap()["customData"].is_null());
        cast.load_with_next(&current, Some(&next), Duration::from_secs(3), true)
            .unwrap();
        assert_eq!(
            cast.poll().unwrap().unwrap().queue_id.as_deref(),
            Some("current")
        );
        let http = Media {
            queue_id: "http-library".into(),
            url: "http://fixture/local.mp3".into(),
            ..next.clone()
        };
        cast.load_with_next(&http, Some(&next), Duration::from_secs(7), true)
            .unwrap();
        assert!(!cast.uses_patina_screen());
        cast.closed = true;
        drop(cast);
        let loads = mock.join().unwrap();
        assert_eq!(loads.len(), 3);
        for (load, quality) in loads.iter().zip(["FLAC 24/44.1", "MP3 320"]) {
            let data = &load["media"]["customData"];
            assert_eq!(data["accent"], "#83d5c6");
            assert_eq!(data["quality"], quality);
            assert_eq!(data["waveform"], json!([0.12, 0.88]));
            assert_eq!(data["font"], "Inter");
            assert_eq!(data["radius"], 18.0);
            assert_eq!(
                data["theme"],
                json!({
                    "surface":"#182120", "onSurface":"#edf1ef",
                    "onSurfaceVariant":"#bec9c5", "primary":"#83d5c6"
                })
            );
            assert_eq!(data["lyrics"], json!([{"t_ms":1200,"line":"A timed line"}]));
            assert_eq!(load["queueData"]["items"][0]["media"], load["media"]);
            let preview = &load["queueData"]["items"][1];
            assert_eq!(preview["autoplay"], false);
            assert!(preview["media"]["customData"].get("waveform").is_none());
            assert_eq!(
                preview["media"]["metadata"],
                json!({
                    "metadataType":3,"title":"Next","artist":"Artist","albumName":"Album",
                    "images":[{"url":"https://fixture/next-cover"}],
                })
            );
        }
        assert_eq!(loads[2]["sessionId"], "standard-session");
        assert_eq!(loads[2]["currentTime"], 7.0);
        assert_eq!(loads[2]["media"]["contentId"], "http://fixture/local.mp3");
        assert!(loads[2]["media"]["customData"].is_null());
        assert!(loads[2]["queueData"].is_null());
        println!("Stopped the Patina media session and sent the HTTP LOAD to Google standard.");
    }

    #[test]
    fn slow_load_and_superseded_status_never_retry_or_advance() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
            let mut wire = rustls::StreamOwned::new(
                rustls::ServerConnection::new(mock_config()).unwrap(),
                tcp,
            );
            let mut loads = Vec::<Value>::new();
            let mut polls = 0;
            while let Some((namespace, message)) = request(&mut wire) {
                let Some(id) = message["requestId"].as_u64() else {
                    continue;
                };
                let old_status = |reason: &str| {
                    json!({
                        "mediaSessionId":41,"playerState":"IDLE","idleReason":reason,"currentItemId":2
                    })
                };
                let status = |id, entries| {
                    json!({
                        "type":"MEDIA_STATUS","requestId":id,"status":entries
                    })
                };
                match message["type"].as_str() {
                    Some("LAUNCH" | "GET_STATUS") if namespace == RECEIVER => response(
                        &mut wire,
                        RECEIVER,
                        json!({
                            "type":"RECEIVER_STATUS","requestId":id,"status":{"applications":[
                                {"appId":PATINA_APP,"sessionId":"session","transportId":"channel"}
                            ]}
                        }),
                    ),
                    Some("LOAD") => {
                        if let Some(first) = loads.first() {
                            response(
                                &mut wire,
                                MEDIA,
                                json!({
                                    "type":"LOAD_FAILED","requestId":first["requestId"]
                                }),
                            );
                            response(&mut wire, MEDIA, status(0, json!([old_status("ERROR")])));
                            response(
                                &mut wire,
                                MEDIA,
                                status(0, json!([old_status("INTERRUPTED")])),
                            );
                            // CAF can acknowledge a request before exposing its media session.
                            response(&mut wire, MEDIA, status(id, json!([])));
                        } else {
                            // A Patina queue reports preloaded media during a slow LOAD.
                            response(
                                &mut wire,
                                MEDIA,
                                status(
                                    0,
                                    json!([{
                                        "mediaSessionId":41,"playerState":"BUFFERING","currentItemId":2,
                                        "media":message["queueData"]["items"][1]["media"]
                                    }]),
                                ),
                            );
                            let ready = Instant::now() + Duration::from_secs(15);
                            wire.sock
                                .set_read_timeout(Some(HEARTBEAT_INTERVAL + IO_TIMEOUT))
                                .unwrap();
                            while Instant::now() + HEARTBEAT_INTERVAL < ready {
                                let (namespace, message) = request(&mut wire).unwrap();
                                assert_eq!(namespace, HEARTBEAT);
                                assert_eq!(message["type"], "PING");
                                response(&mut wire, HEARTBEAT, json!({"type":"PONG"}));
                            }
                            thread::sleep(ready.saturating_duration_since(Instant::now()));
                            wire.sock.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
                            response(
                                &mut wire,
                                MEDIA,
                                status(
                                    id,
                                    json!([{
                                        "mediaSessionId":41,"playerState":"PLAYING","currentItemId":1
                                    }]),
                                ),
                            );
                        }
                        loads.push(message);
                    }
                    Some("GET_STATUS") if namespace == MEDIA => {
                        polls += 1;
                        match polls {
                            1 => response(
                                &mut wire,
                                MEDIA,
                                status(
                                    id,
                                    json!([{
                                        "mediaSessionId":42,"playerState":"PLAYING","currentItemId":1,
                                        "media":loads[1]["media"]
                                    }]),
                                ),
                            ),
                            2 => {
                                response(
                                    &mut wire,
                                    MEDIA,
                                    status(0, json!([old_status("FINISHED")])),
                                );
                                response(
                                    &mut wire,
                                    MEDIA,
                                    status(
                                        id,
                                        json!([{
                                            "mediaSessionId":42,"playerState":"IDLE",
                                            "idleReason":"INTERRUPTED","currentItemId":2
                                        }]),
                                    ),
                                );
                            }
                            3 => response(
                                &mut wire,
                                MEDIA,
                                status(
                                    id,
                                    json!([{
                                        "mediaSessionId":42,"playerState":"IDLE","idleReason":"FINISHED",
                                        "currentItemId":1
                                    }]),
                                ),
                            ),
                            _ => panic!("unexpected poll"),
                        }
                    }
                    _ => panic!("unexpected mock request: {message}"),
                }
            }
            loads
        });
        let mut cast =
            GoogleCast::connect_at(address, IO_TIMEOUT, IO_TIMEOUT, TvScreen::Patina).unwrap();
        let track = |id: &str| Media {
            queue_id: id.into(),
            url: format!("https://fixture/{id}.flac"),
            mime_type: "audio/flac".into(),
            mp3_url: Some(format!("https://fixture/{id}.mp3")),
            cover_url: None,
            title: id.into(),
            artist: String::new(),
            album: String::new(),
            duration: None,
            tv: crate::TvMetadata {
                waveform: if id == "first" {
                    vec![0.1234, 0.8]
                } else {
                    Vec::new()
                },
                ..Default::default()
            },
        };
        cast.load_with_next(
            &track("first"),
            Some(&track("second")),
            Duration::ZERO,
            true,
        )
        .unwrap();
        cast.load_with_next(&track("fifth"), Some(&track("sixth")), Duration::ZERO, true)
            .unwrap();
        for _ in 0..2 {
            let status = cast.poll().unwrap().unwrap();
            assert_eq!(status.queue_id.as_deref(), Some("fifth"));
            assert_eq!(status.playback, Playback::Playing);
        }
        let finished = cast.poll().unwrap().unwrap();
        assert_eq!(finished.queue_id.as_deref(), Some("fifth"));
        assert_eq!(finished.playback, Playback::Ended);
        cast.closed = true;
        drop(cast);
        let loads = mock.join().unwrap();
        assert_eq!(loads.len(), 2);
        assert_eq!(
            loads[0]["media"]["customData"]["waveform"],
            json!([0.12, 0.8])
        );
        assert!(loads[1]["media"]["customData"].get("waveform").is_none());

        assert_eq!(loads[1]["media"]["metadata"]["title"], "fifth");
        assert_eq!(loads[1]["media"]["contentType"], "audio/flac");
        assert_eq!(loads[1]["queueData"]["items"][1]["preloadTime"], 10);
        println!(
            "15-second initial LOAD completed. One final FLAC LOAD; stale failures and IDLE/INTERRUPTED preserved playback."
        );
    }

    #[test]
    fn receiver_choice_falls_back_on_launch_error_missing_app_and_timeout() {
        for (screen, outcome) in [
            (TvScreen::Google, "standard"),
            (TvScreen::default(), "error"),
            (TvScreen::Patina, "missing"),
            (TvScreen::Lyrics, "timeout"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let mock = thread::spawn(move || {
                let config = mock_config();
                let mut launches = Vec::new();
                for _ in 0..if outcome == "timeout" { 2 } else { 1 } {
                    let (socket, _) = listener.accept().unwrap();
                    socket.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
                    let mut wire = rustls::StreamOwned::new(
                        rustls::ServerConnection::new(config.clone()).unwrap(),
                        socket,
                    );
                    while let Some((ns, message)) = request(&mut wire) {
                        if message["type"] != "LAUNCH" {
                            continue;
                        }
                        assert_eq!(ns, RECEIVER);
                        let id = message["requestId"].as_u64().unwrap();
                        let app = message["appId"].as_str().unwrap();
                        launches.push(app.to_owned());
                        let reply = match (app, outcome) {
                            (PATINA_APP, "error") => json!({"type":"LAUNCH_ERROR","requestId":id}),
                            (PATINA_APP, "missing") => json!({
                                "type":"RECEIVER_STATUS","requestId":id,"status":{"applications":[]}
                            }),
                            (PATINA_APP, "timeout") => {
                                thread::sleep(Duration::from_millis(350));
                                break;
                            }
                            (DEFAULT_APP, _) => json!({
                                "type":"RECEIVER_STATUS","requestId":id,"status":{"applications":[
                                    {"appId":DEFAULT_APP,"sessionId":"default-session","transportId":"default-channel"}
                                ]}
                            }),
                            _ => panic!("unexpected Cast app"),
                        };
                        response(&mut wire, RECEIVER, reply);
                    }
                }
                launches
            });
            let mut cast = GoogleCast::connect_at(
                address,
                Duration::from_millis(250),
                Duration::from_millis(250),
                screen,
            )
            .unwrap();
            assert!(!cast.uses_patina_screen());
            cast.closed = true;
            drop(cast);
            let expected = if screen == TvScreen::Google {
                vec![DEFAULT_APP]
            } else {
                vec![PATINA_APP, DEFAULT_APP]
            };
            assert_eq!(mock.join().unwrap(), expected);
        }
    }

    #[test]
    fn delayed_pong_and_transient_loss_reattach_before_handoff() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let config = mock_config();
            let mut commands = Vec::new();
            let app =
                json!({"appId":PATINA_APP,"transportId":"transport-1","sessionId":"session-1"});
            let mut playing = false;
            for connection in 0..5 {
                let (tcp, _) = listener.accept().unwrap();
                if (1..=3).contains(&connection) {
                    continue; // The original app keeps playing during these socket failures.
                }
                tcp.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
                let mut wire = rustls::StreamOwned::new(
                    rustls::ServerConnection::new(config.clone()).unwrap(),
                    tcp,
                );
                let mut polls = 0;
                while let Some((ns, message)) = request(&mut wire) {
                    let kind = message["type"].as_str().unwrap();
                    commands.push(format!("{connection} {ns} {kind}"));
                    if kind == "PING" {
                        response(&mut wire, HEARTBEAT, json!({"type":"PING"}));
                    }
                    let Some(id) = message["requestId"].as_u64() else {
                        continue;
                    };
                    if ns == RECEIVER {
                        if connection == 0 && polls == 1 {
                            break; // Lose the TLS read midway through normal playback.
                        }
                        let apps = if kind == "STOP" {
                            assert!(!playing, "media STOP must precede app STOP");
                            vec![]
                        } else {
                            vec![app.clone()]
                        };
                        let id = if connection == 4 && kind == "GET_STATUS" {
                            0 // Receiver broadcasts can identify the app after a TLS reconnect.
                        } else {
                            id
                        };
                        response(
                            &mut wire,
                            RECEIVER,
                            json!({
                                "type":"RECEIVER_STATUS","requestId":id,"status":{"applications":apps}
                            }),
                        );
                    } else {
                        if kind == "LOAD" {
                            playing = true;
                        }
                        if kind == "STOP" {
                            assert_eq!(message["mediaSessionId"], 42);
                            playing = false;
                        }
                        if kind == "GET_STATUS" {
                            polls += 1;
                        }
                        let status = if playing { "PLAYING" } else { "IDLE" };
                        response(
                            &mut wire,
                            MEDIA,
                            json!({
                                "type":"MEDIA_STATUS","requestId":id,
                                "status":[{"mediaSessionId":42,"playerState":status,"currentTime":12.5}]
                            }),
                        );
                        if connection == 0 && kind == "GET_STATUS" {
                            response(&mut wire, HEARTBEAT, json!({"type":"PONG"}));
                        }
                    }
                }
            }
            commands
        });
        let mut cast = GoogleCast::connect_at(
            address,
            Duration::from_millis(500),
            Duration::from_millis(500),
            TvScreen::Patina,
        )
        .unwrap();
        cast.load(
            &Media {
                queue_id: "continuing-track".into(),
                url: "https://fixture/track.mp3".into(),
                mime_type: "audio/mpeg".into(),
                mp3_url: None,
                cover_url: None,
                title: "Track".into(),
                artist: String::new(),
                album: String::new(),
                duration: None,
                tv: Default::default(),
            },
            Duration::ZERO,
            true,
        )
        .unwrap();
        assert_eq!(cast.poll().unwrap().unwrap().playback, Playback::Playing);
        println!("Delayed PONG and incoming PING preserved active playback.");
        for _ in 0..3 {
            assert!(cast.poll().unwrap().is_none());
        }
        assert!(cast.last_received.elapsed() < HEARTBEAT_TIMEOUT);
        // A further socket failure only becomes a loss after the liveness window.
        cast.last_received = Instant::now() - HEARTBEAT_TIMEOUT;
        assert!(cast.poll().is_err());
        assert!(cast.may_play_independently());
        println!("Socket failures inside the heartbeat window did not report loss.");
        let recovered = cast.poll().unwrap().unwrap();
        assert_eq!(recovered.playback, Playback::Playing);
        assert_eq!(recovered.queue_id.as_deref(), Some("continuing-track"));
        assert_eq!(recovered.position, Duration::from_millis(12_500));
        cast.disconnect().unwrap();
        let commands = mock.join().unwrap();
        assert_eq!(
            commands
                .iter()
                .filter(|line| line.ends_with(" LAUNCH"))
                .count(),
            1
        );
        assert_eq!(
            commands
                .iter()
                .filter(|line| line.ends_with(" LOAD"))
                .count(),
            1
        );
        assert!(
            commands
                .iter()
                .any(|line| line == &format!("0 {HEARTBEAT} PONG"))
        );
        assert!(
            commands
                .iter()
                .any(|line| line == &format!("4 {MEDIA} STOP"))
        );
        assert!(
            commands
                .iter()
                .any(|line| line == &format!("4 {RECEIVER} STOP"))
        );
        println!(
            "Reattached original media session without loading, then confirmed media and app STOP."
        );
    }

    #[test]
    fn silent_cast_receiver_is_lost_only_after_three_heartbeat_periods() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(HEARTBEAT_TIMEOUT)).unwrap();
            let mut wire = rustls::StreamOwned::new(
                rustls::ServerConnection::new(mock_config()).unwrap(),
                socket,
            );
            let mut pings = 0;
            while let Some((namespace, message)) = request(&mut wire) {
                match message["type"].as_str() {
                    Some("LAUNCH") => response(
                        &mut wire,
                        RECEIVER,
                        json!({
                            "type":"RECEIVER_STATUS","requestId":message["requestId"],
                            "status":{"applications":[{"appId":DEFAULT_APP,"sessionId":"session",
                                "transportId":"channel"}]}
                        }),
                    ),
                    Some("PING") if namespace == HEARTBEAT => pings += 1,
                    _ => {}
                }
            }
            pings
        });
        let mut cast = GoogleCast::connect_at(
            address,
            Duration::from_millis(350),
            IO_TIMEOUT,
            TvScreen::Google,
        )
        .unwrap();
        let last_received = cast.last_received;
        loop {
            match cast.poll() {
                Err(error) => {
                    assert_eq!(error.to_string(), "Cast heartbeat timed out");
                    assert!(last_received.elapsed() >= HEARTBEAT_TIMEOUT);
                    assert!(cast.wire.is_none());
                    assert!(cast.may_play_independently());
                    break;
                }
                Ok(_) => {
                    assert!(
                        cast.wire.is_some(),
                        "silence closed the transport too early"
                    );
                    assert!(last_received.elapsed() < HEARTBEAT_TIMEOUT + IO_TIMEOUT);
                }
            }
        }
        cast.closed = true;
        drop(cast);
        assert!(mock.join().unwrap() >= 3);
        println!(
            "A silent receiver stayed connected through three heartbeat periods before loss was reported."
        );
    }

    #[test]
    #[ignore = "three minutes of real playback time; run explicitly"]
    fn three_minutes_of_cast_playback_keeps_one_tls_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(HEARTBEAT_TIMEOUT)).unwrap();
            let mut wire = rustls::StreamOwned::new(
                rustls::ServerConnection::new(mock_config()).unwrap(),
                socket,
            );
            let start = Instant::now();
            let mut loads = 0;
            let mut pings = Vec::new();
            let mut pongs = 0;
            let mut skipped_statuses = 0;
            let mut binary_messages = 0;
            while let Some((namespace, message)) = request(&mut wire) {
                let id = &message["requestId"];
                let elapsed = start.elapsed().as_secs();
                let binary_only = (75..96).contains(&elapsed);
                match message["type"].as_str() {
                    Some("PING") if namespace == HEARTBEAT => {
                        pings.push(Instant::now());
                        if binary_only {
                            // No PONG, PING or status for more than 15s. Only
                            // this unrelated Cast message proves liveness.
                            mock_frame(&mut wire, "urn:x-cast:mock.telemetry", 7, &[0xff, 1, 2]);
                            binary_messages += 1;
                        } else {
                            response(&mut wire, HEARTBEAT, json!({"type":"PING"}));
                            response(&mut wire, HEARTBEAT, json!({"type":"PONG"}));
                        }
                    }
                    Some("PONG") if namespace == HEARTBEAT => pongs += 1,
                    Some("GET_STATUS")
                        if binary_only
                            || namespace == RECEIVER && (27..30).contains(&(elapsed % 30)) =>
                    {
                        skipped_statuses += 1;
                    }
                    Some("LAUNCH" | "GET_STATUS") if namespace == RECEIVER => {
                        response(
                            &mut wire,
                            RECEIVER,
                            json!({
                                "type":"RECEIVER_STATUS","requestId":id,
                                "status":{"applications":[{"appId":PATINA_APP,"sessionId":"session",
                                    "transportId":"channel"}]}
                            }),
                        );
                    }
                    Some("LOAD" | "GET_STATUS") if namespace == MEDIA => {
                        if message["type"] == "LOAD" {
                            loads += 1;
                        }
                        response(
                            &mut wire,
                            MEDIA,
                            json!({
                                "type":"MEDIA_STATUS","requestId":id,
                                "status":[{"mediaSessionId":42,"playerState":"PLAYING",
                                    "currentTime":elapsed}]
                            }),
                        );
                    }
                    Some("CONNECT") if namespace == CONNECTION => {}
                    _ => panic!("Unexpected mock Cast request: {message}"),
                }
            }
            listener.set_nonblocking(true).unwrap();
            assert!(
                matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
            );
            (loads, pings, pongs, skipped_statuses, binary_messages)
        });
        let mut cast =
            GoogleCast::connect_at(address, IO_TIMEOUT, IO_TIMEOUT, TvScreen::Patina).unwrap();
        cast.load(
            &Media {
                queue_id: "soak-track".into(),
                url: "https://fixture/long.mp3".into(),
                mime_type: "audio/mpeg".into(),
                mp3_url: None,
                cover_url: None,
                title: "Long track".into(),
                artist: String::new(),
                album: String::new(),
                duration: Some(Duration::from_secs(240)),
                tv: Default::default(),
            },
            Duration::ZERO,
            true,
        )
        .unwrap();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(180) {
            let status = cast
                .poll()
                .unwrap()
                .expect("playing status after every poll");
            assert_eq!(status.playback, Playback::Playing);
            assert_eq!(status.queue_id.as_deref(), Some("soak-track"));
            assert_eq!(cast.media_session, Some(42));
            thread::sleep(Duration::from_millis(400));
        }
        cast.closed = true;
        drop(cast);
        let (loads, pings, pongs, skipped_statuses, binary_messages) = mock.join().unwrap();
        assert_eq!(loads, 1);
        assert!(pings.len() >= 35);
        assert!(
            pings
                .windows(2)
                .all(|pair| pair[1] - pair[0] <= Duration::from_secs(7))
        );
        assert!(pongs >= 28);
        assert!(skipped_statuses >= 5);
        assert!(binary_messages >= 3);
        println!(
            "180 seconds playing: 1 TLS connection, 1 LOAD, {} sender PINGs, {pongs} PONG replies, {skipped_statuses} skipped status replies, {binary_messages} binary-only liveness messages.",
            pings.len()
        );
    }

    #[test]
    fn playing_heartbeat_and_idle_reattach_keep_one_socket_until_stop() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let config = mock_config();
            let mut seen = Vec::new();
            for connection in 0..2 {
                let (socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
                let mut wire = rustls::StreamOwned::new(
                    rustls::ServerConnection::new(config.clone()).unwrap(),
                    socket,
                );
                let mut playing = false;
                let mut media_queries = 0;
                while let Some((namespace, message)) = request(&mut wire) {
                    let kind = message["type"].as_str().unwrap();
                    seen.push((connection, namespace.clone(), kind.to_owned()));
                    if namespace == HEARTBEAT {
                        if kind == "PING" {
                            response(&mut wire, HEARTBEAT, json!({"type":"PING"}));
                            response(&mut wire, HEARTBEAT, json!({"type":"PONG"}));
                        }
                        continue;
                    }
                    let Some(id) = message["requestId"].as_u64() else {
                        continue;
                    };
                    if kind == "SET_VOLUME" && connection == 0 {
                        break; // SDK error took down the sender connection.
                    }
                    if namespace == RECEIVER {
                        let apps = if kind == "STOP" {
                            assert!(!playing, "media must stop before the receiver app");
                            assert_eq!(message["sessionId"], "session-1");
                            vec![]
                        } else {
                            vec![json!({"appId":PATINA_APP,
                                "sessionId":format!("session-{connection}"),
                                "transportId":format!("transport-{connection}")})]
                        };
                        response(
                            &mut wire,
                            RECEIVER,
                            json!({
                                "type":"RECEIVER_STATUS","requestId":id,
                                "status":{"applications":apps}
                            }),
                        );
                        continue;
                    }
                    if kind == "LOAD" {
                        if connection == 1 {
                            assert_eq!(message["currentTime"], 12.5);
                        }
                        playing = true;
                    }
                    if kind == "STOP" {
                        assert_eq!(message["mediaSessionId"], 42);
                        playing = false;
                    }
                    if kind == "GET_STATUS" && !playing && connection == 1 {
                        media_queries += 1;
                        if media_queries <= 3 {
                            // CAF has no active media handler, but its platform is responsive.
                            continue;
                        }
                    }
                    let position = if connection == 0 { 12.5 } else { 21.5 };
                    let status = if playing { "PLAYING" } else { "IDLE" };
                    response(
                        &mut wire,
                        MEDIA,
                        json!({
                            "type":"MEDIA_STATUS","requestId":id,"status":[
                                {"mediaSessionId":42,"playerState":status,"currentTime":position}
                            ]
                        }),
                    );
                }
            }
            seen
        });

        let timeout = Duration::from_millis(250);
        let mut cast = GoogleCast::connect_at(address, timeout, timeout, TvScreen::Patina).unwrap();
        let track = Media {
            queue_id: "current".into(),
            url: "https://fixture/current.mp3".into(),
            mime_type: "audio/mpeg".into(),
            mp3_url: None,
            cover_url: None,
            title: "Current".into(),
            artist: String::new(),
            album: String::new(),
            duration: None,
            tv: Default::default(),
        };
        cast.load(&track, Duration::ZERO, true).unwrap();
        let until = Instant::now() + HEARTBEAT_INTERVAL + Duration::from_millis(150);
        while Instant::now() < until {
            assert_eq!(cast.poll().unwrap().unwrap().playback, Playback::Playing);
            thread::sleep(Duration::from_millis(50));
        }
        let _ = cast.set_volume(0.5);
        let offered = (0..5)
            .find_map(|_| {
                cast.poll()
                    .unwrap()
                    .filter(|status| status.playback == Playback::NeedsReload)
            })
            .unwrap();
        assert_eq!(offered.position, Duration::from_millis(12_500));
        assert!(cast.may_play_independently());
        assert_eq!(
            cast.poll().unwrap().unwrap().playback,
            Playback::NeedsReload
        );
        cast.load(&track, offered.position, true).unwrap();
        assert_eq!(cast.poll().unwrap().unwrap().playback, Playback::Playing);
        assert_eq!(
            cast.disconnect_with_position().unwrap(),
            Some(Duration::from_millis(21_500))
        );
        let seen = mock.join().unwrap();
        assert!(
            seen.iter()
                .filter(|(connection, ns, kind)| *connection == 0
                    && ns == HEARTBEAT
                    && kind == "PING")
                .count()
                >= 2
        );
        assert!(
            seen.iter()
                .any(|(_, ns, kind)| ns == HEARTBEAT && kind == "PONG")
        );
        assert_eq!(
            seen.iter().filter(|(_, _, kind)| kind == "LAUNCH").count(),
            1
        );
        assert_eq!(seen.iter().filter(|(_, _, kind)| kind == "LOAD").count(), 2);
        assert!(
            seen.windows(2)
                .any(|pair| pair[0] == (1, MEDIA.into(), "STOP".into())
                    && pair[1] == (1, RECEIVER.into(), "STOP".into()))
        );
        println!("Sent periodic platform PING and answered receiver PING while playing.");
        println!(
            "Held one reattached socket through three unanswered media probes, offered one retry, and stopped media before the app at 21.5 seconds."
        );
    }

    #[test]
    fn mock_tls_receiver_commands_and_end() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
            let mut wire = rustls::StreamOwned::new(
                rustls::ServerConnection::new(mock_config()).unwrap(),
                tcp,
            );
            let mut commands = Vec::new();
            let mut state = "PAUSED";
            let mut polls = 0;
            loop {
                let mut len = [0; 4];
                if wire.read_exact(&mut len).is_err() {
                    break;
                }
                let mut bytes = vec![0; u32::from_be_bytes(len) as usize];
                wire.read_exact(&mut bytes).unwrap();
                let (ns, payload, _) = decode_frame(&bytes).unwrap();
                let v: Value = serde_json::from_slice(&payload).unwrap();
                let kind = v["type"].as_str().unwrap().to_owned();
                commands.push((ns.clone(), v.clone()));
                if kind == "CLOSE"
                    && ns == CONNECTION
                    && commands
                        .iter()
                        .filter(|(_, v)| v["type"] == "CLOSE")
                        .count()
                        == 2
                {
                    break;
                }
                let Some(id) = v["requestId"].as_u64() else {
                    continue;
                };
                if kind == "LAUNCH" {
                    response(
                        &mut wire,
                        RECEIVER,
                        json!({"type":"RECEIVER_STATUS","requestId":id,"status":{"applications":[{"appId":"CC1AD845","transportId":"transport-1","sessionId":"session-1"}]}}),
                    );
                    continue;
                }
                if ns == RECEIVER && kind == "GET_STATUS" && polls >= 2 {
                    response(
                        &mut wire,
                        RECEIVER,
                        json!({"type":"RECEIVER_STATUS","requestId":id,"status":{"applications":[]}}),
                    );
                    continue;
                }
                if ns == RECEIVER {
                    response(
                        &mut wire,
                        RECEIVER,
                        json!({"type":"RECEIVER_STATUS","requestId":id,"status":{"applications":[{"appId":"CC1AD845","transportId":"transport-1","sessionId":"session-1"}],"volume":{"level":0.4,"muted":true}}}),
                    );
                    continue;
                }
                if kind == "LOAD" && v["media"]["contentType"] != "audio/mpeg" {
                    response(
                        &mut wire,
                        MEDIA,
                        json!({"type":"LOAD_FAILED","requestId":id}),
                    );
                    continue;
                }
                if kind == "PLAY" {
                    state = "PLAYING";
                }
                if kind == "PAUSE" {
                    state = "PAUSED";
                }
                if kind == "GET_STATUS" {
                    polls += 1;
                    if polls == 2 {
                        state = "IDLE";
                    }
                }
                response(
                    &mut wire,
                    MEDIA,
                    json!({"type":"MEDIA_STATUS","requestId":id,"status":[{"mediaSessionId":42,"playerState":state,"idleReason":if state == "IDLE" {"FINISHED"} else {""},"currentTime":12.5}]}),
                );
            }
            commands
        });
        let device = Device {
            id: "mock".into(),
            name: "Mock".into(),
            protocol: Protocol::GoogleCast,
            kind: DeviceKind::Tv,
            address,
        };
        let mut cast = GoogleCast::connect_with_screen(&device, TvScreen::Google).unwrap();
        cast.stop().unwrap();
        let media = Media {
            queue_id: "q1".into(),
            url: "http://fixture/original".into(),
            mime_type: "audio/flac".into(),
            mp3_url: Some("http://fixture/mp3".into()),
            cover_url: Some("http://fixture/cover".into()),
            title: "Title".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            duration: Some(Duration::from_secs(30)),
            tv: Default::default(),
        };
        let mut missing_fallback = media.clone();
        missing_fallback.mime_type = "audio/unsupported".into();
        missing_fallback.mp3_url = None;
        cast.load(&missing_fallback, Duration::ZERO, false).unwrap();
        assert_eq!(
            cast.status.as_ref().unwrap().playback,
            Playback::NeedsReload
        );
        cast.load(&media, Duration::from_secs(3), false).unwrap();
        cast.play().unwrap();
        cast.pause().unwrap();
        cast.seek(Duration::from_secs(12)).unwrap();
        cast.set_volume(0.4).unwrap();
        cast.set_muted(true).unwrap();
        let status = cast.poll().unwrap().unwrap();
        assert_eq!(status.queue_id.as_deref(), Some("q1"));
        assert_eq!(status.playback, Playback::Paused);
        assert_eq!(status.position, Duration::from_millis(12500));
        assert_eq!(status.volume, Some(0.4));
        assert_eq!(status.muted, Some(true));
        assert_eq!(cast.poll().unwrap().unwrap().playback, Playback::Ended);
        assert!(cast.poll().unwrap().is_none()); // One missing status cannot trigger hand-back.
        cast.closed = true;
        cast.wire = None;
        drop(cast);
        let commands = mock.join().unwrap();
        let loads: Vec<_> = commands
            .iter()
            .filter(|(_, v)| v["type"] == "LOAD")
            .collect();
        assert_eq!(loads.len(), 3);
        assert_eq!(loads[0].1["media"]["contentType"], "audio/unsupported");
        assert_eq!(loads[1].1["media"]["contentType"], "audio/flac");
        let load = &loads[2].1;
        assert_eq!(load["media"]["contentId"], "http://fixture/mp3");
        assert_eq!(load["media"]["contentType"], "audio/mpeg");
        assert_eq!(
            load["media"]["metadata"]["images"][0]["url"],
            "http://fixture/cover"
        );
        assert_eq!(load["media"]["metadata"]["artist"], "Artist");
        assert!(
            commands
                .iter()
                .any(|(_, v)| v["type"] == "SEEK" && v["currentTime"].as_f64() == Some(12.0))
        );
    }
    #[test]
    fn dns_parser_rejects_pointer_loop_and_malformed_frame() {
        assert!(dns_name(&[0xc0, 0], &mut 0).is_err());
        assert!(decode_frame(&[0x32, 0xff]).is_err());
    }
    #[test]
    fn discovery_parses_isolated_service_records() {
        fn name(out: &mut Vec<u8>, s: &str) {
            for label in s.split('.') {
                out.push(label.len() as u8);
                out.extend_from_slice(label.as_bytes());
            }
            out.push(0);
        }
        fn record(out: &mut Vec<u8>, owner: &str, kind: u16, data: &[u8]) {
            name(out, owner);
            out.extend_from_slice(&kind.to_be_bytes());
            out.extend_from_slice(&[0, 1, 0, 0, 0, 120]);
            out.extend_from_slice(&(data.len() as u16).to_be_bytes());
            out.extend_from_slice(data);
        }
        let instance = "test._googlecast._tcp.local";
        let mut bytes = vec![0, 0, 0x84, 0, 0, 0, 0, 3, 0, 0, 0, 0];
        let mut srv = vec![0, 0, 0, 0, 0x1f, 0x49];
        name(&mut srv, "mock.local");
        record(&mut bytes, instance, 33, &srv);
        record(
            &mut bytes,
            instance,
            16,
            b"\x07id=1234\x07fn=Test\x0dmd=Chromecast",
        );
        record(&mut bytes, "mock.local", 1, &[127, 0, 0, 1]);
        let mut found = Discovery::default();
        parse_dns(&bytes, &mut found).unwrap();
        let device = &found.instances[instance];
        assert_eq!(
            (&*device.host, device.port, &*device.id, &*device.name),
            ("mock.local", 8009, "1234", "Test")
        );
        assert_eq!(device.kind(), DeviceKind::Tv);
        assert_eq!(found.addresses["mock.local"], Ipv4Addr::LOCALHOST);
    }
}
