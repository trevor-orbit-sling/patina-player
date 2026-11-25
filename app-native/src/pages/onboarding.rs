use crate::{Context, View, model};
use pp_app::{App, Failure, server::Credentials};
use pp_ui::{Connection, Entry, MainWindow, Shell};
use slint::ComponentHandle;

pub fn accounts(app: &App, view: &View) {
    let servers = app.server().list();
    view.update(move |ui| {
        let shell = ui.global::<Shell>();
        if let Some(s) = servers.iter().find(|s| s.active) {
            shell.set_server(s.name.as_str().into());
            shell.set_account(format!("{} · {}", s.username, s.url).into());
        }
        let rows = servers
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
        ui.global::<Connection>().set_servers(model(rows));
    });
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let submit = ctx.clone();
    let weak = ui.as_weak();
    ui.global::<Connection>().on_submit(move |save| {
        let Some(ui) = weak.upgrade() else { return };
        let c = ui.global::<Connection>();
        if c.get_busy() || (save && !c.get_tested()) {
            return;
        }
        let input = Credentials {
            id: None,
            name: String::new(),
            url: c.get_address().to_string(),
            username: c.get_username().to_string(),
            password: c.get_password().to_string(),
            allow_plain_http: c.get_http(),
            trusted_fingerprint: c.get_trust().then(|| c.get_fingerprint().to_string()),
            use_api_key: None,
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
                accounts(&app, &view);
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
    ui.global::<Connection>().on_choose(move |id| {
        let id = id.to_string();
        actions.submit(move |app, view| async move {
            app.server().set_active(id).await?;
            accounts(&app, &view);
            crate::events::library(&app, &view).await
        });
    });
    let actions = ctx.clone();
    ui.global::<Connection>().on_rename(move |name| {
        let name = name.to_string();
        actions.submit(move |app, view| async move {
            let active = app
                .server()
                .list()
                .into_iter()
                .find(|s| s.active)
                .ok_or_else(|| Failure::new("server", "No active server."))?;
            app.server().rename(active.id, name).await?;
            accounts(&app, &view);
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
