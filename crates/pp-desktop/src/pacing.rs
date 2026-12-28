//! The player reports its position many times a second. System panels move the position
//! themselves, so they only need real changes and an occasional correction.
use crate::PlayerState;
use std::time::{Duration, Instant};

const CORRECTION: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct Pacing(Option<(PlayerState, Instant)>);

impl Pacing {
    /// Whether `state` should reach the panel now. Records it when it should.
    pub fn due(&mut self, state: &PlayerState, now: Instant) -> bool {
        let still = PlayerState {
            position: 0,
            ..state.clone()
        };
        if self
            .0
            .as_ref()
            .is_some_and(|(sent, at)| *sent == still && now.duration_since(*at) < CORRECTION)
        {
            return false;
        }
        self.0 = Some((still, now));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_ticks_wait_but_changes_do_not() {
        let mut pacing = Pacing::default();
        let start = Instant::now();
        let mut state = PlayerState::default();
        assert!(pacing.due(&state, start));
        state.position = 50_000;
        assert!(!pacing.due(&state, start + Duration::from_millis(50)));
        assert!(pacing.due(&state, start + CORRECTION));
        state.title = "Next".into();
        let soon = start + CORRECTION + Duration::from_millis(50);
        assert!(pacing.due(&state, soon));
        assert!(!pacing.due(&state, soon));
    }
}
