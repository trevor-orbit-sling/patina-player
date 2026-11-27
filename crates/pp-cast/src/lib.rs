//! Network playback endpoints. The application owns the queue and playback policy.
#![forbid(unsafe_code)]

mod snapcast;
pub use snapcast::Snapcast;

use std::{net::SocketAddr, time::Duration};

pub const PCM_RATE: u32 = 48_000;
pub const PCM_CHANNELS: usize = 2;

mod sendspin;
pub use sendspin::Sendspin;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Protocol {
    GoogleCast,
    Sendspin,
    Snapcast,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub address: SocketAddr,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    /// The receiver fetches the media URL and reports the playback clock.
    MediaUrl,
    /// Patina drives the queue and clock and feeds the renderer signed stereo PCM at 48 kHz.
    Pcm,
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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Playback {
    Buffering,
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

    /// Replace the current item. The application advances its queue on an Ended status.
    /// PCM renderers may report metadata here while Patina continues to own the audio clock.
    fn load(&mut self, media: &Media, position: Duration, autoplay: bool) -> Result<()>;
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

    /// Stop the current output before returning success, including any known playout tail.
    fn disconnect(&mut self) -> Result<()>;
}

mod google;
pub use google::GoogleCast;
