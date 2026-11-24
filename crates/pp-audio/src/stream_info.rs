use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
};

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    pub codec: &'static str,
    pub sample_rate: u32,
    pub bit_depth: Option<u32>,
    /// Measured from the compressed packet bytes and decoded frame count.
    pub bitrate_kbps: Option<u32>,
}

#[derive(Clone)]
pub(crate) struct StreamMeasurement {
    pub(crate) format: StreamInfo,
    pub(crate) bitrate: Arc<AtomicU32>,
}

impl StreamMeasurement {
    pub(crate) fn info(&self) -> StreamInfo {
        let bitrate = self.bitrate.load(Relaxed);
        StreamInfo {
            bitrate_kbps: (bitrate > 0).then_some(bitrate),
            ..self.format
        }
    }
}
