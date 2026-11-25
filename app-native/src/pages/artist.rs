use crate::{Context, View, model};
use pp_app::{App, Event, info::Info};
use pp_ui::{CatalogItem, Details, InfoLink, MainWindow};
use slint::ComponentHandle;

use super::album::detail::{DetailRequest, Header, HeaderResult};
use super::albums::actions::counted;

pub fn install(ui: &MainWindow, ctx: &Context) {
    let weak = ui.as_weak();
    let c = ctx.clone();
    let m = ui.global::<Details>();
    m.on_load_artist(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let request = DetailRequest::begin(&ui, "Artist", id.to_string());
        c.submit(move |app, view| async move {
            tokio::spawn(async move {
                let data = load(&app, &request.raw).await;
                request.finish(app, view, data).await;
            });
            Ok(())
        });
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    m.on_info(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let m = ui.global::<Details>();
        m.set_info_loading(true);
        m.set_info_error("".into());
        let request = DetailRequest {
            route: "Artist",
            raw: id.to_string(),
            account: ui.global::<pp_ui::Connection>().get_active_id().to_string(),
        };
        c.submit(move |app, view| async move {
            tokio::spawn(read_info(app, view, request));
            Ok(())
        });
    });
    let c = ctx.clone();
    m.on_open_link(move |url| {
        c.submit(move |app, _| async move { app.info().open_external(url.to_string()) });
    });
}

async fn load(app: &App, id: &str) -> HeaderResult {
    let Some(detail) = app.library().artist(id.into()).await? else {
        return Ok(None);
    };
    let person = detail.artist;
    let mut h = Header::new(
        person.name,
        format!(
            "{} · {}",
            counted(person.album_count, "album", "albums"),
            counted(person.track_count, "track", "tracks")
        ),
    );
    h.cover = person.cover_id;
    h.albums = detail.albums.into_iter().take(32).map(Into::into).collect();
    Ok(Some(h))
}

fn show_info(view: &View, request: DetailRequest, info: Info) {
    view.update(move |ui| {
        if !request.current(&ui) {
            return;
        }
        let m = ui.global::<Details>();
        m.set_info_loading(info.loading);
        m.set_bio(info.paragraphs.join("\n\n").into());
        m.set_links(model(
            info.links
                .into_iter()
                .take(2)
                .map(|link| InfoLink {
                    label: link.label.into(),
                    url: link.url.into(),
                })
                .collect(),
        ));
        m.set_similar(model(
            info.similar_artists
                .into_iter()
                .filter_map(|person| {
                    Some(CatalogItem {
                        id: person.id?.into(),
                        title: person.name.into(),
                        ..Default::default()
                    })
                })
                .take(2)
                .collect(),
        ));
    });
}

async fn read_info(app: App, view: View, request: DetailRequest) {
    let mut events = app.subscribe();
    let read = async {
        let info = app.info().artist(request.raw.clone()).await?;
        let loading = info.loading;
        show_info(&view, request.clone(), info);
        if loading {
            loop {
                match events.recv().await {
                    Ok(Event::InfoUpdated(e))
                        if e.kind == "artist"
                            && e.id == request.raw
                            && e.server_id == request.account =>
                    {
                        if let Some(error) = e.error {
                            return Err(error);
                        }
                        break;
                    }
                    Err(_) => break,
                    _ => {}
                }
            }
            show_info(
                &view,
                request.clone(),
                app.info().artist(request.raw.clone()).await?,
            );
        }
        Ok::<(), pp_app::Failure>(())
    };
    let message = match tokio::time::timeout(std::time::Duration::from_secs(20), read).await {
        Ok(Ok(())) => return,
        Ok(Err(error)) => error.message,
        Err(_) => "The server took too long to respond.".into(),
    };
    view.update(move |ui| {
        if !request.current(&ui) {
            return;
        }
        let m = ui.global::<Details>();
        m.set_info_loading(false);
        m.set_info_error(message.into());
    });
}
