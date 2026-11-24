//! Streaming decode, gapless queueing, and Linux audio output.
//!
//! Call [Player::pump] on a worker while [Output::render] runs on the device
//! thread, or use [DeviceOutput] to attach the queue to cpal. The player
//! prefetches the next source on a separate thread. Seek replaces buffered
//! audio in the ring, and a device buffer already submitted to cpal can
//! still play out.
//!
//! The playback tests generate fixtures with FFmpeg (including libmp3lame,
//! libvorbis and libopus). Device builds need the ALSA and PipeWire headers
//! and libclang for the PipeWire bindings.
#![forbid(unsafe_code)]

mod decoder;
mod output;
mod player;
mod resample;
mod source;

pub use decoder::{Decoder, SymphoniaDecoder};
pub use output::DeviceOutput;
pub use player::{Output, Player, Position};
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
    #[error("the next track's decoder thread panicked")]
    Prefetch,
    #[error("the audio output ring must hold at least one frame")]
    EmptyRing,
    #[error("resampling failed: {0}")]
    Resample(String),
}

pub type Result<T> = std::result::Result<T, Error>;
