use pp_desktop::{Command, Desktop, PlayerControl, PlayerState, desktop_settings, forward};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};
struct Control(mpsc::Sender<Command>);
impl PlayerControl for Control {
    fn command(&self, command: Command) {
        let _ = self.0.send(command);
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(arg) = std::env::args().nth(1) {
        forward(&arg)?;
        return Ok(());
    }
    println!("Portal settings: {:?}", desktop_settings());
    let (tx, rx) = mpsc::channel();
    let mut state = PlayerState {
        playback_status: "Playing".into(),
        title: "First track".into(),
        artists: vec!["Patina artist".into()],
        album: "Demo album".into(),
        cover: std::fs::canonicalize("app/src-tauri/icons/icon.png").ok(),
        length: 180_000_000,
        track_id: "/io/github/trevororbitsling/PatinaPlayer/track/1".try_into()?,
        can_go_next: true,
        can_go_previous: true,
        can_play: true,
        can_pause: true,
        can_seek: true,
        ..Default::default()
    };
    let desktop = Desktop::start(Arc::new(Control(tx)), state.clone())?;
    println!("Ready");
    if let Err(e) = desktop.notify_track(Duration::from_secs(1)) {
        eprintln!("Notification: {e}");
    }
    for command in rx {
        println!("Command: {command:?}");
        let track_changed = matches!(command, Command::Next | Command::Previous);
        match command {
            Command::PlayPause => {
                state.playback_status = if state.playback_status == "Playing" {
                    "Paused"
                } else {
                    "Playing"
                }
                .into()
            }
            Command::Play => state.playback_status = "Playing".into(),
            Command::Pause => state.playback_status = "Paused".into(),
            Command::Stop => state.playback_status = "Stopped".into(),
            Command::Next => {
                state.title = "Next track".into();
                state.track_id = "/io/github/trevororbitsling/PatinaPlayer/track/2".try_into()?;
            }
            Command::Previous => {
                state.title = "First track".into();
                state.track_id = "/io/github/trevororbitsling/PatinaPlayer/track/1".try_into()?;
            }
            Command::Seek(offset) => {
                state.position = state.position.saturating_add(offset).clamp(0, state.length);
                desktop.seeked(state.position)?;
            }
            Command::SetPosition(id, pos)
                if id == state.track_id && pos >= 0 && pos <= state.length =>
            {
                state.position = pos;
                desktop.seeked(pos)?;
            }
            Command::Volume(v) => state.volume = v,
            Command::Shuffle(v) => state.shuffle = v,
            Command::LoopStatus(v) => state.loop_status = v,
            _ => {}
        }
        desktop.update(state.clone())?;
        if track_changed {
            match desktop.notify_track(Duration::from_secs(1)) {
                Ok(sent) => println!("Track notification sent: {sent}"),
                Err(error) => eprintln!("Notification: {error}"),
            }
        }
    }
    Ok(())
}
