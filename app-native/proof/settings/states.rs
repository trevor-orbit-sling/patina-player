//! Render transient and exceptional states with the same native page components as the shell.
use pp_theme::{Contrast, Mode, Spec, Variant};
use pp_ui::{
    About, Connection, Developer, DiagnosticRow, Entry, General, MainWindow, Playback,
    PlayingPreferences, Shell, Sound, StreamDefaults, Styles, Theme,
};
use slint::{ComponentHandle, ModelRc, VecModel};

fn rows<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(std::env::var("PP_HEADLESS").as_deref(), Ok("1"));
    let state = std::env::args().nth(1).expect("choose a proof state");
    let loading = state == "loading";
    let failed = state == "error";
    let worst = state == "worst";
    let ui = MainWindow::new()?;
    let shuffle_mode = std::env::var("PP_SHUFFLE_PROOF_MODE").ok();
    let mode = if shuffle_mode.as_deref() == Some("light") {
        Mode::Light
    } else {
        Mode::Dark
    };
    let seed = pp_app::theme::ThemeSettings::default().seed;
    let tokens = pp_theme::generate(
        u32::from_str_radix(seed.trim_start_matches('#'), 16)?,
        Variant::TonalSpot,
        Spec::V2021,
        Contrast::Default,
        mode,
    )?;
    pp_ui::apply_theme(&ui.global::<Theme>(), &tokens, mode)?;
    let shell = ui.global::<Shell>();
    shell.set_page("Settings".into());
    shell.set_page_id(
        if shuffle_mode.is_some() {
            "Playback"
        } else {
            "General"
        }
        .into(),
    );
    shell.set_ready(true);
    let weak = ui.as_weak();
    shell.on_navigate(move |page, id| {
        if let Some(ui) = weak.upgrade() {
            let s = ui.global::<Shell>();
            s.set_page(page);
            s.set_page_id(id);
        }
    });
    let title = "夜の図書館と音楽 🎶 ".repeat(18);
    let g = ui.global::<General>();
    g.set_loaded(!loading);
    g.set_restore(true);
    g.set_usage(
        if failed {
            "Could not read cache usage."
        } else {
            "0 MB audio · 0 MB in 0 covers"
        }
        .into(),
    );
    g.set_limits(rows(vec![
        "256 MB".into(),
        "1.0 GB".into(),
        "64.0 GB".into(),
    ]));
    let p = ui.global::<PlayingPreferences>();
    p.set_loaded(!loading);
    if failed {
        shell.set_notice("Could not save the settings.".into());
    }
    let sound = ui.global::<Sound>();
    sound.set_loaded(!loading);
    if shuffle_mode.is_some() {
        sound.set_spread_artists(true);
        sound.set_spread_albums(true);
        sound.set_skip_duplicates(true);
        sound.set_endless(true);
        sound.set_recent(2);
        sound.set_shuffle_genres(rows(vec![
            Entry {
                id: "Audiobook".into(),
                title: "Audiobook".into(),
                detail: Default::default(),
            },
            Entry {
                id: "Podcast".into(),
                title: "Podcast".into(),
                detail: Default::default(),
            },
        ]));
    }
    sound.set_fades(rows(vec![0.; 4]));
    if failed {
        sound.set_device_error("Could not enumerate audio outputs.".into());
    }
    if worst || loading || failed {
        let entry = Entry {
            id: "fixture".into(),
            title: if worst {
                title.as_str()
            } else {
                "Proof server"
            }
            .into(),
            ..Default::default()
        };
        ui.global::<Connection>()
            .set_servers(rows(vec![entry.clone()]));
        ui.global::<Connection>().set_active_id(entry.id.clone());
        let stream = ui.global::<StreamDefaults>();
        stream.set_server(entry.id.clone());
        stream.set_checking(loading);
        stream.set_retryable(failed);
        if failed {
            stream
                .set_note("Couldn’t check server formats. The music server did not answer.".into());
        }
        sound.set_devices(rows(vec![entry]));
    }
    if worst {
        let transport = ui.global::<Playback>();
        transport.set_title(title.as_str().into());
        transport.set_artist("🎹".into());
        sound.set_bands(rows(
            (0..10)
                .map(|_| pp_ui::FilterBand {
                    kind: 0,
                    hz: "18000".into(),
                    gain: "-18".into(),
                    q: "12".into(),
                })
                .collect(),
        ));
        ui.global::<About>().set_facts(rows(vec![DiagnosticRow {
            name: "Server".into(),
            value: title.as_str().into(),
        }]));
        let styles = ui.global::<Styles>();
        styles.set_name(title.as_str().into());
        styles.set_report(rows(
            (1..=200)
                .map(|i| format!("Skipped · option {i} · {title}").into())
                .collect(),
        ));
    }
    ui.global::<About>().set_busy(loading);
    if failed {
        ui.global::<About>()
            .set_error("Could not read the diagnostics or log file.".into());
        ui.global::<Styles>()
            .set_error("Could not read the selected style.".into());
    }
    ui.global::<Styles>().set_busy(loading);
    ui.global::<Developer>().set_frames("Unavailable".into());
    ui.window().set_maximized(true);
    ui.run()?;
    Ok(())
}
