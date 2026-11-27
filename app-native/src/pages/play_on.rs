use crate::{Context, View, model};
use pp_app::{
    Failure,
    player::Status,
    cast::{Device, DeviceKind, Protocol, TvScreen},
};
use pp_ui::{MainWindow, PlayOnModel, ReceiverKind, ReceiverRow};
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

fn key(device: &Device) -> String {
    format!("{:?}:{}", device.protocol, device.id)
}

pub fn state(view: &View, device: Option<Device>, waiting: bool, status: Status) {
    view.update(move |ui| {
        let model = ui.global::<PlayOnModel>();
        model.set_selected_id(device.as_ref().map(key).unwrap_or_default().into());
        model.set_waiting(waiting);
        model.set_playing(status == Status::Playing);
        model.set_playback_detail(match status {
            Status::Playing => "Playing",
            Status::Paused => "Paused",
            Status::Stopped => "Connected",
        }.into());
        model.set_selected_name(device.map(|d| d.name).unwrap_or_default().into());
    });
}

fn screen_index(screen: TvScreen) -> i32 {
    match screen {
        TvScreen::Patina => 0,
        TvScreen::Lyrics => 1,
        TvScreen::Google => 2,
    }
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    ctx.submit(|app, view| async move {
        let screen = screen_index(app.cast().tv_screen());
        view.update(move |ui| ui.global::<PlayOnModel>().set_tv_screen(screen));
        Ok(())
    });
    let commands = ctx.clone();
    ui.global::<PlayOnModel>().on_set_tv_screen(move |index| {
        let screen = match index {
            1 => TvScreen::Lyrics,
            2 => TvScreen::Google,
            _ => TvScreen::Patina,
        };
        commands.submit(move |app, view| async move {
            let result = app.cast().set_tv_screen(screen).await;
            if result.is_err() {
                let previous = screen_index(app.cast().tv_screen());
                view.update(move |ui| ui.global::<PlayOnModel>().set_tv_screen(previous));
            }
            result
        });
    });
    let devices = Arc::new(Mutex::new(Vec::<Device>::new()));
    let discovered = devices.clone();
    let commands = ctx.clone();
    ui.global::<PlayOnModel>().on_discover(move || {
        let discovered = discovered.clone();
        commands.submit(move |app, view| async move {
            // Discovery has its own deadline and must not stall the transport command queue.
            tokio::spawn(async move {
                let mut found = app.cast().discover().await;
                if let Some(current) = app.cast().current()
                    && !found.iter().any(|device| key(device) == key(&current))
                {
                    found.push(current);
                }
                let rows = found
                    .iter()
                    .map(|device| ReceiverRow {
                        id: key(device).into(),
                        title: device.name.clone().into(),
                        detail: match (device.protocol, device.kind) {
                            (Protocol::GoogleCast, DeviceKind::Tv) => "Google Cast · TV",
                            (Protocol::GoogleCast, DeviceKind::SpeakerGroup) => "Google Cast · Speaker group",
                            (Protocol::GoogleCast, _) => "Google Cast · Speaker",
                            (Protocol::Sendspin, DeviceKind::MusicAssistant) => "Sendspin · Music Assistant · Experimental",
                            (Protocol::Sendspin, _) => "Sendspin · Experimental",
                            (Protocol::Snapcast, _) => "Snapcast · Multiroom",
                        }.into(),
                        kind: match device.kind {
                            DeviceKind::Tv => ReceiverKind::Tv,
                            DeviceKind::SpeakerGroup => ReceiverKind::SpeakerGroup,
                            DeviceKind::Multiroom => ReceiverKind::Multiroom,
                            _ => ReceiverKind::Speaker,
                        },
                    })
                    .collect();
                *discovered.lock().expect("receiver cache") = found;
                view.update(move |ui| {
                    let picker = ui.global::<PlayOnModel>();
                    picker.set_devices(model(rows));
                    picker.set_searching(false);
                });
            });
            Ok(())
        });
    });
    let commands = ctx.clone();
    ui.global::<PlayOnModel>().on_select(move |id| {
        let id = id.to_string();
        let devices = devices.clone();
        commands.submit(move |app, view| async move {
            let device = devices
                .lock()
                .expect("receiver cache")
                .iter()
                .find(|device| key(device) == id)
                .cloned();
            tokio::spawn(async move {
                let result = if id.is_empty() {
                    app.cast().local().await
                } else if let Some(device) = device {
                    app.cast().select(device).await
                } else {
                    Err(Failure::new(
                        "play-on",
                        "The receiver is gone. Refresh devices to try again.",
                    ))
                };
                let waiting = app.player().state().receiver_waiting;
                view.update(move |ui| {
                    let picker = ui.global::<PlayOnModel>();
                    picker.set_switching(false);
                    picker.set_failed_id(if result.is_err() { id.into() } else { "".into() });
                    match result {
                        Ok(()) => {
                            picker.set_error("".into());
                            if !waiting {
                                picker.set_completed(picker.get_completed().wrapping_add(1));
                            }
                        }
                        Err(error) => picker.set_error(error.message.into()),
                    }
                });
            });
            Ok(())
        });
    });
}
