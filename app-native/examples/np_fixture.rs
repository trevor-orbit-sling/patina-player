#![forbid(unsafe_code)]
//! The production Slint window with a deterministic clock and lyric source for private proofs.

#[path = "../src/navigation.rs"]
mod navigation;

use pp_theme::{Contrast, Extraction, Mode, Spec, Variant};
use pp_ui::{
    Entry, InfoModel, LyricLine, LyricsModel, MainWindow, NowPlayingModel, Playback,
    PlayingPreferences, QualityModel, Shell, SimilarArtist, SpectrumModel, Theme,
};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::{cell::Cell, env, fs, path::PathBuf, rc::Rc, time::Duration};

fn sample_lines() -> Vec<LyricLine> {
    (0..400)
        .map(|i| LyricLine {
            text: match i {
                50 => format!(
                    "東京 🌙 {}",
                    "Long lyric line with CJK 歌詞 and emoji 🎵 ".repeat(8)
                )
                .into(),
                51 => "".into(),
                _ => format!("Line {i} · それでも歌う 🎶").into(),
            },
            start: i * 2000,
            end: (i + 1) * 2000,
        })
        .collect()
}

fn mockup_lines(path: PathBuf) -> Result<Vec<LyricLine>, Box<dyn std::error::Error>> {
    let cues: Vec<(i32, Option<String>)> = serde_json::from_slice(&fs::read(path)?)?;
    Ok(cues
        .iter()
        .enumerate()
        .map(|(index, (start, words))| LyricLine {
            text: words.as_deref().unwrap_or_default().into(),
            start: start * 1000,
            end: cues.get(index + 1).map_or(i32::MAX, |cue| cue.0 * 1000),
        })
        .collect())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .select()?;
    let ui = MainWindow::new()?;
    let mode = match env::var("PP_FIXTURE_MODE").as_deref() {
        Ok("light") => Mode::Light,
        Ok("black") => Mode::Black,
        _ => Mode::Dark,
    };
    let cover_path = env::var_os("PP_FIXTURE_COVER")
        .map(PathBuf::from)
        .unwrap_or_else(|| "app/src/lib/api/mock/covers/vespertine.png".into());
    let mockup = env::var_os("PP_FIXTURE_CUES").map(PathBuf::from);
    let seed = if mockup.is_some() {
        pp_theme::extract(&fs::read(&cover_path)?, Extraction::Material)?
    } else {
        0xff3e9e8f
    };
    let theme = ui.global::<Theme>();
    let tokens = pp_theme::generate(
        seed,
        Variant::TonalSpot,
        Spec::V2021,
        Contrast::Default,
        mode,
    )?;
    pp_ui::apply_theme(&theme, &tokens, mode)?;
    theme.set_reduced_motion(env::var_os("PP_FIXTURE_REDUCED_MOTION").is_some());
    pp_ui::install_menu_navigation(&ui.global::<pp_ui::MenuNavigation>());

    let shell = ui.global::<Shell>();
    shell.set_ready(true);
    shell.set_step(-1);
    navigation::install(&ui);
    shell.invoke_navigate("Now Playing".into(), "".into());

    let player = ui.global::<Playback>();
    let page = ui.global::<NowPlayingModel>();
    let lyrics = ui.global::<LyricsModel>();
    pp_ui::install_lyrics_cue(&lyrics);
    player.set_queue_id("fixture".into());
    player.set_queue_index(0);
    player.set_volume(0.6);
    player.set_repeat_mode("off".into());
    let (lines, duration) = if let Some(path) = mockup {
        player.set_title("The Long Way Home".into());
        player.set_artist("Still Weather".into());
        player.set_position(74.);
        page.set_album("Land Between".into());
        let quality = ui.global::<QualityModel>();
        quality.set_label("FLAC 24/48".into());
        quality.set_spoken("FLAC, 24-bit at 48 kilohertz".into());
        (mockup_lines(path)?, 242.)
    } else {
        player.set_title(format!("東京の夜 🌙 — {}", "A very long title ".repeat(14)).into());
        player.set_artist("山下 達郎 · Björk · 🎼".into());
        player.set_position(101.);
        page.set_album("Été à 東京 — a record with a very long name".into());
        page.set_artists(ModelRc::new(VecModel::from(vec![
            SimilarArtist {
                id: "a".into(),
                name: "山下 達郎".into(),
            },
            SimilarArtist {
                id: "b".into(),
                name: "Björk 🎼".into(),
            },
        ])));
        (sample_lines(), 800.)
    };
    player.set_duration(duration);
    player.set_queue(ModelRc::new(VecModel::from(vec![Entry {
        id: "fixture".into(),
        title: player.get_title(),
        detail: player.get_artist(),
    }])));
    player.set_peaks(ModelRc::new(VecModel::from(
        (0..300)
            .map(|i| {
                let phase = i as f32;
                0.12 + ((phase * 0.105).sin().abs() * 0.58 + (phase * 1.62).cos().abs() * 0.21)
            })
            .collect::<Vec<_>>(),
    )));
    let weak = ui.as_weak();
    let generation = Cell::new(0_u32);
    player.on_seek(move |value, _| {
        println!("FIXTURE_SEEK {value:.2}");
        if let Some(ui) = weak.upgrade() {
            generation.set(generation.get() + 1);
            let player = ui.global::<Playback>();
            player.set_seek_generation(generation.get().to_string().into());
            player.set_position(value);
        }
    });
    let weak = ui.as_weak();
    player.on_command(move |command| {
        if command == "Play"
            && let Some(ui) = weak.upgrade()
        {
            let player = ui.global::<Playback>();
            player.set_playing(!player.get_playing());
        }
    });
    let clock = Timer::default();
    let weak = ui.as_weak();
    clock.start(TimerMode::Repeated, Duration::from_millis(40), move || {
        if let Some(ui) = weak.upgrade() {
            let player = ui.global::<Playback>();
            if player.get_playing() {
                player.set_position((player.get_position() + 0.04).min(duration));
            }
        }
    });

    page.set_album_id("fixture-album".into());
    page.set_artist_id("fixture-artist".into());
    ui.global::<InfoModel>()
        .on_load(|kind, id| println!("FIXTURE_INFO {kind} {id}"));
    let image = slint::Image::load_from_path(&cover_path)?;
    page.set_cover(image.clone());
    page.set_blur(image);

    lyrics.set_id("fixture".into());
    lyrics.set_open(env::var_os("PP_FIXTURE_PLAYER").is_none());
    lyrics.set_layout(match env::var("PP_FIXTURE_LAYOUT").as_deref() {
        Ok("b") => 1,
        Ok("c") => 2,
        _ => i32::from(env::var_os("PP_FIXTURE_IMMERSIVE").is_some()),
    });
    let state = env::var("PP_FIXTURE_STATE").unwrap_or_else(|_| "synced".into());
    lyrics.set_state(
        if matches!(state.as_str(), "synced" | "plain") {
            "ready"
        } else {
            &state
        }
        .into(),
    );
    lyrics.set_synced(state == "synced");
    lyrics.set_lines(ModelRc::from(Rc::new(VecModel::from(lines))));
    let weak = ui.as_weak();
    lyrics.on_adjust(move |_, delta| {
        if let Some(ui) = weak.upgrade() {
            let model = ui.global::<LyricsModel>();
            model.set_adjustment(model.get_adjustment() + delta);
        }
    });
    let preferences = ui.global::<PlayingPreferences>();
    preferences.set_loaded(true);
    let weak = ui.as_weak();
    preferences.on_change(move |key, value| {
        if key == "lyrics"
            && let Some(ui) = weak.upgrade()
        {
            ui.global::<LyricsModel>().set_layout(value);
        }
    });

    ui.global::<SpectrumModel>().set_on(false);
    let (width, height) = env::var("PP_FIXTURE_SIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
        })
        .unwrap_or((1280., 800.));
    ui.window().set_size(slint::LogicalSize::new(width, height));
    if env::var_os("PP_FIXTURE_MAXIMIZED").is_some() {
        ui.window().set_maximized(true);
    }
    ui.run()?;
    Ok(())
}
