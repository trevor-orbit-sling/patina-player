//! Streaming decode, gapless queueing, and Linux audio output.
//!
//! Call [Player::pump] on a worker while [Output::render] runs on the device
//! thread, or use [DeviceOutput::pump] for cpal playback and device recovery.
//! Subscribe with [Player::events] before playback. Position and scrobble
//! events follow rendered PCM, including when several tracks share a callback.
//! [StreamCache] opens, reads and prefetches HTTP sources on background
//! decoder workers during playback. [Player::seek] opens a replacement decoder
//! synchronously on the caller's worker. Seek replaces buffered
//! audio in the ring, and a device buffer already submitted to cpal can
//! still play out.
//!
//! The playback tests generate fixtures with FFmpeg (including libmp3lame,
//! libvorbis and libopus). Device builds need the ALSA and PipeWire headers
//! and libclang for the PipeWire bindings. HTTPS uses native TLS with the
//! system trust store on Linux.
#![forbid(unsafe_code)]

mod cache;
mod decoder;
mod events;
mod gain;
mod output;
mod player;
mod queue;
mod resample;
mod source;
mod track;

pub use cache::{StreamCache, StreamRequest, StreamSource, Url, header};
pub use decoder::{Decoder, SymphoniaDecoder};
pub use events::{PlayerEvent, PlayerState, ScrobbleSettings};
pub use gain::{ReplayGain, ReplayGainMode, ReplayGainSettings};
pub use output::{DeviceId, DeviceOutput, DeviceSelection, OutputDevice};
pub use player::{Output, Player, Position};
pub use queue::{QueueItem, QueueSnapshot, Repeat, Shuffle, TrackId};
pub use source::{LocalFile, Source, SourceReader};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AudioSpec {
    pub rate: u32,
    pub channels: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Decode(#[from] symphonia::core::errors::Error),
    #[error(transparent)]
    Device(#[from] cpal::Error),
    #[error("no default output device")]
    NoDevice,
    #[error("unsupported output sample format {0}")]
    SampleFormat(cpal::SampleFormat),
    #[error("unsupported audio layout: {0:?}")]
    Layout(AudioSpec),
    #[error("unsupported channel conversion from {source_channels} to {device_channels}")]
    ChannelConversion {
        source_channels: usize,
        device_channels: usize,
    },
    #[error("no playable audio track with a known sample rate and channel count")]
    NoTrack,
    #[error("audio parameters changed in the middle of a track")]
    FormatChanged,
    #[error("cannot seek to the requested frame")]
    Seek,
    #[error("the audio worker panicked while opening a track")]
    Prefetch,
    #[error("the audio decoder worker stopped unexpectedly")]
    DecodeWorker,
    #[error("the audio output ring must hold at least one frame")]
    EmptyRing,
    #[error("resampling failed: {0}")]
    Resample(String),
}

pub type Result<T> = std::result::Result<T, Error>;
