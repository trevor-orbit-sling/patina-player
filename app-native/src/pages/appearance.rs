use crate::{Context, model};
use pp_app::{
    Failure,
    prefs::{Document, ProgressStyle},
    theme::ThemePayload,
};
use pp_ui::{Appearance, Choice, Fonts, MainWindow, Setting, Theme};
use slint::{ComponentHandle, Model};

const FONTS: &[&str] = &[
    "system",
    "dm-sans",
    "figtree",
    "ibm-plex-sans",
    "inter",
    "jetbrains-mono",
    "lato",
    "lexend",
    "lora",
    "manrope",
    "merriweather",
    "montserrat",
    "noto-sans",
    "nunito",
    "open-sans",
    "outfit",
    "plus-jakarta-sans",
    "poppins",
    "roboto-flex",
    "source-sans-3",
    "work-sans",
];

fn group(
    key: &str,
    label: &str,
    current: &str,
    choices: &[(&str, &str)],
    _omarchy: bool,
) -> Setting {
    Setting {
        key: key.into(),
        label: label.into(),
        value: current.into(),
        choices: model(
            choices
                .iter()
                .map(|&(value, label)| Choice {
                    value: value.into(),
                    label: label.into(),
                    enabled: true,
                })
                .collect(),
        ),
    }
}

pub fn paint(ui: &MainWindow, payload: &ThemePayload, prefs: &Document) {
    let theme = ui.global::<Theme>();
    let mode = match payload.mode {
        "light" => pp_theme::Mode::Light,
        "black" => pp_theme::Mode::Black,
        _ => pp_theme::Mode::Dark,
    };
    let previous = theme.get_roles();
    if let Err(error) = pp_ui::apply_theme(&theme, &payload.tokens, mode) {
        tracing::warn!(%error,"Invalid theme");
        return;
    }
    let s = &payload.settings;
    let values = serde_json::to_value(s).expect("serialize theme settings");
    let appearance = ui.global::<Appearance>();
    let key = appearance.get_instant_key();
    let keyboard_choice = values.get(key.as_str()).is_some_and(|value| {
        let expected = appearance.get_instant_value();
        value.as_str() == Some(expected.as_str())
            || value
                .as_bool()
                .is_some_and(|b| b.to_string() == expected.as_str())
    });
    if keyboard_choice {
        appearance.set_instant_key(Default::default());
    }
    appearance.invoke_transition(
        previous,
        theme.get_roles(),
        ui.global::<pp_ui::Shell>().get_ready()
            && !s.instant
            && !keyboard_choice
            && !theme.get_reduced_motion(),
    );
    appearance.set_seed(s.seed.as_str().into());
    appearance.set_omarchy(payload.omarchy_detected);
    appearance.set_match_omarchy(s.match_omarchy);
    appearance.set_ignore(s.ignore_surfaces);
    appearance.set_instant(s.instant);
    appearance.set_tint_artwork(s.tint_artwork);
    appearance.set_tint_strength(f32::from(s.tint_strength));
    appearance.set_tint_everywhere(s.tint_everywhere);
    theme.set_shape_scale(s.radius);
    let mut rows = Vec::new();
    let mut add = |key: &str, label: &str, choices: &[(&str, &str)]| {
        rows.push(group(
            key,
            label,
            values[key].as_str().unwrap_or_default(),
            choices,
            payload.omarchy_available,
        ));
    };
    add(
        "mode",
        "Theme mode",
        &[
            ("system-light-dark", "System"),
            ("light", "Light"),
            ("dark", "Dark"),
            ("black", "Black"),
            ("system-light-black", "System / black"),
        ],
    );
    add(
        "source",
        "Colour source",
        &[
            ("custom", "Custom seed"),
            ("system", "System accent"),
            ("theme", "Custom theme"),
        ],
    );
    add(
        "palette",
        "Palette style",
        &[
            ("tonal-spot", "Tonal spot"),
            ("neutral", "Neutral"),
            ("vibrant", "Vibrant"),
            ("expressive", "Expressive"),
            ("rainbow", "Rainbow"),
            ("fruit-salad", "Fruit salad"),
            ("monochrome", "Monochrome"),
            ("fidelity", "Fidelity"),
            ("content", "Content"),
        ],
    );
    add(
        "spec",
        "Colour specification",
        &[("2021", "2021"), ("2025", "2025")],
    );
    add(
        "contrast",
        "Contrast",
        &[
            ("very-low", "Very low"),
            ("low", "Low"),
            ("default", "Default"),
            ("high", "High"),
            ("very-high", "Very high"),
        ],
    );
    appearance.set_setup_options(model(rows[..2].to_vec()));
    appearance.set_colour_options(model(rows));
    let mut player_options = vec![group(
        "nowPlaying",
        "Now playing colours",
        values["nowPlaying"].as_str().unwrap_or_default(),
        &[
            ("disabled", "Disabled"),
            ("material", "Material"),
            ("theme-mode", "Theme mode"),
            ("dominant", "Dominant"),
            ("vibrant", "Vibrant"),
        ],
        true,
    )];
    let fonts = ui.global::<Fonts>();
    let labels = fonts.get_labels().iter().collect::<Vec<_>>();
    let font_choices = FONTS
        .iter()
        .zip(&labels)
        .map(|(&key, label)| (key, label.as_str()))
        .collect::<Vec<_>>();
    let font = match values["font"].as_str().unwrap_or("system") {
        "noto" => "noto-sans",
        "mono" => "jetbrains-mono",
        other => other,
    };
    let index = FONTS.iter().position(|&f| f == font).unwrap_or(0);
    theme.set_font_ui(if index == 0 {
        // Slint's own defaults are Arial on Windows and Helvetica on macOS. Helvetica loses the
        // dots of its letters at small sizes there, and Slint cannot draw Apple's system font
        // well, so the bundled Inter stands in for it.
        if cfg!(windows) {
            "Segoe UI"
        } else if cfg!(target_os = "macos") {
            "Inter"
        } else {
            ""
        }
        .into()
    } else {
        fonts.get_names().row_data(index).unwrap_or_default()
    });
    appearance.set_font_option(group("font", "Font", font, &font_choices, true));
    for (key, label, style) in [
        (
            "progressTransport",
            "Transport progress",
            prefs.progress_transport,
        ),
        (
            "progressNowPlaying",
            "Now Playing progress",
            prefs.progress_now_playing,
        ),
    ] {
        player_options.push(group(
            key,
            label,
            if style == ProgressStyle::Bar {
                "bar"
            } else {
                "waveform"
            },
            &[("waveform", "Waveform"), ("bar", "Bar")],
            true,
        ));
    }
    ui.global::<pp_ui::Playback>()
        .set_waveform(prefs.progress_transport == ProgressStyle::Waveform);
    ui.global::<pp_ui::NowPlayingModel>()
        .set_waveform(prefs.progress_now_playing == ProgressStyle::Waveform);
    appearance.set_player_options(model(player_options));
    tracing::info!(
        revision = payload.rev,
        mode = payload.mode,
        seed = payload.seed,
        from_cover = payload.from_cover,
        "Applied native palette"
    );
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let weak = ui.as_weak();
    let timer = std::rc::Rc::new(slint::Timer::default());
    ui.global::<Appearance>()
        .on_transition(move |from, to, fade| {
            timer.stop();
            if !fade || from == to {
                return;
            }
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let duration =
                std::time::Duration::from_millis(ui.global::<Theme>().get_dur_theme() as u64);
            ui.global::<Theme>().set_roles(from.clone());
            let began = std::time::Instant::now();
            let weak = ui.as_weak();
            let running = std::rc::Rc::downgrade(&timer);
            timer.start(
                slint::TimerMode::Repeated,
                std::time::Duration::from_millis(8),
                move || {
                    let t = (began.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.);
                    if let Some(ui) = weak.upgrade() {
                        ui.global::<Theme>()
                            .set_roles(pp_ui::blend_roles(&from, &to, t));
                    }
                    if t >= 1.
                        && let Some(timer) = running.upgrade()
                    {
                        timer.stop();
                    }
                },
            );
        });
    let ctx = ctx.clone();
    ui.global::<Appearance>().on_change(move |key, value| {
        let (key, value) = (key.to_string(), value.to_string());
        ctx.submit(move |app, view| async move {
            let payload = app
                .theme()
                .get(None)
                .await
                .map_err(|e| Failure::new("theme", e))?;
            if key == "progressTransport" || key == "progressNowPlaying" {
                let style = if value == "waveform" {
                    ProgressStyle::Waveform
                } else {
                    ProgressStyle::Bar
                };
                let mut prefs = app.prefs().get();
                if key == "progressTransport" {
                    prefs.progress_transport = style;
                } else {
                    prefs.progress_now_playing = style;
                }
                let prefs = app.prefs().set(prefs).await?;
                view.update(move |ui| paint(&ui, &payload, &prefs));
                return Ok(());
            }
            if key == "seed"
                && !(value.len() == 7
                    && value.starts_with('#')
                    && value[1..].bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(Failure::new(
                    "seed",
                    "Enter a six-digit hex colour beginning with #.",
                ));
            }
            let mut settings = serde_json::to_value(payload.settings).expect("serialize settings");
            settings[&key] = if key == "instant"
                || key == "ignoreSurfaces"
                || key == "matchOmarchy"
                || key == "tintArtwork"
                || key == "tintEverywhere"
            {
                (value == "true").into()
            } else if key == "tintStrength" {
                (value
                    .parse::<f32>()
                    .unwrap_or(100.0)
                    .round()
                    .clamp(0.0, 100.0) as u8)
                    .into()
            } else {
                value.into()
            };
            let settings = serde_json::from_value(settings)
                .map_err(|_| Failure::new("theme", "Unknown appearance option."))?;
            app.theme()
                .set(settings)
                .await
                .map_err(|e| Failure::new("theme", e))?;
            Ok(())
        });
    });
}
