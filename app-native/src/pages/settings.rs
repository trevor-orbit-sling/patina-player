use crate::{Context, pages::onboarding::accounts};
use pp_ui::{Connection, MainWindow, Shell};
use slint::ComponentHandle;

pub fn install(ui: &MainWindow, ctx: &Context) {
    let actions = ctx.clone();
    ui.global::<Connection>().on_choose(move |id| {
        let id = id.to_string();
        actions.submit(move |app, view| async move {
            app.server().set_active(id).await?;
            accounts(&app, &view).await;
            crate::events::library(&app, &view).await
        });
    });
    let actions = ctx.clone();
    ui.global::<Connection>().on_rename(move |id, name| {
        let id = id.to_string();
        let name = name.to_string();
        actions.submit(move |app, view| async move {
            app.server().rename(id, name).await?;
            accounts(&app, &view).await;
            Ok(())
        });
    });

    let actions = ctx.clone();
    ui.global::<Connection>().on_edit(move || {
        actions.submit(|app, view| async move {
            if let Some(s) = app.server().list().into_iter().find(|s| s.active) {
                view.update(move |ui| {
                    let c = ui.global::<Connection>();
                    c.invoke_reset();
                    c.set_edit_id(s.id.into());
                    c.set_address(s.url.into());
                    c.set_username(s.username.into());
                    c.set_http(s.allow_plain_http);
                    c.set_api_key(s.probe.auth_mode == "api-key");
                    c.set_editing(true);
                });
            }
            Ok(())
        })
    });
    let actions = ctx.clone();
    ui.global::<Connection>().on_remove(move |id| {
        let id = id.to_string();
        actions.submit(|app, view| async move {
            {
                app.server().remove(id).await?;
                accounts(&app, &view).await;
                let empty = app.library().source_id().is_none();
                view.update(move |ui| {
                    ui.global::<Connection>().invoke_reset();
                    ui.global::<Connection>().set_editing(false);
                    if empty {
                        ui.global::<Shell>().set_step(0);
                    }
                });
                crate::events::library(&app, &view).await?;
            }
            Ok(())
        })
    });
    let actions = ctx.clone();
    ui.global::<Connection>()
        .on_permission(move |id, index, enabled| {
            let id = id.to_string();
            actions.submit(move |app, view| async move {
                let mut writes = app.server().writes(id.clone()).await?;
                match index {
                    0 => writes.scrobble = enabled,
                    1 => writes.favourites = enabled,
                    2 => writes.playlists = enabled,
                    3 => writes.play_queue = enabled,
                    _ => return Ok(()),
                }
                app.server().set_writes(id, writes).await?;
                accounts(&app, &view).await;
                Ok(())
            });
        });
}
