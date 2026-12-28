use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample};

use crate::route::{self, DefaultRoute};
use crate::spectrum::{Input, Tap};
use crate::{AudioSpec, Error, Output, Player, PlayerEvent, Result, Spectrum};

pub use cpal::DeviceId;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum DeviceSelection {
    #[default]
    SystemDefault,
    Device(DeviceId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputDevice {
    pub id: DeviceId,
    pub name: String,
}

const REMOVED: u8 = 1;
const ROUTE_CHANGED: u8 = 2;
const XRUN: u8 = 4;
const BACKEND_ERROR: u8 = 8;
const RETRY_DELAY: Duration = Duration::from_millis(250);
/// A pinned stream that fails sooner than this is not reopened on the same device.
const STABLE: Duration = Duration::from_secs(1);

/// Owns the output stream. Use pump on the player worker to handle device routing
/// and decode PCM. PipeWire and CoreAudio move a system-default stream to the new
/// default themselves. On Windows, maintain rebuilds it there.
pub struct DeviceOutput {
    // Drop the metadata watcher before the CPAL stream releases PipeWire.
    default_route: Option<DefaultRoute>,
    stream: cpal::Stream,
    active_device: DeviceId,
    backend_id: DeviceId,
    description: String,
    backend_description: String,
    selection: DeviceSelection,
    started: Cell<bool>,
    opened: Instant,
    retry_after: Option<Instant>,
    notifications: Arc<AtomicU8>,
    buffer_nanos: Arc<AtomicU64>,
    spectrum: Option<Spectrum>,
}

impl DeviceOutput {
    pub fn list_devices() -> Result<Vec<OutputDevice>> {
        Ok(unique_outputs(route::outputs(&cpal::default_host())?))
    }

    pub fn open_default(buffer_frames: usize) -> Result<(Player, Self)> {
        Self::open(buffer_frames, DeviceSelection::SystemDefault)
    }

    pub fn open(buffer_frames: usize, selection: DeviceSelection) -> Result<(Player, Self)> {
        Self::open_inner(buffer_frames, selection, None)
    }

    pub fn open_with_spectrum(
        buffer_frames: usize,
        selection: DeviceSelection,
        spectrum: Spectrum,
    ) -> Result<(Player, Self)> {
        Self::open_inner(buffer_frames, selection, Some(spectrum))
    }

    fn open_inner(
        buffer_frames: usize,
        selection: DeviceSelection,
        spectrum: Option<Spectrum>,
    ) -> Result<(Player, Self)> {
        let device = find_device(&selection)?;
        let config = device.default_output_config()?;
        let (mut player, output) = Player::new(audio_spec(&config), buffer_frames)?;
        let (device, input) = Self::build(&device, config, output, selection, spectrum)?;
        device.attach_spectrum(input);
        player.bind_device(device.active_device.clone());
        Ok((player, device))
    }

    /// Reattach a hardware sink to an existing player without rebuilding its queue.
    pub fn attach(
        player: &mut Player,
        selection: DeviceSelection,
        spectrum: Spectrum,
    ) -> Result<Self> {
        let device = find_device(&selection)?;
        let config = device.default_output_config()?;
        let (pipeline, output) = player.replacement_output(audio_spec(&config), &device.id()?)?;
        let (sink, input) = Self::build(&device, config, output, selection, Some(spectrum))?;
        sink.play()?;
        sink.attach_spectrum(input);
        player.attach_output(pipeline, Some(sink.active_device.clone()));
        Ok(sink)
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    /// The resolved sink. Its stable ID is the PipeWire node name, WASAPI endpoint
    /// ID or CoreAudio device UID.
    pub fn active_device(&self) -> &DeviceId {
        &self.active_device
    }

    pub fn selection(&self) -> &DeviceSelection {
        &self.selection
    }

    pub fn play(&self) -> Result<()> {
        self.stream.play()?;
        self.started.set(true);
        Ok(())
    }

    /// Switch devices at the last rendered position. On failure, keep the
    /// existing device and queue.
    pub fn select(&mut self, player: &mut Player, selection: DeviceSelection) -> Result<()> {
        if selection == self.selection && self.retry_after.is_none() {
            return Ok(());
        }
        self.switch(player, selection)
    }

    fn switch(&mut self, player: &mut Player, selection: DeviceSelection) -> Result<()> {
        let device = find_device(&selection)?;
        let config = device.default_output_config()?;
        let (pipeline, output) = player.replacement_output(audio_spec(&config), &device.id()?)?;
        let (replacement, input) =
            Self::build(&device, config, output, selection, self.spectrum.clone())?;
        if self.started.get() {
            replacement.play()?;
        }
        replacement.attach_spectrum(input);
        *self = replacement;
        player.attach_output(pipeline, Some(self.active_device.clone()));
        player.emit(PlayerEvent::OutputChanged(self.description.clone()));
        Ok(())
    }

    fn attach_spectrum(&self, input: Option<Input>) {
        if let (Some(spectrum), Some(input)) = (&self.spectrum, input) {
            spectrum.attach(input);
        }
    }

    /// Services output notifications and attempts to recover failed streams.
    /// It is also safe to call while the player is paused.
    pub fn maintain(&mut self, player: &mut Player) {
        let notices = self.notifications.swap(0, Relaxed);
        if notices & REMOVED != 0 {
            self.retry_after = Some(Instant::now());
        }
        // WASAPI ends the stream thread after any error that is not listed in notice().
        if cfg!(windows) && notices & BACKEND_ERROR != 0 && self.retry_after.is_none() {
            self.retry_after = Some(Instant::now() + RETRY_DELAY);
        }
        let route = self
            .default_route
            .as_ref()
            .and_then(|route| route.latest(notices & ROUTE_CHANGED != 0));
        let mut changed = false;
        match route {
            None => (),
            Some(Err(_)) => self.retry_after = Some(Instant::now()),
            Some(Ok(id)) => {
                let id = id.unwrap_or_else(|| self.backend_id.clone());
                if self.active_device != id {
                    self.description =
                        describe_route(&self.backend_description, &self.backend_id, &id);
                    self.active_device = id;
                    player.bind_device(self.active_device.clone());
                    changed = true;
                }
            }
        }
        if changed || notices & ROUTE_CHANGED != 0 {
            player.emit(PlayerEvent::OutputChanged(self.description.clone()));
        }
        if notices & BACKEND_ERROR != 0 {
            player.emit(PlayerEvent::Error(ErrorKind::BackendError.to_string()));
        }
        if notices & XRUN != 0 {
            player.emit(PlayerEvent::Error(ErrorKind::Xrun.to_string()));
        }
        if self
            .retry_after
            .is_some_and(|deadline| Instant::now() >= deadline)
            && let Err(error) = self.recover(player)
        {
            self.retry_after = Some(Instant::now() + RETRY_DELAY);
            player.emit(PlayerEvent::Error(error.to_string()));
        }
    }

    fn recover(&mut self, player: &mut Player) -> Result<()> {
        // WASAPI and CoreAudio also end a stream when its device changes format. Keep
        // the user's choice then; a device that is really gone fails to open.
        if cfg!(not(target_os = "linux"))
            && self.selection != DeviceSelection::SystemDefault
            && self.opened.elapsed() >= STABLE
            && self.switch(player, self.selection.clone()).is_ok()
        {
            return Ok(());
        }
        self.switch(player, DeviceSelection::SystemDefault)
    }

    /// Drive hardware recovery, rendering feedback and decoding together.
    pub fn pump(&mut self, player: &mut Player) -> Result<()> {
        self.maintain(player);
        player.pump()
    }

    /// Poll for device failure when using a custom worker loop.
    pub fn check_error(&self) -> Result<()> {
        let notices = self.notifications.load(Relaxed);
        if notices & REMOVED != 0 {
            Err(cpal::Error::new(ErrorKind::DeviceNotAvailable).into())
        } else if notices & BACKEND_ERROR != 0 {
            Err(cpal::Error::new(ErrorKind::BackendError).into())
        } else {
            Ok(())
        }
    }

    /// Estimated time for the most recent device buffer to finish playing.
    pub fn buffer_time(&self) -> Duration {
        Duration::from_nanos(self.buffer_nanos.load(Relaxed))
    }

    fn build(
        device: &cpal::Device,
        default: cpal::SupportedStreamConfig,
        output: Output,
        selection: DeviceSelection,
        spectrum: Option<Spectrum>,
    ) -> Result<(Self, Option<Input>)> {
        let spec = output.spec();
        let backend_id = device.id()?;
        let backend_description = format!(
            "{} / {} ({} Hz, {} channels, {})",
            backend_id.host().name(),
            device.description()?.name(),
            spec.rate,
            spec.channels,
            default.sample_format(),
        );
        let notifications = Arc::new(AtomicU8::new(0));
        let buffer_nanos = Arc::new(AtomicU64::new(0));
        let config = default.config();
        let (tap, input) = spectrum.as_ref().map(|spectrum| spectrum.tap(spec)).unzip();

        macro_rules! stream {
            ($sample:ty) => {
                build_stream::<$sample>(
                    device,
                    config,
                    output,
                    Arc::clone(&notifications),
                    Arc::clone(&buffer_nanos),
                    tap,
                )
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
        let default_route = if selection == DeviceSelection::SystemDefault {
            DefaultRoute::start(backend_id.host())?
        } else {
            None
        };
        let active_device = default_route
            .as_ref()
            .and_then(DefaultRoute::initial)
            .unwrap_or_else(|| backend_id.clone());
        let description = describe_route(&backend_description, &backend_id, &active_device);
        Ok((
            Self {
                default_route,
                stream,
                active_device,
                backend_id,
                description,
                backend_description,
                selection,
                started: Cell::new(false),
                opened: Instant::now(),
                retry_after: None,
                notifications,
                buffer_nanos,
                spectrum,
            },
            input,
        ))
    }
}

/// Caller-paced signed PCM from the same output stage as the hardware sink.
/// The receiving device controls its own volume.
pub struct StreamOutput {
    output: Output,
    tap: Tap,
}

impl StreamOutput {
    pub(crate) fn new(output: Output, spectrum: &Spectrum) -> Self {
        let (tap, input) = spectrum.tap(output.spec());
        spectrum.attach(input);
        Self { output, tap }
    }

    /// Render post-DSP PCM and transport fades, including silence on underrun.
    pub fn render(&mut self, pcm: &mut [i16]) -> usize {
        let mut capture = self.tap.begin(Duration::ZERO);
        self.output.render_with_level(
            pcm,
            false,
            |sample| (sample * 32768.0).round() as i16,
            |pcm, level, epoch| {
                if let Some(capture) = &mut capture {
                    capture.push(pcm, level, epoch);
                }
            },
        )
    }
}

fn unique_outputs(mut outputs: Vec<OutputDevice>) -> Vec<OutputDevice> {
    let mut ids = HashSet::new();
    outputs.retain(|output| ids.insert(output.id.clone()));
    let mut counts = HashMap::from([("System default".to_owned(), 1)]);
    for output in &outputs {
        *counts.entry(output.name.clone()).or_insert(0) += 1;
    }
    for output in &mut outputs {
        if counts[&output.name] > 1 {
            output.name = format!("{} — {}", output.name, output.id.id());
        }
    }
    outputs.sort_by(|left, right| left.name.cmp(&right.name));
    outputs
}

fn describe_route(description: &str, backend: &DeviceId, active: &DeviceId) -> String {
    if active == backend {
        description.to_owned()
    } else {
        format!("{description} → {}", route::label(active))
    }
}

fn find_device(selection: &DeviceSelection) -> Result<cpal::Device> {
    match selection {
        DeviceSelection::SystemDefault => cpal::default_host().default_output_device(),
        DeviceSelection::Device(id) => cpal::host_from_id(id.host())?
            .device_by_id(id)
            .filter(DeviceTrait::supports_output),
    }
    .ok_or_else(|| match selection {
        DeviceSelection::SystemDefault => Error::NoDevice,
        DeviceSelection::Device(_) => cpal::Error::new(ErrorKind::DeviceNotAvailable).into(),
    })
}

fn audio_spec(config: &cpal::SupportedStreamConfig) -> AudioSpec {
    AudioSpec {
        rate: config.sample_rate(),
        channels: usize::from(config.channels()),
    }
}

fn build_stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut output: Output,
    notifications: Arc<AtomicU8>,
    buffer_nanos: Arc<AtomicU64>,
    mut tap: Option<Tap>,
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
            let convert = |sample: f32| {
                // Float PCM can represent +1. The integer converters require [-1, 1).
                let upper = if matches!(T::FORMAT, SampleFormat::F32 | SampleFormat::F64) {
                    1.0
                } else {
                    1.0 - f32::EPSILON / 2.0
                };
                T::from_sample(sample.clamp(-1.0, upper))
            };
            if let Some(mut capture) = tap.as_mut().and_then(|tap| tap.begin(latency)) {
                output.render_with_tap(pcm, convert, |pcm, level, epoch| {
                    capture.push(pcm, level, epoch);
                });
            } else {
                output.render_as(pcm, convert);
            }
        },
        move |error| {
            notifications.fetch_or(notice(error.kind()), Relaxed);
        },
        None,
    )
}

fn notice(error: ErrorKind) -> u8 {
    match error {
        ErrorKind::DeviceNotAvailable
        | ErrorKind::HostUnavailable
        | ErrorKind::StreamInvalidated => REMOVED,
        ErrorKind::DeviceChanged => ROUTE_CHANGED,
        ErrorKind::Xrun => XRUN,
        // Playback continues at normal thread priority.
        ErrorKind::RealtimeDenied => 0,
        _ => BACKEND_ERROR,
    }
}
