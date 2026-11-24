use serde::{Deserialize, Serialize};
use symphonia::core::meta::StandardTag;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplayGain {
    pub track_gain_db: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_gain_db: Option<f64>,
    pub album_peak: Option<f64>,
}

impl ReplayGain {
    pub(crate) fn fill_missing(self, tags: Self) -> Self {
        let gain = |value: Option<f64>| value.filter(|n| n.is_finite());
        let peak = |value: Option<f64>| value.filter(|n| n.is_finite() && *n > 0.0);
        Self {
            track_gain_db: gain(self.track_gain_db).or(gain(tags.track_gain_db)),
            track_peak: peak(self.track_peak).or(peak(tags.track_peak)),
            album_gain_db: gain(self.album_gain_db).or(gain(tags.album_gain_db)),
            album_peak: peak(self.album_peak).or(peak(tags.album_peak)),
        }
    }

    pub(crate) fn read_tag(&mut self, tag: &StandardTag) {
        let (field, raw) = match tag {
            StandardTag::ReplayGainTrackGain(value) => (&mut self.track_gain_db, value),
            StandardTag::ReplayGainTrackPeak(value) => (&mut self.track_peak, value),
            StandardTag::ReplayGainAlbumGain(value) => (&mut self.album_gain_db, value),
            StandardTag::ReplayGainAlbumPeak(value) => (&mut self.album_peak, value),
            _ => return,
        };
        let value = raw.trim();
        let number = value
            .strip_suffix("dB")
            .or_else(|| value.strip_suffix("db"))
            .unwrap_or(value);
        *field = number.trim().parse().ok();
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplayGainSettings {
    pub mode: ReplayGainMode,
    pub preamp_db: f64,
    pub fallback_db: f64,
    pub prevent_clipping: bool,
}

impl Default for ReplayGainSettings {
    fn default() -> Self {
        Self {
            mode: ReplayGainMode::Off,
            preamp_db: 0.0,
            fallback_db: 0.0,
            prevent_clipping: true,
        }
    }
}

impl ReplayGainSettings {
    /// Convert dB to an amplitude multiplier. Album mode falls back to track gain
    /// when album gain is missing. Untagged audio uses fallback dB plus preamp.
    /// A known peak limits positive gain to the digital full-scale ceiling.
    pub fn multiplier(self, metadata: ReplayGain, consecutive_album: bool) -> f32 {
        if self.mode == ReplayGainMode::Off {
            return 1.0;
        }
        let metadata = metadata.fill_missing(ReplayGain::default());
        let album = (self.mode == ReplayGainMode::Album
            || (self.mode == ReplayGainMode::Auto && consecutive_album))
            && metadata.album_gain_db.is_some();
        let (gain, peak) = if album {
            (
                metadata.album_gain_db,
                metadata.album_peak.or(metadata.track_peak),
            )
        } else {
            (metadata.track_gain_db, metadata.track_peak)
        };
        let finite = |db: f64| if db.is_finite() { db } else { 0.0 };
        let db = gain.unwrap_or_else(|| finite(self.fallback_db)) + finite(self.preamp_db);
        let gain = 10_f64.powf(db / 20.0);
        let limit = if self.prevent_clipping {
            // With no measured peak, assume full-scale source samples.
            1.0 / peak.unwrap_or(1.0)
        } else {
            f64::INFINITY
        };
        gain.min(limit).min(f64::from(f32::MAX)) as f32
    }
}
