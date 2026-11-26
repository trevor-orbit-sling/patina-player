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
use std::{
    cell::Cell,
    env, fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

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

fn artwork(path: &Path) -> Result<(slint::Image, slint::Image), Box<dyn std::error::Error>> {
    let pixels = pp_app::covers::blur_background(&fs::read(path)?)?;
    let blur = slint::Image::from_rgba8(
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &pixels.pixels,
            pixels.width,
            pixels.height,
        ),
    );
    Ok((slint::Image::load_from_path(path)?, blur))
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
    let (cover, blur) = artwork(&cover_path)?;
    page.set_direction(3);
    page.set_cover(cover.clone());
    page.set_blur(blur.clone());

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
    if let Some(second) = env::var_os("PP_FIXTURE_NEXT_COVER") {
        let next = artwork(&PathBuf::from(second))?;
        let art = [(cover, blur), next];
        let thumbs = [art[0].0.clone(), art[1].0.clone()];
        let thumb_window = ui.as_weak();
        ui.global::<NowPlayingModel>().on_load_next(move |id| {
            if let Some(ui) = thumb_window.upgrade() {
                let model = ui.global::<NowPlayingModel>();
                let index = id
                    .strip_prefix("fixture-")
                    .and_then(|v| v.parse::<usize>().ok());
                model.set_next_art_id(id);
                model.set_next_art(index.map(|n| thumbs[n % 2].clone()).unwrap_or_default());
            }
        });
        let saved_lines = lyrics.get_lines();
        let titles = ["The Long Way Home", "After the Rain", "Field Notes"];
        player.set_queue(ModelRc::new(VecModel::from(
            titles
                .iter()
                .enumerate()
                .map(|(i, title)| Entry {
                    id: format!("fixture-{i}").into(),
                    title: (*title).into(),
                    detail: "Still Weather".into(),
                })
                .collect::<Vec<_>>(),
        )));
        player.set_queue_id("fixture-0".into());
        lyrics.set_id("fixture-0".into());
        let weak = ui.as_weak();
        player.on_command(move |command| {
            let Some(ui) = weak.upgrade() else { return };
            let player = ui.global::<Playback>();
            if command == "Play" {
                player.set_playing(!player.get_playing());
                return;
            }
            let index = match command.as_str() {
                "Next" => (player.get_queue_index() + 1).min(2),
                "Previous" => (player.get_queue_index() - 1).max(0),
                _ => return,
            };
            let id = format!("fixture-{index}");
            player.set_queue_index(index);
            player.set_queue_id(id.as_str().into());
            player.set_title(titles[index as usize].into());
            let page = ui.global::<NowPlayingModel>();
            page.set_direction(index * 5);
            page.set_cover(art[index as usize % 2].0.clone());
            page.set_blur(art[index as usize % 2].1.clone());
            let lyrics = ui.global::<LyricsModel>();
            lyrics.set_state("loading".into());
            lyrics.set_id(id.clone().into());
            lyrics.set_lines(Default::default());
            let weak = ui.as_weak();
            let lines = saved_lines.clone();
            Timer::single_shot(Duration::from_millis(1100), move || {
                if let Some(ui) = weak.upgrade()
                    && ui.global::<Playback>().get_queue_id() == id
                {
                    let lyrics = ui.global::<LyricsModel>();
                    if index == 1 {
                        lyrics.set_state("empty".into());
                    } else {
                        lyrics.set_lines(lines);
                        lyrics.set_state("ready".into());
                    }
                }
            });
        });
    }
    let preferences = ui.global::<PlayingPreferences>();
    preferences.set_loaded(true);
    preferences.set_moving_background(env::var_os("PP_FIXTURE_STATIC").is_none());
    let weak = ui.as_weak();
    preferences.on_change(move |key, value| {
        if key == "lyrics"
            && let Some(ui) = weak.upgrade()
        {
            ui.global::<LyricsModel>().set_layout(value);
        } else if key == "moving-background"
            && let Some(ui) = weak.upgrade()
        {
            ui.global::<PlayingPreferences>()
                .set_moving_background(value != 0);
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
    if env::var_os("PP_FIXTURE_MAXIMIZED").is_none() {
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(300), move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().set_size(slint::LogicalSize::new(width, height));
            }
        });
    }
    ui.run()?;
    Ok(())
}
