#![forbid(unsafe_code)]
//! Isolated display fixture for worst-case lyric and metadata layout.
use pp_theme::{Contrast, Mode, Spec, Variant};
use pp_ui::{
    Entry, InfoModel, LyricLine, LyricsModel, MainWindow, NowPlayingModel, Playback, Shell,
    SimilarArtist, SpectrumModel, Theme,
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{env, path::PathBuf, rc::Rc};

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
    let tokens = pp_theme::generate(
        0xff3e9e8f,
        Variant::TonalSpot,
        Spec::V2021,
        Contrast::Default,
        mode,
    )?;
    pp_ui::apply_theme(&ui.global::<Theme>(), &tokens, mode)?;
    let shell = ui.global::<Shell>();
    shell.set_ready(true);
    shell.set_step(-1);
    shell.set_page("Now Playing".into());
    let player = ui.global::<Playback>();
    player.set_queue_id("fixture".into());
    player.set_queue_index(0);
    player.set_title(format!("東京の夜 🌙 — {}", "A very long title ".repeat(14)).into());
    player.set_artist("山下 達郎 · Björk · 🎼".into());
    player.set_duration(800.);
    player.set_position(101.);
    player.set_volume(0.6);
    player.set_queue(ModelRc::new(VecModel::from(vec![Entry {
        id: "fixture".into(),
        title: "東京の夜".into(),
        detail: "山下 達郎".into(),
    }])));
    player.on_seek(|value, _| println!("FIXTURE_SEEK {value:.1}"));
    let page = ui.global::<NowPlayingModel>();
    page.set_album_id("fixture-album".into());
    page.set_artist_id("fixture-artist".into());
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
    ui.global::<InfoModel>()
        .on_load(|kind, id| println!("FIXTURE_INFO {kind} {id}"));
    page.set_album("Été à 東京 — a record with a very long name".into());
    let path = env::var_os("PP_FIXTURE_COVER")
        .map(PathBuf::from)
        .unwrap_or_else(|| "app/src/lib/api/mock/covers/vespertine.png".into());
    let image = slint::Image::load_from_path(&path)?;
    page.set_cover(image.clone());
    page.set_blur(image);
    let lyrics = ui.global::<LyricsModel>();
    lyrics.set_open(env::var_os("PP_FIXTURE_PLAYER").is_none());
    if env::var_os("PP_FIXTURE_IMMERSIVE").is_some() {
        lyrics.set_layout(1);
    }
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
    let weak = ui.as_weak();
    lyrics.on_adjust(move |_, delta| {
        if let Some(ui) = weak.upgrade() {
            let model = ui.global::<LyricsModel>();
            model.set_adjustment(model.get_adjustment() + delta);
        }
    });
    lyrics.set_lines(ModelRc::from(Rc::new(VecModel::from(
        (0..400)
            .map(|i| LyricLine {
                text: if i == 50 {
                    format!(
                        "東京 🌙 {}",
                        "Long lyric line with CJK 歌詞 and emoji 🎵 ".repeat(8)
                    )
                    .into()
                } else if i == 51 {
                    "".into()
                } else {
                    format!("Line {i} · それでも歌う 🎶").into()
                },
                start: i * 2000,
                end: (i + 1) * 2000,
            })
            .collect::<Vec<_>>(),
    ))));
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
