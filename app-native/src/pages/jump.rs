use crate::{Context, View, model, raster};
use pp_app::{
    App, Failure,
    library::{Hit, Kind, Search},
    theme::ThemeMode,
};
use pp_ui::{Connection, JumpModel, JumpRow, JumpScope, MainWindow, Playback, Shell, WindowChrome};
use slint::{ComponentHandle, Model, ModelRc};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use super::albums::{
    self,
    actions::{self, counted},
};

#[derive(Clone)]
struct ResultRow {
    kind: &'static str,
    id: String,
    title: String,
    detail: String,
    target: String,
    cover: Option<String>,
}
impl ResultRow {
    fn view(&self, group: &str) -> JumpRow {
        JumpRow {
            id: self.id.as_str().into(),
            kind: self.kind.into(),
            title: self.title.as_str().into(),
            detail: self.detail.as_str().into(),
            group: group.into(),
            target: self.target.as_str().into(),
            cover: self.cover.as_deref().unwrap_or_default().into(),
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

const SCOPE_LIMIT: usize = 50;

const SCOPES: [(&str, &str, usize); 5] = [
    ("Albums", "Album", 3),
    ("Artists", "Artist", 3),
    ("Tracks", "Track", 5),
    ("Playlists", "Playlist", 3),
    ("Genres", "Genre", 3),
];

fn group<'a>(
    label: &'a str,
    rows: impl IntoIterator<Item = &'a ResultRow>,
) -> impl Iterator<Item = JumpRow> {
    rows.into_iter()
        .enumerate()
        .map(move |(i, row)| row.view(if i == 0 { label } else { "" }))
}

fn scopes(search: Search, query: &str) -> Vec<JumpScope> {
    let mut actions = action_matches(query);
    let mut grouped = Vec::new();
    let collections: [Vec<ResultRow>; SCOPES.len()] = if query.is_empty() {
        let recent: Vec<_> = search.recent.into_iter().map(ResultRow::from).collect();
        grouped.extend(group("Recent", recent.iter().take(6)));
        if !recent.is_empty() {
            actions.truncate(4);
        }
        SCOPES.map(|(_, kind, _)| {
            recent
                .iter()
                .filter(|row| row.kind == kind)
                .cloned()
                .collect()
        })
    } else {
        let collections: [Vec<ResultRow>; SCOPES.len()] = [
            search
                .albums
                .into_iter()
                .map(|hit| Hit::Album(hit).into())
                .collect(),
            search
                .artists
                .into_iter()
                .map(|hit| Hit::Artist(hit).into())
                .collect(),
            search
                .tracks
                .into_iter()
                .map(|hit| Hit::Track(hit).into())
                .collect(),
            search
                .playlists
                .into_iter()
                .map(|hit| Hit::Playlist(hit).into())
                .collect(),
            search
                .genres
                .into_iter()
                .map(|hit| Hit::Genre(hit).into())
                .collect(),
        ];
        let top = if actions
            .first()
            .is_some_and(|a| action_score(&a.title, query) == 6)
        {
            Some(actions.remove(0))
        } else {
            search.top.map(ResultRow::from)
        };
        grouped.extend(group("Top hit", &top));
        // Keep the existing preview order in the combined scope.
        for i in [1, 0, 2, 3, 4] {
            let (label, _, limit) = SCOPES[i];
            let rows = collections[i].iter().filter(|row| {
                !top.as_ref()
                    .is_some_and(|top| top.kind == row.kind && top.id == row.id)
            });
            grouped.extend(group(label, rows.take(limit)));
        }
        collections
    };
    grouped.extend(group("Actions", &actions));
    let all = JumpScope {
        label: "Top hit".into(),
        empty_title: "No matching results".into(),
        rows: model(grouped),
    };
    std::iter::once(all)
        .chain(
            SCOPES
                .into_iter()
                .zip(collections)
                .map(|((name, _, _), rows)| {
                    let count = rows.len();
                    let label = if count > SCOPE_LIMIT {
                        format!("{name} {SCOPE_LIMIT}+")
                    } else {
                        format!("{name} {count}")
                    };
                    let qualifier = if query.is_empty() {
                        "recent"
                    } else {
                        "matching"
                    };
                    JumpScope {
                        label: label.into(),
                        empty_title: format!("No {qualifier} {}", name.to_lowercase()).into(),
                        rows: model(
                            rows.iter()
                                .take(SCOPE_LIMIT)
                                .map(|row| row.view(""))
                                .collect(),
                        ),
                    }
                }),
        )
        .collect()
}

fn selection(rows: &ModelRc<JumpRow>, previous: Option<JumpRow>) -> i32 {
    if rows.row_count() == 0 {
        return -1;
    }
    previous
        .and_then(|old| {
            rows.iter().position(|row| {
                old.kind == row.kind
                    && old.id == row.id
                    && (row.kind != "Action" || old.target == row.target)
            })
        })
        .unwrap_or_default() as i32
}

fn show(m: &JumpModel, search: Search, query: &str) {
    let previous = usize::try_from(m.get_active())
        .ok()
        .and_then(|index| m.get_rows().row_data(index));
    m.set_scopes(model(scopes(search, query)));
    m.set_active(selection(&m.get_rows(), previous));
}

struct Request {
    serial: Arc<AtomicU64>,
    id: u64,
    account: String,
}

impl Request {
    fn start(ui: &MainWindow, serial: &Arc<AtomicU64>) -> Self {
        Self {
            id: serial.fetch_add(1, Ordering::Relaxed) + 1,
            serial: serial.clone(),
            account: ui.global::<Connection>().get_active_id().to_string(),
        }
    }

    fn current(&self, ui: &MainWindow) -> bool {
        self.serial.load(Ordering::Relaxed) == self.id
            && ui.global::<WindowChrome>().get_jump_open()
            && ui.global::<Connection>().get_active_id() == self.account
    }

    async fn search(self, app: App, view: View, text: String, reset: bool) {
        if self.serial.load(Ordering::Relaxed) != self.id {
            return;
        }
        let search = app
            .library()
            .search(text.clone(), Some(SCOPE_LIMIT as u32 + 1))
            .await;
        view.update(move |ui| {
            if !self.current(&ui) {
                return;
            }
            let m = ui.global::<JumpModel>();
            m.set_waiting(false);
            match search {
                Ok(found) => {
                    if reset {
                        m.set_active(-1);
                    }
                    show(&m, found, &text);
                    m.invoke_load_art();
                }
                Err(error) => {
                    m.set_active(-1);
                    m.set_error(error.message.into());
                }
            }
        });
    }

    async fn load_art(self: Arc<Self>, app: App, view: View, covers: Vec<(usize, String)>) {
        for (index, cover) in covers {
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
                    if let Some(mut row) = rows.row_data(index) {
                        row.art = raster(pixels);
                        rows.set_row_data(index, row);
                    }
                });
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
    let art_serial = Arc::new(AtomicU64::new(0));
    {
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        let serial = serial.clone();
        let art_serial = art_serial.clone();
        m.on_search(move |text, reset| {
            let Some(ui) = weak.upgrade() else { return };
            let m = ui.global::<JumpModel>();
            art_serial.fetch_add(1, Ordering::Relaxed);
            m.set_error("".into());
            m.set_waiting(true);
            if reset {
                m.set_scope(0);
                m.set_active(-1);
                show(&m, Search::default(), "");
            }
            let request = Request::start(&ui, &serial);
            let text = text.trim().to_string();
            ctx.submit(move |app, view| async move {
                tokio::spawn(request.search(app, view, text, reset));
                Ok(())
            });
        });
    }
    {
        let weak = ui.as_weak();
        m.on_select_scope(move |scope| {
            let Some(ui) = weak.upgrade() else { return };
            let m = ui.global::<JumpModel>();
            if m.get_scope() == scope {
                return;
            }
            m.set_scope(scope);
            m.set_active(selection(&m.get_rows(), None));
            if !m.get_waiting() && m.get_error().is_empty() {
                m.invoke_load_art();
            }
        });
    }
    {
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        let art_serial = art_serial.clone();
        m.on_load_art(move || {
            let Some(ui) = weak.upgrade() else { return };
            let request = Arc::new(Request::start(&ui, &art_serial));
            let covers: Vec<_> = ui
                .global::<JumpModel>()
                .get_rows()
                .iter()
                .enumerate()
                .filter(|(_, row)| !row.cover.is_empty() && row.art.size().width == 0)
                .map(|(index, row)| (index, row.cover.to_string()))
                .collect();
            if !covers.is_empty() {
                ctx.submit(move |app, view| async move {
                    tokio::spawn(request.load_art(app, view, covers));
                    Ok(())
                });
            }
        });
    }
    m.on_dismiss(move || {
        serial.fetch_add(1, Ordering::Relaxed);
        art_serial.fetch_add(1, Ordering::Relaxed);
    });
    let weak = ui.as_weak();
    let ctx = ctx.clone();
    m.on_run(move |index, command| {
        let Some(ui) = weak.upgrade() else { return };
        let m = ui.global::<JumpModel>();
        let Some(row) = usize::try_from(index)
            .ok()
            .and_then(|index| m.get_rows().row_data(index))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, time::Instant};

    #[test]
    #[ignore = "requires a synced 100k-track native interaction proof profile"]
    fn scoped_search_latency() {
        assert_eq!(std::env::var("PP_HEADLESS").as_deref(), Ok("1"));
        let profile = PathBuf::from(std::env::var_os("PP_JUMP_PROOF_CONFIG").unwrap());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let app = App::open(
                &profile,
                &profile.join("cache"),
                runtime.handle().clone(),
                Default::default(),
            )
            .unwrap();
            assert!(app.library().counts().await.unwrap().tracks >= 100_000);
            let mut samples = Vec::new();
            for _ in 0..5 {
                for query in [
                    "s",
                    "synthetic",
                    "synthetic album",
                    "artist",
                    "track",
                    "cafe au lait",
                    "東京の夜",
                    "the sine suite",
                    "bjrok",
                    "no results",
                ] {
                    let start = Instant::now();
                    let found = app
                        .library()
                        .search(query.into(), Some(SCOPE_LIMIT as u32 + 1))
                        .await
                        .unwrap();
                    let models = scopes(found, query);
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                    assert_eq!(models.len(), 6);
                }
            }
            samples.sort_by(f64::total_cmp);
            let p95 = samples[(samples.len() * 95).div_ceil(100) - 1];
            println!(
                "{} Jump searches (query and scope models), p95 {p95:.2} ms, max {:.2} ms",
                samples.len(),
                samples.last().unwrap()
            );
            assert!(p95 < 30.0);
        });
    }
}
