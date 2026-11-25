use crate::{LyricLine, LyricsModel};
use slint::{Model, ModelRc};

pub fn install_lyrics_cue(model: &LyricsModel<'_>) {
    model.on_cue_at(cue_at);
}

fn cue_at(lines: ModelRc<LyricLine>, time_ms: f32) -> i32 {
    let mut lo = 0;
    let mut hi = lines.row_count();
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if lines
            .row_data(mid)
            .is_some_and(|line| line.start as f32 <= time_ms)
        {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo as i32 - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::VecModel;
    use std::rc::Rc;

    #[test]
    fn cue_tracks_boundaries_and_equal_timestamps() {
        let lines = ModelRc::from(Rc::new(VecModel::from(
            [1000, 2000, 2000, 4500]
                .map(|start| LyricLine {
                    start,
                    ..Default::default()
                })
                .to_vec(),
        )));
        for (ms, index) in [(0., -1), (1000., 0), (1999., 0), (2000., 2), (4800., 3)] {
            assert_eq!(cue_at(lines.clone(), ms), index);
        }
        assert_eq!(cue_at(ModelRc::default(), 0.), -1);
    }
}
