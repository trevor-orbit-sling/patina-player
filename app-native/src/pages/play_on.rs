use crate::{Context, View, model};
use pp_app::{
    Failure,
    cast::{Device, Protocol},
};
use pp_ui::{MainWindow, PlayOnModel, ReceiverRow};
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

fn key(device: &Device) -> String {
    format!("{:?}:{}", device.protocol, device.id)
}

pub fn state(view: &View, device: Option<Device>, waiting: bool) {
    view.update(move |ui| {
        let model = ui.global::<PlayOnModel>();
        model.set_selected_id(device.as_ref().map(key).unwrap_or_default().into());
        model.set_waiting(waiting);
        model.set_selected_name(device.map(|d| d.name).unwrap_or_default().into());
    });
}

pub fn install(ui: &MainWindow, ctx: &Context) {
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
                        detail: match device.protocol {
                            Protocol::GoogleCast => "Google Cast",
                            Protocol::Sendspin => "Sendspin (experimental)",
                            Protocol::Snapcast => "Snapcast",
                        }
                        .into(),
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
