//! CastV2 sender. Receiver certificates are self-signed; TLS encrypts the channel
//! but does not authenticate the device. Only connect to devices on a trusted LAN.
use crate::{Device, Error, Input, Media, Playback, Protocol, Renderer, Result, Status};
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
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const LIMIT: usize = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(3);
fn err(e: impl std::fmt::Display) -> Error {
    Error(e.to_string())
}
trait Wire: Read + Write + Send {}
impl<T: Read + Write + Send> Wire for T {}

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

/// A single CastV2 Default Media Receiver session.
pub struct GoogleCast {
    wire: Box<dyn Wire>,
    transport: String,
    session: String,
    media_session: Option<i64>,
    request: u64,
    queue_id: Option<String>,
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
        self.wire
            .write_all(&len.to_be_bytes())
            .and_then(|()| self.wire.write_all(&data))
            .and_then(|()| self.wire.flush())
            .map_err(err)
    }
    fn command(&mut self, dest: &str, namespace: &str, mut payload: Value) -> Result<()> {
        self.request += 1;
        payload["requestId"] = json!(self.request);
        self.send(dest, namespace, payload)
    }
    fn receive(&mut self) -> Result<Value> {
        let mut len = [0; 4];
        self.wire.read_exact(&mut len).map_err(err)?;
        let len = u32::from_be_bytes(len) as usize;
        if len > LIMIT {
            return Err(err("Cast frame exceeds limit"));
        }
        let mut bytes = vec![0; len];
        self.wire.read_exact(&mut bytes).map_err(err)?;
        let (namespace, payload) = decode_frame(&bytes)?;
        let value: Value = serde_json::from_slice(&payload).map_err(err)?;
        if namespace == HEARTBEAT && value["type"] == "PING" {
            self.send("receiver-0", HEARTBEAT, json!({"type":"PONG"}))?;
        }
        if value["type"] == "CLOSE" {
            return Err(err("Cast receiver closed the session"));
        }
        if matches!(
            value["type"].as_str(),
            Some("LOAD_CANCELLED" | "INVALID_REQUEST" | "LAUNCH_ERROR")
        ) {
            return Err(err(format!("Cast receiver error: {}", value["type"])));
        }
        self.update(&value);
        Ok(value)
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
        if value["type"] != "MEDIA_STATUS" {
            return;
        }
        let Some(s) = value["status"].as_array().and_then(|a| a.first()) else {
            return;
        };
        self.media_session = s["mediaSessionId"].as_i64().or(self.media_session);
        self.media_failed |= s["playerState"] == "IDLE" && s["idleReason"] == "ERROR";
        let playback = match s["playerState"].as_str() {
            Some("PLAYING") => Playback::Playing,
            Some("PAUSED") => Playback::Paused,
            Some("BUFFERING" | "LOADING") => Playback::Buffering,
            Some("IDLE") if s["idleReason"] == "FINISHED" => Playback::Ended,
            Some("IDLE") => Playback::Paused,
            _ => return,
        };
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
        // The socket timeout bounds each read; a cap also bounds unsolicited messages.
        let deadline = Instant::now() + IO_TIMEOUT;
        for _ in 0..64 {
            if Instant::now() >= deadline {
                break;
            }
            let value = self.receive()?;
            if value["requestId"].as_u64() == Some(request) {
                return Ok(value);
            }
        }
        Err(err("Cast receiver did not respond in time"))
    }
    fn load_item(&mut self, payload: Value) -> Result<bool> {
        self.media_session = None;
        self.status = None;
        self.media_failed = false;
        self.command(&self.transport.clone(), MEDIA, payload)?;
        let reply = self.wait_for(self.request)?;
        Ok(reply["type"] != "LOAD_FAILED" && !self.media_failed && self.media_session.is_some())
    }

    fn load_mp3(&mut self) -> Result<()> {
        let payload = self
            .fallback_load
            .take()
            .ok_or_else(|| err("Cast receiver rejected media"))?;
        if !self.load_item(payload)? {
            return Err(err("Cast receiver rejected MP3 fallback"));
        }
        Ok(())
    }

    fn media_command(&mut self, kind: &str, extra: Value) -> Result<()> {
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
        self.wait_for(self.request)?;
        Ok(())
    }
}
impl Renderer for GoogleCast {
    fn discover(timeout: Duration) -> Result<Vec<Device>> {
        discover(timeout)
    }
    fn connect(device: &Device) -> Result<Self> {
        if device.protocol != Protocol::GoogleCast {
            return Err(err("Not a Google Cast device"));
        }
        let tcp = TcpStream::connect_timeout(&device.address, IO_TIMEOUT).map_err(err)?;
        tcp.set_read_timeout(Some(IO_TIMEOUT)).map_err(err)?;
        tcp.set_write_timeout(Some(IO_TIMEOUT)).map_err(err)?;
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
        let mut this = Self {
            wire: Box::new(rustls::StreamOwned::new(conn, tcp)),
            transport: String::new(),
            session: String::new(),
            media_session: None,
            request: 0,
            queue_id: None,
            status: None,
            fallback_load: None,
            media_failed: false,
            volume: None,
            muted: None,
            closed: false,
        };
        this.send("receiver-0", CONNECTION, json!({"type":"CONNECT"}))?;
        this.command(
            "receiver-0",
            RECEIVER,
            json!({"type":"LAUNCH","appId":"CC1AD845"}),
        )?;
        let reply = this.wait_for(this.request)?;
        let app = reply["status"]["applications"]
            .as_array()
            .and_then(|a| a.iter().find(|v| v["appId"] == "CC1AD845"))
            .ok_or_else(|| err("Default Media Receiver did not launch"))?;
        this.transport = app["transportId"]
            .as_str()
            .ok_or_else(|| err("Missing Cast transport"))?
            .into();
        this.session = app["sessionId"]
            .as_str()
            .ok_or_else(|| err("Missing Cast session"))?
            .into();
        this.send(
            &this.transport.clone(),
            CONNECTION,
            json!({"type":"CONNECT"}),
        )?;
        Ok(this)
    }
    fn input(&self) -> Input {
        Input::MediaUrl
    }
    fn load(&mut self, media: &Media, position: Duration, autoplay: bool) -> Result<()> {
        let supported = matches!(
            media.mime_type.to_ascii_lowercase().as_str(),
            "audio/mpeg"
                | "audio/mp3"
                | "audio/mp4"
                | "audio/aac"
                | "audio/ogg"
                | "audio/wav"
                | "audio/x-wav"
                | "audio/flac"
        );
        let (url, mime) = if supported {
            (&media.url, media.mime_type.as_str())
        } else {
            (
                media
                    .mp3_url
                    .as_ref()
                    .ok_or_else(|| err("Unsupported Cast codec and no MP3 fallback URL"))?,
                "audio/mpeg",
            )
        };
        let mut metadata = json!({"metadataType":3,"title":media.title,"artist":media.artist,"albumName":media.album});
        if let Some(cover) = &media.cover_url {
            metadata["images"] = json!([{"url":cover}]);
        }
        let mut item =
            json!({"contentId":url,"contentType":mime,"streamType":"BUFFERED","metadata":metadata});
        if let Some(duration) = media.duration {
            item["duration"] = json!(duration.as_secs_f64());
        }
        self.queue_id = Some(media.queue_id.clone());
        let payload = json!({"type":"LOAD","sessionId":self.session,"media":item,"autoplay":autoplay,"currentTime":position.as_secs_f64()});
        self.fallback_load = media
            .mp3_url
            .as_ref()
            .filter(|_| !matches!(mime, "audio/mpeg" | "audio/mp3"))
            .map(|fallback| {
                let mut payload = payload.clone();
                payload["media"]["contentId"] = json!(fallback);
                payload["media"]["contentType"] = json!("audio/mpeg");
                payload
            });
        if !self.load_item(payload)? {
            self.load_mp3()?;
        }
        Ok(())
    }
    fn play(&mut self) -> Result<()> {
        self.media_command("PLAY", json!({}))
    }
    fn pause(&mut self) -> Result<()> {
        self.media_command("PAUSE", json!({}))
    }
    fn seek(&mut self, position: Duration) -> Result<()> {
        self.media_command("SEEK", json!({"currentTime":position.as_secs_f64()}))
    }
    fn stop(&mut self) -> Result<()> {
        if self.media_session.is_none() {
            return Ok(());
        }
        self.media_command("STOP", json!({}))?;
        self.media_session = None;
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
        self.command("receiver-0", RECEIVER, json!({"type":"GET_STATUS"}))?;
        let reply = self.wait_for(self.request)?;
        if !reply["status"]["applications"]
            .as_array()
            .is_some_and(|apps| {
                apps.iter().any(|app| {
                    app["appId"] == "CC1AD845"
                        && app["sessionId"] == self.session
                        && app["transportId"] == self.transport
                })
            })
        {
            return Err(err("Default Media Receiver session ended"));
        }
        if self.media_session.is_some() {
            self.command(&self.transport.clone(), MEDIA, json!({"type":"GET_STATUS"}))?;
            self.wait_for(self.request)?;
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
    fn disconnect(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let result = self.send(
            "receiver-0",
            RECEIVER,
            json!({"type":"STOP","sessionId":self.session}),
        );
        let _ = self.send(&self.transport.clone(), CONNECTION, json!({"type":"CLOSE"}));
        let _ = self.send("receiver-0", CONNECTION, json!({"type":"CLOSE"}));
        result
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
fn decode_frame(data: &[u8]) -> Result<(String, Vec<u8>)> {
    let mut p = 0;
    let mut namespace = None;
    let mut payload = None;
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
                if tag >> 3 == 4 {
                    namespace = Some(String::from_utf8(data[p..end].to_vec()).map_err(err)?);
                }
                if tag >> 3 == 6 {
                    payload = Some(data[p..end].to_vec());
                }
                p = end;
            }
            _ => return Err(err("Unsupported protobuf field")),
        }
    }
    Ok((
        namespace.ok_or_else(|| err("Missing namespace"))?,
        payload.ok_or_else(|| err("Missing JSON payload"))?,
    ))
}

#[derive(Default)]
struct Discovery {
    instances: HashMap<String, (String, u16, String, String)>,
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
                entry.0 = host;
                entry.1 = port;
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
                        entry.2 = v.into();
                    }
                    if let Some(v) = txt.strip_prefix("fn=") {
                        entry.3 = v.into();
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
                    for (instance, (host, _, _, _)) in &found.instances {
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
    for (instance, (host, port, id, name)) in found.instances {
        if let Some(ip) = found.addresses.get(&host)
            && port != 0
            && !id.is_empty()
        {
            devices.push(Device {
                id,
                name: if name.is_empty() { instance } else { name },
                protocol: Protocol::GoogleCast,
                address: SocketAddr::from((*ip, port)),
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
        let mut frame = Vec::new();
        field(&mut frame, 4, 2, namespace.as_bytes());
        field(&mut frame, 6, 2, value.to_string().as_bytes());
        wire.write_all(&(frame.len() as u32).to_be_bytes()).unwrap();
        wire.write_all(&frame).unwrap();
        wire.flush().unwrap();
    }
    #[test]
    fn mock_tls_receiver_commands_and_end() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mock = thread::spawn(move || {
            let cert = CertificateDer::from(
                include_bytes!("../tests/fixtures/google-mock-cert.der").to_vec(),
            );
            let key = PrivateKeyDer::try_from(
                include_bytes!("../tests/fixtures/google-mock-key.der").to_vec(),
            )
            .unwrap();
            let config = rustls::ServerConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .unwrap();
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
            let mut wire = rustls::StreamOwned::new(
                rustls::ServerConnection::new(Arc::new(config)).unwrap(),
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
                let (ns, payload) = decode_frame(&bytes).unwrap();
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
                if kind == "LOAD" && v["media"]["contentType"] == "audio/flac" {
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
            address,
        };
        let mut cast = GoogleCast::connect(&device).unwrap();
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
        };
        let mut missing_fallback = media.clone();
        missing_fallback.mime_type = "audio/unsupported".into();
        missing_fallback.mp3_url = None;
        assert!(cast.load(&missing_fallback, Duration::ZERO, false).is_err());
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
        assert!(cast.poll().is_err()); // Receiver app vanished while TLS remains open.
        cast.stop().unwrap();
        cast.disconnect().unwrap();
        drop(cast);
        let commands = mock.join().unwrap();
        let loads: Vec<_> = commands
            .iter()
            .filter(|(_, v)| v["type"] == "LOAD")
            .collect();
        assert_eq!(loads.len(), 2);
        assert_eq!(loads[0].1["media"]["contentType"], "audio/flac");
        let load = &loads[1].1;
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
    fn transport_loss_is_reported() {
        let mut cast = GoogleCast {
            wire: Box::new(std::io::Cursor::new(Vec::<u8>::new())),
            transport: String::new(),
            session: String::new(),
            media_session: None,
            request: 0,
            queue_id: None,
            status: None,
            fallback_load: None,
            media_failed: false,
            volume: None,
            muted: None,
            closed: true,
        };
        assert!(cast.receive().is_err());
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
        record(&mut bytes, instance, 16, b"\x07id=1234\x07fn=Test");
        record(&mut bytes, "mock.local", 1, &[127, 0, 0, 1]);
        let mut found = Discovery::default();
        parse_dns(&bytes, &mut found).unwrap();
        assert_eq!(
            found.instances[instance],
            ("mock.local".into(), 8009, "1234".into(), "Test".into())
        );
        assert_eq!(found.addresses["mock.local"], Ipv4Addr::LOCALHOST);
    }
}
