use crate::{Context, View, model};
use pp_app::App;
use pp_ui::{General, MainWindow, Shell};
use slint::ComponentHandle;

pub(super) fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}
fn limits(current: u32) -> Vec<u32> {
    let mut values = vec![256, 512, 1024, 2048, 4096, 8192, current];
    values.sort_unstable();
    values.dedup();
    values
}
async fn refresh(app: &App, view: &View) {
    let p = app.prefs().get();
    let notify = app.desktop().preferences().notifications;
    let usage = match app.prefs().cache_usage().await {
        Ok(u) => format!(
            "{} of {} audio · {} in {} covers",
            size(u.audio_bytes),
            size(u.audio_limit_bytes),
            size(u.cover_bytes),
            u.cover_files
        ),
        Err(e) => e.message,
    };
    view.update(move |ui| {
        let g = ui.global::<General>();
        let choices = limits(p.audio_cache_mb);
        g.set_limit_index(
            choices
                .iter()
                .position(|&v| v == p.audio_cache_mb)
                .unwrap_or_default() as i32,
        );
        g.set_values(model(choices.iter().map(|&mb| mb as i32).collect()));
        g.set_limits(model(
            choices
                .iter()
                .map(|&mb| size(u64::from(mb) << 20).into())
                .collect(),
        ));
        g.set_restore(p.restore_queue);
        g.set_background(p.close_to_background);
        g.set_can_notify(pp_app::desktop::TRACK_NOTIFICATIONS);
        g.set_notify(notify);
        g.set_usage(usage.into());
        g.set_loaded(true);
        g.set_clearing(false);
    });
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let g = ui.global::<General>();
    let c = ctx.clone();
    g.on_load(move || {
        c.submit(|app, view| async move {
            refresh(&app, &view).await;
            Ok(())
        })
    });
    let c = ctx.clone();
    g.on_toggle(move |key, v| {
        let key = key.to_string();
        c.submit(move |app, view| async move {
            let result = if key == "notifications" {
                app.desktop().set_notifications(v).await
            } else {
                let mut p = app.prefs().get();
                match key.as_str() {
                    "restore" => p.restore_queue = v,
                    "background" => p.close_to_background = v,
                    _ => return Ok(()),
                }
                app.prefs().set(p).await.map(drop)
            };
            refresh(&app, &view).await;
            result
        });
    });
    let c = ctx.clone();
    g.on_limit(move |mb| {
        c.submit(move |app, view| async move {
            let mut p = app.prefs().get();
            p.audio_cache_mb = mb as u32;
            let result = app.prefs().set(p).await;
            refresh(&app, &view).await;
            result.map(drop)
        });
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_clear(move || {
        if let Some(ui) = weak.upgrade() {
            if ui.global::<General>().get_clearing() {
                return;
            }
            ui.global::<General>().set_clearing(true);
        }
        c.submit(|app, view| async move {
            let result = app.prefs().cache_clear().await;
            refresh(&app, &view).await;
            result?;
            view.update(|ui| ui.global::<Shell>().set_notice("Cache cleared.".into()));
            Ok(())
        });
    });
}
