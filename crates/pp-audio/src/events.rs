use std::time::Duration;

use crate::{Position, QueueSnapshot, TrackId};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PlayerState {
    #[default]
    Idle,
    Buffering,
    Playing,
    Paused,
    Ended,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    State(PlayerState),
    Position(Position),
    TrackChanged(TrackId),
    QueueChanged(QueueSnapshot),
    Buffering(bool),
    Error(String),
    SeekFailed(String),
    NowPlaying(TrackId),
    Played(TrackId),
    OutputChanged(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrobbleSettings {
    /// Fraction of the song that must actually be rendered. A seek does not count.
    pub fraction: f64,
    /// Cap the time required, also used when the track duration is unknown.
    pub max_time: Duration,
}

impl Default for ScrobbleSettings {
    fn default() -> Self {
        Self {
            fraction: 0.5,
            max_time: Duration::from_secs(4 * 60),
        }
    }
}

impl ScrobbleSettings {
    pub(crate) fn frames(self, duration: Option<Duration>, rate: u32) -> u64 {
        let seconds = self.max_time.as_secs_f64();
        let fraction = if self.fraction.is_finite() {
            self.fraction.clamp(0.0, 1.0)
        } else {
            Self::default().fraction
        };
        let threshold = duration.map_or(seconds, |d| seconds.min(d.as_secs_f64() * fraction));
        // Round up to the first frame that meets the threshold.
        (threshold * f64::from(rate)).ceil() as u64
    }
}
