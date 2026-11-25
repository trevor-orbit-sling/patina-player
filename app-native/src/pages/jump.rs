use crate::{Context, View, model, raster};
use pp_app::{
    App, Failure,
    library::{Hit, Kind, Search},
    theme::ThemeMode,
};
use pp_ui::{Connection, JumpModel, JumpRow, MainWindow, Playback, Shell};
use slint::{ComponentHandle, Model};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use super::albums::{
    self,
    actions::{self, counted},
};

struct ResultRow {
    kind: &'static str,
    id: String,
    title: String,
    detail: String,
    target: String,
    cover: Option<String>,
}
impl ResultRow {
    fn view(self, group: &str) -> JumpRow {
        JumpRow {
            id: self.id.into(),
            kind: self.kind.into(),
            title: self.title.into(),
            detail: self.detail.into(),
            group: group.into(),
            target: self.target.into(),
            art: Default::default(),
        }
    }
    fn action(id: &str, title: &str, target: &str) -> Self {
        Self {
            kind: "Action",
            id: id.into(),
            title: title.into(),
            target: target.into(),
            detail: String::new(),
            cover: None,
        }
    }
}

impl From<Hit> for ResultRow {
    fn from(hit: Hit) -> Self {
        let (kind, id, title, detail, target, cover) = match hit {
            Hit::Artist(a) => (
                "Artist",
                a.id,
                a.name,
                format!("Artist · {}", counted(a.album_count, "album", "albums")),
                String::new(),
                a.cover_id,
            ),
            Hit::Album(a) => (
                "Album",
                a.id,
                a.title,
                format!("Album · {}", a.artist),
                String::new(),
                a.cover_id,
            ),
            Hit::Track(t) => (
                "Track",
                t.id,
                t.title,
                format!("Track · {} · {}", t.artist, t.album),
                t.album_id,
                t.cover_id,
            ),
            Hit::Playlist(p) => (
                "Playlist",
                p.id,
                p.name,
                format!("Playlist · {}", counted(p.track_count, "track", "tracks")),
                String::new(),
                None,
            ),
            Hit::Genre(g) => (
                "Genre",
                g.id,
                g.name,
                format!("Genre · {}", counted(g.album_count, "album", "albums")),
                String::new(),
                None,
            ),
        };
        Self {
            kind,
            id,
            title,
            detail,
            target,
            cover,
        }
    }
}

const CORE_ACTIONS: &[(&str, &str, &str)] = &[
    ("shuffle", "Shuffle all", "random play everything library"),
    (
        "mode",
        "Toggle dark mode",
        "theme night light colours appearance",
    ),
    ("queue", "Toggle queue", "show hide panel next up"),
    ("play", "Play or pause", "resume stop toggle playback"),
    ("next", "Next track", "skip forward"),
    ("previous", "Previous track", "skip back"),
    ("settings", "Open settings", "preferences options"),
];
const ROUTES: &[&str] = &[
    "Home",
    "Albums",
    "Artists",
    "Album artists",
    "Genres",
    "Tracks",
    "Playlists",
];
const SETTINGS: &[&str] = &[
    "Server",
    "Appearance",
    "General",
    "Playback",
    "Now Playing",
    "Shortcuts",
    "About",
];

fn action_score(text: &str, query: &str) -> u8 {
    let clean = |value: &str| {
        let parts: Vec<_> = value
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();
        parts.join(" ").to_lowercase()
    };
    let query = clean(query);
    if query.is_empty() {
        return 0;
    }
    let text = clean(text);
    if text.starts_with(&query) {
        6
    } else if text.split_whitespace().any(|word| word.starts_with(&query)) {
        4
    } else if text.contains(&query) {
        2
    } else if text
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .collect::<String>()
        .starts_with(&query)
    {
        1
    } else {
        0
    }
}

fn action_matches(query: &str) -> Vec<ResultRow> {
    let mut actions: Vec<_> = CORE_ACTIONS
        .iter()
        .map(|(id, title, terms)| (ResultRow::action(id, title, ""), *terms))
        .collect();
    if !query.trim().is_empty() {
        actions.extend(ROUTES.iter().map(|route| {
            (
                ResultRow::action("go", &format!("Go to {route}"), route),
                "browse library page",
            )
        }));
        actions.extend(SETTINGS.iter().map(|route| {
            (
                ResultRow::action("settings", &format!("Open settings: {route}"), route),
                "preferences options",
            )
        }));
        actions.sort_by_cached_key(|(row, terms)| {
            std::cmp::Reverse(action_score(&row.title, query).max(action_score(terms, query) / 2))
        });
        actions.retain(|(row, terms)| {
            action_score(&row.title, query) > 0 || action_score(terms, query) > 0
        });
        actions.truncate(5);
    }
    actions.into_iter().map(|(row, _)| row).collect()
}

fn groups(search: Search, query: &str) -> Vec<(&'static str, Vec<ResultRow>)> {
    let mut actions = action_matches(query);
    if query.trim().is_empty() {
        let recent: Vec<_> = search.recent.into_iter().take(6).map(Into::into).collect();
        if !recent.is_empty() {
            actions.truncate(4);
        }
        return vec![("Recent", recent), ("Actions", actions)];
    }
    let collections = [
        (
            "Artists",
            search
                .artists
                .into_iter()
                .map(Hit::Artist)
                .collect::<Vec<_>>(),
            3,
        ),
        (
            "Albums",
            search.albums.into_iter().map(Hit::Album).collect(),
            3,
        ),
        (
            "Tracks",
            search.tracks.into_iter().map(Hit::Track).collect(),
            5,
        ),
        (
            "Playlists",
            search.playlists.into_iter().map(Hit::Playlist).collect(),
            3,
        ),
        (
            "Genres",
            search.genres.into_iter().map(Hit::Genre).collect(),
            3,
        ),
    ];
    let strong_action = actions
        .first()
        .is_some_and(|a| action_score(&a.title, query) == 6);
    let top: Option<ResultRow> = if strong_action {
        Some(actions.remove(0))
    } else {
        search.top.map(Into::into)
    };
    let mut found = Vec::new();
    for (label, hits, limit) in collections {
        let mut rows = Vec::new();
        for hit in hits {
            let row = ResultRow::from(hit);
            if !top
                .as_ref()
                .is_some_and(|top| top.kind == row.kind && top.id == row.id)
            {
                rows.push(row);
            }
        }
        rows.truncate(limit);
        found.push((label, rows));
    }
    found.push(("Actions", actions));
    if let Some(top) = top {
        found.insert(0, ("Top hit", vec![top]));
    }
    found
}

fn show(
    ui: &MainWindow,
    groups: Vec<(&str, Vec<ResultRow>)>,
) -> Vec<(usize, String, String, String)> {
    let m = ui.global::<JumpModel>();
    let selected = usize::try_from(m.get_active())
        .ok()
        .and_then(|i| m.get_rows().row_data(i));
    let mut covers = Vec::new();
    let mut rows = Vec::new();
    let mut active = 0;
    for (group, group_rows) in groups {
        for (i, row) in group_rows.into_iter().enumerate() {
            if let Some(cover) = row.cover.clone() {
                covers.push((rows.len(), row.id.clone(), row.kind.to_owned(), cover));
            }
            if selected.as_ref().is_some_and(|old| {
                old.kind == row.kind && old.id == row.id && old.target == row.target
            }) {
                active = rows.len() as i32;
            }
            rows.push(row.view(if i == 0 { group } else { "" }));
        }
    }
    m.set_rows(model(rows));
    m.set_active(active);
    covers
}

struct SearchRequest {
    serial: Arc<AtomicU64>,
    id: u64,
    account: String,
    text: String,
}

impl SearchRequest {
    fn current(&self, ui: &MainWindow) -> bool {
        self.serial.load(Ordering::Relaxed) == self.id
            && ui.global::<pp_ui::WindowChrome>().get_jump_open()
            && ui.global::<Connection>().get_active_id() == self.account
    }

    async fn run(self: Arc<Self>, app: App, view: View) {
        let search = app.library().search(self.text.clone(), Some(5)).await;
        let rows = match search {
            Ok(found) => groups(found, &self.text),
            Err(error) => {
                view.update(move |ui| {
                    if self.current(&ui) {
                        let m = ui.global::<JumpModel>();
                        m.set_waiting(false);
                        m.set_error(error.message.into());
                    }
                });
                return;
            }
        };
        let (send, receive) = tokio::sync::oneshot::channel();
        let current = self.clone();
        view.update(move |ui| {
            if !current.current(&ui) {
                return;
            }
            let covers = show(&ui, rows);
            ui.global::<JumpModel>().set_waiting(false);
            let _ = send.send(covers);
        });
        if let Ok(covers) = receive.await {
            for (index, id, kind, cover) in covers {
                if self.serial.load(Ordering::Relaxed) != self.id
                    || !albums::active(&app, &self.account)
                {
                    break;
                }
                if let Ok(pixels) = app.covers().rgba(&cover, 48).await {
                    let request = self.clone();
                    view.update(move |ui| {
                        if !request.current(&ui) {
                            return;
                        }
                        let rows = ui.global::<JumpModel>().get_rows();
                        if let Some(mut row) = rows.row_data(index)
                            && row.id == id
                            && row.kind == kind
                        {
                            row.art = raster(pixels);
                            rows.set_row_data(index, row);
                        }
                    });
                }
            }
        }
    }
}

fn run_action(ui: &MainWindow, ctx: &Context, row: JumpRow) {
    let navigation = ui.global::<Shell>();
    match row.id.as_str() {
        "go" => navigation.invoke_navigate(row.target, "".into()),
        "settings" => navigation.invoke_navigate("Settings".into(), row.target),
        "queue" => navigation.invoke_show_queue(!navigation.get_queue_open(), false),
        "play" => ui.global::<Playback>().invoke_command("Play".into()),
        "next" => ui.global::<Playback>().invoke_command("Next".into()),
        "previous" => ui.global::<Playback>().invoke_command("Previous".into()),
        "shuffle" => ctx.submit(|app, _| async move { app.player().shuffle_all().await }),
        "mode" => ctx.submit(|app, _| async move {
            let failure = |msg| Failure::new("appearance", msg);
            let state = app.theme().get(None).await.map_err(failure)?;
            let mut settings = state.settings;
            settings.mode = if state.mode == "light" {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            app.theme().set(settings).await.map(|_| ()).map_err(failure)
        }),
        _ => {}
    }
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let m = ui.global::<JumpModel>();
    let serial = Arc::new(AtomicU64::new(0));
    {
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        m.on_search(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            let m = ui.global::<JumpModel>();
            m.set_error("".into());
            m.set_waiting(!text.trim().is_empty());
            if text.trim().is_empty() {
                show(&ui, groups(Search::default(), ""));
            }
            let request = Arc::new(SearchRequest {
                id: serial.fetch_add(1, Ordering::Relaxed) + 1,
                serial: serial.clone(),
                account: ui.global::<Connection>().get_active_id().to_string(),
                text: text.trim().to_string(),
            });
            ctx.submit(move |app, view| async move {
                tokio::spawn(request.run(app, view));
                Ok(())
            });
        });
    }
    {
        let weak = ui.as_weak();
        m.on_step(move |step, group| {
            let Some(ui) = weak.upgrade() else { return };
            let m = ui.global::<JumpModel>();
            let rows = m.get_rows();
            if rows.row_count() == 0 {
                return;
            }
            let index = m.get_active().max(0);
            let next = if group {
                let starts: Vec<_> = rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| (!row.group.is_empty()).then_some(i as i32))
                    .collect();
                let current = starts.partition_point(|&i| i <= index).saturating_sub(1) as i32;
                starts[(current + step).rem_euclid(starts.len() as i32) as usize]
            } else {
                (index + step).clamp(0, rows.row_count() as i32 - 1)
            };
            m.set_active(next);
        });
    }
    let weak = ui.as_weak();
    let ctx = ctx.clone();
    m.on_run(move |index, command| {
        let Some(ui) = weak.upgrade() else { return };
        let Some(row) = ui
            .global::<JumpModel>()
            .get_rows()
            .row_data(index.max(0) as usize)
        else {
            return;
        };
        if row.kind == "Action" {
            run_action(&ui, &ctx, row);
            return;
        }
        let navigation = ui.global::<Shell>();
        if command == 0 {
            if row.kind == "Track" && !row.target.is_empty() {
                navigation
                    .invoke_navigate("Album".into(), format!("{}\n{}", row.target, row.id).into());
            } else if row.kind != "Track" {
                navigation.invoke_navigate(row.kind.clone(), row.id.clone());
            }
        }
        let account = ui.global::<Connection>().get_active_id().to_string();
        ctx.submit(move |app, _| async move {
            if !albums::active(&app, &account) {
                return Ok(());
            }
            let kind = match row.kind.as_str() {
                "Artist" => Kind::Artist,
                "Album" => Kind::Album,
                "Track" => Kind::Track,
                "Genre" => Kind::Genre,
                "Playlist" => Kind::Playlist,
                _ => return Ok(()),
            };
            app.library().record_jump(kind, row.id.to_string()).await?;
            if command != 0 || kind == Kind::Track && row.target.is_empty() {
                let ids = actions::tracks(&app, &row.kind, row.id.to_string()).await?;
                actions::play(&app, ids, (command - 1).max(0)).await?;
            }
            Ok(())
        });
    });
}
