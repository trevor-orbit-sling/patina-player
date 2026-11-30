use crate::{Context, View, model};
use pp_app::{
    Failure,
    player::Status,
    cast::{Device, DeviceKind, Pairing, Protocol, SnapcastSettings, TvScreen, device_key},
};
use pp_ui::{MainWindow, PlayOnModel, ReceiverKind, ReceiverRow, Shell};
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

fn key(device: &Device) -> String {
    device_key(device)
}

pub fn state(view: &View, state: &pp_app::player::PlayerState) {
    let device = state.renderer.clone();
    let pairing = state.receiver_pairing.clone();
    let waiting = state.receiver_waiting;
    let status = state.status;
    let buffering = state.receiver_buffering;
    let needs_reload = state.receiver_needs_reload;
    view.update(move |ui| {
        let model = ui.global::<PlayOnModel>();
        model.set_selected_id(device.as_ref().map(key).unwrap_or_default().into());
        model.set_waiting(waiting);
        model.set_playing(status == Status::Playing);
        model.set_needs_reload(needs_reload);
        model.set_pairing_status(match &pairing {
            Some(Pairing::Code(_)) => "Waiting for pairing",
            Some(Pairing::Paired) => "Paired · Waiting for input approval",
            Some(Pairing::Connected) => "Connected",
            None => "",
        }.into());
        model.set_pairing_code(match pairing {
            Some(Pairing::Code(code)) => code.into(),
            _ => "".into(),
        });
        model.set_playback_detail(if needs_reload {
            "Ready to retry"
        } else if buffering {
            "Buffering…"
        } else {
            match status {
                Status::Playing => "Playing",
                Status::Paused => "Paused",
                Status::Stopped => "Connected",
            }
        }.into());
        model.set_selected_name(device.map(|d| d.name).unwrap_or_default().into());
    });
}

async fn refresh(app: &pp_app::App, view: &View, cache: &Mutex<Vec<Device>>) {
    let mut found = app.cast().discover().await;
    let settings = app.cast().settings();
    found.retain(|device| settings.sendspin_experimental || device.protocol != Protocol::Sendspin);
    for device in settings.remembered.iter().cloned().chain(app.cast().current()) {
        if device.protocol == Protocol::Sendspin && !settings.sendspin_experimental {
            continue;
        }
        if !found.iter().any(|known| key(known) == key(&device)) {
            found.push(device);
        }
    }
    let rows = found.iter().map(|device| ReceiverRow {
        id: key(device).into(),
        title: device.name.clone().into(),
        protocol: match device.protocol {
            Protocol::GoogleCast => "Google Cast",
            Protocol::Sendspin => "Sendspin",
            Protocol::Snapcast => "Snapcast",
        }.into(),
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
        remembered: settings.remembered.iter().any(|saved| key(saved) == key(device)),
        paired: matches!(app.cast().pairing(device), Some(Pairing::Paired | Pairing::Connected)),
    }).collect();
    *cache.lock().expect("receiver cache") = found;
    view.update(move |ui| {
        let picker = ui.global::<PlayOnModel>();
        picker.set_devices(model(rows));
        picker.set_sendspin_experimental(settings.sendspin_experimental);
        picker.set_searching(false);
        picker.set_default_output(if !settings.sendspin_experimental && settings.default_output.starts_with("Sendspin:") {
            "".into()
        } else {
            settings.default_output.into()
        });
        picker.set_snapcast_server(settings.snapcast.server.into());
        picker.set_snapcast_source(settings.snapcast.source.into());
        picker.set_snapcast_stream(settings.snapcast.stream.into());
        picker.set_snapcast_rate(match settings.snapcast.rate { 44100 => 0, 96000 => 2, _ => 1 });
        picker.set_snapcast_channels(if settings.snapcast.channels == 1 { 0 } else { 1 });
    });
}

fn receiver(devices: &Mutex<Vec<Device>>, id: &str) -> Option<Device> {
    devices.lock().expect("receiver cache").iter().find(|device| key(device) == id).cloned()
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
        let sendspin = app.cast().settings().sendspin_experimental;
        view.update(move |ui| {
            let model = ui.global::<PlayOnModel>();
            model.set_tv_screen(screen);
            model.set_sendspin_experimental(sendspin);
        });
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
    ui.global::<PlayOnModel>().on_set_sendspin_experimental(move |enabled| {
        let discovered = discovered.clone();
        commands.submit(move |app, view| async move {
            let result = app.cast().set_sendspin_experimental(enabled).await;
            refresh(&app, &view, &discovered).await;
            result
        });
    });
    let discovered = devices.clone();
    let commands = ctx.clone();
    ui.global::<PlayOnModel>().on_discover(move || {
        let discovered = discovered.clone();
        commands.submit(move |app, view| async move {
            // Discovery has its own deadline and must not stall the transport command queue.
            tokio::spawn(async move {
                refresh(&app, &view, &discovered).await;
            });
            Ok(())
        });
    });
    let commands = ctx.clone();
    let known = devices.clone();
    ui.global::<PlayOnModel>().on_default_device(move |id| {
        let device = receiver(&known, id.as_str());
        let known = known.clone();
        commands.submit(move |app, view| async move {
            app.cast().default_output(device).await?;
            refresh(&app, &view, &known).await;
            Ok(())
        });
    });
    let commands = ctx.clone();
    let known = devices.clone();
    ui.global::<PlayOnModel>().on_forget_device(move |id| {
        let device = receiver(&known, id.as_str());
        let known = known.clone();
        commands.submit(move |app, view| async move {
            if let Some(device) = device {
                app.cast().forget_device(device).await?;
                refresh(&app, &view, &known).await;
            }
            Ok(())
        });
    });
    let commands = ctx.clone();
    let known = devices.clone();
    ui.global::<PlayOnModel>().on_forget_pairing(move |id| {
        let device = receiver(&known, id.as_str());
        let known = known.clone();
        commands.submit(move |app, view| async move {
            if let Some(device) = device {
                app.cast().forget_pairing(device).await?;
                refresh(&app, &view, &known).await;
            }
            Ok(())
        });
    });
    let commands = ctx.clone();
    let known = devices.clone();
    ui.global::<PlayOnModel>().on_open_music_assistant(move |id| {
        let device = receiver(&known, id.as_str());
        commands.submit(move |app, _| async move {
            if let Some(device) = device { app.cast().open_music_assistant(&device)?; }
            Ok(())
        });
    });
    let commands = ctx.clone();
    let known = devices.clone();
    ui.global::<PlayOnModel>().on_manual_device(move |protocol, address| {
        let address = address.to_string();
        let known = known.clone();
        commands.submit(move |app, view| async move {
            let protocol = match protocol { 1 => Protocol::Sendspin, 2 => Protocol::Snapcast, _ => Protocol::GoogleCast };
            app.cast().add_manual(protocol, &address).await?;
            refresh(&app, &view, &known).await;
            Ok(())
        });
    });
    let commands = ctx.clone();
    let known = devices.clone();
    ui.global::<PlayOnModel>().on_save_snapcast(move |server, source, stream, rate, channels| {
        let settings = SnapcastSettings {
            server: server.to_string(), source: source.to_string(), stream: stream.to_string(),
            rate: match rate { 0 => 44_100, 2 => 96_000, _ => 48_000 },
            channels: if channels == 0 { 1 } else { 2 },
        };
        let known = known.clone();
        commands.submit(move |app, view| async move {
            app.cast().set_snapcast(settings).await?;
            refresh(&app, &view, &known).await;
            Ok(())
        });
    });
    let commands = ctx.clone();
    ui.global::<PlayOnModel>().on_retry_track(move || {
        commands.submit(|app, _| async move { app.player().play().await });
    });
    let commands = ctx.clone();
    ui.global::<PlayOnModel>().on_stop_casting(move || {
        commands.submit(|app, view| async move {
            tokio::spawn(async move {
                let result = app.cast().stop_casting().await;
                view.update(move |ui| {
                    let model = ui.global::<PlayOnModel>();
                    model.set_switching(false);
                    match result {
                        Ok(()) => model.set_completed(model.get_completed().wrapping_add(1)),
                        Err(error) => {
                            let message = slint::SharedString::from(error.message);
                            ui.global::<Shell>().set_notice(message.clone());
                            model.set_error(message);
                        }

                    }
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
            let device = receiver(&devices, &id);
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
