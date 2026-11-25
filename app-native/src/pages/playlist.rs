use crate::Context;
use pp_ui::{Details, MainWindow};
use slint::ComponentHandle;

use super::album::detail::{DetailRequest, Header};
use super::albums::actions::{counted, duration};

pub fn install(ui: &MainWindow, ctx: &Context) {
    let weak = ui.as_weak();
    let ctx = ctx.clone();
    ui.global::<Details>().on_load_playlist(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let request = DetailRequest::begin(&ui, "Playlist", id.to_string());
        ctx.submit(move |app, view| async move {
            tokio::spawn(async move {
                let data = app
                    .library()
                    .playlist(request.raw.clone())
                    .await
                    .map(|playlist| {
                        playlist.map(|p| {
                            Header::new(
                                p.name,
                                format!(
                                    "{} · {}",
                                    counted(p.track_count, "track", "tracks"),
                                    duration(p.duration_secs)
                                ),
                            )
                        })
                    });
                request.finish(app, view, data).await;
            });
            Ok(())
        });
    });
}
