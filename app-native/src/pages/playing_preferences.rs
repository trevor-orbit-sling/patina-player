use crate::{Context, View};
use pp_app::{App, prefs::ProgressStyle};
use pp_ui::{LyricsModel, MainWindow, Playback, PlayingPreferences};
use serde_json::{Value, json};
use slint::ComponentHandle;

pub(super) fn ui_preferences(app: &App) -> Value {
    app.settings()
        .get("ui".into())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}
const LYRICS_LAYOUTS: [&str; 3] = ["lyrics-left", "over-colour", "under-cover"];

fn lyrics_layout(value: &Value) -> usize {
    match value.as_str() {
        Some("immersive" | "over-colour") => 1,
        Some("under-cover") => 2,
        _ => 0,
    }
}

fn migrate_lyrics(doc: &mut Value) -> bool {
    let Some(lyrics) = doc.get_mut("lyrics").and_then(Value::as_object_mut) else {
        return false;
    };
    let mut changed = lyrics.remove("fullList").is_some();
    if let Some(layout) = lyrics.get_mut("layout")
        && matches!(layout.as_str(), Some("split" | "immersive"))
    {
        *layout = json!(LYRICS_LAYOUTS[lyrics_layout(layout)]);
        changed = true;
    }
    changed
}

fn refresh(app: &App, view: &View) {
    let doc = ui_preferences(app);
    let prefs = app.prefs().get();
    view.update(move |ui| {
        let g = ui.global::<PlayingPreferences>();
        g.set_moving_background(
            doc["nowPlaying"]["movingBackground"]
                .as_bool()
                .unwrap_or(true),
        );
        g.set_spectrum_choice(doc["spectrum"]["on"].as_bool().map(i32::from).unwrap_or(-1));
        ui.global::<LyricsModel>()
            .set_layout(lyrics_layout(&doc["lyrics"]["layout"]) as i32);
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
            let mut doc = ui_preferences(&app);
            if migrate_lyrics(&mut doc) {
                app.settings().set("ui".into(), doc).await?;
            }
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
                    let layout = LYRICS_LAYOUTS.get(v as usize).unwrap_or(&LYRICS_LAYOUTS[0]);
                    doc =
                        super::now_playing::patch_ui(Some(doc), "lyrics", "layout", json!(layout));
                } else if key == "moving-background" {
                    doc = super::now_playing::patch_ui(
                        Some(doc),
                        "nowPlaying",
                        "movingBackground",
                        json!(v == 1),
                    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_legacy_and_current_lyric_layouts() {
        for (saved, expected) in [
            (Value::Null, 0),
            (json!("split"), 0),
            (json!("immersive"), 1),
            (json!("lyrics-left"), 0),
            (json!("over-colour"), 1),
            (json!("under-cover"), 2),
        ] {
            assert_eq!(lyrics_layout(&saved), expected);
        }
    }
}
