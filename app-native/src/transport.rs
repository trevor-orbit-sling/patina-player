use crate::{Context, View, model, raster};
use pp_app::{
    App, Failure,
    player::{PlayerState, Repeat, Status},
};
use pp_ui::{Entry, MainWindow, Playback};
use slint::ComponentHandle;

pub fn install(ui: &MainWindow, ctx: &Context) {
    let commands = ctx.clone();
    let weak = ui.as_weak();
    ui.global::<Playback>().on_command(move |action| {
        if weak
            .upgrade()
            .is_some_and(|ui| ui.global::<pp_ui::InputDebug>().get_enabled())
        {
            tracing::info!(target: "input", event = "playback-command", %action);
        }
        let action = action.to_string();
        commands.submit(move |app, _| async move {
            let p = app.player();
            let state = p.state();
            match action.as_str() {
                "Play" if state.status == Status::Playing => p.pause().await,
                "Play" => p.play().await,
                "Previous" => p.previous().await,
                "Next" => p.next().await,
                "Shuffle" => p.set_shuffle(!state.shuffle).await,
                "Repeat" => {
                    p.set_repeat(match state.repeat {
                        Repeat::Off => Repeat::All,
                        Repeat::All => Repeat::One,
                        Repeat::One => Repeat::Off,
                    })
                    .await
                }
                "Mute" => p.set_muted(!state.muted).await,
                _ => Ok(()),
            }
        });
    });
    let commands = ctx.clone();
    ui.global::<Playback>().on_play_item(move |id| {
        let id = id.to_string();
        commands.submit(move |app, _| async move { app.queue().play_item(id).await });
    });
    let commands = ctx.clone();
    let weak = ui.as_weak();
    ui.global::<Playback>().on_seek(move |value, id| {
        if weak
            .upgrade()
            .is_some_and(|ui| ui.global::<pp_ui::InputDebug>().get_enabled())
        {
            tracing::info!(target: "input", event = "playback-seek", seconds = value);
        }
        let id = id.to_string();
        commands.submit(move |app, _| async move {
            app.player().seek(value.into(), Some(id)).await.map(|_| ())
        });
    });
    let commands = ctx.clone();
    ui.global::<Playback>().on_set_volume(move |value| {
        commands.submit(move |app, _| async move { app.player().set_volume(value).await })
    });
}

pub async fn queue(app: &App, view: &View) -> Result<(), Failure> {
    let queue = app.queue().items().await?;
    view.update(move |ui| {
        ui.global::<Playback>().set_queue(model(
            queue
                .into_iter()
                .map(|q| Entry {
                    id: q.queue_id.into(),
                    title: q.track.title.into(),
                    detail: q.track.artist.into(),
                })
                .collect(),
        ))
    });
    Ok(())
}
pub fn state(app: &App, view: &View, state: &PlayerState, current: &mut Option<String>) {
    crate::pages::quality::state(view, state);
    crate::pages::play_on::state(view, state);
    let id = state.current.as_ref().map(|q| q.queue_id.clone());
    let changed = *current != id;
    current.clone_from(&id);
    let state = state.clone();
    let cover = state
        .current
        .as_ref()
        .and_then(|i| i.track.cover_id.clone());
    view.update(move |ui| {
        let p = ui.global::<Playback>();
        let queue = ui.global::<pp_ui::QueueModel>();
        if let Ok(revision) = queue.get_undo_revision().parse::<u64>()
            && state.queue_revision > revision
        {
            queue.set_undo_revision("".into());
        }
        p.set_playing(state.status == Status::Playing);
        p.set_queue_index(state.index.clamp(-1, i32::MAX as i64) as i32);
        p.set_shuffle(state.shuffle);
        p.set_muted(state.muted);
        p.set_volume(state.volume);
        p.set_seek_generation(state.seek_revision.to_string().into());
        p.set_position(state.position_secs as f32);
        p.set_repeat_mode(
            match state.repeat {
                Repeat::Off => "off",
                Repeat::One => "one",
                Repeat::All => "all",
            }
            .into(),
        );
        if changed {
            p.set_cover(Default::default());
            p.set_peaks(Default::default());
        }
        let current = state.current;
        p.set_duration(
            current
                .as_ref()
                .map_or(0., |q| q.track.duration_secs as f32),
        );
        if let Some(q) = current {
            p.set_queue_id(q.queue_id.into());
            p.set_track_id(q.track.id.into());
            p.set_title(q.track.title.into());
            p.set_artist(q.track.artist.into());
        } else {
            p.set_queue_id("".into());
            p.set_track_id("".into());
            p.set_title("".into());
            p.set_artist("".into());
        }
    });
    if changed && let Some(id) = id {
        let app = app.clone();
        let view = view.clone();
        tokio::spawn(async move {
            if let Some(cover) = cover
                && let Ok(pixels) = app.covers().player_rgba(&cover, 96).await
            {
                let id = id.clone();
                view.update(move |ui| {
                    let p = ui.global::<Playback>();
                    if p.get_queue_id() == id {
                        p.set_cover(raster(pixels));
                    }
                });
            }
            if let Ok(Some(w)) = app.player().waveform(id.clone()).await {
                view.update(move |ui| {
                    let p = ui.global::<Playback>();
                    if p.get_queue_id() == id {
                        p.set_peaks(model(w.peaks));
                    }
                });
            }
        });
    }
}

/// The other shell and pp-app checkpoint the same local queue on close.
pub async fn restore(app: &App) -> Result<(), Failure> {
    if !app.prefs().get().restore_queue || app.player().state().current.is_some() {
        return Ok(());
    }
    let Some(saved) = app.settings().get("session.queue".into()) else {
        return Ok(());
    };
    let Some(ids) = saved.get("ids").and_then(|v| v.as_array()) else {
        return Ok(());
    };
    let tracks = ids
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    if tracks.is_empty() {
        return Ok(());
    }
    let index = saved.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let position = saved
        .get("positionSecs")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.);
    app.queue().restore(tracks, index, position).await
}
