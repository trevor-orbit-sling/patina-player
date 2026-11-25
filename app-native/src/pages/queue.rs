use super::albums::actions::{counted, duration};
use crate::{Context, View, model};
use pp_app::{App, player::QueueItem};
use pp_ui::{Connection, MainWindow, QueueModel, QueueRow, Shell, TracksModel};
use slint::ComponentHandle;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

fn row(item: QueueItem) -> QueueRow {
    let track = item.track;
    QueueRow {
        id: item.queue_id.into(),
        track_id: track.id.into(),
        title: track.title.into(),
        artist: track.artist.into(),
        album_id: track.album_id.into(),
        artist_id: track.artist_id.into(),
        time: duration(track.duration_secs).into(),
    }
}

async fn refresh(app: App, view: View, account: String, serial: Arc<AtomicU64>, generation: u64) {
    let current = app.player().state().current;
    let result = app.queue().items().await;
    view.update(move |ui| {
        let shell = ui.global::<Shell>();
        if !shell.get_queue_open()
            || ui.global::<Connection>().get_active_id() != account
            || serial.load(Ordering::Relaxed) != generation
        {
            return;
        }
        let m = ui.global::<QueueModel>();
        m.set_loading(false);
        let all = match result {
            Ok(rows) => rows,
            Err(error) => {
                m.set_error(error.message.into());
                return;
            }
        };
        let id = current.as_ref().map(|row| row.queue_id.as_str());
        let start = id
            .and_then(|id| all.iter().position(|item| item.queue_id == id))
            .map_or(0, |index| index + 1);
        let duration_secs = all
            .iter()
            .skip(start)
            .map(|q| q.track.duration_secs)
            .sum::<i64>();
        let next_count = all.len() - start;
        m.set_summary(
            if next_count == 0 {
                String::new()
            } else {
                format!(
                    "{} up next · {}",
                    counted(next_count as i64, "track", "tracks"),
                    duration(duration_secs)
                )
            }
            .into(),
        );
        if let Some(item) = current {
            ui.global::<TracksModel>()
                .set_current_track(item.track.id.as_str().into());
            m.set_current(row(item));
        } else {
            m.set_current(QueueRow::default());
        }
        m.set_next(model(all.into_iter().skip(start).map(row).collect()));
        m.set_error("".into());
    });
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let m = ui.global::<QueueModel>();
    let serial = Arc::new(AtomicU64::new(0));
    {
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        m.on_refresh(move || {
            let Some(ui) = weak.upgrade() else { return };
            let account = ui.global::<Connection>().get_active_id().to_string();
            ui.global::<QueueModel>().set_loading(true);
            let generation = serial.fetch_add(1, Ordering::Relaxed) + 1;
            let serial = serial.clone();
            ctx.submit(move |app, view| async move {
                tokio::spawn(refresh(app, view, account, serial, generation));
                Ok(())
            });
        });
    }
    let ctx = ctx.clone();
    let weak = ui.as_weak();
    m.on_command(move |cmd, id, before| {
        let Some(ui) = weak.upgrade() else { return };
        let account = ui.global::<Connection>().get_active_id().to_string();
        if cmd == "move" && id == before {
            return;
        }
        ctx.submit(move |app, _| async move {
            if !super::albums::active(&app, &account) {
                return Ok(());
            }
            match cmd.as_str() {
                "clear" => app.queue().clear().await,
                "play" => app.queue().play_item(id.to_string()).await,
                "remove" => app.queue().remove_item(id.to_string()).await,
                "move" => {
                    app.queue()
                        .move_item(
                            id.to_string(),
                            (!before.is_empty()).then(|| before.to_string()),
                        )
                        .await
                }
                _ => Ok(()),
            }
        });
    });
}
