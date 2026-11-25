use crate::{Context, model};
use pp_ui::{LyricLine, LyricsModel, MainWindow, Playback};
use slint::ComponentHandle;

pub fn install(ui: &MainWindow, ctx: &Context) {
    pp_ui::install_lyrics_cue(&ui.global::<LyricsModel>());
    let worker = ctx.clone();
    ui.global::<LyricsModel>().on_load(move |id| {
        let id = id.to_string();
        worker.submit(move |app, view| async move {
            if id.is_empty() {
                return Ok(());
            }
            let source = app
                .server()
                .list()
                .into_iter()
                .find(|s| s.active)
                .map(|s| s.id)
                .unwrap_or_default();
            let requested = id.clone();
            view.update(move |ui| {
                if ui.global::<Playback>().get_queue_id() != requested {
                    return;
                }
                let lyrics = ui.global::<LyricsModel>();
                lyrics.set_id(requested.into());
                lyrics.set_state("loading".into());
                lyrics.set_lines(Default::default());
            });
            tokio::spawn(async move {
                let result = app.lyrics().get(id.clone()).await;
                view.update(move |ui| {
                    if ui.global::<Playback>().get_queue_id() != id
                        || ui.global::<pp_ui::Connection>().get_active_id() != source
                    {
                        return;
                    }
                    let lyrics = ui.global::<LyricsModel>();
                    match result {
                        Ok(Some(data)) => {
                            let lines = data
                                .lines
                                .iter()
                                .enumerate()
                                .map(|(index, line)| LyricLine {
                                    text: line.value.as_str().into(),
                                    start: line
                                        .start
                                        .unwrap_or(0)
                                        .clamp(i32::MIN as i64, i32::MAX as i64)
                                        as i32,
                                    end: data
                                        .lines
                                        .get(index + 1)
                                        .and_then(|l| l.start)
                                        .unwrap_or(i32::MAX as i64)
                                        .clamp(i32::MIN as i64, i32::MAX as i64)
                                        as i32,
                                })
                                .collect();
                            lyrics.set_synced(data.synced);
                            lyrics.set_offset(
                                data.offset_ms.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                            );
                            lyrics.set_adjustment(data.adjustment_ms as i32);
                            lyrics.set_source(data.source.into());
                            lyrics.set_lines(model(lines));
                            lyrics.set_state("ready".into());
                        }
                        Ok(None) => lyrics.set_state("empty".into()),
                        Err(_) => lyrics.set_state("error".into()),
                    }
                });
            });
            Ok(())
        });
    });
    let worker = ctx.clone();
    ui.global::<LyricsModel>().on_adjust(move |id, delta| {
        let id = id.to_string();
        worker.submit(move |app, view| async move {
            let offset = app.lyrics().adjust(id.clone(), i64::from(delta)).await?;
            view.update(move |ui| {
                if ui.global::<Playback>().get_queue_id() == id {
                    ui.global::<LyricsModel>().set_adjustment(offset as i32);
                }
            });
            Ok(())
        });
    });
}
