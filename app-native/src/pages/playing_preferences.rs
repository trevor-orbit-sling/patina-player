use crate::{Context, View};
use pp_app::{App, prefs::ProgressStyle};
use pp_ui::{MainWindow, Playback, PlayingPreferences};
use serde_json::{Value, json};
use slint::ComponentHandle;

pub(super) fn ui_preferences(app: &App) -> Value {
    app.settings()
        .get("ui".into())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}
fn refresh(app: &App, view: &View) {
    let doc = ui_preferences(app);
    let prefs = app.prefs().get();
    view.update(move |ui| {
        let g = ui.global::<PlayingPreferences>();
        g.set_spectrum_choice(doc["spectrum"]["on"].as_bool().map(i32::from).unwrap_or(-1));
        g.set_immersive(doc["lyrics"]["layout"] == "immersive");
        g.set_transport_bar(prefs.progress_transport == ProgressStyle::Bar);
        g.set_expanded_bar(prefs.progress_now_playing == ProgressStyle::Bar);
        ui.global::<Playback>().set_waveform(!g.get_transport_bar());
        g.set_loaded(true);
    });
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let c = ctx.clone();
    ui.global::<PlayingPreferences>().on_load(move || {
        c.submit(|app, view| async move {
            refresh(&app, &view);
            Ok(())
        })
    });
    let c = ctx.clone();
    ui.global::<PlayingPreferences>().on_change(move |key, v| {
        let key = key.to_string();
        c.submit(move |app, view| async move {
            let result = if key == "transport" || key == "expanded" {
                let mut p = app.prefs().get();
                let style = if v == 1 {
                    ProgressStyle::Bar
                } else {
                    ProgressStyle::Waveform
                };
                if key == "transport" {
                    p.progress_transport = style;
                } else {
                    p.progress_now_playing = style;
                }
                app.prefs().set(p).await.map(drop)
            } else {
                let mut doc = ui_preferences(&app);
                if key == "lyrics" {
                    doc["lyrics"] = json!({"layout":if v==1 {"immersive"} else {"split"}});
                } else {
                    doc["spectrum"] = json!({"on":(v>=0).then_some(v==1)});
                }
                app.settings().set("ui".into(), doc).await
            };
            refresh(&app, &view);
            result
        });
    });
    ui.global::<PlayingPreferences>().invoke_load();
}
