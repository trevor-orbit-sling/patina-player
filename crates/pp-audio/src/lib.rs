//! Streaming decode, gapless queueing, and audio output.
//!
//! Call [Player::pump] on a worker while [Output::render] runs on the device
//! thread, or use [DeviceOutput::pump] for cpal playback and device recovery.
//! Subscribe with [Player::events] before playback. Position and scrobble
//! events follow rendered PCM, including when several tracks share a callback.
//! [StreamCache] opens, reads and prefetches HTTP sources on background
//! decoder workers during playback and seeking. A seek may fade out before replacing
//! buffered audio. A device buffer already submitted to cpal can still play out.
//!
//! Use [Player::set_device_profile] with [OutputDevice::id] (or
//! [DeviceOutput::active_device] for the resolved system default). Profiles are
//! serializable. A default [DeviceProfile] keeps the original gapless path and
//! applies no DSP. Set [QueueItem::track_number] and [QueueItem::album] for smart
//! crossfade. DSP is applied to rendered PCM, including frames already queued.
//!
//! [Player::waveform] fetches analyzed peak/RMS for a queue item. [StreamCache]
//! schedules analysis of complete cached media, including when playback first
//! reaches the end of a download. For local files, set [Player::set_waveform_cache]
//! and give the item a stable [QueueItem::waveform_key].
//!
//! The playback tests generate fixtures with FFmpeg (including libmp3lame,
//! libvorbis and libopus). Output goes through PipeWire (or ALSA) on Linux, WASAPI
//! on Windows and CoreAudio on macOS. Linux builds need the ALSA and PipeWire
//! headers and libclang for the PipeWire bindings. HTTPS uses rustls with the
//! system trust store.
#![forbid(unsafe_code)]

mod cache;
mod decoder;
mod dsp;
mod events;
mod files;
mod gain;
mod lyrics;
mod output;
mod player;
mod profile;
mod queue;
mod resample;
mod route;
mod source;
mod spectrum;
mod stream_info;
mod track;
mod transition;
mod waveform;

pub use cache::{StreamCache, StreamRequest, StreamSource, Url, header};
pub use decoder::{Decoder, SymphoniaDecoder, embedded_lyrics};
pub use dsp::{DspError, DspSettings, EqBand, FilterKind, MAX_EQ_BANDS};
pub use events::{PlayerEvent, PlayerState, ScrobbleSettings};
pub use gain::{ReplayGain, ReplayGainMode, ReplayGainSettings};
pub use lyrics::EmbeddedLyrics;
pub use output::{DeviceId, DeviceOutput, DeviceSelection, OutputDevice, StreamOutput};
pub use player::{Output, Player, Position};
pub use profile::DeviceProfile;
pub use queue::{QueueItem, QueueSnapshot, Repeat, Shuffle, TrackId};
pub use source::{Download, LocalFile, Source, SourceReader};
pub use spectrum::{SPECTRUM_BANDS, Spectrum, SpectrumFrame};
pub use stream_info::StreamInfo;
pub use transition::{CrossfadeCurve, CrossfadeSettings, TransportFades};
pub use waveform::{Waveform, WaveformBucket, WaveformCache};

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
    Dsp(#[from] DspError),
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
