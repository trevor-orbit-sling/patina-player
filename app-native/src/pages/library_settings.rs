use crate::{Context, View, model};
use pp_app::{App, Failure, local::ScanState};
use pp_ui::{LocalMusic, MainWindow, MusicFolderRow, Shell};
use slint::{ComponentHandle, Model, VecModel};
use std::{
    borrow::Cow,
    path::{MAIN_SEPARATOR, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use super::albums::actions::{count, counted};
use pp_app::desktop::home_dir;

/// Windows stores folders in a long form such as `\\?\UNC\server\share`. Show the usual one.
fn usual_form(path: &str) -> String {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    }
}

/// For display only. Scans and settings need the folder exactly as it is stored.
fn shown_path(path: &Path) -> Cow<'_, Path> {
    if cfg!(windows) {
        PathBuf::from(usual_form(&path.to_string_lossy())).into()
    } else {
        path.into()
    }
}

fn display_path(path: &Path, home: Option<&Path>) -> (String, String) {
    let path = shown_path(path);
    let path = path.as_ref();
    let short;
    let shown = if let Some(relative) = home.and_then(|home| path.strip_prefix(home).ok()) {
        short = Path::new("~").join(relative);
        short.as_path()
    } else {
        path
    };
    let Some(name) = shown.file_name() else {
        return (String::new(), shown.to_string_lossy().into_owned());
    };
    let mut parent = shown.parent().unwrap_or(Path::new("")).to_string_lossy().into_owned();
    if !parent.is_empty() && !parent.ends_with(MAIN_SEPARATOR) {
        parent.push(MAIN_SEPARATOR);
    }
    (parent, name.to_string_lossy().into_owned())
}

fn input_path(path: &Path, home: Option<&Path>) -> PathBuf {
    if let Some(home) = home
        && let Ok(relative) = path.strip_prefix("~")
    {
        return home.join(relative);
    }
    path.to_owned()
}

fn scanned_ago(stamp: i64, now: i64) -> String {
    let elapsed = now.saturating_sub(stamp);
    for (seconds, single, plural) in [
        (604_800, "week", "weeks"),
        (86_400, "day", "days"),
        (3_600, "hour", "hours"),
        (60, "minute", "minutes"),
    ] {
        if elapsed >= seconds {
            return format!("Scanned {} ago", counted(elapsed / seconds, single, plural));
        }
    }
    "Scanned just now".into()
}

pub fn refresh(app: &App, view: &View) {
    let active = app.local().is_active();
    let home = home_dir();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64);
    let mut total_tracks = 0;
    let mut activity = None;
    let rows: Vec<_> = app.local().folders().into_iter().map(|item| {
        let folder = item.folder;
        total_tracks += folder.tracks;
        let mut fraction = -1.0;
        let status = match &item.state {
            ScanState::Idle => match folder.last_scan {
                Some(stamp) => {
                    let tracks = counted(folder.tracks as i64, "track", "tracks");
                    let age = scanned_ago(stamp, now);
                    if folder.status.is_empty() {
                        format!("{age} · {tracks}")
                    } else {
                        format!("{age} · {tracks} · {}", folder.status)
                    }
                }
                None => "Waiting to scan".into(),
            },
            ScanState::Cancelled => "Scan cancelled · Rescan to continue".into(),
            ScanState::Error(message) => message.clone(),
            ScanState::Scanning(progress) => {
                if progress.total > 0 {
                    fraction = progress.checked as f32 / progress.total as f32;
                }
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
        let (parent, name) = display_path(&folder.path, home.as_deref());
        MusicFolderRow {
            id: folder.id.to_string().into(),
            path: shown_path(&folder.path).to_string_lossy().as_ref().into(),
            parent: parent.into(),
            name: name.into(),
            status: status.into(),
            scanning: matches!(item.state, ScanState::Scanning(_)),
            progress: fraction,
            failed: matches!(item.state, ScanState::Error(_)),
        }
    }).collect();
    view.update(move |ui| {
        let local = ui.global::<LocalMusic>();
        local.set_active(active);
        let scanning = activity.is_some();
        local.set_scanning(scanning);
        // Keep the delegates and their keyboard focus across scan ticks and clock refreshes.
        let previous = local.get_folders();
        if let Some(previous) = previous.as_any().downcast_ref::<VecModel<MusicFolderRow>>()
            && previous.row_count() == rows.len()
            && previous.iter().zip(&rows).all(|(old, new)| old.id == new.id)
        {
            for (index, (old, new)) in previous.iter().zip(rows).enumerate() {
                if old != new {
                    previous.set_row_data(index, new);
                }
            }
        } else {
            local.set_folders(model(rows));
        }
        if active {
            let shell = ui.global::<Shell>();
            shell.set_status(activity.unwrap_or_else(|| format!("{} on this computer", counted(total_tracks as i64, "track", "tracks"))).into());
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
    ui.global::<LocalMusic>().on_refresh_times(move || {
        worker.submit(|app, view| async move {
            refresh(&app, &view);
            Ok(())
        });
    });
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
        let path = input_path(Path::new(path.as_str()), home_dir().as_deref());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_relative_scan_times_and_singular_units() {
        assert_eq!(scanned_ago(120, 100), "Scanned just now");
        assert_eq!(scanned_ago(0, 59), "Scanned just now");
        assert_eq!(scanned_ago(0, 60), "Scanned 1 minute ago");
        assert_eq!(scanned_ago(0, 120), "Scanned 2 minutes ago");
        assert_eq!(scanned_ago(0, 3_600), "Scanned 1 hour ago");
        assert_eq!(scanned_ago(0, 172_800), "Scanned 2 days ago");
    }

    #[test]
    fn shows_windows_folders_in_their_usual_form() {
        assert_eq!(usual_form(r"\\?\UNC\nas\music"), r"\\nas\music");
        assert_eq!(usual_form(r"\\?\D:\Music"), r"D:\Music");
        assert_eq!(usual_form(r"D:\Music"), r"D:\Music");
    }

    #[cfg(windows)]
    #[test]
    fn abbreviates_windows_folders_inside_home() {
        let home = Some(Path::new(r"C:\Users\listener"));
        assert_eq!(display_path(Path::new(r"C:\Users\listener\Music"), home), (r"~\".into(), "Music".into()));
        assert_eq!(display_path(Path::new(r"D:\Music\Live"), home), (r"D:\Music\".into(), "Live".into()));
        assert_eq!(input_path(Path::new(r"~\Music"), home), Path::new(r"C:\Users\listener\Music"));
    }

    #[cfg(unix)]
    #[test]
    fn abbreviates_only_paths_inside_home_and_accepts_them_in_the_path_form() {
        let home = Some(Path::new("/home/listener"));
        assert_eq!(display_path(Path::new("/home/listener/Music"), home), ("~/".into(), "Music".into()));
        assert_eq!(display_path(Path::new("/home/listener"), home), ("".into(), "~".into()));
        assert_eq!(display_path(Path::new("/home/listener-archive/Music"), home), ("/home/listener-archive/".into(), "Music".into()));
        assert_eq!(display_path(Path::new("/"), home), ("".into(), "/".into()));
        assert_eq!(input_path(Path::new("~/Music"), home), Path::new("/home/listener/Music"));
        assert_eq!(input_path(Path::new("~other/Music"), home), Path::new("~other/Music"));
    }
}
