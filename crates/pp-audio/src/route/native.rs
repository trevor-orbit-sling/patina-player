//! WASAPI and CoreAudio. CPAL watches the system default itself: CoreAudio moves the
//! running stream and reports DeviceChanged, while WASAPI reports StreamInvalidated
//! and DeviceOutput rebuilds the stream on the new default.
use cpal::traits::{DeviceTrait, HostTrait};

use crate::{DeviceId, Error, OutputDevice, Result};

/// Every active output, including the current default: unlike ALSA's, it is a real
/// device that can be pinned. One that disappears during the listing is left out.
pub(crate) fn outputs(host: &cpal::Host) -> Result<Vec<OutputDevice>> {
    Ok(host
        .output_devices()?
        .filter_map(|device| {
            Some(OutputDevice {
                id: device.id().ok()?,
                name: device.description().ok()?.name().to_owned(),
            })
        })
        .collect())
}

/// The device's name. Its ID is a GUID or an opaque UID here.
pub(crate) fn label(id: &DeviceId) -> String {
    cpal::default_host()
        .device_by_id(id)
        .and_then(|device| device.description().ok())
        .map_or_else(
            || id.id().to_owned(),
            |description| description.name().to_owned(),
        )
}

/// Resolves the device behind a stream that CPAL has already moved.
pub(crate) struct DefaultRoute;

impl DefaultRoute {
    pub(crate) fn start(_host: cpal::HostId) -> std::io::Result<Option<Self>> {
        Ok(Some(Self))
    }

    /// The stream's own device ID is already the real one.
    pub(crate) fn initial(&self) -> Option<DeviceId> {
        None
    }

    /// An error means the stream was moved to no usable device and must be rebuilt.
    pub(crate) fn latest(&self, rerouted: bool) -> Option<Result<Option<DeviceId>>> {
        rerouted.then(|| {
            let device = cpal::default_host()
                .default_output_device()
                .ok_or(Error::NoDevice)?;
            Ok(Some(device.id()?))
        })
    }
}
