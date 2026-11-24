use std::sync::{
    Arc,
    mpsc::{self, Receiver, TryRecvError},
};
use std::thread;
use std::time::Duration;

use crate::resample::scale_frames;
use crate::stream_info::StreamMeasurement;
use crate::{AudioSpec, Decoder, Error, ReplayGain, Result, Source, SymphoniaDecoder};

enum Decode {
    Local(Box<SymphoniaDecoder>),
    Stream(Receiver<Result<Option<Vec<f32>>>>),
}

pub(crate) struct OpenTrack {
    decode: Decode,
    first_block: Option<Vec<f32>>,
    pub(crate) spec: AudioSpec,
    pub(crate) source: Arc<dyn Source>,
    pub(crate) stream: StreamMeasurement,
    pub(crate) duration: Option<Duration>,
    pub(crate) replay_gain: ReplayGain,
    pub(crate) next_frame: u64,
    pub(crate) playback: u64,
    pub(crate) gain: f32,
    pub(crate) eof: bool,
}

impl OpenTrack {
    pub(crate) fn open(source: Arc<dyn Source>, device: AudioSpec, seek: Duration) -> Result<Self> {
        let mut decoder = SymphoniaDecoder::open(&*source)?;
        let spec = decoder.spec();
        if spec.channels != device.channels
            && !matches!((spec.channels, device.channels), (1, 2) | (2, 1))
        {
            return Err(Error::ChannelConversion {
                source_channels: spec.channels,
                device_channels: device.channels,
            });
        }
        let frame = seek.as_nanos() * u128::from(spec.rate) / 1_000_000_000;
        let frame = u64::try_from(frame).map_err(|_| Error::Seek)?;
        if frame != 0 {
            decoder.seek_from_start(frame)?;
        }
        let mut block = Vec::new();
        if !decoder.decode(&mut block)? {
            return Err(Error::NoTrack);
        }

        let duration = decoder.duration();
        let replay_gain = decoder.replay_gain();
        let stream = decoder.stream_measurement();
        let decode = if source.background_io() {
            let (sender, receiver) = mpsc::sync_channel(4);
            thread::Builder::new()
                .name("pp-audio-decode".into())
                .spawn(move || {
                    loop {
                        let mut pcm = Vec::new();
                        let block = decoder.decode(&mut pcm).map(|audio| audio.then_some(pcm));
                        let more = matches!(&block, Ok(Some(_)));
                        if sender.send(block).is_err() || !more {
                            break;
                        }
                    }
                })?;
            Decode::Stream(receiver)
        } else {
            Decode::Local(Box::new(decoder))
        };
        Ok(Self {
            decode,
            first_block: Some(block),
            spec,
            source,
            stream,
            duration,
            replay_gain,
            next_frame: scale_frames(frame, spec.rate, device.rate),
            playback: 0,
            gain: 1.0,
            eof: false,
        })
    }

    /// None means the network worker has not produced the next block yet.
    pub(crate) fn decode(&mut self, output: &mut Vec<f32>) -> Result<Option<bool>> {
        if let Some(block) = self.first_block.take() {
            *output = block;
            return Ok(Some(true));
        }
        match &mut self.decode {
            Decode::Local(decoder) => decoder.decode(output).map(Some),
            Decode::Stream(receiver) => match receiver.try_recv() {
                Ok(Ok(Some(block))) => {
                    *output = block;
                    Ok(Some(true))
                }
                Ok(Ok(None)) => Ok(Some(false)),
                Ok(Err(error)) => Err(error),
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => Err(Error::DecodeWorker),
            },
        }
    }
}
