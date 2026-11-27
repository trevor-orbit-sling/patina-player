use super::albums::actions::duration;
use crate::{Context, View, model, raster};
use pp_app::{
    App,
    library::{HistoryKind, PersonalEntry, PersonalShelf as CoreShelf},
    player::ShelfAction,
};
use pp_ui::{Connection, ForYouModel, MainWindow, PersonalShelf, RecordTile, Shell};
use slint::{ComponentHandle, Model};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

fn labels(kind: HistoryKind) -> (&'static str, &'static str) {
    match kind {
        HistoryKind::OnRepeat => ("On repeat", "What you played most in the past 30 days."),
        HistoryKind::Rediscover => (
            "Rediscover",
            "Favourites and past repeats you haven’t played in three months.",
        ),
        HistoryKind::NeverPlayed => (
            "Never played",
            "Albums in your library you haven’t started.",
        ),
        HistoryKind::LastYear => (
            "This time last year",
            "Tracks you played within a week of this date last year.",
        ),
        HistoryKind::NewUnplayed => (
            "New and unplayed",
            "Albums added in the past 30 days that you haven’t started.",
        ),
    }
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let page = ui.global::<ForYouModel>();
    let weak = ui.as_weak();
    let actions = ctx.clone();
    page.on_perform(move |index, action| {
        let Some(ui) = weak.upgrade() else { return };
        let page = ui.global::<ForYouModel>();
        let Some(shelf) = page.get_shelves().row_data(index as usize) else {
            return;
        };
        let account = page.get_account().to_string();
        if ui.global::<Connection>().get_active_id() != account {
            return;
        }
        let ids = shelf.rows.iter().map(|r| r.id.to_string()).collect();
        let albums = shelf.albums;
        let action = match action {
            0 => ShelfAction::Play,
            1 => ShelfAction::Shuffle,
            2 => ShelfAction::Append,
            _ => return,
        };
        actions.submit(move |app, _| async move {
            app.player().play_shelf(account, ids, albums, action).await
        });
    });

    let weak = ui.as_weak();
    let ctx = ctx.clone();
    let generation = Arc::new(AtomicU64::new(0));
    let last = std::cell::RefCell::new(None);
    page.on_refresh(move |force| {
        let Some(ui) = weak.upgrade() else { return };
        let source = ui.global::<Connection>().get_active_id().to_string();
        let page = ui.global::<ForYouModel>();
        let day = time::OffsetDateTime::now_utc().date();
        let repeat_albums = page.get_repeat_albums();
        let key = (
            repeat_albums,
            source.clone(),
            day,
            ui.global::<Shell>().get_library_revision(),
            ui.global::<pp_ui::NowPlayingModel>().get_art_revision(),
        );
        if !force && last.borrow().as_ref() == Some(&key) {
            return;
        }
        last.replace(Some(key));
        let token = generation.fetch_add(1, Ordering::SeqCst) + 1;
        if page.get_account() != source {
            page.set_shelves(Default::default());
            page.set_account(source.clone().into());
            page.set_error("".into());
        }
        page.set_loading(!source.is_empty());
        if source.is_empty() {
            return;
        }
        let generation = generation.clone();
        ctx.submit(move |app, view| async move {
            tokio::spawn(async move {
                match app
                    .library()
                    .for_you(source.clone(), force, repeat_albums)
                    .await
                {
                    Ok(shelves) if generation.load(Ordering::SeqCst) == token => {
                        present(app, view, source, shelves, generation, token).await;
                    }
                    Err(error) => view.update(move |ui| {
                        if generation.load(Ordering::SeqCst) == token
                            && ui.global::<Connection>().get_active_id() == source
                        {
                            let page = ui.global::<ForYouModel>();
                            page.set_loading(false);
                            page.set_error(error.message.into());
                        }
                    }),
                    _ => {}
                }
            });
            Ok(())
        });
    });
}

async fn present(
    app: App,
    view: View,
    source: String,
    shelves: Vec<CoreShelf>,
    generation: Arc<AtomicU64>,
    token: u64,
) {
    let mut covers = Vec::new();
    for (i, shelf) in shelves.iter().enumerate() {
        for (j, entry) in shelf.entries.iter().enumerate() {
            let (cover, size) = match entry {
                PersonalEntry::Album(a) => (&a.cover_id, 192),
                PersonalEntry::Track(t) => (&t.cover_id, 48),
            };
            if let Some(cover) = cover {
                covers.push((i, j, cover.clone(), size));
            }
        }
    }
    let account = source.clone();
    let guard = generation.clone();
    view.update(move |ui| {
        if guard.load(Ordering::SeqCst) != token
            || ui.global::<Connection>().get_active_id() != account
        {
            return;
        }
        let page = ui.global::<ForYouModel>();
        let previous = if page.get_shelf_account() == account {
            page.get_shelves()
        } else {
            Default::default()
        };
        page.set_shelf_account(account.into());
        let mut seen_tracks = std::collections::HashSet::new();
        page.set_shelves(model(
            shelves
                .into_iter()
                .map(|shelf| {
                    let (title, subtitle) = labels(shelf.kind);
                    let old = previous.iter().find(|row| row.title == title);
                    PersonalShelf {
                        title: title.into(),
                        subtitle: subtitle.into(),
                        albums: shelf.albums,
                        has_repeat_albums: shelf.has_repeat_albums,
                        rows: model(
                            shelf
                                .entries
                                .into_iter()
                                .map(|entry| match entry {
                                    PersonalEntry::Album(a) => RecordTile {
                                        art: old
                                            .as_ref()
                                            .and_then(|s| s.rows.iter().find(|row| row.id == a.id))
                                            .map(|row| row.art)
                                            .unwrap_or_default(),
                                        id: a.id.into(),
                                        title: a.title.into(),
                                        artist: a.artist.into(),
                                        artist_id: a.artist_id.into(),
                                        favourite: a.favourite,
                                        ..Default::default()
                                    },
                                    PersonalEntry::Track(t) => RecordTile {
                                        art: old
                                            .as_ref()
                                            .and_then(|s| s.rows.iter().find(|row| row.id == t.id))
                                            .map(|row| row.art)
                                            .unwrap_or_default(),
                                        first_occurrence: seen_tracks.insert(t.id.clone()),
                                        id: t.id.into(),
                                        title: t.title.into(),
                                        artist: t.artist.into(),
                                        album: t.album.into(),
                                        album_id: t.album_id.into(),
                                        duration: duration(t.duration_secs).into(),
                                        ..Default::default()
                                    },
                                })
                                .collect(),
                        ),
                    }
                })
                .collect(),
        ));
        page.set_loading(false);
        page.set_error("".into());
    });
    for (i, j, cover, size) in covers {
        if generation.load(Ordering::SeqCst) != token {
            break;
        }
        if let Ok(Some(pixels)) = app.covers().cached_rgba(&source, &cover, size).await {
            let guard = generation.clone();
            let account = source.clone();
            view.update(move |ui| {
                if guard.load(Ordering::SeqCst) != token
                    || ui.global::<Connection>().get_active_id() != account
                {
                    return;
                }
                if let Some(shelf) = ui.global::<ForYouModel>().get_shelves().row_data(i)
                    && let Some(mut row) = shelf.rows.row_data(j)
                {
                    row.art = raster(pixels);
                    shelf.rows.set_row_data(j, row);
                }
            });
        }
    }
}
