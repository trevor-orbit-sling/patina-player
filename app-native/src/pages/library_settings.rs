use crate::{Context, View, model};
use pp_app::{App, Failure, local::ScanState};
use pp_ui::{LocalMusic, MainWindow, MusicFolderRow, Shell};
use slint::ComponentHandle;
use std::path::PathBuf;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub fn refresh(app: &App, view: &View) {
    let active = app.local().is_active();
    let mut scanning = false;
    let mut total_tracks = 0;
    let mut activity = None;
    let count = super::albums::actions::count;
    let rows = app.local().folders().into_iter().map(|item| {
        let folder = item.folder;
        total_tracks += folder.tracks;
        let status = match item.state {
            ScanState::Idle => folder.last_scan.map_or_else(|| "Waiting to scan".into(), |stamp| {
                let when = OffsetDateTime::from_unix_timestamp(stamp).ok()
                    .and_then(|date| date.format(&Rfc3339).ok()).unwrap_or_default();
                let when = when.get(..16).unwrap_or(&when).replace('T', " ");
                let skipped = if folder.status.is_empty() { String::new() } else { format!(" · {}", folder.status) };
                format!("{} tracks{skipped} · Last scanned {when} UTC", count(folder.tracks as i64))
            }),
            ScanState::Cancelled => "Scan cancelled · Rescan to continue".into(),
            ScanState::Error(ref message) => message.clone(),
            ScanState::Scanning(progress) => {
                scanning = true;
                let status = if progress.total == 0 {
                    "Looking for music files…".into()
                } else if progress.checked == progress.total {
                    "Updating the library…".into()
                } else {
                    format!("Scanning {} of {} files…", count(progress.checked as i64), count(progress.total as i64))
                };
                activity = Some(status.clone());
                status
            }
        };
        MusicFolderRow {
            id: folder.id.to_string().into(),
            path: folder.path.to_string_lossy().as_ref().into(),
            status: status.into(),
            scanning: matches!(item.state, ScanState::Scanning(_)),
            failed: matches!(item.state, ScanState::Error(_)),
        }
    }).collect();
    view.update(move |ui| {
        let local = ui.global::<LocalMusic>();
        local.set_active(active);
        local.set_scanning(scanning);
        local.set_folders(model(rows));
        if active {
            let shell = ui.global::<Shell>();
            shell.set_status(activity.unwrap_or_else(|| format!("{} tracks on this computer", count(total_tracks as i64))).into());
            shell.set_sync_state(if scanning { "running" } else { "idle" }.into());
        }
    });
}

async fn add(app: &App, view: &View, path: PathBuf, onboarding: bool) {
    let result = app.local().add(path).await;
    let added = result.is_ok();
    view.update(move |ui| {
        let local = ui.global::<LocalMusic>();
        local.set_busy(false);
        match result {
            Ok(()) => {
                local.set_path("".into());
                local.set_feedback("".into());
                local.set_enter_path(false);
                if onboarding {
                    ui.global::<Shell>().set_step(2);
                }
            }
            Err(error) => {
                local.set_enter_path(true);
                local.set_feedback(error.message.into());
            }
        }
    });
    if added {
        super::onboarding::accounts(app, view).await;
    }
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let worker = ctx.clone();
    let weak = ui.as_weak();
    ui.global::<LocalMusic>().on_choose_folder(move |onboarding| {
        let Some(ui) = weak.upgrade() else { return };
        let local = ui.global::<LocalMusic>();
        if local.get_busy() { return }
        local.set_busy(true);
        local.set_feedback("".into());
        worker.submit(move |app, view| async move {
            match app.local().choose_folder().await {
                Ok(Some(path)) => add(&app, &view, path, onboarding).await,
                result => view.update(move |ui| {
                    let local = ui.global::<LocalMusic>();
                    local.set_busy(false);
                    if let Err(Failure { message, .. }) = result {
                        local.set_enter_path(true);
                        local.set_feedback(message.into());
                    }
                }),
            }
            Ok(())
        });
    });
    let worker = ctx.clone();
    let weak = ui.as_weak();
    ui.global::<LocalMusic>().on_add_path(move |path, onboarding| {
        let Some(ui) = weak.upgrade() else { return };
        let local = ui.global::<LocalMusic>();
        if local.get_busy() { return }
        local.set_busy(true);
        local.set_feedback("".into());
        let path = PathBuf::from(path.as_str());
        worker.submit(move |app, view| async move {
            add(&app, &view, path, onboarding).await;
            Ok(())
        });
    });
    let worker = ctx.clone();
    ui.global::<LocalMusic>().on_rescan(move |id| {
        let Ok(id) = id.parse() else { return };
        worker.submit(move |app, _| async move { app.local().rescan(id); Ok(()) });
    });
    let worker = ctx.clone();
    ui.global::<LocalMusic>().on_cancel(move |id| {
        let Ok(id) = id.parse() else { return };
        worker.submit(move |app, _| async move { app.local().cancel(id); Ok(()) });
    });
    let worker = ctx.clone();
    ui.global::<LocalMusic>().on_remove(move |id| {
        let Ok(id) = id.parse() else { return };
        worker.submit(move |app, view| async move {
            app.local().remove(id).await?;
            super::onboarding::accounts(&app, &view).await;
            if app.library().source_id().is_none() {
                view.update(|ui| ui.global::<Shell>().set_step(0));
            }
            crate::events::library(&app, &view).await
        });
    });
}
