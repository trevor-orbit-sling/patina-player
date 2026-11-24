use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    zvariant::{OwnedObjectPath, OwnedValue, Str},
};

pub const APP_ID: &str = "io.github.trevororbitsling.PatinaPlayer";
// GTK owns APP_ID when its application ID is enabled; use a separate name for forwarding.
const INSTANCE_NAME: &str = "io.github.trevororbitsling.PatinaPlayer.Instance";
const PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_NAME: &str = "org.mpris.MediaPlayer2.PatinaPlayer";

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
    SetPosition(OwnedObjectPath, i64),
    Volume(f64),
    Shuffle(bool),
    LoopStatus(String),
    Show,
}
pub trait PlayerControl: Send + Sync + 'static {
    fn command(&self, command: Command);
}

#[derive(Debug, Clone)]
pub struct PlayerState {
    pub playback_status: String,
    pub loop_status: String,
    pub shuffle: bool,
    pub volume: f64,
    /// Position and length are in microseconds, as required by MPRIS.
    pub position: i64,
    pub length: i64,
    pub track_id: OwnedObjectPath,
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
            track_id: OwnedObjectPath::try_from("/org/mpris/MediaPlayer2/TrackList/NoTrack")
                .expect("valid path"),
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
fn metadata(s: &PlayerState) -> HashMap<String, OwnedValue> {
    let mut m = HashMap::new();
    m.insert(
        "mpris:trackid".into(),
        OwnedValue::try_from(zbus::zvariant::Value::from(s.track_id.clone())).expect("valid path"),
    );
    m.insert("mpris:length".into(), s.length.into());
    m.insert("xesam:title".into(), Str::from(s.title.clone()).into());
    m.insert("xesam:album".into(), Str::from(s.album.clone()).into());
    m.insert(
        "xesam:artist".into(),
        OwnedValue::try_from(zbus::zvariant::Value::from(s.artists.clone()))
            .expect("strings are valid D-Bus values"),
    );
    if let Some(url) = s
        .cover
        .as_ref()
        .and_then(|p| url::Url::from_file_path(p).ok())
    {
        m.insert("mpris:artUrl".into(), Str::from(url.to_string()).into());
    }
    m
}
struct Root {
    control: Arc<dyn PlayerControl>,
}
#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        self.control.command(Command::Show);
    }
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "Patina Player"
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        APP_ID
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<&str> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<&str> {
        vec![]
    }
}
struct Player {
    control: Arc<dyn PlayerControl>,
    state: Arc<RwLock<PlayerState>>,
}
#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        self.control.command(Command::Next);
    }
    fn previous(&self) {
        self.control.command(Command::Previous);
    }
    fn pause(&self) {
        self.control.command(Command::Pause);
    }
    fn play_pause(&self) {
        self.control.command(Command::PlayPause);
    }
    fn stop(&self) {
        self.control.command(Command::Stop);
    }
    fn play(&self) {
        self.control.command(Command::Play);
    }
    fn seek(&self, offset: i64) {
        self.control.command(Command::Seek(offset));
    }
    fn set_position(&self, track_id: OwnedObjectPath, position: i64) {
        self.control
            .command(Command::SetPosition(track_id, position));
    }
    fn open_uri(&self, _uri: &str) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::NotSupported(
            "Opening URIs is not supported".into(),
        ))
    }
    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state.read().unwrap().playback_status.clone()
    }
    #[zbus(property)]
    fn loop_status(&self) -> String {
        self.state.read().unwrap().loop_status.clone()
    }
    #[zbus(property)]
    fn set_loop_status(&self, value: String) -> zbus::fdo::Result<()> {
        if !["None", "Track", "Playlist"].contains(&value.as_str()) {
            return Err(zbus::fdo::Error::InvalidArgs("Invalid loop status".into()));
        }
        self.control.command(Command::LoopStatus(value));
        Ok(())
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn set_rate(&self, value: f64) -> zbus::fdo::Result<()> {
        if value == 1.0 {
            Ok(())
        } else {
            Err(zbus::fdo::Error::NotSupported("Rate is fixed".into()))
        }
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state.read().unwrap().shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&self, value: bool) {
        self.control.command(Command::Shuffle(value));
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        metadata(&self.state.read().unwrap())
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.read().unwrap().volume
    }
    #[zbus(property)]
    fn set_volume(&self, value: f64) -> zbus::fdo::Result<()> {
        if !value.is_finite() || value < 0.0 {
            return Err(zbus::fdo::Error::InvalidArgs("Invalid volume".into()));
        }
        self.control.command(Command::Volume(value));
        Ok(())
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.state.read().unwrap().position
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state.read().unwrap().can_go_next
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.state.read().unwrap().can_go_previous
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.state.read().unwrap().can_play
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state.read().unwrap().can_pause
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.state.read().unwrap().can_seek
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}
struct Instance {
    control: Arc<dyn PlayerControl>,
}
#[zbus::interface(name = "io.github.trevororbitsling.PatinaPlayer")]
impl Instance {
    fn dispatch(&self, command: &str) -> zbus::fdo::Result<()> {
        let command = match command {
            "play-pause" => Command::PlayPause,
            "next" => Command::Next,
            "previous" => Command::Previous,
            "show" => Command::Show,
            _ => return Err(zbus::fdo::Error::InvalidArgs("Unknown command".into())),
        };
        self.control.command(command);
        Ok(())
    }
}

/// Keep this object alive for as long as the primary instance is running.
pub struct Desktop {
    connection: Connection,
    state: Arc<RwLock<PlayerState>>,
    notification: Mutex<(u32, Option<Instant>)>,
}
impl Desktop {
    pub fn start(control: Arc<dyn PlayerControl>, initial: PlayerState) -> zbus::Result<Self> {
        let state = Arc::new(RwLock::new(initial));
        let connection = Builder::session()?
            .name(INSTANCE_NAME)?
            .name(MPRIS_NAME)?
            .serve_at(
                PATH,
                Root {
                    control: control.clone(),
                },
            )?
            .serve_at(
                PATH,
                Player {
                    control: control.clone(),
                    state: state.clone(),
                },
            )?
            .serve_at(
                "/io/github/trevororbitsling/PatinaPlayer",
                Instance { control },
            )?
            .build()?;
        Ok(Self {
            connection,
            state,
            notification: Mutex::new((0, None)),
        })
    }
    /// Publish a complete snapshot and notify MPRIS clients. Call `seeked` for discontinuous seeks.
    pub fn update(&self, state: PlayerState) -> zbus::Result<()> {
        let mut changed: HashMap<&str, OwnedValue> = HashMap::new();
        changed.insert(
            "PlaybackStatus",
            Str::from(state.playback_status.clone()).into(),
        );
        changed.insert("LoopStatus", Str::from(state.loop_status.clone()).into());
        changed.insert("Shuffle", state.shuffle.into());
        changed.insert("Volume", state.volume.into());
        changed.insert("Metadata", metadata(&state).into());
        changed.insert("CanGoNext", state.can_go_next.into());
        changed.insert("CanGoPrevious", state.can_go_previous.into());
        changed.insert("CanPlay", state.can_play.into());
        changed.insert("CanPause", state.can_pause.into());
        changed.insert("CanSeek", state.can_seek.into());
        *self.state.write().unwrap() = state;
        self.connection.emit_signal(
            None::<&str>,
            PATH,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(
                "org.mpris.MediaPlayer2.Player",
                changed,
                Vec::<String>::new(),
            ),
        )
    }

    pub fn seeked(&self, position: i64) -> zbus::Result<()> {
        self.connection.emit_signal(
            None::<&str>,
            PATH,
            "org.mpris.MediaPlayer2.Player",
            "Seeked",
            &(position,),
        )
    }
    /// Returns false when suppressed by the minimum interval.
    pub fn notify_track(&self, minimum_interval: Duration) -> zbus::Result<bool> {
        let mut last = self.notification.lock().unwrap();
        if last.1.is_some_and(|t| t.elapsed() < minimum_interval) {
            return Ok(false);
        }
        let state = self.state.read().unwrap().clone();
        let proxy = Proxy::new(
            &self.connection,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )?;
        let icon = state
            .cover
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let hints: HashMap<&str, OwnedValue> = HashMap::new();
        let id: u32 = proxy.call(
            "Notify",
            &(
                "Patina Player",
                last.0,
                icon,
                state.title,
                state.artists.join(", "),
                Vec::<String>::new(),
                hints,
                -1_i32,
            ),
        )?;
        *last = (id, Some(Instant::now()));
        Ok(true)
    }
}
/// Forward a CLI argument to the primary instance. An absent owner is returned as an error.
pub fn forward(command: &str) -> zbus::Result<()> {
    let command = command.strip_prefix("--").unwrap_or(command);
    let connection = Connection::session()?;
    let proxy = Proxy::new(
        &connection,
        INSTANCE_NAME,
        "/io/github/trevororbitsling/PatinaPlayer",
        APP_ID,
    )?;
    proxy.call("Dispatch", &(command,))
}
