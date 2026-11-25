use super::albums::actions::{counted, duration, split_album};
use crate::Context;
use pp_app::{
    App,
    library::{Browse, Filter},
};
use pp_ui::{Details, MainWindow};
use slint::ComponentHandle;

#[path = "browse_support/detail.rs"]
pub mod detail;
use detail::{DetailRequest, Header, HeaderResult};

pub fn install(ui: &MainWindow, ctx: &Context) {
    detail::actions(ui, ctx);
    let weak = ui.as_weak();
    let ctx = ctx.clone();
    ui.global::<Details>().on_load_album(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let request = DetailRequest::begin(&ui, "Album", id.to_string());
        ctx.submit(move |app, view| async move {
            tokio::spawn(async move {
                let data = load(&app, &request.raw).await;
                request.finish(app, view, data).await;
            });
            Ok(())
        });
    });
}

async fn load(app: &App, raw: &str) -> HeaderResult {
    let (id, target) = split_album(raw);
    let Some(data) = app.library().album(id.into()).await? else {
        return Ok(None);
    };
    let a = data.album;
    let mut facts = vec![
        counted(a.track_count, "track", "tracks"),
        duration(a.duration_secs),
    ];
    if let Some(year) = a.year {
        facts.insert(0, year.to_string());
    }
    if let Some(quality) = a.quality {
        facts.push(quality);
    }
    let mut h = Header::new(a.title, facts.join(" · "));
    h.cover = a.cover_id;
    h.artist = Some((a.artist_id, a.artist));
    h.reveal = target.and_then(|id| data.tracks.iter().position(|t| t.id == id));
    if let Some(name) = a.genre {
        let genres = app
            .library()
            .genres(Some(Browse {
                filter: Filter {
                    text: name.clone(),
                    ..Default::default()
                },
                limit: Some(20),
                ..Default::default()
            }))
            .await?;
        if let Some(genre) = genres.items.into_iter().find(|g| g.name == name) {
            h.genre = Some((genre.id, name));
        }
    }
    Ok(Some(h))
}
