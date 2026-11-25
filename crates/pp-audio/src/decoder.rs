use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU32, Ordering::Relaxed},
};
use std::time::Duration;

use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_AAC, CODEC_ID_FLAC, CODEC_ID_MP3, CODEC_ID_OPUS,
};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{Metadata, RawTag, RawValue};
use symphonia::core::units::{TimeBase, Timestamp};

use crate::source::{MediaReader, SourceReader};
use crate::stream_info::StreamMeasurement;
use crate::{AudioSpec, Error, ReplayGain, Result, Source, StreamInfo};

pub trait Decoder: Send {
    fn spec(&self) -> AudioSpec;

    /// Replaces the buffer with the next interleaved block, returning false at EOF.
    fn decode(&mut self, pcm: &mut Vec<f32>) -> Result<bool>;

    /// Positions the next decoded sample at this frame in the playable PCM.
    fn seek(&mut self, frame: u64) -> Result<()>;
}

pub struct SymphoniaDecoder {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    spec: AudioSpec,
    seekable: bool,
    track_id: u32,
    time_base: TimeBase,
    origin: i64,
    manual_packet_trim: bool,
    playable_end: Option<i64>,
    seek_frame: Option<i64>,
    duration: Option<Duration>,
    gain: ReplayGain,
    stream: StreamMeasurement,
    packet_bytes: u64,
    packet_frames: u64,
}

impl SymphoniaDecoder {
    pub fn open(source: &dyn Source) -> Result<Self> {
        Self::open_reader(source.open()?, source.extension())
    }

    pub(crate) fn open_cached(source: &dyn Source) -> Result<Self> {
        Self::open_reader(source.open_cached()?, source.extension())
    }

    fn open_reader(source: Box<dyn SourceReader>, extension: Option<&str>) -> Result<Self> {
        static CODECS: OnceLock<CodecRegistry> = OnceLock::new();
        let codecs = CODECS.get_or_init(|| {
            let mut registry = CodecRegistry::new();
            symphonia::default::register_enabled_codecs(&mut registry);
            registry.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
            registry
        });

        let seekable = source.is_seekable();
        let mut reader = probe(source, extension)?;
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or(Error::NoTrack)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or(Error::NoTrack)?;
        let codec = params.codec;
        let bit_depth = params.bits_per_coded_sample.or(params.bits_per_sample);
        let decoder =
            codecs.make_audio_decoder(params, &AudioDecoderOptions::default().gapless(true))?;
        let params = decoder.codec_params();
        let spec = AudioSpec {
            rate: params
                .sample_rate
                .filter(|&rate| rate > 0)
                .ok_or(Error::NoTrack)?,
            channels: params
                .channels
                .as_ref()
                .map(|channels| channels.count())
                .filter(|&count| count > 0)
                .ok_or(Error::NoTrack)?,
        };
        let stream = StreamMeasurement {
            format: StreamInfo {
                codec: codecs
                    .get_audio_decoder(codec)
                    .map_or("audio", |decoder| decoder.codec.info.short_name),
                sample_rate: spec.rate,
                bit_depth: bit_depth.or(params.bits_per_sample),
                bitrate_kbps: None,
            },
            bitrate: Arc::new(AtomicU32::new(0)),
        };
        tracing::info!(codec = ?codec, sample_rate = spec.rate, channels = spec.channels, "audio stream format");
        let track_id = track.id;
        let time_base = track
            .time_base
            .or_else(|| TimeBase::try_from_recip(spec.rate))
            .ok_or(Error::NoTrack)?;
        let track_start = timestamp_frames(track.start_ts.get(), time_base, spec.rate);
        let mut origin = if codec == CODEC_ID_OPUS {
            // Ogg Opus granule positions count the pre-skip. The Opus adapter
            // exposes raw PCM, so remove it using the track's playable origin.
            track_start.saturating_add(i64::from(track.delay.unwrap_or(0)))
        } else {
            track_start.max(0)
        };
        let mut playable_end = None;
        // FLAC's STREAMINFO is an exact count, including a short final block.
        if codec == CODEC_ID_FLAC {
            playable_end = track
                .num_frames
                .and_then(|count| i64::try_from(count).ok())
                .and_then(|count| origin.checked_add(count));
        }

        // LAME/Xing takes precedence. The MP4 demuxer exposes the freeform tag,
        // but leaves those AAC packets untrimmed.
        let use_itunes = (codec == CODEC_ID_AAC || codec == CODEC_ID_MP3)
            && track.delay.unwrap_or(0) == 0
            && track.padding.unwrap_or(0) == 0;
        let num_frames = track.num_frames;
        let container_frames = track.duration.and_then(|duration| {
            let ticks = i64::try_from(duration.get()).ok()?;
            u64::try_from(timestamp_frames(ticks, time_base, spec.rate)).ok()
        });
        let (gain, bounds) = read_metadata(reader.metadata(), track_id);
        if let Some((start, end)) = bounds.filter(|_| use_itunes) {
            origin = start;
            playable_end = Some(end);
        }
        let duration = playable_end
            .and_then(|end| u64::try_from(end - origin).ok())
            .or(num_frames)
            .or(container_frames)
            .map(|frames| frames_to_duration(frames, spec.rate));

        Ok(Self {
            reader,
            decoder,
            spec,
            seekable,
            track_id,
            time_base,
            origin,
            manual_packet_trim: codec == CODEC_ID_OPUS,
            playable_end,
            seek_frame: None,
            duration,
            gain,
            stream,
            packet_bytes: 0,
            packet_frames: 0,
        })
    }

    /// A fresh decoder can walk forward through formats delivered without byte ranges.
    pub(crate) fn seek_from_start(&mut self, frame: u64) -> Result<()> {
        if self.seekable {
            return self.seek(frame);
        }
        self.seek_frame = Some(self.timestamp_at(frame)?);
        Ok(())
    }

    fn timestamp_at(&self, frame: u64) -> Result<i64> {
        let wanted = i64::try_from(frame)
            .ok()
            .and_then(|frame| self.origin.checked_add(frame))
            .ok_or(Error::Seek)?;
        if self.playable_end.is_some_and(|end| wanted >= end) {
            return Err(Error::Seek);
        }
        Ok(wanted)
    }

    pub(crate) fn stream_measurement(&self) -> StreamMeasurement {
        self.stream.clone()
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub fn replay_gain(&mut self) -> ReplayGain {
        let (tags, _) = read_metadata(self.reader.metadata(), self.track_id);
        self.gain = tags.fill_missing(self.gain);
        self.gain
    }
}

fn probe(source: Box<dyn SourceReader>, extension: Option<&str>) -> Result<Box<dyn FormatReader>> {
    let mut hint = Hint::new();
    if let Some(extension) = extension {
        hint.with_extension(extension);
    }
    let media = MediaSourceStream::new(Box::new(MediaReader(source)), Default::default());
    Ok(symphonia::default::get_probe().probe(
        &hint,
        media,
        Default::default(),
        Default::default(),
    )?)
}

/// Read lyrics from the original container tags, including ID3 and Vorbis comments.
pub fn embedded_lyrics(source: &dyn Source) -> Result<Option<crate::EmbeddedLyrics>> {
    let input = source.open_cached().or_else(|_| source.open())?;
    let mut reader = probe(input, source.extension())?;
    let track = reader
        .default_track(TrackType::Audio)
        .ok_or(Error::NoTrack)?;
    let id = u64::from(track.id);
    let rate = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .and_then(|p| p.sample_rate)
        .unwrap_or_default();
    let mut metadata = reader.metadata();
    let mut text = None;
    while let Some(revision) = metadata.current() {
        let tags = revision
            .per_track
            .iter()
            .filter(|track| track.track_id == id)
            .flat_map(|track| &track.metadata.tags)
            .chain(&revision.media.tags);
        for tag in tags {
            match crate::lyrics::from_tag(&tag.raw, rate) {
                synced @ Some(crate::EmbeddedLyrics::Synced(_)) => return Ok(synced),
                candidate @ Some(crate::EmbeddedLyrics::Text(_)) if text.is_none() => {
                    text = candidate
                }
                _ => {}
            }
        }
        if metadata.pop().is_none() {
            break;
        }
    }
    Ok(text)
}

impl Decoder for SymphoniaDecoder {
    fn spec(&self) -> AudioSpec {
        self.spec
    }

    fn decode(&mut self, pcm: &mut Vec<f32>) -> Result<bool> {
        pcm.clear();
        while let Some(packet) = self.reader.next_packet()? {
            if packet.track_id != self.track_id {
                continue;
            }
            let packet_start = timestamp_frames(packet.pts.get(), self.time_base, self.spec.rate);
            if self.playable_end.is_some_and(|end| packet_start >= end) {
                break;
            }
            let audio = self.decoder.decode(&packet)?;
            if audio.frames() == 0 {
                continue;
            }
            if audio.spec().rate() != self.spec.rate
                || audio.spec().channels().count() != self.spec.channels
            {
                return Err(Error::FormatChanged);
            }

            // Publish a running bitrate from actual packets, independent of the requested cap.
            // Partially trimmed edge packets may report their full encoded duration
            // as well as the trim. Only whole packets give an unambiguous rate.
            if packet.trim_start.get() == 0
                && packet.trim_end.get() == 0
                && self.packet_frames < u64::from(self.spec.rate) * 8
            {
                self.packet_bytes += packet.data.len() as u64;
                self.packet_frames += timestamp_frames(
                    i64::try_from(packet.block_dur().get()).unwrap_or(i64::MAX),
                    self.time_base,
                    self.spec.rate,
                )
                .max(0) as u64;
                if self.packet_frames >= u64::from(self.spec.rate) / 10 {
                    let kbps = (u128::from(self.packet_bytes) * 8 * u128::from(self.spec.rate)
                        + u128::from(self.packet_frames) * 500)
                        / (u128::from(self.packet_frames) * 1000);
                    self.stream
                        .bitrate
                        .store(kbps.min(u128::from(u32::MAX)) as u32, Relaxed);
                }
            }

            let packet_trim = |duration: symphonia::core::units::Duration| {
                let ticks = i64::try_from(duration.get()).unwrap_or(i64::MAX);
                timestamp_frames(ticks, self.time_base, self.spec.rate)
            };
            let leading = packet_trim(packet.trim_start);
            let first = packet_start.saturating_add(leading);
            let mut start = if self.manual_packet_trim {
                leading as usize
            } else {
                0
            };
            let mut end = audio.frames();
            if self.manual_packet_trim {
                end = end.saturating_sub(packet_trim(packet.trim_end) as usize);
            }

            let wanted = self.seek_frame.unwrap_or(self.origin);
            if self.seek_frame.is_some() && wanted < first {
                return Err(Error::Seek);
            }
            let skipped = wanted.saturating_sub(first).max(0) as usize;
            if let Some(last) = self.playable_end {
                end = end.min(start.saturating_add(last.saturating_sub(first).max(0) as usize));
            }
            start = start.saturating_add(skipped);
            if start < end {
                // Symphonia scales integers directly to f32. All signed 24-bit
                // codes are exactly representable with this power-of-two scale.
                audio.slice(start..end).copy_to_vec_interleaved(pcm);
                self.seek_frame = None;
                return Ok(true);
            }
        }
        if self.seek_frame.is_some() {
            return Err(Error::Seek);
        }
        Ok(false)
    }

    fn seek(&mut self, frame: u64) -> Result<()> {
        let wanted = self.timestamp_at(frame)?;

        // Decode preroll before cutting to the requested sample. That primes
        // decoder history (e.g. the MP3 bit reservoir and AAC overlap).
        let preroll = i64::from(self.spec.rate) * 80 / 1_000;
        let earlier = wanted.saturating_sub(preroll).max(0);
        let ticks = i128::from(earlier) * i128::from(self.time_base.denom.get())
            / (i128::from(self.spec.rate) * i128::from(self.time_base.numer.get()));
        let ts = Timestamp::new(i64::try_from(ticks).map_err(|_| Error::Seek)?);
        self.reader.seek(
            SeekMode::Accurate,
            SeekTo::Timestamp {
                ts,
                track_id: self.track_id,
            },
        )?;
        self.decoder.reset();
        self.seek_frame = Some(wanted);
        Ok(())
    }
}

fn timestamp_frames(ticks: i64, base: TimeBase, rate: u32) -> i64 {
    let scaled = i128::from(ticks) * i128::from(base.numer.get()) * i128::from(rate);
    let denominator = i128::from(base.denom.get());
    let rounded = (scaled.abs() + denominator / 2) / denominator * scaled.signum();
    rounded.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

pub(crate) fn frames_to_duration(frame: u64, rate: u32) -> Duration {
    let rate = u64::from(rate);
    Duration::from_secs(frame / rate) + Duration::from_nanos(frame % rate * 1_000_000_000 / rate)
}

fn read_metadata(mut metadata: Metadata<'_>, track_id: u32) -> (ReplayGain, Option<(i64, i64)>) {
    let mut gain = ReplayGain::default();
    let mut bounds = None;
    while let Some(revision) = metadata.current() {
        let track_tags = revision
            .per_track
            .iter()
            .filter(|track| track.track_id == u64::from(track_id))
            .flat_map(|track| &track.metadata.tags);
        for tag in revision.media.tags.iter().chain(track_tags) {
            if let Some(tag) = &tag.std {
                gain.read_tag(tag);
            }
            bounds = itunes_tag(&tag.raw).or(bounds);
        }
        if metadata.pop().is_none() {
            break;
        }
    }
    (gain, bounds)
}

fn itunes_tag(tag: &RawTag) -> Option<(i64, i64)> {
    let is_smpb = |name: &str| name.eq_ignore_ascii_case("iTunSMPB");
    let matches_freeform =
        is_smpb(&tag.key) || tag.key.eq_ignore_ascii_case("com.apple.iTunes:iTunSMPB");
    let matches_id3 = matches!(tag.key.as_str(), "COMM" | "COM" | "TXXX" | "TXX")
        && tag
            .sub_fields
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|field| matches!(&field.value, RawValue::String(desc) if is_smpb(desc)));
    if !matches_freeform && !matches_id3 {
        return None;
    }
    let RawValue::String(value) = &tag.value else {
        return None;
    };
    let mut fields = value.split_ascii_whitespace().skip(1);
    let mut next_hex = || {
        i64::from_str_radix(fields.next()?, 16)
            .ok()
            .filter(|&n| n >= 0)
    };
    let delay = next_hex()?;
    let padding = next_hex()?;
    let length = next_hex()?;
    if length == 0 {
        return None;
    }
    let end = delay.checked_add(length)?;
    end.checked_add(padding)?;
    Some((delay, end))
}

#[cfg(test)]
#[test]
fn short_gapless_mp3_reports_its_encoded_rate() {
    let mut decoder = SymphoniaDecoder::open(&crate::LocalFile::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/short-silence.mp3"
    )))
    .unwrap();
    let measure = decoder.stream_measurement();
    let mut samples = Vec::new();
    while decoder.decode(&mut samples).unwrap() {}
    assert_eq!(measure.info().bitrate_kbps, Some(16));
}
