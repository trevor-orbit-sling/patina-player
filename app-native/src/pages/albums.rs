use crate::{Context, View, model, raster};
use pp_app::{
    App, Failure,
    library::{Album, Browse, Filter, Page, Sort},
};
use pp_ui::{Catalog, CatalogItem, Connection, MainWindow, MenuAction};
use slint::{ComponentHandle, Model};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering as AtomicOrdering},
    },
    time::Duration,
};

#[path = "browse_support/actions.rs"]
pub mod actions;
#[path = "browse_support/album_artists.rs"]
mod album_artists;
#[path = "browse_support/artists.rs"]
mod artists;
#[path = "browse_support/genres.rs"]
mod genres;
#[path = "browse_support/people.rs"]
mod people;
#[path = "browse_support/playlists.rs"]
mod playlists;
use actions::{counted, duration};

const BLOCK: i32 = 96;

#[derive(Clone)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub metadata: String,
    pub artist_id: String,
    pub cover_id: Option<String>,
    pub favourite: bool,
}

impl From<Album> for Entry {
    fn from(album: Album) -> Self {
        let subtitle = match album.year {
            Some(year) => format!("{} · {year}", album.artist),
            None => album.artist,
        };
        Self {
            id: album.id,
            title: album.title,
            subtitle,
            metadata: format!(
                "{} · {}",
                counted(album.track_count, "track", "tracks"),
                duration(album.duration_secs)
            ),
            artist_id: album.artist_id,
            cover_id: album.cover_id,
            favourite: album.favourite,
        }
    }
}

pub fn project<T: Into<Entry>>(page: Page<T>) -> Page<Entry> {
    Page {
        items: page.items.into_iter().map(Into::into).collect(),
        offset: page.offset,
        total: page.total,
    }
}

#[derive(Clone, Copy)]
pub struct Ordering(pub &'static str, pub &'static str, pub bool);

#[derive(Clone, Copy)]
pub struct Collection {
    pub route: &'static str,
    pub detail: &'static str,
    pub settings: &'static str,
    pub one: &'static str,
    pub many: &'static str,
    pub grid: bool,
    pub sorts: &'static [Ordering],
}

const ALBUMS: Collection = Collection {
    route: "Albums",
    detail: "Album",
    settings: "albums",
    one: "album",
    many: "albums",
    grid: true,
    sorts: &[
        Ordering("recently-added", "Recently added", true),
        Ordering("title", "Title", false),
        Ordering("artist", "Artist", false),
        Ordering("year", "Year", true),
    ],
};

fn collection(route: &str) -> Collection {
    match route {
        "Artists" => artists::COLLECTION,
        "Album artists" => album_artists::COLLECTION,
        "Genres" => genres::COLLECTION,
        "Playlists" => playlists::COLLECTION,
        "Genre" => Collection {
            route: "Genre",
            ..ALBUMS
        },
        _ => ALBUMS,
    }
}

async fn read(app: &App, route: &str, request: Browse) -> Result<Page<Entry>, Failure> {
    match route {
        "Artists" => artists::read(app, request).await,
        "Album artists" => album_artists::read(app, request).await,
        "Genres" => genres::read(app, request).await,
        "Playlists" => playlists::read(app, request).await,
        _ => Ok(project(app.library().albums(Some(request)).await?)),
    }
}

#[derive(Default, Clone)]
struct Query {
    text: String,
    genre: String,
    sort: usize,
    descending: bool,
    favourite: bool,
    lossless: bool,
}
impl Query {
    fn request(&self, collection: Collection, offset: i32, limit: i32) -> Browse {
        Browse {
            offset: offset as u32,
            limit: Some(limit as u32),
            sort: Some(Sort {
                key: collection.sorts[self.sort].0.into(),
                descending: self.descending,
            }),
            filter: Filter {
                text: self.text.trim().into(),
                genre_id: (!self.genre.is_empty()).then(|| self.genre.clone()),
                favourite: self.favourite,
                lossless: self.lossless,
                ..Default::default()
            },
        }
    }
}

struct State {
    collection: Collection,
    account: String,
    query: Query,
    saved: bool,
    grid: bool,
    tile: f32,
    window: (i32, i32, i32),
    block: (i32, i32, i32, i32),
    serial: Arc<AtomicI32>,
    generation: i32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            collection: ALBUMS,
            account: String::new(),
            query: Query::default(),
            saved: false,
            grid: true,
            tile: 48.0,
            window: (0, 16, 160),
            block: (-1, 0, 0, 0),
            serial: Arc::default(),
            generation: 0,
        }
    }
}

impl State {
    fn preferences(&self) -> serde_json::Value {
        serde_json::json!({
            "view": if self.grid { "grid" } else { "list" },
            "tile": self.tile + 112.0,
            "sort": self.collection.sorts[self.query.sort].0,
            "descending": self.query.descending,
            "favourite": self.query.favourite,
            "lossless": self.query.lossless
        })
    }

    fn settings_key(&self) -> String {
        format!("browse:{}", self.collection.settings)
    }

    fn invalidate(&mut self, ui: &MainWindow) {
        self.block = (-1, 0, 0, 0);
        self.window.0 = 0;
        let catalog = ui.global::<Catalog>();
        catalog.set_total(-1);
        catalog.set_rows(Default::default());
        catalog.set_count("".into());
        catalog.set_error("".into());
    }
}

type Local = Rc<RefCell<State>>;

#[derive(Clone)]
struct Request {
    collection: Collection,
    account: String,
    query: Query,
    size: u32,
    start: i32,
    limit: i32,
    first: i32,
    visible: i32,
    generation: i32,
}

pub fn active(app: &App, account: &str) -> bool {
    app.server()
        .list()
        .into_iter()
        .find(|server| server.active)
        .map_or(account.is_empty(), |server| server.id == account)
}

fn show_preferences(ui: &MainWindow, state: &State) {
    let catalog = ui.global::<Catalog>();
    catalog.set_grid(state.grid);
    catalog.set_tile(state.tile);
    catalog.set_sort(state.query.sort as i32);
    catalog.set_descending(state.query.descending);
    catalog.set_favourite(state.query.favourite);
    catalog.set_lossless(state.query.lossless);
}

fn save(ctx: &Context, state: &State) {
    if state.saved {
        let key = state.settings_key();
        let value = state.preferences();
        ctx.submit(move |app, _| async move { app.settings().set(key, value).await });
    }
}

fn request(ctx: &Context, state: &mut State, delay: Duration) {
    if !state.saved {
        return;
    }
    let (first, visible, pixels) = state.window;
    if visible == 0 {
        return;
    }
    // Keep the previous block in view when crossing a boundary; two neighbouring
    // blocks cover normal wheel steps and a direct scrollbar jump uses its new offset.
    let start = first.saturating_sub(BLOCK / 2).max(0) / BLOCK * BLOCK;
    let limit = ((first - start + visible + BLOCK - 1) / BLOCK + 1) * BLOCK;
    let size = ((pixels.max(1) + 31) / 32 * 32).clamp(32, 320);
    // Artwork is loaded for the visible band, with one small runway on either side.
    let art_band = first / 12 * 12;
    let signature = (start, art_band, size, (visible + 11) / 12);
    if state.block == signature {
        return;
    }
    state.block = signature;
    state.generation = state
        .serial
        .fetch_add(1, AtomicOrdering::Relaxed)
        .wrapping_add(1);
    let request = Request {
        collection: state.collection,
        account: state.account.clone(),
        query: state.query.clone(),
        size: size as u32,
        start,
        limit,
        first: art_band,
        visible: visible + 12,
        generation: state.generation,
    };
    // The app's intent runner only starts the work. Large filtered reads and
    // cover decoding never stand in front of playback or a later keystroke.
    let serial = state.serial.clone();
    let weak_generation = request.generation;
    ctx.submit(move |app, view| async move {
        view.update(move |ui| {
            ui.global::<Catalog>().set_request_id(weak_generation);
        });
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            if serial.load(AtomicOrdering::Relaxed) == request.generation {
                run_request(app, view, request, serial).await;
            }
        });
        Ok(())
    });
}

async fn run_request(app: App, view: View, request: Request, serial: Arc<AtomicI32>) {
    let current = {
        let serial = serial.clone();
        let account = request.account.clone();
        let route = request.collection.route;
        let generation = request.generation;
        move |ui: &MainWindow| {
            serial.load(AtomicOrdering::Relaxed) == generation
                && ui.global::<Connection>().get_active_id() == account
                && ui.global::<pp_ui::Shell>().get_page() == route
                && ui.global::<Catalog>().get_request_id() == generation
        }
    };
    if !active(&app, &request.account) {
        return;
    }
    let result = read(
        &app,
        request.collection.route,
        request
            .query
            .request(request.collection, request.start, request.limit),
    )
    .await;
    let page = match result {
        Ok(page) => page,
        Err(error) => {
            view.update(move |ui| {
                if current(&ui) {
                    ui.global::<Catalog>().set_error(error.message.into());
                }
            });
            return;
        }
    };
    let total = page.total;
    let label = counted(total, request.collection.one, request.collection.many);
    let cover_targets: Vec<_> = page
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let index = index as i32 + request.start;
            (index >= request.first && index < request.first + request.visible)
                .then(|| Some((index, row.id.clone(), row.cover_id.clone()?)))?
        })
        .collect();
    let check = current.clone();
    let start = request.start;
    let size = request.size as i32;
    view.update(move |ui| {
        if !check(&ui) {
            return;
        }
        let catalog = ui.global::<Catalog>();
        let previous = catalog.get_rows();
        let previous_start = catalog.get_offset();
        let same_size = catalog.get_art_size() == size;
        let rows = page
            .items
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let old = (index as i32 + start - previous_start)
                    .try_into()
                    .ok()
                    .and_then(|i| previous.row_data(i));
                let art = old
                    .filter(|row| same_size && row.id == item.id)
                    .map(|row| row.art)
                    .unwrap_or_default();
                CatalogItem {
                    id: item.id.into(),
                    title: item.title.into(),
                    subtitle: item.subtitle.into(),
                    metadata: item.metadata.into(),
                    artist_id: item.artist_id.into(),
                    favourite: item.favourite,
                    art,
                }
            })
            .collect();
        catalog.set_offset(start);
        catalog.set_art_size(size);
        catalog.set_rows(model(rows));
        catalog.set_total(total.min(i64::from(i32::MAX)) as i32);
        catalog.set_count(label.into());
        catalog.set_error("".into());
    });
    for (index, id, cover) in cover_targets {
        if serial.load(AtomicOrdering::Relaxed) != request.generation
            || !active(&app, &request.account)
        {
            break;
        }
        if let Ok(pixels) = app.covers().rgba(&cover, request.size).await {
            let check = current.clone();
            view.update(move |ui| {
                if !check(&ui) {
                    return;
                }
                let catalog = ui.global::<Catalog>();
                let Ok(row_index) = usize::try_from(index - catalog.get_offset()) else {
                    return;
                };
                let rows = catalog.get_rows();
                if let Some(mut row) = rows.row_data(row_index)
                    && row.id == id
                {
                    row.art = raster(pixels);
                    rows.set_row_data(row_index, row);
                }
            });
        }
    }
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let state = Local::default();
    let catalog = ui.global::<Catalog>();
    {
        let state = state.clone();
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        catalog.on_mount(move |route, genre| {
            let Some(ui) = weak.upgrade() else { return };
            let (settings, account) = {
                let mut state = state.borrow_mut();
                state.serial.fetch_add(1, AtomicOrdering::Relaxed);
                let route = collection(&route);
                state.collection = route;
                state.account = ui.global::<Connection>().get_active_id().to_string();
                state.saved = false;
                state.query.genre = genre.to_string();
                state.invalidate(&ui);
                let catalog = ui.global::<Catalog>();
                catalog.set_request_id(-1);
                catalog.set_filter_label("One genre".into());
                catalog.set_sorts(model(
                    route
                        .sorts
                        .iter()
                        .map(|option| MenuAction {
                            title: option.1.into(),
                            ..Default::default()
                        })
                        .collect(),
                ));
                (state.settings_key(), state.account.clone())
            };
            let genre = genre.to_string();
            let route = route.to_string();
            ctx.submit(move |app, view| async move {
                let preferences = app.settings().get(settings);
                let genre_name = if genre.is_empty() {
                    None
                } else {
                    app.library()
                        .genre(genre.clone())
                        .await
                        .ok()
                        .flatten()
                        .map(|g| g.name)
                };
                view.update(move |ui| {
                    let catalog = ui.global::<Catalog>();
                    catalog.invoke_preferences(
                        route.into(),
                        genre.into(),
                        account.into(),
                        preferences
                            .map_or_else(String::new, |p| p.to_string())
                            .into(),
                    );
                    if let Some(name) = genre_name {
                        catalog.set_filter_label(name.into());
                    }
                });
                Ok(())
            });
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        catalog.on_preferences(move |route, genre, account, input| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            if route != state.collection.route
                || genre != state.query.genre
                || account != state.account
            {
                return;
            }
            let prefs: serde_json::Value = serde_json::from_str(&input).unwrap_or_default();
            let current = state.collection;
            state.grid = prefs["view"].as_str().map_or(current.grid, |v| v == "grid");
            state.tile = (prefs["tile"].as_f64().unwrap_or(160.0) - 112.0).clamp(0.0, 128.0) as f32;
            state.query.sort = current
                .sorts
                .iter()
                .position(|sort| Some(sort.0) == prefs["sort"].as_str())
                .unwrap_or_default();
            state.query.descending = prefs["descending"]
                .as_bool()
                .unwrap_or(current.sorts[state.query.sort].2);
            state.query.favourite = prefs["favourite"].as_bool().unwrap_or(false);
            state.query.lossless = prefs["lossless"].as_bool().unwrap_or(false);
            state.saved = true;
            show_preferences(&ui, &state);
            request(&ctx, &mut state, Duration::ZERO);
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        catalog.on_filter(move |text, favourite, lossless| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            state.query.text = text.to_string();
            if !state.saved {
                return;
            }
            let changed = state.query.favourite != favourite || state.query.lossless != lossless;
            state.query.favourite = favourite;
            state.query.lossless = lossless;
            if changed {
                save(&ctx, &state);
            }
            state.invalidate(&ui);
            request(&ctx, &mut state, Duration::from_millis(85));
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        catalog.on_layout(move |grid, tile| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            state.grid = grid;
            state.tile = tile;
            show_preferences(&ui, &state);
            save(&ctx, &state);
        });
    }
    {
        let state = state.clone();
        let weak = ui.as_weak();
        let ctx = ctx.clone();
        catalog.on_order(move |index, flip| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            let index = index.max(0) as usize;
            let Some(order) = state.collection.sorts.get(index) else {
                return;
            };
            state.query.sort = index;
            state.query.descending = if flip {
                !state.query.descending
            } else {
                order.2
            };
            show_preferences(&ui, &state);
            save(&ctx, &state);
            state.invalidate(&ui);
            request(&ctx, &mut state, Duration::ZERO);
        });
    }
    {
        let state = state.clone();
        let ctx = ctx.clone();
        catalog.on_window(move |first, count, pixels| {
            let mut state = state.borrow_mut();
            state.window = (first, count, pixels);
            request(&ctx, &mut state, Duration::from_millis(22));
        });
    }
    {
        let state = state.clone();
        let ctx = ctx.clone();
        catalog.on_retint(move || {
            let mut state = state.borrow_mut();
            state.block = (-1, 0, 0, 0);
            request(&ctx, &mut state, Duration::ZERO);
        });
    }
    {
        let state = state.clone();
        let ctx = ctx.clone();
        catalog.on_retry(move || {
            let mut state = state.borrow_mut();
            state.block = (-1, 0, 0, 0);
            request(&ctx, &mut state, Duration::ZERO);
        });
    }
    {
        let ctx = ctx.clone();
        catalog.on_play(move |id, cmd| {
            let snapshot = state.borrow();
            let route = snapshot.collection.detail;
            let account = snapshot.account.clone();
            let id = id.to_string();
            ctx.submit(move |app, _| async move {
                if !active(&app, &account) {
                    return Ok(());
                }
                let tracks = actions::tracks(&app, route, id).await?;
                actions::play(&app, tracks, cmd).await
            });
        });
    }
}
