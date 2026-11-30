use crate::{Context, View, model};
use pp_app::{App, server::Credentials};
use pp_ui::{Connection, Entry, MainWindow, PlayOnModel, ServerRequestRow, Shell};
use slint::ComponentHandle;

pub async fn accounts(app: &App, view: &View) {
    let servers = app.server().list();
    let selected = app.library().source_id().unwrap_or_default();
    let local = app.local().is_active();
    let has_folders = app.local().has_folders();
    super::library_settings::refresh(app, view);
    let active = servers.iter().find(|s| s.active);
    let permissions = match active {
        Some(s) => app.server().writes(s.id.clone()).await.ok(),
        None => None,
    };
    let google_standard = app.cast().requires_google_standard();
    view.update(move |ui| {
        ui.global::<PlayOnModel>().set_requires_google_standard(google_standard);
        let shell = ui.global::<Shell>();
        let connection = ui.global::<Connection>();
        connection.set_active_id(selected.into());
        connection.set_permissions(model(
            permissions
                .map(|w| vec![w.scrobble, w.favourites, w.playlists, w.play_queue])
                .unwrap_or_default(),
        ));
        if local {
            shell.set_server("This computer".into());
            shell.set_last_sync("".into());
            shell.set_account("Music folders".into());
        } else if let Some(s) = servers.iter().find(|s| s.active) {
            shell.set_server(s.name.as_str().into());
            shell.set_last_sync(s.last_synced_at.as_deref().unwrap_or("").into());
            shell.set_account(format!("{} · {}", s.username, s.url).into());
        }
        let rows: Vec<_> = servers
            .into_iter()
            .map(|s| Entry {
                id: s.id.into(),
                title: s.name.into(),
                detail: format!(
                    "{}{} · {}",
                    if s.active { "In use · " } else { "" },
                    s.username,
                    s.url
                )
                .into(),
            })
            .collect();
        let mut sources = rows.clone();
        if has_folders {
            sources.push(Entry {
                id: "local:".into(),
                title: "This computer".into(),
                detail: "Music folders".into(),
            });
        }
        connection.set_servers(model(rows));
        connection.set_sources(model(sources));
    });
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let activity = ctx.clone();
    let window = ui.as_weak();
    ui.global::<Connection>().on_refresh_activity(move || {
        let Some(ui) = window.upgrade() else { return };
        let account = ui.global::<Connection>().get_active_id().to_string();
        activity.submit(move |app, view| async move {
            let snapshot = app.server().recent_activity(&account).await;
            view.update(move |ui| {
                let c = ui.global::<Connection>();
                if c.get_active_id() != account {
                    return;
                }
                let count = super::albums::actions::counted;
                c.set_activity_summary(
                    format!(
                        "{} · {} · avg {} ms",
                        count(snapshot.requests as i64, "request", "requests"),
                        count(snapshot.errors as i64, "error", "errors"),
                        snapshot.average_ms
                    )
                    .into(),
                );
                c.set_activity(model(
                    snapshot
                        .rows
                        .into_iter()
                        .map(|r| ServerRequestRow {
                            age: if r.age_secs == 0 {
                                "Just now".into()
                            } else {
                                format!("{}s ago", r.age_secs).into()
                            },
                            operation: r.operation.into(),
                            ok: r.ok,
                            duration: format!("{} ms", r.duration_ms).into(),
                        })
                        .collect(),
                ));
                c.set_activity_account(account.into());
            });
            Ok(())
        });
    });
    let submit = ctx.clone();
    let weak = ui.as_weak();
    ui.global::<Connection>().on_submit(move |save| {
        let Some(ui) = weak.upgrade() else { return };
        let c = ui.global::<Connection>();
        if c.get_busy() || (save && !c.get_tested()) {
            return;
        }
        let input = Credentials {
            id: (!c.get_edit_id().is_empty()).then(|| c.get_edit_id().to_string()),
            name: if c.get_edit_id().is_empty() {
                String::new()
            } else {
                ui.global::<Shell>().get_server().to_string()
            },
            url: c.get_address().to_string(),
            username: c.get_username().to_string(),
            password: c.get_password().to_string(),
            allow_plain_http: c.get_http(),
            trusted_fingerprint: c.get_trust().then(|| c.get_fingerprint().to_string()),
            use_api_key: Some(c.get_api_key()),
        };
        let onboarding = ui.global::<Shell>().get_step() >= 0;
        c.set_busy(true);
        c.set_feedback("Checking the connection…".into());
        submit.submit(move |app, view| async move {
            let result = if save {
                app.server().save(input).await.map(|s| s.probe)
            } else {
                app.server().test(input).await
            };
            let saved = save && result.is_ok();
            view.update(move |ui| {
                let c = ui.global::<Connection>();
                c.set_busy(false);
                match result {
                    Ok(info) => {
                        c.set_error_code("".into());
                        c.set_tested(true);
                        c.set_feedback(
                            format!(
                                "{} {} · {} extensions",
                                info.server_type.as_deref().unwrap_or("Subsonic"),
                                info.server_version.unwrap_or(info.api_version),
                                info.extensions.len()
                            )
                            .into(),
                        );
                        if save {
                            c.invoke_reset();
                            c.set_editing(false);
                            if onboarding {
                                ui.global::<Shell>().set_step(2);
                            }
                        }
                    }
                    Err(e) => {
                        c.set_tested(false);
                        c.set_feedback(e.message.into());
                        c.set_error_code(e.code.into());
                        c.set_fingerprint(e.fingerprint.unwrap_or_default().into());
                        c.set_trust(false);
                    }
                }
            });
            if saved {
                accounts(&app, &view).await;
                if onboarding {
                    app.settings()
                        .set("native.onboarding".into(), true.into())
                        .await?;
                }
            }
            Ok(())
        });
    });
    let actions = ctx.clone();
    ui.global::<Shell>()
        .on_sync(move || actions.submit(|app, _| async move { app.library().sync().await }));
    let actions = ctx.clone();
    ui.global::<Shell>().on_finish(move || {
        actions.submit(|app, view| async move {
            app.settings()
                .set("native.onboarding".into(), false.into())
                .await?;
            view.update(|ui| {
                ui.global::<Shell>().set_step(-1);
                ui.global::<Shell>()
                    .invoke_navigate("Home".into(), "".into());
            });
            Ok(())
        })
    });
}
