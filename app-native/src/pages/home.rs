use crate::{Context, View, model, raster};
use pp_app::{App, Failure, library::Browse};
use pp_ui::{Connection, HomeModel, HomeShelf, MainWindow, RecordTile};
use slint::{ComponentHandle, Model};

use super::albums::actions;

pub fn install(ui: &MainWindow, ctx: &Context) {
    let home = ui.global::<HomeModel>();
    {
        let ctx = ctx.clone();
        let weak = ui.as_weak();
        home.on_play(move |kind, id, command| {
            let Some(ui) = weak.upgrade() else { return };
            let target = ui.global::<Connection>().get_active_id().to_string();
            let kind = kind.to_string();
            let id = id.to_string();
            ctx.submit(move |app, _| async move {
                if account(&app) != target {
                    return Ok(());
                }
                let tracks = actions::tracks(&app, &kind, id).await?;
                actions::play(&app, tracks, command).await
            });
        });
    }
    {
        let ctx = ctx.clone();
        home.on_shuffle(move || {
            ctx.submit(|app, _| async move { app.player().shuffle_all().await });
        });
    }
    let ctx = ctx.clone();
    home.on_refresh(move || {
        ctx.submit(|app, view| async move {
            tokio::spawn(async move {
                let _ = refresh(&app, &view).await;
            });
            Ok(())
        });
    });
}

fn account(app: &App) -> String {
    app.server()
        .list()
        .into_iter()
        .find(|s| s.active)
        .map_or_else(String::new, |s| s.id)
}

pub async fn refresh(app: &App, view: &View) -> Result<(), Failure> {
    let source = account(app);
    match read(app, view, &source).await {
        Ok(()) => Ok(()),
        Err(error) => {
            view.update(move |ui| {
                if ui.global::<Connection>().get_active_id() != source {
                    return;
                }
                let home = ui.global::<HomeModel>();
                home.set_loading(false);
                home.set_error(error.message.into());
            });
            Ok(())
        }
    }
}

async fn read(app: &App, view: &View, source: &str) -> Result<(), Failure> {
    let mut shelves = Vec::new();
    let mut covers = Vec::new();
    for shelf in app.library().home().await? {
        let title = match shelf.id {
            "recently-added" => "Recently added",
            "recently-played" => "Recently played",
            "favourite-albums" => "Favourite albums",
            _ => "Random picks",
        };
        if shelf.albums.is_empty() {
            continue;
        }
        let mut tiles = Vec::new();
        for album in shelf.albums {
            if let Some(cover) = album.cover_id {
                covers.push((shelves.len(), tiles.len(), album.id.clone(), cover));
            }
            tiles.push((
                album.id,
                album.title,
                album.artist,
                album.artist_id,
                album.favourite,
            ));
        }
        shelves.push((title, "Album", tiles));
    }
    let playlists = app
        .library()
        .playlists(Some(Browse {
            limit: Some(16),
            ..Default::default()
        }))
        .await?;
    if !playlists.items.is_empty() {
        shelves.push((
            "Mixes",
            "Playlist",
            playlists
                .items
                .into_iter()
                .map(|p| {
                    (
                        p.id,
                        p.name,
                        actions::counted(p.track_count, "track", "tracks"),
                        String::new(),
                        false,
                    )
                })
                .collect(),
        ));
    }
    let target = source.to_owned();
    view.update(move |ui| {
        if ui.global::<Connection>().get_active_id() != target {
            return;
        }
        let home = ui.global::<HomeModel>();
        let previous = if home.get_shelf_account() == target {
            home.get_shelves()
        } else {
            Default::default()
        };
        home.set_shelf_account(target.into());
        home.set_shelves(model(
            shelves
                .into_iter()
                .map(|(title, route, albums)| {
                    let old = previous
                        .iter()
                        .find(|shelf| shelf.title == title && shelf.route == route);
                    HomeShelf {
                        title: title.into(),
                        route: route.into(),
                        albums: model(
                            albums
                                .into_iter()
                                .map(|(id, title, artist, artist_id, favourite)| {
                                    let art = old
                                        .as_ref()
                                        .and_then(|shelf| {
                                            shelf.albums.iter().find(|row| row.id == id)
                                        })
                                        .map(|row| row.art)
                                        .unwrap_or_default();
                                    RecordTile {
                                        id: id.into(),
                                        title: title.into(),
                                        artist: artist.into(),
                                        artist_id: artist_id.into(),
                                        favourite,
                                        art,
                                        ..Default::default()
                                    }
                                })
                                .collect(),
                        ),
                    }
                })
                .collect(),
        ));
        home.set_loading(false);
        home.set_error("".into());
    });
    let app = app.clone();
    let view = view.clone();
    let source = source.to_owned();
    tokio::spawn(async move {
        for (shelf, index, id, cover) in covers {
            if account(&app) != source {
                break;
            }
            if let Ok(pixels) = app.covers().rgba(&cover, 192).await {
                let source = source.clone();
                view.update(move |ui| {
                    if ui.global::<Connection>().get_active_id() != source {
                        return;
                    }
                    if let Some(shelf) = ui.global::<HomeModel>().get_shelves().row_data(shelf)
                        && let Some(mut row) = shelf.albums.row_data(index)
                        && row.id == id
                    {
                        row.art = raster(pixels);
                        shelf.albums.set_row_data(index, row);
                    }
                });
            }
        }
    });
    Ok(())
}
