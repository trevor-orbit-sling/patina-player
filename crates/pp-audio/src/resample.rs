use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

use crate::{AudioSpec, Error, Result};

const CHUNK: usize = 1024;

pub(crate) struct Converter {
    pub source_rate: u32,
    device: AudioSpec,
    sinc: Option<Sinc>,
    input_frames: u64,
    emitted: u64,
}

struct Sinc {
    resampler: SincFixedIn<f32>,
    input: Vec<Vec<f32>>,
    output: Vec<Vec<f32>>,
    filled: usize,
    delay: usize,
}

impl Converter {
    pub fn new(source_rate: u32, device: AudioSpec) -> Result<Self> {
        let sinc = if source_rate == device.rate {
            None
        } else {
            let ratio = f64::from(device.rate) / f64::from(source_rate);
            // Bound the allocation implied by the output rate, including for invalid media headers.
            if !(1.0 / 64.0..=64.0).contains(&ratio) {
                return Err(Error::Resample(format!(
                    "unsupported rate conversion from {source_rate} to {} Hz",
                    device.rate
                )));
            }
            let resampler = SincFixedIn::new(
                ratio,
                1.0,
                SincInterpolationParameters {
                    sinc_len: 256,
                    f_cutoff: 0.95,
                    interpolation: SincInterpolationType::Linear,
                    oversampling_factor: 128,
                    window: WindowFunction::BlackmanHarris2,
                },
                CHUNK,
                device.channels,
            )
            .map_err(|err| Error::Resample(err.to_string()))?;
            Some(Sinc {
                filled: 0,
                delay: resampler.output_delay(),
                input: resampler.input_buffer_allocate(true),
                output: resampler.output_buffer_allocate(true),
                resampler,
            })
        };
        Ok(Self {
            source_rate,
            device,
            sinc,
            input_frames: 0,
            emitted: 0,
        })
    }

    /// Length of the entire run at this rate. Rounding the cumulative boundary
    /// keeps adjacent tracks from gaining or losing a sample at every join.
    pub fn output_frames(&self) -> u64 {
        scale_frames(self.input_frames, self.source_rate, self.device.rate)
    }

    pub fn push(&mut self, pcm: &[f32], channels: usize, ready: &mut Vec<f32>) -> Result<()> {
        self.input_frames += (pcm.len() / channels) as u64;
        let limit = self.output_frames();
        let to = self.device.channels;

        if let Some(sinc) = &mut self.sinc {
            for frame in pcm.chunks_exact(channels) {
                for (channel, plane) in sinc.input.iter_mut().enumerate() {
                    plane[sinc.filled] = mapped_sample(frame, to, channel);
                }
                sinc.filled += 1;
                if sinc.filled == CHUNK {
                    self.emitted += sinc.process(ready, limit - self.emitted)?;
                }
            }
        } else if channels == to {
            ready.extend_from_slice(pcm);
        } else {
            for frame in pcm.chunks_exact(channels) {
                ready.extend((0..to).map(|channel| mapped_sample(frame, to, channel)));
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, ready: &mut Vec<f32>) -> Result<()> {
        let limit = self.output_frames();
        if let Some(sinc) = &mut self.sinc {
            while self.emitted < limit {
                for plane in &mut sinc.input {
                    plane[sinc.filled..].fill(0.0);
                }
                self.emitted += sinc.process(ready, limit - self.emitted)?;
            }
        }
        Ok(())
    }
}

impl Sinc {
    fn process(&mut self, ready: &mut Vec<f32>, remaining: u64) -> Result<u64> {
        let (_, count) = self
            .resampler
            .process_into_buffer(&self.input, &mut self.output, None)
            .map_err(|err| Error::Resample(err.to_string()))?;
        self.filled = 0;
        let skip = self.delay.min(count);
        self.delay -= skip;
        let keep = (count - skip).min(usize::try_from(remaining).unwrap_or(usize::MAX));
        for frame in skip..skip + keep {
            ready.extend(self.output.iter().map(|plane| plane[frame]));
        }
        Ok(keep as u64)
    }
}

fn mapped_sample(frame: &[f32], channels: usize, channel: usize) -> f32 {
    match (frame, channels) {
        ([mono], 2) => *mono,
        ([left, right], 1) => (left + right) * 0.5,
        _ => frame[channel],
    }
}

pub(crate) fn scale_frames(frames: u64, from: u32, to: u32) -> u64 {
    let from = u128::from(from);
    let value = (u128::from(frames) * u128::from(to) + from / 2) / from;
    u64::try_from(value).unwrap_or(u64::MAX)
}
