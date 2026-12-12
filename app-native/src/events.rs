use crate::{View, model, pages, transport, window};
use pp_app::{App, Event, Failure, player::PlayerState, server::SyncStatus};
use pp_ui::{Entry, Playback, Shell};
use slint::{ComponentHandle, winit_030::WinitWindowAccessor};
use tokio::sync::broadcast::{Receiver, error::RecvError};

pub async fn library(app: &App, view: &View) -> Result<(), Failure> {
    let counts = app.library().counts().await?;
    let lists = app
        .library()
        .playlists(Some(pp_app::library::Browse {
            limit: Some(5000),
            ..Default::default()
        }))
        .await?;
    view.update(move |ui| {
        let s = ui.global::<Shell>();
        s.set_library_revision(s.get_library_revision().wrapping_add(1));
        s.set_counts(model(
            [
                counts.albums,
                counts.artists,
                counts.album_artists,
                counts.genres,
                counts.tracks,
                counts.playlists,
            ]
            .into_iter()
            .map(|n| crate::pages::albums::actions::count(n).into())
            .collect(),
        ));
        s.set_playlists(model(
            lists
                .items
                .into_iter()
                .map(|p| Entry {
                    id: p.id.into(),
                    title: p.name.into(),
                    detail: p.track_count.to_string().into(),
                })
                .collect(),
        ));
    });
    pages::home::refresh(app, view).await
}
fn sync_status(view: &View, status: SyncStatus) {
    let (kind, text) = match status {
        SyncStatus::Idle => ("idle", "Waiting for sync".into()),
        SyncStatus::Running { progress } => (
            "running",
            format!(
                "Syncing · {} albums · {} tracks",
                progress.albums_seen, progress.tracks_fetched
            ),
        ),
        SyncStatus::Complete { progress, .. } => (
            "complete",
            format!(
                "Synced · {} albums · {} tracks fetched",
                progress.albums_seen, progress.tracks_fetched
            ),
        ),
        SyncStatus::Error { error } => ("error", error.message),
    };
    if kind == "complete" || kind == "error" {
        tracing::info!(%text,"Library sync");
    }
    view.update(move |ui| {
        let shell = ui.global::<Shell>();
        shell.set_sync_state(kind.into());
        shell.set_status(text.into());
    });
}
// Position is published separately at 20 Hz. Reprojecting the entire player state
// for each tick needlessly invalidates unrelated bindings.
fn same_transport_state(a: &PlayerState, b: &PlayerState) -> bool {
    let mut left = a.clone();
    let mut right = b.clone();
    left.position_secs = 0.;
    right.position_secs = 0.;
    left.revision = 0;
    right.revision = 0;
    // Measured bitrate changes while decoding. A lossless chip does not display
    // it; a lossy chip needs at most one update per displayed second.
    if let Some(stream) = left.stream.as_mut() {
        stream.bitrate_kbps = None;
    }
    if let Some(stream) = right.stream.as_mut() {
        stream.bitrate_kbps = None;
    }
    if left != right {
        return false;
    }
    match (a.stream, b.stream) {
        (Some(old), Some(new)) if old.bitrate_kbps != new.bitrate_kbps => {
            ignore_bitrate_change(new.codec, a.position_secs as f32, b.position_secs as f32)
        }
        _ => true,
    }
}

fn ignore_bitrate_change(codec: &str, before: f32, after: f32) -> bool {
    let codec = codec.to_ascii_lowercase();
    let lossless = codec.starts_with("pcm")
        || matches!(
            codec.as_str(),
            "flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv" | "dsf" | "dff"
        );
    lossless || position_bucket(before, false) == position_bucket(after, false)
}

fn position_bucket(value: f32, fine: bool) -> i64 {
    (value.max(0.) * if fine { 4. } else { 1. }).floor() as i64
}

fn tint_signature(
    p: &pp_app::theme::ThemePayload,
) -> (bool, u8, bool, Option<u32>, Option<u32>, Option<u32>) {
    (
        p.settings.tint_artwork,
        p.settings.tint_strength,
        p.settings.tint_everywhere,
        p.role_argb("surface"),
        p.role_argb("primary"),
        p.role_argb("on-surface"),
    )
}

fn refresh_art(ui: &pp_ui::MainWindow) {
    let player = ui.global::<pp_ui::NowPlayingModel>();
    player.set_art_revision(player.get_art_revision().wrapping_add(1));
    let shell = ui.global::<Shell>();
    let page = shell.get_page();
    if [
        "Albums",
        "Artists",
        "Album artists",
        "Genres",
        "Playlists",
        "Genre",
    ]
    .contains(&page.as_str())
    {
        ui.global::<pp_ui::Catalog>().invoke_retint();
    }
    if ["Tracks", "Album", "Artist", "Playlist"].contains(&page.as_str()) {
        ui.global::<pp_ui::TracksModel>().invoke_retry();
    }
    match page.as_str() {
        "Home" => ui.global::<pp_ui::HomeModel>().invoke_refresh(),
        "For You" => ui.global::<pp_ui::ForYouModel>().invoke_refresh(false),
        "Album" => ui
            .global::<pp_ui::Details>()
            .invoke_load_album(shell.get_page_id()),
        "Artist" => ui
            .global::<pp_ui::Details>()
            .invoke_load_artist(shell.get_page_id()),
        "Playlist" => ui
            .global::<pp_ui::Details>()
            .invoke_load_playlist(shell.get_page_id()),
        _ => {}
    }
    if shell.get_queue_open() {
        ui.global::<pp_ui::QueueModel>().invoke_refresh();
    }
    if ui.global::<pp_ui::WindowChrome>().get_jump_open() {
        ui.global::<pp_ui::JumpModel>().invoke_load_art();
    }
    ui.global::<pp_ui::InfoModel>().invoke_retint();
    let next = player.get_next_art_id();
    if !next.is_empty() {
        player.set_next_art_id(Default::default());
        player.invoke_load_next(next);
    }
    let id = ui.global::<Playback>().get_queue_id();
    if !id.is_empty() {
        player.invoke_load(id);
    }
}

pub async fn listen(app: App, view: View, mut receiver: Receiver<Event>, mut theme_rev: u64) {
    let mut tint = app.theme().get(None).await.ok().map(|p| tint_signature(&p));
    let mut current = None;
    let mut player_rev = 0;
    let mut seek_rev = 0;
    let mut projected: Option<PlayerState>;
    loop {
        let state = app.player().state();
        player_rev = player_rev.max(state.revision);
        seek_rev = seek_rev.max(state.seek_revision);
        transport::state(&app, &view, &state, &mut current);
        projected = Some(state);
        if let Err(error) = transport::queue(&app, &view).await {
            view.error(error);
        }
        if app.local().is_active() {
            pages::library_settings::refresh(&app, &view);
        } else {
            sync_status(&view, app.library().sync_status());
        }
        if let Err(error) = library(&app, &view).await {
            view.error(error);
        }
        loop {
            match receiver.recv().await {
                Ok(Event::ShowWindow) => view.update(|ui| {
                    ui.global::<pp_ui::WindowChrome>().set_shown(true);
                    let _ = ui.show();
                    ui.window().set_minimized(false);
                    ui.window().with_winit_window(|w| w.focus_window());
                }),
                Ok(Event::ButtonLayout(layout)) => {
                    view.update(move |ui| window::buttons(&ui, &layout))
                }
                Ok(Event::ThemeChanged(payload)) if payload.rev >= theme_rev => {
                    theme_rev = payload.rev;
                    let next = tint_signature(&payload);
                    let refresh = tint
                        .as_ref()
                        .is_some_and(|old| old != &next && (old.0 || next.0));
                    tint = Some(next);
                    let prefs = app.prefs().get();
                    view.update(move |ui| {
                        pages::appearance::paint(&ui, &payload, &prefs);
                        if refresh {
                            refresh_art(&ui);
                        }
                    });
                    if refresh {
                        let mut force = None;
                        transport::state(&app, &view, &app.player().state(), &mut force);
                    }
                }
                Ok(Event::LocalLibrary { catalog_changed }) => {
                    if catalog_changed {
                        pages::onboarding::accounts(&app, &view).await;
                        if app.local().is_active()
                            && let Err(error) = library(&app, &view).await
                        {
                            view.error(error);
                        }
                    } else {
                        pages::library_settings::refresh(&app, &view);
                    }
                }
                Ok(Event::LibrarySync(s)) if !app.local().is_active() => {
                    let complete = matches!(s, SyncStatus::Complete { .. });
                    sync_status(&view, s);
                    if complete {
                        pages::onboarding::accounts(&app, &view).await;
                        if let Err(error) = library(&app, &view).await {
                            view.error(error);
                        }
                    }
                }
                Ok(Event::PlayerState(s)) if s.revision >= player_rev => {
                    player_rev = s.revision;
                    seek_rev = s.seek_revision;
                    if projected
                        .as_ref()
                        .is_none_or(|old| !same_transport_state(old, &s))
                    {
                        transport::state(&app, &view, &s, &mut current);
                        projected = Some((*s).clone());
                    }
                }
                Ok(Event::PlayerPosition(pos))
                    if pos.queue_id == current && pos.seek_revision >= seek_rev =>
                {
                    view.update(move |ui| {
                        let playback = ui.global::<Playback>();
                        let position = pos.position_secs as f32;
                        let lyrics = ui.global::<pp_ui::LyricsModel>();
                        let fine = !ui.global::<pp_ui::Theme>().get_reduced_motion()
                            || (lyrics.get_open() && lyrics.get_state() == "ready");
                        let now_playing = ui.global::<Shell>().get_page() == "Now Playing";
                        if !now_playing
                            || position_bucket(playback.get_position(), fine)
                                != position_bucket(position, fine)
                        {
                            playback.set_position(position);
                        }
                    });
                }
                Ok(Event::PlayerQueue(_)) => {
                    if let Err(error) = transport::queue(&app, &view).await {
                        view.error(error);
                    }
                }
                Ok(Event::PlayerWaveform(w)) if Some(&w.queue_id) == current.as_ref() => {
                    view.update(move |ui| {
                        ui.global::<Playback>()
                            .set_peaks(model(w.waveform.map(|w| w.peaks).unwrap_or_default()))
                    });
                }
                Ok(Event::InfoUpdated(event)) => {
                    pages::info::updated(&app, &view, event).await;
                }
                Ok(Event::PlayerError(error)) => {
                    pages::quality::error(&view, &error);
                    view.error(error);
                }
                Err(RecvError::Lagged(_)) => {
                    if let Ok(p) = app.theme().get(None).await {
                        theme_rev = p.rev;
                        let next = tint_signature(&p);
                        let refresh = tint
                            .as_ref()
                            .is_some_and(|old| old != &next && (old.0 || next.0));
                        tint = Some(next);
                        let prefs = app.prefs().get();
                        view.update(move |ui| {
                            pages::appearance::paint(&ui, &p, &prefs);
                            if refresh {
                                refresh_art(&ui);
                            }
                        });
                        if refresh {
                            let mut force = None;
                            transport::state(&app, &view, &app.player().state(), &mut force);
                        }
                    }
                    let layout = app.desktop().button_layout();
                    view.update(move |ui| window::buttons(&ui, &layout));
                    break;
                }
                Err(RecvError::Closed) => return,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod position_tests {
    use super::{ignore_bitrate_change, position_bucket, same_transport_state};
    use pp_app::player::{PlayerState, Status};

    #[test]
    fn position_ticks_do_not_reproject_transport_but_seeks_and_status_do() {
        let a = PlayerState::default();
        let mut b = a.clone();
        b.position_secs = 0.75;
        b.revision = 42;
        assert!(same_transport_state(&a, &b));
        b.seek_revision = 1;
        assert!(!same_transport_state(&a, &b));
        b.seek_revision = 0;
        b.status = Status::Playing;
        assert!(!same_transport_state(&a, &b));
    }
    #[test]
    fn bitrate_updates_are_bounded_without_losing_lossy_details() {
        assert!(ignore_bitrate_change("flac", 0.1, 2.0));
        assert!(ignore_bitrate_change("opus", 1.1, 1.9));
        assert!(!ignore_bitrate_change("opus", 1.9, 2.0));
    }
    #[test]
    fn positions_are_bucketed_for_coarse_and_smooth_display() {
        assert_eq!(position_bucket(1.24, false), position_bucket(1.99, false));
        assert_ne!(position_bucket(1.24, true), position_bucket(1.26, true));
        assert_eq!(position_bucket(-1., false), 0);
    }
}
