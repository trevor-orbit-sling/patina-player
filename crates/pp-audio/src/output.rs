use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use crate::{AudioSpec, Error, Output, Player, Result};

/// Owns a cpal stream. The data callback only converts and consumes queued PCM.
pub struct DeviceOutput {
    stream: cpal::Stream,
    description: String,
    errors: Receiver<cpal::Error>,
    buffer_nanos: Arc<AtomicU64>,
}

impl DeviceOutput {
    /// Opens the default Linux output. cpal prefers PipeWire when available
    /// and provides ALSA on systems without it. Call play after prebuffering.
    pub fn open_default(buffer_frames: usize) -> Result<(Player, Self)> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(Error::NoDevice)?;
        let default = device.default_output_config()?;
        let spec = AudioSpec {
            rate: default.sample_rate(),
            channels: usize::from(default.channels()),
        };
        let (player, output) = Player::new(spec, buffer_frames)?;
        let description = format!(
            "{} / {} ({} Hz, {} channels, {})",
            host.id().name(),
            device.description()?.name(),
            spec.rate,
            spec.channels,
            default.sample_format(),
        );
        let (sender, errors) = mpsc::channel();
        let buffer_nanos = Arc::new(AtomicU64::new(0));
        let config = default.config();

        macro_rules! stream {
            ($sample:ty) => {
                build_stream::<$sample>(&device, config, output, sender, Arc::clone(&buffer_nanos))
            };
        }
        let stream = match default.sample_format() {
            SampleFormat::I8 => stream!(i8),
            SampleFormat::I16 => stream!(i16),
            SampleFormat::I24 => stream!(cpal::I24),
            SampleFormat::I32 => stream!(i32),
            SampleFormat::I64 => stream!(i64),
            SampleFormat::U8 => stream!(u8),
            SampleFormat::U16 => stream!(u16),
            SampleFormat::U24 => stream!(cpal::U24),
            SampleFormat::U32 => stream!(u32),
            SampleFormat::U64 => stream!(u64),
            SampleFormat::F32 => stream!(f32),
            SampleFormat::F64 => stream!(f64),
            format => return Err(Error::SampleFormat(format)),
        }?;
        Ok((
            player,
            Self {
                stream,
                description,
                errors,
                buffer_nanos,
            },
        ))
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn play(&self) -> Result<()> {
        self.stream.play()?;
        Ok(())
    }

    pub fn check_error(&self) -> Result<()> {
        if let Ok(error) = self.errors.try_recv() {
            return Err(error.into());
        }
        Ok(())
    }

    /// Estimated time for the most recent device buffer to finish playing.
    pub fn buffer_time(&self) -> Duration {
        Duration::from_nanos(self.buffer_nanos.load(Relaxed))
    }
}

fn build_stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut output: Output,
    errors: Sender<cpal::Error>,
    buffer_nanos: Arc<AtomicU64>,
) -> std::result::Result<cpal::Stream, cpal::Error> {
    let spec = output.spec();
    device.build_output_stream::<T, _, _>(
        config,
        move |pcm, info| {
            let timestamps = info.timestamp();
            let latency = timestamps
                .playback
                .saturating_duration_since(timestamps.callback);
            let frames = (pcm.len() / spec.channels) as u64;
            let period = Duration::from_nanos(frames * 1_000_000_000 / u64::from(spec.rate));
            let nanos =
                u64::try_from(latency.saturating_add(period).as_nanos()).unwrap_or(u64::MAX);
            buffer_nanos.store(nanos, Relaxed);
            // The integer FromSample implementations expect the range [-1, 1).
            const FULL_SCALE: f32 = 1.0 - f32::EPSILON / 2.0;
            output.render_as(pcm, |sample| T::from_sample(sample.clamp(-1.0, FULL_SCALE)));
        },
        move |error| {
            let _ = errors.send(error);
        },
        None,
    )
}
