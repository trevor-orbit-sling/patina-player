//! Snapcast TCP source and JSON-RPC control. Patina remains the transport clock.
//!
//! The server must have a TCP source configured for 48000:16:2. `Device.address`
//! is the JSON-RPC address, not the audio source address. Explicit configuration:
//! `PATINA_SNAPCAST_SERVER` (RPC socket), `PATINA_SNAPCAST_STREAM` (source ID),
//! and `PATINA_SNAPCAST_SOURCE` (TCP source socket). The source defaults to the
//! server host on port 4953, and the stream ID defaults to `Patina`.
//! `PATINA_SNAPCAST_BUFFER_MS` can supply a custom global server buffer when
//! the selected stream's URI does not publish it.
use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, SocketAddrV6, TcpStream},
    time::{Duration, Instant},
};

use mdns_sd::{ScopedIp, ServiceDaemon, ServiceEvent};
use serde_json::{Value, json};

use crate::{
    Device, DeviceKind, Error, Input, Media, PCM_CHANNELS, PCM_RATE, Playback, Protocol, Renderer,
    Result, Status,
};

const IO_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_BUFFER_MS: u64 = 1_000;
const MAX_RPC_LINE: u64 = 1024 * 1024;

pub struct Snapcast {
    device: Device,
    source: SocketAddr,
    stream_id: String,
    rate: u32,
    channels: usize,
    audio: Option<TcpStream>,
    playout_delay: Duration,
    audible_until: Option<Instant>,
    queue_id: Option<String>,
    position: Duration,
    playing: bool,
    volume: f32,
    muted: bool,
}

fn failure(context: &str, error: impl std::fmt::Display) -> Error {
    Error(format!("Snapcast {context}: {error}"))
}

fn rpc(address: SocketAddr, method: &str, params: Value) -> Result<Value> {
    let mut socket = TcpStream::connect_timeout(&address, IO_TIMEOUT)
        .map_err(|e| failure("control connection", e))?;
    socket
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|e| failure("control timeout", e))?;
    socket
        .set_write_timeout(Some(IO_TIMEOUT))
        .map_err(|e| failure("control timeout", e))?;
    writeln!(
        socket,
        "{}",
        json!({"id": 1, "jsonrpc": "2.0", "method": method, "params": params})
    )
    .map_err(|e| failure("control write", e))?;
    let mut reader = BufReader::new(socket);
    let deadline = Instant::now() + IO_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Error("Snapcast control response timed out".into()));
        }
        reader
            .get_ref()
            .set_read_timeout(Some(remaining))
            .map_err(|e| failure("control timeout", e))?;
        let mut line = String::new();
        let count = (&mut reader)
            .take(MAX_RPC_LINE)
            .read_line(&mut line)
            .map_err(|e| failure("control read", e))?;
        if count == 0 || !line.ends_with('\n') {
            return Err(Error(
                "Snapcast control response missing or too large".into(),
            ));
        }
        let response: Value =
            serde_json::from_str(&line).map_err(|e| failure("control response", e))?;
        if response.get("id") != Some(&json!(1)) {
            continue;
        }
        if let Some(error) = response.get("error") {
            return Err(failure("control error", error));
        }
        return response
            .get("result")
            .cloned()
            .ok_or_else(|| Error("Snapcast control response has no result".into()));
    }
}
use std::io::Read;

fn configured_socket(name: &str) -> Result<Option<SocketAddr>> {
    match std::env::var(name) {
        Ok(value) => value.parse().map(Some).map_err(|e| failure(name, e)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(e) => Err(failure(name, e)),
    }
}

fn browse(timeout: Duration) -> Result<Vec<Device>> {
    const SERVICE: &str = "_snapcast._tcp.local.";
    let daemon = ServiceDaemon::new().map_err(|e| failure("discovery", e))?;
    let receiver = daemon
        .browse(SERVICE)
        .map_err(|e| failure("discovery", e))?;
    let deadline = Instant::now() + timeout;
    let mut devices = Vec::new();
    while Instant::now() < deadline {
        match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let address = info
                    .get_addresses()
                    .iter()
                    .filter(|ip| !ip.to_ip_addr().is_unspecified())
                    .map(|ip| match ip {
                        ScopedIp::V6(v6) => SocketAddr::V6(SocketAddrV6::new(
                            *v6.addr(),
                            1705,
                            0,
                            v6.scope_id().index,
                        )),
                        _ => SocketAddr::new(ip.to_ip_addr(), 1705),
                    })
                    .min_by_key(|address| (address.is_ipv6(), *address));
                if let Some(address) = address {
                    let instance = info.get_fullname();
                    let id = format!("snapcast:{instance}");
                    devices.retain(|device: &Device| device.id != id && device.address != address);
                    devices.push(Device {
                        id,
                        name: crate::friendly_name(
                            instance.trim_end_matches("._snapcast._tcp.local."),
                            "Snapcast server",
                        ),
                        protocol: Protocol::Snapcast,
                        kind: DeviceKind::Multiroom,
                        address,
                    });
                }
            }
            Ok(ServiceEvent::SearchStopped(_)) => break,
            Ok(_) => {}
            Err(error) => {
                if !receiver.is_disconnected() {
                    break;
                }
                let _ = daemon.stop_browse(SERVICE);
                let _ = daemon.shutdown();
                return Err(failure("discovery", error));
            }
        }
    }
    let _ = daemon.stop_browse(SERVICE);
    let _ = daemon.shutdown();
    Ok(devices)
}

impl Snapcast {
    pub fn connect_configured(
        device: &Device,
        source: Option<SocketAddr>,
        stream_id: &str,
        rate: u32,
        channels: usize,
    ) -> Result<Self> {
        if device.protocol != Protocol::Snapcast {
            return Err(Error("Not a Snapcast device".into()));
        }
        let mut default_source = device.address;
        default_source.set_port(4953);
        let source = configured_socket("PATINA_SNAPCAST_SOURCE")?
            .or(source)
            .unwrap_or(default_source);
        let stream_id =
            std::env::var("PATINA_SNAPCAST_STREAM").unwrap_or_else(|_| stream_id.into());
        if !matches!(rate, 44_100 | 48_000 | 96_000) || !matches!(channels, 1 | 2) {
            return Err(Error(
                "Snapcast supports 44.1, 48 or 96 kHz with mono or stereo signed 16-bit PCM".into(),
            ));
        }
        let mut result = Self {
            device: device.clone(),
            source,
            stream_id,
            rate,
            channels,
            audio: None,
            playout_delay: Duration::from_millis(DEFAULT_BUFFER_MS),
            audible_until: None,
            queue_id: None,
            position: Duration::ZERO,
            playing: false,
            volume: 1.0,
            muted: false,
        };
        let status = result.status()?;
        let streams = status
            .pointer("/server/streams")
            .and_then(Value::as_array)
            .ok_or_else(|| Error("Snapcast status has no streams".into()))?;
        let stream = streams
            .iter()
            .find(|stream| stream["id"].as_str() == Some(&result.stream_id))
            .ok_or_else(|| Error(format!("Snapcast stream '{}' not found", result.stream_id)))?;
        let buffer_ms = stream
            .pointer("/uri/query/buffer")
            .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()))
            .or_else(|| {
                std::env::var("PATINA_SNAPCAST_BUFFER_MS")
                    .ok()?
                    .parse()
                    .ok()
            })
            .unwrap_or(DEFAULT_BUFFER_MS);
        let client_latency_ms = result
            .clients(&status)?
            .iter()
            .filter_map(|client| client.pointer("/config/latency")?.as_i64())
            .filter_map(|latency| u64::try_from(latency).ok())
            .max()
            .unwrap_or_default();
        result.playout_delay = Duration::from_millis(buffer_ms.saturating_add(client_latency_ms));

        result.open_audio()?;
        Ok(result)
    }
    fn open_audio(&mut self) -> Result<()> {
        let stream = TcpStream::connect_timeout(&self.source, IO_TIMEOUT)
            .map_err(|e| failure("source connection", e))?;
        stream
            .set_write_timeout(Some(IO_TIMEOUT))
            .map_err(|e| failure("source timeout", e))?;
        self.audio = Some(stream);
        Ok(())
    }

    fn status(&self) -> Result<Value> {
        rpc(self.device.address, "Server.GetStatus", json!({}))
    }

    fn clients<'a>(&self, status: &'a Value) -> Result<Vec<&'a Value>> {
        let groups = status
            .pointer("/server/groups")
            .and_then(Value::as_array)
            .ok_or_else(|| Error("Snapcast status has no groups".into()))?;
        Ok(groups
            .iter()
            .filter(|g| g.get("stream_id").and_then(Value::as_str) == Some(&self.stream_id))
            .flat_map(|g| {
                g.get("clients")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
            })
            .filter(|c| c.get("connected").and_then(Value::as_bool) == Some(true))
            .collect())
    }

    fn update_volume(&self, volume: Option<f32>, muted: Option<bool>) -> Result<()> {
        let status = self.status()?;
        for client in self.clients(&status)? {
            let id = client
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| Error("Snapcast client has no id".into()))?;
            let current = client
                .pointer("/config/volume")
                .ok_or_else(|| Error("Snapcast client has no volume".into()))?;
            let percent = match volume {
                Some(value) => (value * 100.0).round() as u64,
                None => current
                    .get("percent")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Error("Snapcast client has no volume percent".into()))?,
            };
            let mute = match muted {
                Some(value) => value,
                None => current
                    .get("muted")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| Error("Snapcast client has no mute state".into()))?,
            };
            rpc(
                self.device.address,
                "Client.SetVolume",
                json!({"id": id, "volume": {"percent": percent, "muted": mute}}),
            )?;
        }
        Ok(())
    }
}

impl Renderer for Snapcast {
    fn discover(timeout: Duration) -> Result<Vec<Device>> {
        let configured = configured_socket("PATINA_SNAPCAST_SERVER")?;
        let mut devices = match browse(timeout) {
            Ok(devices) => devices,
            Err(_) if configured.is_some() => Vec::new(),
            Err(error) => return Err(error),
        };
        if let Some(address) = configured
            && !devices.iter().any(|device| device.address == address)
        {
            devices.push(Device {
                id: format!("snapcast:{address}"),
                name: "Snapcast server".into(),
                protocol: Protocol::Snapcast,
                kind: DeviceKind::Multiroom,
                address,
            });
        }
        Ok(devices)
    }

    fn connect(device: &Device) -> Result<Self> {
        Self::connect_configured(device, None, "Patina", PCM_RATE, PCM_CHANNELS)
    }

    fn pcm_format(&self) -> (u32, usize) {
        (self.rate, self.channels)
    }
    fn input(&self) -> Input {
        Input::Pcm
    }
    fn load(&mut self, media: &Media, position: Duration, autoplay: bool) -> Result<()> {
        self.queue_id = Some(media.queue_id.clone());
        self.position = position;
        self.playing = autoplay;
        if autoplay && self.audio.is_none() {
            self.open_audio()?;
        }
        Ok(())
    }
    fn play(&mut self) -> Result<()> {
        if self.audio.is_none() {
            self.open_audio()?;
        }
        self.playing = true;
        Ok(())
    }
    fn pause(&mut self) -> Result<()> {
        self.playing = false;
        self.audio = None;
        Ok(())
    }
    fn seek(&mut self, position: Duration) -> Result<()> {
        self.position = position;
        self.audio = None;
        if self.playing {
            self.open_audio()?;
        }
        Ok(())
    }
    fn stop(&mut self) -> Result<()> {
        self.playing = false;
        self.queue_id = None;
        self.position = Duration::ZERO;
        self.audio = None;
        Ok(())
    }
    fn set_volume(&mut self, volume: f32) -> Result<()> {
        if !volume.is_finite() {
            return Err(Error("Snapcast volume must be finite".into()));
        }
        let volume = volume.clamp(0.0, 1.0);
        self.update_volume(Some(volume), None)?;
        self.volume = volume;
        Ok(())
    }
    fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.update_volume(None, Some(muted))?;
        self.muted = muted;
        Ok(())
    }
    fn poll(&mut self) -> Result<Option<Status>> {
        let status = self.status()?;
        let streams = status
            .pointer("/server/streams")
            .and_then(Value::as_array)
            .ok_or_else(|| Error("Snapcast status has no streams".into()))?;
        if !streams
            .iter()
            .any(|s| s.get("id").and_then(Value::as_str) == Some(&self.stream_id))
        {
            return Err(Error("Snapcast stream disappeared".into()));
        }
        let clients = self.clients(&status)?;
        let remote_volume = clients.first().and_then(|c| c.pointer("/config/volume"));
        let volume = remote_volume
            .and_then(|v| v.get("percent"))
            .and_then(Value::as_u64)
            .map(|v| v as f32 / 100.0);
        let muted = remote_volume
            .and_then(|v| v.get("muted"))
            .and_then(Value::as_bool);
        if let Some(value) = volume {
            self.volume = value;
        }
        if let Some(value) = muted {
            self.muted = value;
        }
        Ok(Some(Status {
            queue_id: self.queue_id.clone(),
            playback: if self.playing {
                Playback::Playing
            } else {
                Playback::Paused
            },
            position: self.position,
            volume,
            muted,
        }))
    }
    fn push_pcm(&mut self, samples: &[i16]) -> Result<()> {
        if samples.len() > self.rate as usize * self.channels {
            return Err(Error("Snapcast PCM block exceeds one second".into()));
        }
        if !samples.len().is_multiple_of(self.channels) {
            return Err(Error("Snapcast PCM must contain complete frames".into()));
        }
        if !self.playing {
            return Ok(());
        }
        let audio = self
            .audio
            .as_mut()
            .ok_or_else(|| Error("Snapcast source is disconnected".into()))?;
        // Chunk conversion bounds allocation independently of caller buffer size.
        for chunk in samples.chunks(4096) {
            let bytes: Vec<u8> = chunk
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            let duration = Duration::from_secs_f64(
                (chunk.len() / self.channels) as f64 / f64::from(self.rate),
            );
            // A partial TCP write can still reach the client. Account for that tail as well.
            if let Some(deadline) = (Instant::now() + duration).checked_add(self.playout_delay) {
                self.audible_until = self.audible_until.max(Some(deadline));
            }
            audio
                .write_all(&bytes)
                .map_err(|e| failure("source write", e))?;
            self.position += duration;
        }
        Ok(())
    }
    fn disconnect(&mut self) -> Result<()> {
        self.stop()?;
        if let Some(deadline) = self.audible_until.take() {
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, net::TcpListener, thread};

    fn media(id: &str) -> Media {
        Media {
            queue_id: id.into(),
            url: String::new(),
            mime_type: String::new(),
            mp3_url: None,
            cover_url: None,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration: None,
            tv: Default::default(),
        }
    }

    #[test]
    fn pcm_stays_connected_across_track_metadata_and_is_little_endian() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let capture = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = [0; 8];
            stream.read_exact(&mut bytes).unwrap();
            bytes
        });
        let device = Device {
            id: "test".into(),
            name: "test".into(),
            protocol: Protocol::Snapcast,
            kind: DeviceKind::Multiroom,
            address,
        };
        let mut renderer = Snapcast {
            device,
            source: address,
            stream_id: "Patina".into(),
            rate: PCM_RATE,
            channels: PCM_CHANNELS,
            audio: None,
            playout_delay: Duration::from_millis(DEFAULT_BUFFER_MS),
            audible_until: None,
            queue_id: None,
            position: Duration::ZERO,
            playing: false,
            volume: 1.0,
            muted: false,
        };
        renderer.open_audio().unwrap();
        renderer.load(&media("one"), Duration::ZERO, true).unwrap();
        renderer.push_pcm(&[1, -2]).unwrap();
        renderer.load(&media("two"), Duration::ZERO, true).unwrap();
        renderer.push_pcm(&[0x1234, -32768]).unwrap();
        assert_eq!(
            capture.join().unwrap(),
            [1, 0, 254, 255, 0x34, 0x12, 0, 128]
        );
        assert_eq!(renderer.queue_id.as_deref(), Some("two"));
        assert!(renderer.push_pcm(&[1]).is_err());
        renderer.pause().unwrap();
        renderer.seek(Duration::from_secs(3)).unwrap();
        renderer.push_pcm(&[9, 9]).unwrap();
        assert_eq!(renderer.position, Duration::from_secs(3));
        let deadline = Instant::now() + Duration::from_millis(20);
        renderer.audible_until = Some(deadline);
        renderer.disconnect().unwrap();
        assert!(renderer.audio.is_none());
        assert!(Instant::now() >= deadline);
    }

    #[test]
    fn pause_and_seek_replace_the_source_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            for expected in [1u8, 2, 3] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = Vec::new();
                stream.read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes, [expected, 0, expected, 0]);
            }
        });
        let device = Device {
            id: "test".into(),
            name: "test".into(),
            protocol: Protocol::Snapcast,
            kind: DeviceKind::Multiroom,
            address,
        };
        let mut renderer = Snapcast {
            device,
            source: address,
            stream_id: "Patina".into(),
            rate: PCM_RATE,
            channels: PCM_CHANNELS,
            audio: None,
            playout_delay: Duration::from_millis(DEFAULT_BUFFER_MS),
            audible_until: None,
            queue_id: None,
            position: Duration::ZERO,
            playing: false,
            volume: 1.0,
            muted: false,
        };
        renderer.load(&media("one"), Duration::ZERO, true).unwrap();
        renderer.push_pcm(&[1, 1]).unwrap();
        renderer.pause().unwrap();
        renderer.play().unwrap();
        renderer.push_pcm(&[2, 2]).unwrap();
        renderer.seek(Duration::from_secs(5)).unwrap();
        renderer.push_pcm(&[3, 3]).unwrap();
        renderer.stop().unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn rpc_ignores_notifications_and_reports_server_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut request)
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&request).unwrap()["method"],
                "Server.GetStatus"
            );
            stream
                .write_all(b"{\"method\":\"notification\"}\n{\"id\":1,\"error\":{\"code\":-1}}\n")
                .unwrap();
        });
        assert!(
            rpc(address, "Server.GetStatus", json!({}))
                .unwrap_err()
                .to_string()
                .contains("control error")
        );
        server.join().unwrap();
    }
}
