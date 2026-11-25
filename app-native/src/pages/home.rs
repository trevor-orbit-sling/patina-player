use crate::{Context, View, model, raster};
use pp_app::{App, Failure};
use pp_ui::{HomeModel, MainWindow, RecordTile};
use slint::{ComponentHandle, Model};

pub fn install(ui: &MainWindow, ctx: &Context) {
    let ctx = ctx.clone();
    ui.global::<HomeModel>().on_play(move |id| {
        let id = id.to_string();
        ctx.submit(move |app, _| async move {
            let tracks = app.library().album_track_ids(id).await?;
            app.player().play_now(tracks, None).await
        });
    });
}
pub async fn refresh(app: &App, view: &View) -> Result<(), Failure> {
    let account = app
        .server()
        .list()
        .into_iter()
        .find(|s| s.active)
        .map(|s| s.id);
    let shelf = app
        .library()
        .home()
        .await?
        .into_iter()
        .find(|s| s.id == "recently-added");
    let albums = shelf.map(|s| s.albums).unwrap_or_default();
    let covers = albums
        .iter()
        .enumerate()
        .filter_map(|(i, a)| Some((i, a.id.clone(), a.cover_id.clone()?)))
        .collect::<Vec<_>>();
    let source = account.clone().unwrap_or_default();
    view.update(move |ui| {
        if ui.global::<pp_ui::Connection>().get_active_id() != source {
            return;
        }
        ui.global::<HomeModel>().set_albums(model(
            albums
                .into_iter()
                .map(|a| RecordTile {
                    id: a.id.into(),
                    title: a.title.into(),
                    artist: a.artist.into(),
                    art: Default::default(),
                })
                .collect(),
        ))
    });
    let app = app.clone();
    let view = view.clone();
    tokio::spawn(async move {
        for (i, id, cover) in covers {
            if app
                .server()
                .list()
                .into_iter()
                .find(|s| s.active)
                .map(|s| s.id)
                != account
            {
                break;
            }
            if let Ok(pixels) = app.covers().rgba(&cover, 300).await {
                let source = account.clone().unwrap_or_default();
                view.update(move |ui| {
                    if ui.global::<pp_ui::Connection>().get_active_id() != source {
                        return;
                    }
                    let rows = ui.global::<HomeModel>().get_albums();
                    if let Some(mut album) = rows.row_data(i)
                        && album.id == id
                    {
                        album.art = raster(pixels);
                        rows.set_row_data(i, album);
                    }
                });
            }
        }
    });
    Ok(())
}
