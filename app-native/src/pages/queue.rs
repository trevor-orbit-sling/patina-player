use super::albums::actions::{counted, duration};
use crate::{Context, View, model, raster};
use pp_app::{App, player::QueueItem};
use pp_ui::{Connection, MainWindow, QueueDrop, QueueModel, QueueRow, Shell};
use slint::{ComponentHandle, DataTransfer, Model, SharedString};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

enum Drag {
    Track { index: i32, request: i32 },
    QueueItem(SharedString),
}

fn transfer(drag: Drag) -> DataTransfer {
    let mut data = DataTransfer::default();
    // In-memory data is available inside this window. External drags cannot
    // manufacture these values or queue items in a running account.
    data.set_user_data(std::rc::Rc::new(drag));
    data
}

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
        cover_id: track.cover_id.unwrap_or_default().into(),
        art: Default::default(),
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
            m.set_current(row(item));
        } else {
            m.set_current(QueueRow::default());
        }
        m.set_next(model(all.into_iter().skip(start).map(row).collect()));
        m.set_error("".into());
    });
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let drop = ui.global::<QueueDrop>();
    drop.on_track(|index, request| transfer(Drag::Track { index, request }));
    drop.on_queue_item(|id| transfer(Drag::QueueItem(id)));
    drop.on_item_id(|data| {
        match data
            .user_data()
            .and_then(|v| v.downcast::<Drag>().ok())
            .as_deref()
        {
            Some(Drag::QueueItem(id)) => id.clone(),
            _ => SharedString::default(),
        }
    });
    drop.on_track_index(|data, revision| {
        match data
            .user_data()
            .and_then(|v| v.downcast::<Drag>().ok())
            .as_deref()
        {
            Some(Drag::Track { index, request }) if *request == revision => *index,
            _ => -1,
        }
    });
    let m = ui.global::<QueueModel>();
    let pictures = ctx.clone();
    let window = ui.as_weak();
    m.on_thumbnail(move |index, id, cover| {
        let Some(ui) = window.upgrade() else { return };
        let account = ui.global::<Connection>().get_active_id().to_string();
        let (id, cover) = (id.to_string(), cover.to_string());
        pictures.submit(move |app, view| async move {
            tokio::spawn(async move {
                if !super::albums::active(&app, &account) {
                    return;
                }
                let Ok(pixels) = app.covers().rgba(&cover, 48).await else {
                    return;
                };
                view.update(move |ui| {
                    if ui.global::<Connection>().get_active_id() != account {
                        return;
                    }
                    let rows = ui.global::<QueueModel>().get_next();
                    let index = index as usize;
                    if let Some(mut row) = rows.row_data(index)
                        && row.id == id
                        && row.cover_id == cover
                    {
                        row.art = raster(pixels);
                        rows.set_row_data(index, row);
                    }
                });
            });
            Ok(())
        });
    });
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
        if cmd == "undo" {
            ui.global::<QueueModel>().set_undo_revision("".into());
        }
        ctx.submit(move |app, view| async move {
            if !super::albums::active(&app, &account) {
                return Ok(());
            }
            match cmd.as_str() {
                "clear" | "remove" => {
                    let clear = cmd == "clear";
                    let revision = app
                        .queue()
                        .edit_with_undo((!clear).then(|| id.to_string()))
                        .await?;
                    view.update(move |ui| {
                        if ui.global::<Connection>().get_active_id() == account {
                            let queue = ui.global::<QueueModel>();
                            queue.set_undo_message(
                                if clear {
                                    "Queue cleared"
                                } else {
                                    "Track removed from queue"
                                }
                                .into(),
                            );
                            queue.set_undo_revision(revision.to_string().into());
                        }
                    });
                    Ok(())
                }
                "undo" => {
                    if let Ok(revision) = id.parse() {
                        app.queue().undo_edit(revision).await?;
                    }
                    Ok(())
                }
                "play" => app.queue().play_item(id.to_string()).await,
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
