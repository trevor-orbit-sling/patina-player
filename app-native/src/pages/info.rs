use crate::{Context, View, model, raster};
use pp_app::{App, Failure, info::InfoEvent};
use pp_ui::{InfoModel, MainWindow, NPInfoLink, SimilarArtist};
use slint::ComponentHandle;

async fn fetch(app: &App, view: &View, kind: String, id: String) -> Result<(), Failure> {
    let info = if kind == "artist" {
        app.info().artist(id.clone()).await?
    } else {
        app.info().album(id.clone()).await?
    };
    let image = info.image.clone();
    let cover = info.cover_id.clone();
    let source = app
        .server()
        .list()
        .into_iter()
        .find(|s| s.active)
        .map(|s| s.id)
        .unwrap_or_default();
    let art_kind = kind.clone();
    let art_id = id.clone();
    let art_app = app.clone();
    let art_view = view.clone();
    tokio::spawn(async move {
        let pixels = if let Some(image) = image {
            art_app.info().image_rgba(&image, 144).await.ok()
        } else if let Some(cover) = cover {
            art_app.covers().player_rgba(&cover, 144).await.ok()
        } else {
            None
        };
        if let Some(pixels) = pixels {
            art_view.update(move |ui| {
                let state = ui.global::<InfoModel>();
                if state.get_kind() == art_kind
                    && state.get_id() == art_id
                    && ui.global::<pp_ui::Connection>().get_active_id() == source
                {
                    state.set_art(raster(pixels));
                }
            });
        }
    });
    view.update(move |ui| {
        let state = ui.global::<InfoModel>();
        if state.get_kind() != kind || state.get_id() != id {
            return;
        }
        state.set_name(info.name.into());
        state.set_facts(if kind == "artist" {
            format!("{} albums · {} tracks", info.album_count, info.track_count).into()
        } else {
            let duration = if info.duration_secs < 60 {
                format!("{} sec", info.duration_secs)
            } else {
                format!("{} min", info.duration_secs / 60)
            };
            let formats = if info.formats.is_empty() {
                String::new()
            } else {
                format!(" · {}", info.formats.join(", "))
            };
            format!(
                "{} tracks · {duration}{}{}",
                info.track_count,
                info.year.map_or_else(String::new, |y| format!(" · {y}")),
                formats
            )
            .into()
        });
        state.set_text(info.paragraphs.join("\n\n").into());
        state.set_links(model(
            info.links
                .into_iter()
                .map(|link| NPInfoLink {
                    label: link.label.into(),
                    url: link.url.into(),
                })
                .collect(),
        ));
        state.set_similar(model(
            info.similar_artists
                .into_iter()
                .map(|a| SimilarArtist {
                    id: a.id.unwrap_or_default().into(),
                    name: a.name.into(),
                })
                .collect(),
        ));
        state.set_state(if info.loading { "loading" } else { "ready" }.into());
    });
    Ok(())
}
pub async fn updated(app: &App, view: &View, event: InfoEvent) {
    if app
        .server()
        .list()
        .into_iter()
        .find(|s| s.active)
        .map(|s| s.id)
        .as_deref()
        != Some(event.server_id.as_str())
    {
        return;
    }
    if event.error.is_some() {
        view.update(move |ui| {
            let state = ui.global::<InfoModel>();
            if state.get_kind() == event.kind && state.get_id() == event.id {
                state.set_state("error".into());
            }
        });
    } else if let Err(e) = fetch(app, view, event.kind, event.id).await {
        view.error(e);
    }
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let worker = ctx.clone();
    ui.global::<InfoModel>().on_load(move |kind, id| {
        let (kind, id) = (kind.to_string(), id.to_string());
        worker.submit(move |app, view| async move {
            let k = kind.clone();
            let i = id.clone();
            view.update(move |ui| {
                let state = ui.global::<InfoModel>();
                state.set_kind(k.into());
                state.set_id(i.into());
                state.set_art(Default::default());
                state.set_text("".into());
                state.set_state("loading".into());
                state.set_links(Default::default());
                state.set_similar(Default::default());
            });
            tokio::spawn(async move {
                if fetch(&app, &view, kind.clone(), id.clone()).await.is_err() {
                    view.update(move |ui| {
                        let state = ui.global::<InfoModel>();
                        if state.get_kind() == kind && state.get_id() == id {
                            state.set_state("error".into());
                        }
                    });
                }
            });
            Ok(())
        });
    });
    let worker = ctx.clone();
    let weak = ui.as_weak();
    ui.global::<InfoModel>().on_retint(move || {
        let Some(ui) = weak.upgrade() else { return };
        let info = ui.global::<InfoModel>();
        if info.get_kind() != "album" || info.get_id().is_empty() {
            return;
        }
        let id = info.get_id().to_string();
        worker.submit(move |app, view| async move {
            tokio::spawn(async move {
                let _ = fetch(&app, &view, "album".into(), id).await;
            });
            Ok(())
        });
    });
    let worker = ctx.clone();
    ui.global::<InfoModel>().on_external(move |url| {
        let url = url.to_string();
        worker.submit(move |app, _| async move { app.info().open_external(url) });
    });
    let worker = ctx.clone();
    ui.global::<InfoModel>().on_action(move |kind, id, action| {
        let (kind, id, action) = (kind.to_string(), id.to_string(), action.to_string());
        worker.submit(move |app, _| async move {
            let ids = if kind == "artist" && action == "shuffle" {
                app.library()
                    .track_ids(Some(pp_app::library::Browse {
                        limit: Some(500),
                        filter: pp_app::library::Filter {
                            artist_id: Some(id),
                            ..Default::default()
                        },
                        ..Default::default()
                    }))
                    .await?
            } else if kind == "artist" {
                app.info()
                    .artist_top_songs(id, 20)
                    .await?
                    .into_iter()
                    .map(|t| t.id)
                    .collect()
            } else {
                app.library().album_track_ids(id).await?
            };
            if action == "shuffle" {
                app.player().set_shuffle(true).await?;
            }
            if action == "queue" {
                app.queue().add(ids, None).await
            } else {
                app.player().play_now(ids, None).await
            }
        });
    });
}
