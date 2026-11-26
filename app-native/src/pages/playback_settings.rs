use super::playing_preferences::ui_preferences;
use crate::{Context, View, model};
use pp_app::{
    App, Failure,
    prefs::{GainMode, ShuffleFavour},
};
use pp_audio::{CrossfadeCurve, DeviceProfile, DspSettings, EqBand, FilterKind, ReplayGainMode};
use pp_ui::{Entry, FilterBand, MainWindow, Shell, Sound};
use slint::ComponentHandle;
use std::io::Read;

const KINDS: [FilterKind; 5] = [
    FilterKind::Peaking,
    FilterKind::LowShelf,
    FilterKind::HighShelf,
    FilterKind::LowPass,
    FilterKind::HighPass,
];
const MODES: [ReplayGainMode; 4] = [
    ReplayGainMode::Off,
    ReplayGainMode::Track,
    ReplayGainMode::Album,
    ReplayGainMode::Auto,
];
const GLOBAL_MODES: [GainMode; 4] = [
    GainMode::Off,
    GainMode::Track,
    GainMode::Album,
    GainMode::Auto,
];
const CURVES: [CrossfadeCurve; 3] = [
    CrossfadeCurve::Linear,
    CrossfadeCurve::EqualPower,
    CrossfadeCurve::SCurve,
];
fn device(app: &App) -> Option<String> {
    ui_preferences(app)["output"]["id"]
        .as_str()
        .map(str::to_owned)
}
fn paint(app: &App, view: &View) {
    let id = device(app);
    let p = app.prefs().get();
    let profile = app.player().sound_profile(id.as_deref());
    view.update(move |ui| {
        let g = ui.global::<Sound>();
        g.set_spread_artists(p.shuffle.spread_artists);
        g.set_spread_albums(p.shuffle.spread_albums);
        g.set_skip_duplicates(p.shuffle.skip_duplicates);
        g.set_endless(p.shuffle.endless);
        g.set_recent(
            [0, 1, 3, 7, 30]
                .iter()
                .position(|v| *v == p.shuffle.avoid_recent_days)
                .unwrap_or_default() as i32,
        );
        g.set_favour(match p.shuffle.favour {
            ShuffleFavour::Off => 0,
            ShuffleFavour::Starred => 1,
            ShuffleFavour::HighlyRated => 2,
            ShuffleFavour::RarelyPlayed => 3,
        });
        g.set_album_shuffle(p.shuffle.album_shuffle);
        g.set_gain_mode(
            if id.is_some() {
                MODES.iter().position(|v| *v == profile.replay_gain)
            } else {
                GLOBAL_MODES.iter().position(|v| *v == p.gain_mode)
            }
            .unwrap_or_default() as i32,
        );
        g.set_device(id.unwrap_or_default().into());
        g.set_preamp(p.gain_preamp_db as f32);
        g.set_fallback(p.gain_fallback_db as f32);
        g.set_clipping(p.gain_prevent_clipping);
        let f = profile.transport_fades;
        g.set_fades(model(
            [
                profile.crossfade.duration_ms,
                f.play_ms,
                f.pause_ms,
                f.seek_ms,
            ]
            .map(|v| v as f32)
            .into(),
        ));
        g.set_curve(
            CURVES
                .iter()
                .position(|v| *v == profile.crossfade.curve)
                .unwrap_or_default() as i32,
        );
        g.set_smart(profile.crossfade.smart);
        g.set_guard(profile.dsp.clipping_guard);
        g.set_eq_preamp(profile.dsp.preamp_db as f32);
        g.set_bands(model(
            profile
                .dsp
                .eq
                .iter()
                .map(|b| FilterBand {
                    kind: KINDS.iter().position(|v| *v == b.kind).unwrap_or_default() as i32,
                    hz: b.frequency_hz.to_string().into(),
                    gain: b.gain_db.to_string().into(),
                    q: b.q.to_string().into(),
                })
                .collect(),
        ));
        g.set_loaded(true);
    });
}
fn id_option(id: String) -> Option<String> {
    (!id.is_empty()).then_some(id)
}
async fn update_profile(
    app: &App,
    id: Option<String>,
    edit: impl FnOnce(&mut DeviceProfile) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let mut p = app.player().sound_profile(id.as_deref());
    edit(&mut p)?;
    app.player().set_sound_profile(id, p).await
}
async fn edit(app: &App, id: Option<String>, key: &str, v: f32) -> Result<(), Failure> {
    let mode = v as usize;
    let mut p = app.prefs().get();
    match key {
        "reset" => {
            p.gain_preamp_db = 0.;
            p.gain_fallback_db = 0.;
            p.gain_prevent_clipping = true;
            if id.is_none() {
                p.gain_mode = GainMode::Off;
            } else {
                update_profile(app, id, |profile| {
                    profile.replay_gain = ReplayGainMode::Off;
                    Ok(())
                })
                .await?;
            }
        }
        "mode" if id.is_none() => p.gain_mode = GLOBAL_MODES[mode.min(3)],
        "preamp" => p.gain_preamp_db = v.into(),
        "fallback" => p.gain_fallback_db = v.into(),
        "clip" => p.gain_prevent_clipping = v != 0.,
        _ => {
            return update_profile(app, id, |p| {
                match key {
                    "mode" => p.replay_gain = MODES[mode.min(3)],
                    "Crossfade" => p.crossfade.duration_ms = v as u32,
                    "Fade on play" => p.transport_fades.play_ms = v as u32,
                    "Fade on pause" => p.transport_fades.pause_ms = v as u32,
                    "Fade on seek" => p.transport_fades.seek_ms = v as u32,
                    "curve" => p.crossfade.curve = CURVES[mode.min(2)],
                    "smart" => p.crossfade.smart = v != 0.,
                    "eq-preamp" => p.dsp.preamp_db = v.into(),
                    "guard" => p.dsp.clipping_guard = v != 0.,
                    _ => return Err(Failure::new("settings", "Unknown playback control.")),
                }
                Ok(())
            })
            .await;
        }
    }
    app.prefs().set(p).await.map(drop)
}
pub(super) fn read_file(path: &str, limit: usize) -> Result<Vec<u8>, Failure> {
    let path = super::about::destination(path)?;
    if !std::fs::metadata(&path)
        .map_err(|e| Failure::new("file", e.to_string()))?
        .is_file()
    {
        return Err(Failure::new("file", "Choose a regular file."));
    }
    let file = std::fs::File::open(path).map_err(|e| Failure::new("file", e.to_string()))?;
    let mut data = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| Failure::new("file", e.to_string()))?;
    if data.len() > limit {
        return Err(Failure::new(
            "file",
            "This file exceeds the import size limit.",
        ));
    }
    Ok(data)
}
async fn shuffle_genres(app: &App, view: &View) -> Result<(), Failure> {
    let mut names: Vec<String> = app
        .library()
        .genres(Some(pp_app::library::Browse {
            limit: Some(5000),
            ..Default::default()
        }))
        .await?
        .items
        .into_iter()
        .map(|g| g.name)
        .collect();
    let excluded = app.prefs().get().shuffle.exclude_genres;
    for name in &excluded {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names.sort();
    names.dedup();
    view.update(move |ui| {
        ui.global::<Sound>().set_shuffle_genres(model(
            names
                .into_iter()
                .map(|name| Entry {
                    id: name.clone().into(),
                    title: name.clone().into(),
                    detail: if excluded.contains(&name) {
                        "selected".into()
                    } else {
                        Default::default()
                    },
                })
                .collect(),
        ))
    });
    Ok(())
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let g = ui.global::<Sound>();
    let c = ctx.clone();
    g.on_load(move || {
        c.submit(|app, view| async move {
            paint(&app, &view);
            shuffle_genres(&app, &view).await?;
            let devices = app.player().output_devices().await;
            view.update(move |ui| {
                let g = ui.global::<Sound>();
                match devices {
                    Ok(rows) => {
                        g.set_devices(model(
                            rows.into_iter()
                                .map(|d| Entry {
                                    id: d.id.unwrap_or_default().into(),
                                    title: d.name.into(),
                                    detail: Default::default(),
                                })
                                .collect(),
                        ));
                        g.set_device_error(Default::default());
                    }
                    Err(e) => g.set_device_error(e.message.into()),
                }
            });
            Ok(())
        })
    });
    let c = ctx.clone();
    g.on_shuffle_edit(move |key, value, text| {
        let (key, text) = (key.to_string(), text.to_string());
        c.submit(move |app, view| async move {
            let mut p = app.prefs().get();
            match key.as_str() {
                "reset" => p.shuffle = Default::default(),
                "artists" => p.shuffle.spread_artists = value != 0,
                "albums" => p.shuffle.spread_albums = value != 0,
                "duplicates" => p.shuffle.skip_duplicates = value != 0,
                "endless" => p.shuffle.endless = value != 0,
                "recent" => {
                    p.shuffle.avoid_recent_days = [0, 1, 3, 7, 30][(value.max(0) as usize).min(4)]
                }
                "favour" => {
                    p.shuffle.favour = [
                        ShuffleFavour::Off,
                        ShuffleFavour::Starred,
                        ShuffleFavour::HighlyRated,
                        ShuffleFavour::RarelyPlayed,
                    ][(value.max(0) as usize).min(3)]
                }
                "album-shuffle" => p.shuffle.album_shuffle = value != 0,
                "genre" => {
                    if let Some(index) = p.shuffle.exclude_genres.iter().position(|g| g == &text) {
                        p.shuffle.exclude_genres.remove(index);
                    } else {
                        p.shuffle.exclude_genres.push(text);
                    }
                }
                _ => return Ok(()),
            }
            let result = app.prefs().set(p).await;
            paint(&app, &view);
            shuffle_genres(&app, &view).await?;
            result.map(drop)
        });
    });
    let c = ctx.clone();
    g.on_output(move |id| {
        let id = id_option(id.to_string());
        c.submit(move |app, view| async move {
            let previous = device(&app);
            app.player().set_output_device(id.clone()).await?;
            let mut doc = ui_preferences(&app);
            doc["output"] = serde_json::json!({"id":id});
            if let Err(save) = app.settings().set("ui".into(), doc).await {
                app.player()
                    .set_output_device(previous)
                    .await
                    .map_err(|restore| {
                        Failure::new(
                            "output",
                            format!("{save} Could not restore the previous output: {restore}"),
                        )
                    })?;
                return Err(save);
            }
            paint(&app, &view);
            Ok(())
        });
    });
    let c = ctx.clone();
    g.on_edit(move |id, key, v| {
        let (id, key) = (id_option(id.to_string()), key.to_string());
        c.submit(move |app, view| async move {
            let result = edit(&app, id, &key, v).await;
            paint(&app, &view);
            result
        });
    });
    let c = ctx.clone();
    g.on_band(move |id, i, b| {
        let id = id_option(id.to_string());
        let (hz, gain, q, kind) = (
            b.hz.to_string(),
            b.gain.to_string(),
            b.q.to_string(),
            b.kind,
        );
        c.submit(move |app, view| async move {
            update_profile(&app, id, |p| {
                let i = i as usize;
                if kind == -1 && i < p.dsp.eq.len() {
                    p.dsp.eq.remove(i);
                    return Ok(());
                }
                let number = |s: &str| {
                    s.trim()
                        .parse::<f64>()
                        .map_err(|_| Failure::new("eq", "Enter numeric frequency, gain and Q."))
                };
                let band = EqBand {
                    kind: *KINDS
                        .get(kind as usize)
                        .ok_or_else(|| Failure::new("eq", "Choose a filter type."))?,
                    frequency_hz: number(&hz)?,
                    gain_db: number(&gain)?,
                    q: number(&q)?,
                };
                if let Some(old) = p.dsp.eq.get_mut(i) {
                    *old = band;
                } else if i == p.dsp.eq.len() {
                    p.dsp.eq.push(band);
                } else {
                    return Err(Failure::new("eq", "The band list changed. Try again."));
                }
                Ok(())
            })
            .await?;
            paint(&app, &view);
            Ok(())
        });
    });
    let c = ctx.clone();
    g.on_import_eq(move |id, path| {
        let (id, path) = (id_option(id.to_string()), path.to_string());
        c.submit(move |app, view| async move {
            let data = read_file(&path, 256 * 1024)?;
            let text = std::str::from_utf8(&data)
                .map_err(|_| Failure::new("eq", "Choose a UTF-8 AutoEQ text file."))?;
            let dsp =
                DspSettings::from_autoeq(text).map_err(|e| Failure::new("eq", e.to_string()))?;
            update_profile(&app, id, |p| {
                p.dsp = dsp;
                Ok(())
            })
            .await?;
            paint(&app, &view);
            view.update(|ui| {
                ui.global::<Shell>()
                    .set_notice("AutoEQ profile imported.".into())
            });
            Ok(())
        });
    });
}
