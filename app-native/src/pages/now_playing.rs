use crate::{Context, model, raster};
use pp_app::prefs::ProgressStyle;
use pp_ui::{MainWindow, NowPlayingModel, Playback, SimilarArtist};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    hash::{BuildHasher, RandomState},
};

/// Patch the shared Tauri/native view document without discarding unrelated choices.
pub fn patch_ui(
    document: Option<serde_json::Value>,
    section: &str,
    key: &str,
    value: serde_json::Value,
) -> serde_json::Value {
    let mut document = document
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    if !document[section].is_object() {
        document[section] = serde_json::json!({});
    }
    document[section][key] = value;
    document
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let pictures = ctx.clone();
    let window = ui.as_weak();
    ui.global::<NowPlayingModel>().on_load_next(move |id| {
        let Some(ui) = window.upgrade() else { return };
        let page = ui.global::<NowPlayingModel>();
        if page.get_next_art_id() == id {
            return;
        }
        page.set_next_art_id(id.clone());
        page.set_next_art(Default::default());
        if id.is_empty() {
            return;
        }
        let account = ui.global::<pp_ui::Connection>().get_active_id().to_string();
        pictures.submit(move |app, view| async move {
            tokio::spawn(async move {
                let Ok(queue) = app.queue().items().await else {
                    return;
                };
                let cover = queue
                    .into_iter()
                    .find(|row| row.queue_id == id.as_str())
                    .and_then(|row| row.track.cover_id);
                if let Some(cover) = cover
                    && let Ok(pixels) = app.covers().rgba(&cover, 48).await
                {
                    view.update(move |ui| {
                        let page = ui.global::<NowPlayingModel>();
                        if page.get_next_art_id() == id
                            && ui.global::<pp_ui::Connection>().get_active_id() == account
                        {
                            page.set_next_art(raster(pixels));
                        }
                    });
                }
            });
            Ok(())
        });
    });
    let favourite = ctx.clone();
    ui.global::<NowPlayingModel>()
        .on_toggle_favourite(move |id, value| {
            let id = id.to_string();
            favourite.submit(move |app, view| async move {
                if let Some(item) = app
                    .player()
                    .state()
                    .current
                    .filter(|item| item.queue_id == id)
                {
                    app.player().set_favourite(item.track.id, value).await?;
                    view.update(move |ui| {
                        if ui.global::<Playback>().get_queue_id() == id {
                            ui.global::<NowPlayingModel>().set_favourite(value);
                        }
                    });
                }
                Ok(())
            });
        });
    let worker = ctx.clone();
    ui.global::<NowPlayingModel>().on_rate(move |id, rating| {
        let id = id.to_string();
        worker.submit(move |app, view| async move {
            if let Some(row) = app.player().state().current.filter(|item| item.queue_id == id) {
                app.local().rate(row.track.id, rating as u8).await?;
                view.update(move |ui| {
                    if ui.global::<Playback>().get_queue_id() == id {
                        ui.global::<NowPlayingModel>().set_rating(rating);
                    }
                });
            }
            Ok(())
        });
    });
    let ctx = ctx.clone();
    let requested_art = RefCell::new(None);
    let weak = ui.as_weak();
    let directions = RandomState::new();
    ui.global::<NowPlayingModel>().on_load(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let source = ui.global::<pp_ui::Connection>().get_active_id();
        let key = (
            source,
            id.clone(),
            ui.global::<NowPlayingModel>().get_art_revision(),
        );
        let needs_art = requested_art.borrow().as_ref() != Some(&key);
        let revision = key.2;
        if needs_art {
            let changed_track = requested_art
                .borrow()
                .as_ref()
                .is_none_or(|(old_source, old_id, _)| old_source != &key.0 || old_id != &key.1);
            let direction = (directions.hash_one((&key.0, &key.1)) % 16) as i32;
            ui.global::<NowPlayingModel>().set_direction(direction);
            if changed_track {
                ui.global::<NowPlayingModel>().set_cover(Default::default());
            }
            if requested_art
                .borrow()
                .as_ref()
                .is_some_and(|(old, _, _)| old != &key.0)
            {
                ui.global::<NowPlayingModel>().set_blur(Default::default());
            }
            requested_art.replace(Some(key));
        }
        let id = id.to_string();
        ctx.submit(move |app, view| async move {
            let state = app.player().state();
            let item = state.current.filter(|item| item.queue_id == id);
            let waveform = app.prefs().get().progress_now_playing == ProgressStyle::Waveform;
            let spectrum = app
                .settings()
                .get("ui".into())
                .and_then(|v| v.get("spectrum")?.get("on")?.as_bool());
            let album = item
                .as_ref()
                .map_or_else(String::new, |item| item.track.album.clone());
            let album_id = item
                .as_ref()
                .map_or_else(String::new, |item| item.track.album_id.clone());
            let artist_id = item
                .as_ref()
                .map_or_else(String::new, |item| item.track.artist_id.clone());
            let track_id = item.as_ref().map(|item| item.track.id.clone());
            let favourite = item.as_ref().is_some_and(|item| item.track.favourite);
            let rating = match track_id.as_ref().filter(|_| app.local().is_active()) {
                Some(track) => i32::from(app.local().rating(track.clone()).await?),
                None => 0,
            };
            let cover = item.and_then(|item| item.track.cover_id);
            let account = app.library().source_id().unwrap_or_default();
            let identity = id.clone();
            view.update(move |ui| {
                if ui.global::<Playback>().get_queue_id() == identity {
                    let page = ui.global::<NowPlayingModel>();
                    page.set_album(album.into());
                    page.set_favourite(favourite);
                    page.set_rating(rating);
                    page.set_album_id(album_id.into());
                    page.set_artist_id(artist_id.into());
                    page.set_artists(Default::default());
                    page.set_waveform(waveform);
                    let visualizer = ui.global::<pp_ui::SpectrumModel>();
                    visualizer.set_explicit_choice(spectrum.is_some());
                    visualizer.set_on(
                        spectrum.unwrap_or(!ui.global::<pp_ui::Theme>().get_reduced_motion()),
                    );
                }
            });
            if let Some(track_id) = track_id {
                let credits_app = app.clone();
                let credits_view = view.clone();
                let identity = id.clone();
                let source = account.clone();
                tokio::spawn(async move {
                    if let Ok(credits) = credits_app.library().track_artists(track_id).await {
                        credits_view.update(move |ui| {
                            if ui.global::<Playback>().get_queue_id() == identity
                                && ui.global::<pp_ui::Connection>().get_active_id() == source
                            {
                                ui.global::<NowPlayingModel>().set_artists(model(
                                    credits
                                        .into_iter()
                                        .map(|artist| SimilarArtist {
                                            id: artist.id.into(),
                                            name: artist.name.into(),
                                        })
                                        .collect(),
                                ));
                            }
                        });
                    }
                });
            }
            if !needs_art {
                return Ok(());
            }
            tokio::spawn(async move {
                let blurred = match &cover {
                    Some(cover) => app.covers().blurred_rgba(cover).await.ok(),
                    None => None,
                };
                let identity = id.clone();
                let source = account.clone();
                view.update(move |ui| {
                    if ui.global::<Playback>().get_queue_id() == identity
                        && ui.global::<pp_ui::Connection>().get_active_id() == source
                        && ui.global::<NowPlayingModel>().get_art_revision() == revision
                    {
                        ui.global::<NowPlayingModel>()
                            .set_blur(blurred.map(raster).unwrap_or_default());
                    }
                });
                if let Some(cover) = cover
                    && let Ok(pixels) = app.covers().player_rgba(&cover, 1024).await
                {
                    view.update(move |ui| {
                        if ui.global::<Playback>().get_queue_id() == id
                            && ui.global::<pp_ui::Connection>().get_active_id() == account
                            && ui.global::<NowPlayingModel>().get_art_revision() == revision
                        {
                            ui.global::<NowPlayingModel>().set_cover(raster(pixels));
                        }
                    });
                }
            });
            Ok(())
        });
    });
}

#[cfg(test)]
mod tests {
    use super::patch_ui;
    use serde_json::json;

    #[test]
    fn patches_shared_view_preferences_without_losing_other_fields() {
        let original = json!({"lyrics": {"layout": "split", "future": true}, "spectrum": {"on": true}, "albums": {"view": "grid"}});
        let updated = patch_ui(Some(original), "lyrics", "layout", json!("immersive"));
        assert_eq!(updated["lyrics"]["layout"], "immersive");
        assert_eq!(updated["lyrics"]["future"], true);
        assert_eq!(updated["spectrum"]["on"], true);
        assert_eq!(updated["albums"]["view"], "grid");
        assert_eq!(
            patch_ui(
                Some(json!({"lyrics": 4})),
                "lyrics",
                "layout",
                json!("split")
            )["lyrics"]["layout"],
            "split"
        );
    }
}
