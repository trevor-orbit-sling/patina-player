use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::resample::{Converter, scale_frames};
use crate::{AudioSpec, Decoder, Error, Result, Source, SymphoniaDecoder};

const MAX_CHANNELS: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    /// Stable index returned by Player::enqueue.
    pub track: usize,
    /// Number of output frames consumed for this track, including the seek offset.
    pub frame: u64,
    pub rate: u32,
}

impl Position {
    pub fn time(&self) -> Duration {
        Duration::from_secs(self.frame / u64::from(self.rate))
            + Duration::from_nanos(
                self.frame % u64::from(self.rate) * 1_000_000_000 / u64::from(self.rate),
            )
    }
}

#[derive(Clone, Copy)]
struct Frame {
    pcm: [f32; MAX_CHANNELS],
    epoch: u64,
    track: usize,
    end_frame: u64,
}

#[derive(Default)]
struct Clock {
    epoch: AtomicU64,
    sequence: AtomicU64,
    rendered_epoch: AtomicU64,
    track: AtomicU64,
    frame: AtomicU64,
}

impl Clock {
    fn position(&self, rate: u32) -> Option<Position> {
        // A single callback writer publishes one snapshot per render. Only
        // the control thread retries when it races the writer.
        loop {
            let seq = self.sequence.load(SeqCst);
            let epoch = self.rendered_epoch.load(SeqCst);
            let track = self.track.load(SeqCst) as usize;
            let frame = self.frame.load(SeqCst);
            if seq & 1 == 0 && seq == self.sequence.load(SeqCst) {
                return (epoch != 0 && epoch == self.epoch.load(SeqCst)).then_some(Position {
                    track,
                    frame,
                    rate,
                });
            }
        }
    }

    fn publish(&self, frame: Frame) {
        self.sequence.fetch_add(1, SeqCst);
        self.track.store(frame.track as u64, SeqCst);
        self.frame.store(frame.end_frame, SeqCst);
        self.rendered_epoch.store(frame.epoch, SeqCst);
        self.sequence.fetch_add(1, SeqCst);
    }
}

/// The realtime end of the queue. Own it on one audio thread or use it as a capture sink.
pub struct Output {
    consumer: Consumer<Frame>,
    clock: Arc<Clock>,
    spec: AudioSpec,
}

impl Output {
    pub fn spec(&self) -> AudioSpec {
        self.spec
    }

    /// Fills a device buffer with interleaved frames and silence on underrun.
    /// Returns the number of PCM frames consumed. Never allocates, waits or locks.
    pub fn render(&mut self, output: &mut [f32]) -> usize {
        self.render_as(output, |sample| sample)
    }

    pub(crate) fn render_as<T: Copy>(
        &mut self,
        output: &mut [T],
        convert: impl Fn(f32) -> T,
    ) -> usize {
        // Observe the producer's tail before loading the epoch. Any new
        // epoch present in this snapshot was published before its first frame.
        let mut available = self.consumer.slots();
        let epoch = self.clock.epoch.load(SeqCst);
        let silence = convert(0.0);
        let channels = self.spec.channels;
        let mut chunks = output.chunks_exact_mut(channels);
        let mut written = 0;
        let mut last = None;

        // Bound discard work even when a producer is refilling after a seek.
        for dest in chunks.by_ref() {
            let frame = loop {
                if available == 0 {
                    break None;
                }
                available -= 1;
                let frame = self
                    .consumer
                    .pop()
                    .expect("snapshot counts readable frames");
                if frame.epoch == epoch {
                    break Some(frame);
                }
            };
            if let Some(frame) = frame {
                dest.iter_mut()
                    .zip(frame.pcm)
                    .for_each(|(sample, pcm)| *sample = convert(pcm));
                written += 1;
                last = Some(frame);
            } else {
                dest.fill(silence);
            }
        }
        chunks.into_remainder().fill(silence);
        if let Some(frame) = last {
            self.clock.publish(frame);
        }
        written
    }
}

struct OpenTrack {
    decoder: SymphoniaDecoder,
    first_block: Option<Vec<f32>>,
    next_frame: u64,
}

impl OpenTrack {
    fn open(source: &dyn Source, device: AudioSpec, seek: Duration) -> Result<Self> {
        let mut decoder = SymphoniaDecoder::open(source)?;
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
            decoder.seek(frame)?;
        }
        let mut block = Vec::new();
        let has_audio = decoder.decode(&mut block)?;
        Ok(Self {
            decoder,
            first_block: has_audio.then_some(block),
            next_frame: scale_frames(frame, spec.rate, device.rate),
        })
    }
}

struct Span {
    track: usize,
    next_frame: u64,
    remaining: u64,
}

/// Drives decoding and queueing on a control or worker thread.
/// Call pump regularly to keep the output fed. It may block on source I/O.
pub struct Player {
    spec: AudioSpec,
    producer: Producer<Frame>,
    clock: Arc<Clock>,
    epoch: u64,
    sources: Vec<Arc<dyn Source>>,
    next_index: usize,
    seek_track: usize,
    current: Option<OpenTrack>,
    prefetch: Option<(usize, JoinHandle<Result<OpenTrack>>)>,
    converter: Option<Converter>,
    spans: VecDeque<Span>,
    decoded: Vec<f32>,
    ready: Vec<f32>,
    ready_cursor: usize,
}

impl Player {
    pub fn new(spec: AudioSpec, buffer_frames: usize) -> Result<(Self, Output)> {
        if spec.rate == 0 || !(1..=MAX_CHANNELS).contains(&spec.channels) {
            return Err(Error::Layout(spec));
        }
        if buffer_frames == 0 {
            return Err(Error::EmptyRing);
        }
        let (producer, consumer) = RingBuffer::new(buffer_frames);
        let clock = Arc::new(Clock::default());
        let epoch = 1;
        clock.epoch.store(epoch, SeqCst);
        let output = Output {
            consumer,
            clock: Arc::clone(&clock),
            spec,
        };
        let player = Self {
            spec,
            producer,
            clock,
            epoch,
            sources: Vec::new(),
            next_index: 0,
            seek_track: 0,
            current: None,
            prefetch: None,
            converter: None,
            spans: VecDeque::new(),
            decoded: Vec::new(),
            ready: Vec::new(),
            ready_cursor: 0,
        };
        Ok((player, output))
    }

    pub fn enqueue(&mut self, source: impl Source + 'static) -> usize {
        let index = self.sources.len();
        self.sources.push(Arc::new(source));
        index
    }

    pub fn position(&self) -> Option<Position> {
        self.clock.position(self.spec.rate)
    }

    pub fn buffered_frames(&self) -> usize {
        self.producer.buffer().capacity() - self.producer.slots()
    }

    /// The last track has been decoded and all its frames have reached the ring.
    pub fn input_finished(&self) -> bool {
        self.current.is_none()
            && self.next_index == self.sources.len()
            && self.converter.is_none()
            && self.ready_cursor == self.ready.len()
    }

    pub fn is_finished(&self) -> bool {
        self.input_finished() && self.buffered_frames() == 0
    }

    /// Seek on the track the output last consumed, even if the producer has moved
    /// on. Until the new epoch reaches output, position() reports None.
    pub fn seek(&mut self, time: Duration) -> Result<()> {
        let index = self.position().map_or(self.seek_track, |pos| pos.track);
        let source = self.sources.get(index).ok_or(Error::Seek)?;
        let replacement = OpenTrack::open(&**source, self.spec, time)?;

        self.epoch += 1;
        self.clock.epoch.store(self.epoch, SeqCst);
        self.seek_track = index;
        self.current = Some(replacement);
        self.next_index = index + 1;
        self.converter = None;
        self.spans.clear();
        self.ready.clear();
        self.ready_cursor = 0;
        Ok(())
    }

    pub fn pump(&mut self) -> Result<()> {
        let mut slots = self.producer.slots();
        while slots > 0 {
            self.write_ready(&mut slots);
            if slots == 0 {
                break;
            }
            self.ready.clear();
            self.ready_cursor = 0;

            if self.current.is_none() {
                if self.next_index == self.sources.len() {
                    if let Some(mut converter) = self.converter.take() {
                        converter.finish(&mut self.ready)?;
                        continue;
                    }
                    break;
                }
                let Some(track) = self.open_current()? else {
                    break;
                };
                self.current = Some(track);
                self.next_index += 1;
            }

            self.prefetch_next()?;
            let track = self.current.as_mut().expect("current track open");
            let source_spec = track.decoder.spec();
            if self
                .converter
                .as_ref()
                .is_some_and(|converter| converter.source_rate != source_spec.rate)
            {
                let mut converter = self.converter.take().expect("previous converter");
                converter.finish(&mut self.ready)?;
                continue;
            }
            if let Some(block) = track.first_block.take() {
                self.decoded = block;
            } else if !track.decoder.decode(&mut self.decoded)? {
                self.current = None;
                continue;
            }

            if self.converter.is_none() {
                self.converter = Some(Converter::new(source_spec.rate, self.spec)?);
            }
            let converter = self
                .converter
                .as_mut()
                .expect("converter for current track");
            let first = converter.output_frames();
            converter.push(&self.decoded, source_spec.channels, &mut self.ready)?;
            let count = converter.output_frames() - first;
            if count > 0 {
                let index = self.next_index - 1;
                if let Some(span) = self.spans.back_mut().filter(|span| span.track == index) {
                    span.remaining += count;
                } else {
                    self.spans.push_back(Span {
                        track: index,
                        next_frame: track.next_frame,
                        remaining: count,
                    });
                }
                track.next_frame += count;
            }
        }
        Ok(())
    }

    fn write_ready(&mut self, slots: &mut usize) {
        let channels = self.spec.channels;
        for samples in self.ready[self.ready_cursor..]
            .chunks_exact(channels)
            .take(*slots)
        {
            let span = self
                .spans
                .front_mut()
                .expect("converted PCM has a timeline span");
            let mut pcm = [0.0; MAX_CHANNELS];
            pcm[..channels].copy_from_slice(samples);
            span.next_frame += 1;
            self.producer
                .push(Frame {
                    pcm,
                    epoch: self.epoch,
                    track: span.track,
                    end_frame: span.next_frame,
                })
                .expect("snapshot counts writable frames");
            span.remaining -= 1;
            if span.remaining == 0 {
                self.spans.pop_front();
            }
            self.ready_cursor += channels;
            *slots -= 1;
        }
    }

    fn open_current(&mut self) -> Result<Option<OpenTrack>> {
        if let Some((_, job)) = self
            .prefetch
            .as_ref()
            .filter(|(index, _)| *index == self.next_index)
        {
            if !job.is_finished() {
                return Ok(None);
            }
            let (_, job) = self.prefetch.take().expect("prefetch exists");
            return job.join().map_err(|_| Error::Prefetch)?.map(Some);
        }

        OpenTrack::open(&*self.sources[self.next_index], self.spec, Duration::ZERO).map(Some)
    }

    fn prefetch_next(&mut self) -> Result<()> {
        if self.next_index == self.sources.len() {
            return Ok(());
        }
        if let Some((index, job)) = &self.prefetch {
            if *index == self.next_index || !job.is_finished() {
                return Ok(());
            }
            // A seek can make an in-flight prefetch obsolete. Keep at most one
            // background open, even if a cache reader takes time to return.
            let (_, job) = self.prefetch.take().expect("prefetch exists");
            let _ = job.join();
        }

        let source = Arc::clone(&self.sources[self.next_index]);
        let spec = self.spec;
        let job = thread::Builder::new()
            .name("pp-audio-prefetch".into())
            .spawn(move || OpenTrack::open(&*source, spec, Duration::ZERO))?;
        self.prefetch = Some((self.next_index, job));
        Ok(())
    }
}
