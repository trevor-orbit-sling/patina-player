use serde::{Deserialize, Serialize};

use crate::{CrossfadeSettings, DspSettings, ReplayGainMode, TransportFades};

/// Sound settings associated with a stable output device ID.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceProfile {
    pub replay_gain: ReplayGainMode,
    pub dsp: DspSettings,
    pub crossfade: CrossfadeSettings,
    pub transport_fades: TransportFades,
}
