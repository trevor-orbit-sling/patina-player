use std::path::PathBuf;

pub const APP_ID: &str = "io.github.trevororbitsling.PatinaPlayer";
pub(crate) const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

/// Commands are intents; the owner updates the snapshot when playback actually changes.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    PlayPause,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek(i64),
    /// Track name as published in `PlayerState::track_id`, and microseconds.
    SetPosition(String, i64),
    Volume(f64),
    Shuffle(bool),
    LoopStatus(String),
    Show,
}
impl Command {
    /// The commands another process may send, as in `--play-pause`.
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "play-pause" => Self::PlayPause,
            "next" => Self::Next,
            "previous" => Self::Previous,
            "show" => Self::Show,
            _ => return None,
        })
    }
}
pub trait PlayerControl: Send + Sync + 'static {
    fn command(&self, command: Command);
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerState {
    pub playback_status: String,
    pub loop_status: String,
    pub shuffle: bool,
    pub volume: f64,
    /// Position and length are in microseconds, as MPRIS requires.
    pub position: i64,
    pub length: i64,
    /// A valid D-Bus object path, unique to the queue entry.
    pub track_id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    pub cover: Option<PathBuf>,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_seek: bool,
}
impl Default for PlayerState {
    fn default() -> Self {
        Self {
            playback_status: "Stopped".into(),
            loop_status: "None".into(),
            shuffle: false,
            volume: 1.0,
            position: 0,
            length: 0,
            track_id: NO_TRACK.into(),
            title: String::new(),
            artists: vec![],
            album: String::new(),
            cover: None,
            can_go_next: false,
            can_go_previous: false,
            can_play: false,
            can_pause: false,
            can_seek: false,
        }
    }
}
