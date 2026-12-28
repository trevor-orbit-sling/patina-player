//! Windows 10 and 11: System Media Transport Controls and the shell's appearance settings.
use crate::{
    ColorScheme, Command, DesktopSettings, Error, NO_TRACK, PlayerControl, PlayerState, Result,
};
use std::{
    ffi::OsStr,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode, MediaPlaybackStatus,
        MediaPlaybackType, Playback::MediaPlayer, PlaybackPositionChangeRequestedEventArgs,
        ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Storage::{StorageFile, Streams::RandomAccessStreamReference},
    UI::ViewManagement::{UIColorType, UISettings},
    core::HSTRING,
};

/// Media keys and the now-playing panel.
///
/// The usual desktop route needs a window handle and an unsafe call. A `MediaPlayer` owns
/// controls of its own that need neither. It never plays anything here, and turning its command
/// manager off leaves the controls to us, as Microsoft documents for manual control.
pub(crate) struct Panel {
    _player: MediaPlayer,
    controls: SystemMediaTransportControls,
    track: Arc<Mutex<String>>,
    /// The details on show, so a position update does not reload the cover.
    shown: Option<Details>,
}

/// Track ID, title, artists, album and cover.
type Details = (String, String, Vec<String>, String, Option<PathBuf>);

/// WinRT counts time in units of 100 nanoseconds.
fn span(micros: i64) -> TimeSpan {
    TimeSpan {
        Duration: micros.max(0).saturating_mul(10),
    }
}

impl Panel {
    pub fn new(control: Arc<dyn PlayerControl>) -> Result<Self> {
        let player = MediaPlayer::new()?;
        // Windows 10 before version 1607 has no command manager, and so nothing to turn off.
        if let Ok(manager) = player.CommandManager() {
            manager.SetIsEnabled(false)?;
        }
        let controls = player.SystemMediaTransportControls()?;
        controls.SetIsEnabled(false)?;
        let track = Arc::new(Mutex::new(NO_TRACK.to_owned()));

        let owner = control.clone();
        controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            type Button = SystemMediaTransportControlsButton;
            owner.command(match args.ok()?.Button()? {
                Button::Play => Command::Play,
                Button::Pause => Command::Pause,
                Button::Stop => Command::Stop,
                Button::Next => Command::Next,
                Button::Previous => Command::Previous,
                _ => return Ok(()),
            });
            Ok(())
        }))?;

        let owner = control.clone();
        let current = track.clone();
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            PlaybackPositionChangeRequestedEventArgs,
        >::new(move |_, args| {
            let position = args.ok()?.RequestedPlaybackPosition()?.Duration / 10;
            let track = current.lock().unwrap().clone();
            owner.command(Command::SetPosition(track, position));
            Ok(())
        }))?;

        let owner = control.clone();
        controls.ShuffleEnabledChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            ShuffleEnabledChangeRequestedEventArgs,
        >::new(move |_, args| {
            owner.command(Command::Shuffle(args.ok()?.RequestedShuffleEnabled()?));
            Ok(())
        }))?;

        controls.AutoRepeatModeChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            AutoRepeatModeChangeRequestedEventArgs,
        >::new(move |_, args| {
            let mode = match args.ok()?.RequestedAutoRepeatMode()? {
                MediaPlaybackAutoRepeatMode::Track => "Track",
                MediaPlaybackAutoRepeatMode::List => "Playlist",
                _ => "None",
            };
            control.command(Command::LoopStatus(mode.into()));
            Ok(())
        }))?;

        Ok(Self {
            _player: player,
            controls,
            track,
            shown: None,
        })
    }

    pub fn publish(&mut self, state: &PlayerState) -> Result<()> {
        let controls = &self.controls;
        self.track.lock().unwrap().clone_from(&state.track_id);
        if state.track_id == NO_TRACK {
            self.shown = None;
            controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            controls.DisplayUpdater()?.ClearAll()?;
            controls.SetIsEnabled(false)?;
            return Ok(());
        }
        controls.SetIsEnabled(true)?;
        controls.SetIsPlayEnabled(state.can_play)?;
        controls.SetIsPauseEnabled(state.can_pause)?;
        controls.SetIsStopEnabled(state.can_pause)?;
        controls.SetIsNextEnabled(state.can_go_next)?;
        controls.SetIsPreviousEnabled(state.can_go_previous)?;
        controls.SetShuffleEnabled(state.shuffle)?;
        controls.SetAutoRepeatMode(match state.loop_status.as_str() {
            "Track" => MediaPlaybackAutoRepeatMode::Track,
            "Playlist" => MediaPlaybackAutoRepeatMode::List,
            _ => MediaPlaybackAutoRepeatMode::None,
        })?;
        controls.SetPlaybackStatus(match state.playback_status.as_str() {
            "Playing" => MediaPlaybackStatus::Playing,
            "Paused" => MediaPlaybackStatus::Paused,
            _ => MediaPlaybackStatus::Stopped,
        })?;

        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        let length = span(state.length);
        timeline.SetStartTime(span(0))?;
        timeline.SetMinSeekTime(span(0))?;
        timeline.SetEndTime(length)?;
        timeline.SetMaxSeekTime(if state.can_seek { length } else { span(0) })?;
        timeline.SetPosition(span(state.position.min(state.length)))?;
        controls.UpdateTimelineProperties(&timeline)?;

        let details: Details = (
            state.track_id.clone(),
            state.title.clone(),
            state.artists.clone(),
            state.album.clone(),
            state.cover.clone(),
        );
        if self.shown.as_ref() != Some(&details) {
            self.show(state)?;
            self.shown = Some(details);
        }
        Ok(())
    }

    fn show(&self, state: &PlayerState) -> Result<()> {
        let display = self.controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        // Matches the ID the installer puts on the Start menu shortcut, which supplies the
        // name and icon in the panel.
        display.SetAppMediaId(&HSTRING::from(crate::APP_ID))?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(state.title.as_str()))?;
        music.SetArtist(&HSTRING::from(state.artists.join(", ")))?;
        music.SetAlbumTitle(&HSTRING::from(state.album.as_str()))?;
        if let Some(cover) = &state.cover {
            // The track is worth showing even when its cover cannot be read.
            let thumbnail = StorageFile::GetFileFromPathAsync(&HSTRING::from(cover.as_path()))
                .and_then(|file| file.join())
                .and_then(|file| RandomAccessStreamReference::CreateFromFile(&file));
            match thumbnail {
                Ok(thumbnail) => display.SetThumbnail(&thumbnail)?,
                Err(error) => tracing::debug!(%error, "cover for the media panel"),
            }
        }
        display.Update()?;
        Ok(())
    }
}

/// The usual Windows order, on the right.
pub fn default_button_layout() -> &'static str {
    ":minimize,maximize,close"
}

fn read(settings: &UISettings) -> Result<DesktopSettings> {
    let text = settings.GetColorValue(UIColorType::Foreground)?;
    let accent = settings.GetColorValue(UIColorType::Accent)?;
    // Microsoft's test for dark mode: the text colour is light.
    let light_text = 5 * u32::from(text.G) + 2 * u32::from(text.R) + u32::from(text.B) > 8 * 128;
    let channel = |value: u8| f64::from(value) / 255.0;
    Ok(DesktopSettings {
        button_layout: Some(default_button_layout().into()),
        accent_color: Some((channel(accent.R), channel(accent.G), channel(accent.B))),
        color_scheme: if light_text {
            ColorScheme::PreferDark
        } else {
            ColorScheme::PreferLight
        },
    })
}

pub fn desktop_settings() -> Result<DesktopSettings> {
    read(&UISettings::new()?)
}

/// Subscribe before returning so changes after this call cannot be missed. Dropping the
/// receiver stops the watcher at the next change.
pub fn watch_desktop_settings() -> Result<mpsc::Receiver<DesktopSettings>> {
    let settings = UISettings::new()?;
    let (changed, changes) = mpsc::channel();
    settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
        let _ = changed.send(());
        Ok(())
    }))?;
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("patina-appearance".into())
        .spawn(move || {
            // Windows reports one change several times. The object must outlive the subscription.
            while changes.recv().is_ok() {
                thread::sleep(Duration::from_millis(100));
                while changes.try_recv().is_ok() {}
                if let Ok(current) = read(&settings)
                    && tx.send(current).is_err()
                {
                    break;
                }
            }
        })?;
    Ok(rx)
}

/// Whether "Animation effects" is off in Windows. None when it cannot be read.
pub fn reduced_motion() -> Option<bool> {
    let settings = UISettings::new().ok()?;
    settings.AnimationsEnabled().ok().map(|enabled| !enabled)
}

/// Open a folder or web address in the program Windows chooses for it.
pub fn open(target: impl AsRef<OsStr>) -> Result<()> {
    opener::open(target).map_err(Error::new)
}
