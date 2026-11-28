//! Network playback endpoints. The application owns the queue and playback policy.
#![forbid(unsafe_code)]

mod snapcast;
pub use snapcast::Snapcast;

use std::{net::SocketAddr, time::Duration};

pub const PCM_RATE: u32 = 48_000;
pub const PCM_CHANNELS: usize = 2;

mod sendspin;
pub use sendspin::Sendspin;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Protocol {
    GoogleCast,
    Sendspin,
    Snapcast,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DeviceKind {
    Tv,
    Speaker,
    SpeakerGroup,
    MusicAssistant,
    SendspinServer,
    Multiroom,
}

/// Strip discovery identifiers while keeping user-supplied names and models readable.
pub fn friendly_name(name: &str, fallback: &str) -> String {
    fn has_identifier(value: &str) -> bool {
        let value = value.strip_suffix(')').unwrap_or(value);
        let first = value.split('-').next().unwrap_or_default();
        matches!(first.len(), 8 | 32 | 64) && first.bytes().all(|byte| byte.is_ascii_hexdigit())
    }
    let name = name.trim();
    let name = match name.rsplit_once(" (") {
        Some((label, suffix)) if has_identifier(suffix) => label.trim(),
        _ => name,
    };
    if name.is_empty() || has_identifier(name) {
        fallback.to_owned()
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
#[test]
fn receiver_names_keep_friendly_text_and_fall_back_for_raw_identifiers() {
    assert_eq!(
        friendly_name(
            "Music Assistant (d5369777-music-assistant)",
            "Sendspin server"
        ),
        "Music Assistant"
    );
    assert_eq!(
        friendly_name("d5369777-a501-448d-815c-b5aeabc73c32", "Chromecast"),
        "Chromecast"
    );
    assert_eq!(
        friendly_name("TV (Living Room)", "Chromecast"),
        "TV (Living Room)"
    );
    assert_eq!(friendly_name("  ", "Google Nest Mini"), "Google Nest Mini");
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub kind: DeviceKind,
    pub address: SocketAddr,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    /// The receiver fetches the media URL and reports the playback clock.
    MediaUrl,
    /// Patina drives the queue and clock and feeds the renderer signed stereo PCM at 48 kHz.
    Pcm,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TvScreen {
    #[default]
    Patina,
    Lyrics,
    Google,
}

#[derive(Clone, Default)]
pub struct TvMetadata {
    pub accent: Option<String>,
    pub quality: Option<String>,
    pub fallback_quality: Option<String>,
    pub waveform: Vec<f32>,
    pub font: Option<String>,
    pub radius: Option<f32>,
    pub theme: Option<TvTheme>,
    pub lyrics: Vec<TimedLine>,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TvTheme {
    pub surface: String,
    pub on_surface: String,
    pub on_surface_variant: String,
    pub primary: String,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Pairing {
    Code(String),
    Paired,
    Connected,
}

#[derive(Clone)]
pub struct TimedLine {
    pub t_ms: i64,
    pub line: String,
}

#[derive(Clone)]
pub struct Media {
    pub queue_id: String,
    pub url: String,
    pub mime_type: String,
    /// A compatible MP3 alternative, when the source is in another format.
    pub mp3_url: Option<String>,
    pub cover_url: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<Duration>,
    pub tv: TvMetadata,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Playback {
    Buffering,
    NeedsReload,
    Playing,
    Paused,
    Ended,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub queue_id: Option<String>,
    pub playback: Playback,
    pub position: Duration,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct Error(pub String);

pub type Result<T> = std::result::Result<T, Error>;

pub trait Renderer: Send {
    fn discover(timeout: Duration) -> Result<Vec<Device>>
    where
        Self: Sized;

    /// Open and validate a bounded session with one discovered device.
    fn connect(device: &Device) -> Result<Self>
    where
        Self: Sized;

    fn input(&self) -> Input;

    fn pcm_format(&self) -> (u32, usize) {
        (PCM_RATE, PCM_CHANNELS)
    }

    /// Replace the current item. The application advances its queue on an Ended status.
    /// PCM renderers may report metadata here while Patina continues to own the audio clock.
    fn load(&mut self, media: &Media, position: Duration, autoplay: bool) -> Result<()>;

    /// URL renderers can advertise the upcoming item alongside the current LOAD.
    fn load_with_next(
        &mut self,
        media: &Media,
        _next: Option<&Media>,
        position: Duration,
        autoplay: bool,
    ) -> Result<()> {
        self.load(media, position, autoplay)
    }
    fn play(&mut self) -> Result<()>;
    fn pause(&mut self) -> Result<()>;
    fn seek(&mut self, position: Duration) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
    fn set_volume(&mut self, volume: f32) -> Result<()>;
    fn set_muted(&mut self, muted: bool) -> Result<()>;

    /// Called regularly. Report transport loss and receiver errors with Err.
    fn poll(&mut self) -> Result<Option<Status>>;

    /// Accept interleaved stereo PCM in order. Queueing and network I/O must be bounded.
    fn push_pcm(&mut self, _samples: &[i16]) -> Result<()> {
        Ok(())
    }

    /// A URL receiver may continue playing even when its control socket is unavailable.
    fn may_play_independently(&self) -> bool {
        false
    }

    fn waiting_for_approval(&self) -> bool {
        false
    }

    fn pairing(&self) -> Option<Pairing> {
        None
    }

    /// Stop the current output before returning success, including any known playout tail.
    fn disconnect(&mut self) -> Result<()>;
    /// Return the final receiver position when it was available before stopping.
    fn disconnect_with_position(&mut self) -> Result<Option<Duration>> {
        self.disconnect().map(|()| None)
    }
}

mod google;
pub use google::GoogleCast;
