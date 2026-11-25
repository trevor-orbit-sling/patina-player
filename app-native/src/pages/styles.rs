use super::{
    about::{destination, fail},
    playback_settings::read_file,
};
use crate::{Context, model};
use pp_app::{App, Failure, prefs::ProgressStyle, theme::ThemeSettings};
use pp_styles::{Style, Warning};
use pp_ui::{MainWindow, Shell, Styles};
use serde_json::{Value, json};
use slint::ComponentHandle;
use std::{
    io::Write,
    sync::{Arc, Mutex},
};
const SAVED: &str = "native.style";

fn inspect(bytes: &[u8]) -> Result<(Style, Vec<String>), Failure> {
    let mut rows = vec![];
    let native =
        serde_json::from_slice::<Value>(bytes).is_ok_and(|v| v.get("formatVersion").is_some());
    let style = if native {
        let parsed = pp_styles::import(bytes).map_err(fail)?;
        rows.push("Converted · Valid Patina style, version 1.".into());
        for warning in parsed.warnings {
            rows.push(match warning {
                Warning::Unknown { path } => format!("Skipped · {path} · Unknown setting"),
                Warning::Clamped { path, from, to } => {
                    format!("Approximated · {path} · {from} → {to}")
                }
            });
        }
        parsed.style
    } else {
        let parsed = pp_styles::convert(bytes).map_err(fail)?;
        let mut report = parsed.report;
        report.sort_by_key(|e| e.outcome as u8);
        rows.extend(
            report
                .into_iter()
                .map(|e| format!("{:?} · {} · {}", e.outcome, e.key, e.detail)),
        );
        parsed.style
    };
    let data = serde_json::to_value(&style).map_err(fail)?;
    if let Some(np) = data["nowPlaying"].as_object() {
        for key in np.keys().filter(|k| *k != "progress") {
            rows.push(format!(
                "Skipped in native view · nowPlaying/{key} · Preserved for export."
            ));
        }
    }
    if data["lists"].as_object().is_some_and(|o| !o.is_empty()) {
        rows.push("Skipped in native view · List layouts are preserved for export.".into());
    }
    if let Some(font) = data["theme"]["font"].as_str()
        && serde_json::from_value::<pp_app::theme::FontChoice>(font.into()).is_err()
    {
        rows.push(format!(
            "Skipped · Font {font} is unavailable. Keeping the current font."
        ));
    }
    if let Some(s) = data["nowPlaying"]["progress"]["style"].as_str()
        && !matches!(s, "bar" | "waveform-sharp")
    {
        rows.push(format!(
            "Approximated · {s} uses the closest native progress bar."
        ));
    }
    Ok((style, rows))
}
fn patched_theme(current: &ThemeSettings, patch: &Value) -> Result<ThemeSettings, Failure> {
    let mut merged = serde_json::to_value(current).map_err(fail)?;
    if let Some(fields) = patch.as_object() {
        for (k, v) in fields {
            if k == "font"
                && serde_json::from_value::<pp_app::theme::FontChoice>(v.clone()).is_err()
            {
                continue;
            }
            if k == "seed"
                && let Some(s) = v.as_str().filter(|s| s.len() == 9)
            {
                merged[k] = format!("#{}", &s[3..]).into();
            } else {
                merged[k] = v.clone();
            }
        }
    }
    serde_json::from_value(merged).map_err(fail)
}
async fn current(app: &App) -> Result<Style, Failure> {
    let mut style=app.settings().get(SAVED.into()).unwrap_or_else(||json!({"formatVersion":1,"kind":"app","metadata":{"name":"Patina Player"},"lists":{},"nowPlaying":{}}));
    let actual = app.theme().get(None).await.map_err(fail)?.settings;
    style["theme"] = serde_json::to_value(actual).map_err(fail)?;
    if style["theme"]["source"] == "theme" && style["theme"]["schemes"].is_null() {
        style["theme"]["source"] = "custom".into();
    }
    let p = app.prefs().get().progress_now_playing;
    let saved = style["nowPlaying"]["progress"]["style"].as_str();
    let consistent = matches!(
        (saved, p),
        (Some("bar" | "thick-bar" | "hidden"), ProgressStyle::Bar)
            | (
                Some("waveform-sharp" | "waveform-smooth"),
                ProgressStyle::Waveform
            )
    );
    if !consistent {
        style["nowPlaying"]["progress"]["style"] = if p == ProgressStyle::Bar {
            "bar"
        } else {
            "waveform-sharp"
        }
        .into();
    }
    serde_json::from_value(style).map_err(fail)
}
async fn apply(app: &App, style: Style) -> Result<(), Failure> {
    let incoming = serde_json::to_value(&style).map_err(fail)?;
    let old_theme = app.theme().get(None).await.map_err(fail)?.settings;
    let theme = patched_theme(&old_theme, &incoming["theme"])?;
    let old_prefs = app.prefs().get();
    let mut p = old_prefs.clone();
    if let Some(s) = incoming["nowPlaying"]["progress"]["style"].as_str() {
        p.progress_now_playing = if s.starts_with("waveform") {
            ProgressStyle::Waveform
        } else {
            ProgressStyle::Bar
        };
    }
    let mut merged = serde_json::to_value(current(app).await?).map_err(fail)?;
    merged["metadata"] = incoming["metadata"].clone();
    for key in ["nowPlaying", "lists"] {
        if !incoming[key].is_null() {
            merged[key] = incoming[key].clone();
        }
    }
    merged["theme"] = serde_json::to_value(&theme).map_err(fail)?;
    if theme != old_theme {
        app.theme().set(theme).await.map_err(fail)?;
    }
    if p != old_prefs
        && let Err(e) = app.prefs().set(p).await
    {
        app.theme().set(old_theme).await.map_err(fail)?;
        return Err(e);
    }
    if let Err(e) = app.settings().set(SAVED.into(), merged).await {
        app.theme().set(old_theme).await.map_err(fail)?;
        app.prefs().set(old_prefs).await?;
        return Err(e);
    }
    Ok(())
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let g = ui.global::<Styles>();
    let pending = Arc::new(Mutex::new(None));
    let weak = ui.as_weak();
    let c = ctx.clone();
    let cache = pending.clone();
    g.on_inspect(move |path| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        let g = ui.global::<Styles>();
        g.set_busy(true);
        g.set_name(Default::default());
        g.set_error(Default::default());
        let path = path.to_string();
        let cache = cache.clone();
        c.submit(move |_, view| async move {
            let result = read_file(&path, pp_styles::MAX_BYTES).and_then(|b| inspect(&b));
            let result = result.map(|(style, rows)| {
                let name = style.metadata.name.clone();
                *cache.lock().unwrap() = Some(style);
                (name, rows)
            });
            view.update(move |ui| {
                let g = ui.global::<Styles>();
                g.set_busy(false);
                match result {
                    Ok((name, rows)) => {
                        g.set_name(name.into());
                        g.set_report(model(rows.into_iter().map(Into::into).collect()));
                    }
                    Err(e) => g.set_error(e.message.into()),
                }
            });
            Ok(())
        });
    });
    let weak = ui.as_weak();
    let c = ctx.clone();
    g.on_apply(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.global::<Styles>().set_busy(true);
        let pending = pending.clone();
        c.submit(move |app, view| async move {
            let style = pending.lock().unwrap().clone();
            let result = match style {
                Some(style) => apply(&app, style).await,
                None => Err(fail("Review a style first.")),
            };
            view.update(move |ui| {
                let g = ui.global::<Styles>();
                g.set_busy(false);
                match result {
                    Ok(()) => {
                        g.set_error(Default::default());
                        ui.global::<pp_ui::PlayingPreferences>().invoke_load();
                        ui.global::<Shell>().set_notice("Style applied.".into());
                    }
                    Err(e) => g.set_error(e.message.into()),
                }
            });
            Ok(())
        });
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_save(move |path| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.global::<Styles>().set_busy(true);
        let path = path.to_string();
        c.submit(move |app, view| async move {
            let result = async {
                let p = destination(&path)?;
                let style = current(&app).await?;
                let bytes = pp_styles::export(&style).map_err(fail)?;
                let mut file = tempfile::NamedTempFile::new_in(
                    p.parent().ok_or_else(|| fail("Choose a filename."))?,
                )
                .map_err(fail)?;
                file.write_all(&bytes).map_err(fail)?;
                file.persist_noclobber(p).map_err(fail)?;
                Ok::<_, Failure>(())
            }
            .await;
            view.update(move |ui| {
                let g = ui.global::<Styles>();
                g.set_busy(false);
                match result {
                    Ok(()) => {
                        g.set_error(Default::default());
                        ui.global::<Shell>()
                            .set_notice(format!("Style saved to {path}").into());
                    }
                    Err(e) => g.set_error(e.message.into()),
                }
            });
            Ok(())
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn symfonium_roles_survive_patina_export_and_reopen() {
        let (converted, report) = inspect(include_bytes!(
            "../../../crates/pp-styles/tests/fixtures/colors.json"
        ))
        .unwrap();
        assert!(!report.is_empty());
        let value = serde_json::to_value(&converted).unwrap();
        let theme = patched_theme(&ThemeSettings::default(), &value["theme"]).unwrap();
        let pair = theme.schemes.as_ref().unwrap();
        assert_eq!(pair.light.primary.0, "#1459B3");
        let exported = pp_styles::export(&converted).unwrap();
        assert_eq!(inspect(&exported).unwrap().0, converted);
    }
}
