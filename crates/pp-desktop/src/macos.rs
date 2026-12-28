//! macOS: Now Playing, media keys and appearance settings.
use crate::{
    APP_ID, ColorScheme, Command, DesktopSettings, Error, NO_TRACK, PlayerControl, PlayerState,
    Result,
};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSColor, NSColorSpace, NSWorkspace};
use objc2_foundation::{NSUserDefaults, ns_string};
use playwire::{Capabilities, Event, MediaControls, PlaybackState, PlayerConfig, Repeat, Track};
use std::{
    ffi::OsStr,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

/// Media keys and Control Center. The crate moves its work to the main thread's event loop.
pub(crate) struct Panel {
    control: Arc<dyn PlayerControl>,
    track: Arc<Mutex<String>>,
    /// Exists only while a track is loaded, so an idle Patina leaves the media keys alone.
    controls: Option<MediaControls>,
}

fn micros(duration: Duration) -> i64 {
    i64::try_from(duration.as_micros()).unwrap_or(i64::MAX)
}

impl Panel {
    pub fn new(control: Arc<dyn PlayerControl>) -> Result<Self> {
        Ok(Self {
            control,
            track: Arc::new(Mutex::new(NO_TRACK.into())),
            controls: None,
        })
    }

    fn attach(&self) -> Result<MediaControls> {
        let control = self.control.clone();
        let track = self.track.clone();
        MediaControls::new(
            PlayerConfig::new("PatinaPlayer").desktop_entry(APP_ID),
            move |event| {
                control.command(match event {
                    Event::Play => Command::Play,
                    Event::Pause => Command::Pause,
                    Event::PlayPause => Command::PlayPause,
                    Event::Stop => Command::Stop,
                    Event::Next => Command::Next,
                    Event::Previous => Command::Previous,
                    Event::SeekTo(position) => {
                        Command::SetPosition(track.lock().unwrap().clone(), micros(position))
                    }
                    Event::SeekBy(seconds) => Command::Seek((seconds * 1_000_000.0) as i64),
                    Event::SetShuffle(on) => Command::Shuffle(on),
                    Event::SetRepeat(mode) => Command::LoopStatus(
                        match mode {
                            Repeat::Off => "None",
                            Repeat::One => "Track",
                            Repeat::All => "Playlist",
                        }
                        .into(),
                    ),
                    _ => return,
                });
            },
        )
        .map_err(Error::new)
    }

    pub fn publish(&mut self, state: &PlayerState) -> Result<()> {
        self.track.lock().unwrap().clone_from(&state.track_id);
        if state.track_id == NO_TRACK {
            self.controls = None;
            return Ok(());
        }
        if self.controls.is_none() {
            self.controls = Some(self.attach()?);
        }
        let length = |micros: i64| Duration::from_micros(micros.max(0).unsigned_abs());
        let snapshot = PlaybackState {
            track: Some(Track {
                id: state.track_id.clone(),
                title: state.title.clone(),
                artists: state.artists.clone(),
                album: state.album.clone(),
                artwork_url: state
                    .cover
                    .as_ref()
                    .and_then(|cover| url::Url::from_file_path(cover).ok())
                    .map(String::from)
                    .unwrap_or_default(),
                url: String::new(),
            }),
            playing: state.playback_status == "Playing",
            position: length(state.position),
            duration: (state.length > 0).then(|| length(state.length)),
            volume: state.volume,
            repeat: match state.loop_status.as_str() {
                "Track" => Repeat::One,
                "Playlist" => Repeat::All,
                _ => Repeat::Off,
            },
            shuffle: state.shuffle,
            capabilities: Capabilities {
                can_go_next: state.can_go_next,
                can_go_previous: state.can_go_previous,
                can_seek: state.can_seek,
            },
        };
        match &mut self.controls {
            Some(controls) => controls.set_state(&snapshot).map_err(Error::new),
            None => Ok(()),
        }
    }
}

/// The usual Mac order, on the left.
pub fn default_button_layout() -> &'static str {
    "close,minimize,maximize:"
}

pub fn desktop_settings() -> Result<DesktopSettings> {
    Ok(autoreleasepool(|_| {
        // The key is absent in light mode.
        let style =
            NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("AppleInterfaceStyle"));
        let accent = NSColor::controlAccentColor()
            .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
            .map(|c| (c.redComponent(), c.greenComponent(), c.blueComponent()));
        DesktopSettings {
            button_layout: Some(default_button_layout().into()),
            accent_color: accent,
            color_scheme: if style.is_some_and(|style| style.to_string() == "Dark") {
                ColorScheme::PreferDark
            } else {
                ColorScheme::PreferLight
            },
        }
    }))
}

/// Dropping the receiver stops the watcher at the next change. macOS only reports changes to
/// Objective-C observers, which need unsafe code, so this compares the settings instead.
pub fn watch_desktop_settings() -> Result<mpsc::Receiver<DesktopSettings>> {
    let mut last = desktop_settings()?;
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("patina-appearance".into())
        .spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(2));
                if let Ok(current) = desktop_settings()
                    && current != last
                {
                    last = current.clone();
                    if tx.send(current).is_err() {
                        break;
                    }
                }
            }
        })?;
    Ok(rx)
}

/// Whether "Reduce motion" is on in Accessibility settings.
pub fn reduced_motion() -> Option<bool> {
    Some(autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }))
}

/// Open a folder or web address in the program macOS chooses for it.
pub fn open(target: impl AsRef<OsStr>) -> Result<()> {
    std::process::Command::new("open").arg(target).spawn()?;
    Ok(())
}
