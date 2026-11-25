use crate::{Context, View, model, raster};
use pp_app::{
    App, Failure,
    library::{Browse, Filter, Sort, Track},
};
use pp_ui::{Connection, MainWindow, Shell, TableColumn, TableTrack, TracksModel};
use slint::{ComponentHandle, Model};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
    },
    time::Duration,
};

use super::albums::actions::{self, count, counted, duration};

const BLOCK: i32 = 128;

#[derive(Clone, Copy)]
struct Column {
    key: &'static str,
    label: &'static str,
    normal: f32,
    small: f32,
    stretch: f32,
    optional: bool,
    sortable: bool,
}

const COLUMNS: [Column; 9] = [
    Column {
        key: "index",
        label: "#",
        normal: 52.0,
        small: 42.0,
        stretch: 0.0,
        optional: false,
        sortable: false,
    },
    Column {
        key: "title",
        label: "Title",
        normal: 200.0,
        small: 156.0,
        stretch: 3.0,
        optional: false,
        sortable: true,
    },
    Column {
        key: "artist",
        label: "Artist",
        normal: 120.0,
        small: 96.0,
        stretch: 1.3,
        optional: false,
        sortable: true,
    },
    Column {
        key: "album",
        label: "Album",
        normal: 140.0,
        small: 108.0,
        stretch: 1.6,
        optional: false,
        sortable: true,
    },
    Column {
        key: "year",
        label: "Year",
        normal: 52.0,
        small: 48.0,
        stretch: 0.0,
        optional: true,
        sortable: true,
    },
    Column {
        key: "playCount",
        label: "Plays",
        normal: 64.0,
        small: 48.0,
        stretch: 0.0,
        optional: true,
        sortable: true,
    },
    Column {
        key: "quality",
        label: "Quality",
        normal: 96.0,
        small: 64.0,
        stretch: 0.0,
        optional: true,
        sortable: false,
    },
    Column {
        key: "favourite",
        label: "♥",
        normal: 32.0,
        small: 32.0,
        stretch: 0.0,
        optional: false,
        sortable: false,
    },
    Column {
        key: "durationSecs",
        label: "Time",
        normal: 64.0,
        small: 56.0,
        stretch: 0.0,
        optional: false,
        sortable: true,
    },
];

#[derive(Clone, Default, PartialEq, Eq)]
struct Query {
    route: String,
    id: String,
    text: String,
    sort: String,
    desc: bool,
    favourite: bool,
    lossless: bool,
}
impl Query {
    fn request(&self, start: u32, limit: u32) -> Browse {
        let filter = Filter {
            text: self.text.clone(),
            favourite: self.favourite,
            lossless: self.lossless,
            ..actions::filter(
                &self.route,
                super::albums::actions::split_album(&self.id).0.into(),
            )
        };
        Browse {
            offset: start,
            limit: Some(limit),
            sort: (!self.sort.is_empty()).then(|| Sort {
                key: self.sort.clone(),
                descending: self.desc,
            }),
            filter,
        }
    }
}

#[derive(Default)]
struct Table {
    query: Query,
    account: String,
    serial: Arc<AtomicI32>,
    reads: Arc<tokio::sync::Mutex<()>>,
    selection: BTreeSet<i32>,
    before_range: BTreeSet<i32>,
    anchor: Option<i32>,
    selected_range: bool,
    block: Option<(i32, i32)>,
    window: (i32, i32),
    loaded: bool,
    order: Vec<usize>,
    widths: [Option<f32>; 9],
    available: f32,
}

impl Table {
    fn next(&self) -> i32 {
        self.serial.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    }
    fn prefs_key(&self) -> String {
        format!("table:{}", self.query.route.to_lowercase())
    }
    fn save_columns(&self, ctx: &Context) {
        if !self.loaded {
            return;
        }
        let widths: serde_json::Map<_, _> = self
            .widths
            .iter()
            .enumerate()
            .filter_map(|(i, width)| {
                Some((COLUMNS[i].key.to_owned(), serde_json::json!((*width)?)))
            })
            .collect();
        let order: Vec<_> = self.order.iter().map(|i| COLUMNS[*i].key).collect();
        let value = serde_json::json!({"widths": widths, "order": order});
        let key = self.prefs_key();
        ctx.submit(move |app, _| async move { app.settings().set(key, value).await });
    }
    fn save_browse(&self, ctx: &Context) {
        if self.query.route != "Tracks" || !self.loaded {
            return;
        }
        let value = serde_json::json!({"sort": self.query.sort, "descending": self.query.desc,
            "favourite": self.query.favourite, "lossless": self.query.lossless});
        ctx.submit(
            move |app, _| async move { app.settings().set("browse:tracks".into(), value).await },
        );
    }
    fn publish_selection(&self, ui: &MainWindow) {
        let m = ui.global::<TracksModel>();
        m.set_selected_count(self.selection.len() as i32);
        m.set_selection_revision(m.get_selection_revision().wrapping_add(1));
    }
    fn clear_selection(&mut self, ui: &MainWindow) {
        self.selection.clear();
        self.before_range.clear();
        self.anchor = None;
        self.selected_range = false;
        self.publish_selection(ui);
    }
    fn invalidate(&mut self, ui: &MainWindow) {
        self.block = None;
        self.window.0 = 0;
        self.clear_selection(ui);
        let m = ui.global::<TracksModel>();
        m.set_total(-1);
        m.set_rows(Default::default());
        m.set_count("".into());
        m.set_error("".into());
    }
    fn publish_columns(&self, ui: &MainWindow) {
        let mut shown: Vec<_> = self
            .order
            .iter()
            .copied()
            .filter(|&i| {
                let key = COLUMNS[i].key;
                !(self.query.route == "Artist" && key == "artist"
                    || self.query.route == "Album" && matches!(key, "album" | "year"))
            })
            .collect();
        let minimum = |indices: &[usize], tight| {
            indices
                .iter()
                .map(|&i| {
                    self.widths[i].unwrap_or(if tight {
                        COLUMNS[i].small
                    } else {
                        COLUMNS[i].normal
                    })
                })
                .sum::<f32>()
        };
        if minimum(&shown, false) > self.available {
            shown.retain(|&i| !COLUMNS[i].optional || self.widths[i].is_some());
        }
        let tight = minimum(&shown, false) > self.available;
        let room = (self.available - minimum(&shown, tight)).max(0.0);
        let weight = shown
            .iter()
            .filter(|&&i| self.widths[i].is_none())
            .map(|&i| COLUMNS[i].stretch)
            .sum::<f32>()
            .max(1.0);
        let mut start = 0.0;
        let columns: Vec<_> = shown
            .into_iter()
            .map(|i| {
                let column = COLUMNS[i];
                let width = self.widths[i].unwrap_or_else(|| {
                    (if tight { column.small } else { column.normal })
                        + room * column.stretch / weight
                });
                let result = TableColumn {
                    key: column.key.into(),
                    label: column.label.into(),
                    start,
                    width,
                    sortable: column.sortable
                        && !matches!(self.query.route.as_str(), "Album" | "Playlist"),
                };
                start += width;
                result
            })
            .collect();
        let m = ui.global::<TracksModel>();
        m.set_table_width(start);
        let current = m.get_columns();
        if current.row_count() == columns.len() {
            for (index, column) in columns.into_iter().enumerate() {
                if current.row_data(index).as_ref() != Some(&column) {
                    current.set_row_data(index, column);
                }
            }
        } else {
            m.set_columns(model(columns));
        }
    }
}

fn column_index(key: &str) -> Option<usize> {
    COLUMNS.iter().position(|col| col.key == key)
}

fn is_current(ui: &MainWindow, route: &str, id: &str, account: &str) -> bool {
    let shell = ui.global::<Shell>();
    shell.get_page() == route
        && (route == "Tracks" || shell.get_page_id() == id)
        && ui.global::<Connection>().get_active_id() == account
}

pub fn row(track: Track, index: i32, album_order: bool) -> TableTrack {
    TableTrack {
        id: track.id.into(),
        title: track.title.into(),
        artist: track.artist.into(),
        artist_id: track.artist_id.into(),
        album: track.album.into(),
        album_id: track.album_id.into(),
        year: track
            .year
            .map_or_else(String::new, |y| y.to_string())
            .into(),
        plays: count(track.play_count).into(),
        quality: track.quality.unwrap_or_default().into(),
        favourite: track.favourite,
        time: duration(track.duration_secs).into(),
        number: if album_order {
            track
                .track_number
                .unwrap_or(i64::from(index + 1))
                .to_string()
        } else {
            count(i64::from(index + 1))
        }
        .into(),
        art: Default::default(),
    }
}

fn request(ctx: &Context, ui: &MainWindow, state: &mut Table, delay: Duration) {
    if !state.loaded {
        return;
    }
    let (first, visible) = state.window;
    let start = first.saturating_sub(32).max(0) / BLOCK * BLOCK;
    let cover_start = first / 24 * 24;
    if state.block == Some((start, cover_start)) {
        return;
    }
    state.block = Some((start, cover_start));
    let limit = ((first - start + visible + BLOCK - 1) / BLOCK + 1) * BLOCK;
    let generation = state.next();
    let serial = state.serial.clone();
    let reads = state.reads.clone();
    let active_account = state.account.clone();
    let query = state.query.clone();
    ui.global::<TracksModel>().set_request_id(generation);
    ctx.submit(move |app, view| async move {
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            if serial.load(Ordering::Relaxed) == generation {
                let load = Load {
                    query,
                    active_account,
                    generation,
                    serial,
                    reads,
                    start,
                    limit,
                    cover_start,
                    cover_end: first + visible + 12,
                };
                load.run(app, view).await;
            }
        });
        Ok(())
    });
}

struct Load {
    query: Query,
    active_account: String,
    generation: i32,
    serial: Arc<AtomicI32>,
    reads: Arc<tokio::sync::Mutex<()>>,
    start: i32,
    limit: i32,
    cover_start: i32,
    cover_end: i32,
}

impl Load {
    async fn run(self, app: App, view: View) {
        let start = self.start;
        let result = {
            let _read = self.reads.lock().await;
            if self.serial.load(Ordering::Relaxed) != self.generation {
                return;
            }
            app.library()
                .tracks(Some(self.query.request(start as u32, self.limit as u32)))
                .await
        };
        let route = self.query.route.clone();
        let id = self.query.id.clone();
        let account = self.active_account.clone();
        let serial = self.serial.clone();
        let generation = self.generation;
        let current = move |ui: &MainWindow| {
            serial.load(Ordering::Relaxed) == generation && is_current(ui, &route, &id, &account)
        };
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                view.update(move |ui| {
                    if current(&ui) {
                        ui.global::<TracksModel>().set_error(error.message.into());
                    }
                });
                return;
            }
        };
        let covers: Vec<_> = page
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let index = start + i as i32;
                if index < self.cover_start || index >= self.cover_end {
                    return None;
                }
                Some((index, item.id.clone(), item.cover_id.clone()?))
            })
            .collect();
        let album_order = self.query.route == "Album";
        let label = counted(page.total, "track", "tracks");
        let current_track = app
            .player()
            .state()
            .current
            .map(|q| q.track.id)
            .unwrap_or_default();
        let check = current.clone();
        view.update(move |ui| {
            if !check(&ui) {
                return;
            }
            let m = ui.global::<TracksModel>();
            let previous = m.get_rows();
            let previous_offset = m.get_offset();
            let rows = page
                .items
                .into_iter()
                .enumerate()
                .map(|(i, track)| {
                    let index = start + i as i32;
                    let mut next = row(track, index, album_order);
                    if let Some(old) = usize::try_from(index - previous_offset)
                        .ok()
                        .and_then(|i| previous.row_data(i))
                        && old.id == next.id
                    {
                        next.art = old.art;
                    }
                    next
                })
                .collect();
            m.set_rows(model(rows));
            m.set_offset(start);
            m.set_total(page.total as i32);
            m.set_count(label.into());
            m.set_current_track(current_track.into());
            m.set_error("".into());
        });
        // Adjacent songs usually share artwork. Decode once per block and share
        // the Slint image reference across the rows in that block.
        let mut grouped = std::collections::BTreeMap::<_, Vec<_>>::new();
        for (index, id, cover) in covers {
            grouped.entry(cover).or_default().push((index, id));
        }
        for (cover, targets) in grouped {
            if self.serial.load(Ordering::Relaxed) != self.generation
                || !super::albums::active(&app, &self.active_account)
            {
                break;
            }
            if let Ok(pixels) = app.covers().rgba(&cover, 48).await {
                let check = current.clone();
                view.update(move |ui| {
                    if !check(&ui) {
                        return;
                    }
                    let m = ui.global::<TracksModel>();
                    let art = raster(pixels);
                    let rows = m.get_rows();
                    for (index, id) in targets {
                        if let Ok(index) = usize::try_from(index - m.get_offset())
                            && let Some(mut row) = rows.row_data(index)
                            && row.id == id
                            && row.art.size().width == 0
                        {
                            row.art = art.clone();
                            rows.set_row_data(index, row);
                        }
                    }
                });
            }
        }
    }
}

async fn selected_ids(
    app: &App,
    query: Query,
    indices: BTreeSet<i32>,
) -> Result<Vec<String>, Failure> {
    let mut ids = Vec::new();
    let mut pending = indices.into_iter().peekable();
    while let Some(first) = pending.next() {
        let mut wanted = vec![first];
        while pending.peek().is_some_and(|next| {
            *next - first < 5000 && *next - *wanted.last().unwrap_or(&first) < BLOCK
        }) {
            wanted.extend(pending.next());
        }
        let span = (wanted.last().copied().unwrap_or(first) - first + 1) as u32;
        let page = app
            .library()
            .track_ids(Some(query.request(first as u32, span)))
            .await?;
        ids.extend(
            wanted
                .into_iter()
                .filter_map(|index| page.get((index - first) as usize).cloned()),
        );
    }
    Ok(ids)
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let state = Rc::new(RefCell::new(Table::default()));
    let m = ui.global::<TracksModel>();
    {
        let ctx = ctx.clone();
        m.on_refresh_current(move || {
            ctx.submit(|app, view| async move {
                let current = app.player().state().current;
                let (queue_id, track_id) = current
                    .map(|item| (item.queue_id, item.track.id))
                    .unwrap_or_default();
                view.update(move |ui| {
                    if ui.global::<pp_ui::Playback>().get_queue_id() == queue_id {
                        ui.global::<TracksModel>()
                            .set_current_track(track_id.into());
                    }
                });
                Ok(())
            });
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_mount(move |route, id| {
            let Some(ui) = weak.upgrade() else { return };
            let (route, id, account, key, serial) = {
                let mut state = state.borrow_mut();
                let serial = state.next();
                state.loaded = false;
                state.query.route = route.to_string();
                state.query.id = id.to_string();
                state.query.text.clear();
                state.account = ui.global::<Connection>().get_active_id().to_string();
                state.invalidate(&ui);
                (
                    route.to_string(),
                    id.to_string(),
                    state.account.clone(),
                    state.prefs_key(),
                    serial,
                )
            };
            ctx.submit(move |app, view| async move {
                let cols = app.settings().get(key).unwrap_or_default();
                let browse = (route == "Tracks")
                    .then(|| app.settings().get("browse:tracks".into()))
                    .flatten()
                    .unwrap_or_default();
                view.update(move |ui| {
                    if is_current(&ui, &route, &id, &account) {
                        ui.global::<TracksModel>().invoke_setup(
                            serial,
                            cols.to_string().into(),
                            browse.to_string().into(),
                        );
                    }
                });
                Ok(())
            });
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_setup(move |serial, cols, browse| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            if state.serial.load(Ordering::Relaxed) != serial {
                return;
            }
            let cols: serde_json::Value = serde_json::from_str(&cols).unwrap_or_default();
            let saved: serde_json::Value = serde_json::from_str(&browse).unwrap_or_default();
            state.order.clear();
            if let Some(order) = cols["order"].as_array() {
                for value in order {
                    if let Some(i) = value.as_str().and_then(column_index)
                        && !state.order.contains(&i)
                    {
                        state.order.push(i);
                    }
                }
            }
            for (i, column) in COLUMNS.iter().enumerate() {
                if !state.order.contains(&i) {
                    state.order.push(i);
                }
                state.widths[i] = cols["widths"][column.key]
                    .as_f64()
                    .map(|w| (w as f32).clamp(column.small, 900.0));
            }
            state.query.sort = match state.query.route.as_str() {
                "Album" => "trackNumber",
                "Artist" => "album",
                "Playlist" => "",
                _ => saved["sort"].as_str().unwrap_or("title"),
            }
            .into();
            state.query.desc = saved["descending"].as_bool().unwrap_or(false);
            state.query.favourite = saved["favourite"].as_bool().unwrap_or(false);
            state.query.lossless = saved["lossless"].as_bool().unwrap_or(false);
            state.loaded = true;
            let m = ui.global::<TracksModel>();
            m.set_sort(state.query.sort.as_str().into());
            m.set_descending(state.query.desc);
            m.set_favourite(state.query.favourite);
            m.set_lossless(state.query.lossless);
            state.publish_columns(&ui);
            request(&ctx, &ui, &mut state, Duration::ZERO);
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_filter(move |text, favourite, lossless| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            state.query.text = text.trim().into();
            if !state.loaded {
                return;
            }
            if state.query.favourite != favourite || state.query.lossless != lossless {
                state.query.favourite = favourite;
                state.query.lossless = lossless;
                state.save_browse(&ctx);
            }
            let m = ui.global::<TracksModel>();
            m.set_favourite(favourite);
            m.set_lossless(lossless);
            state.invalidate(&ui);
            request(&ctx, &ui, &mut state, Duration::from_millis(85));
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_window(move |first, visible| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            state.window = (first, visible);
            request(&ctx, &ui, &mut state, Duration::from_millis(20));
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_retry(move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            state.block = None;
            request(&ctx, &ui, &mut state, Duration::ZERO);
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        m.on_layout(move |available| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            state.available = available;
            state.publish_columns(&ui);
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_resize(move |key, width, save| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(i) = column_index(&key) else { return };
            let mut state = state.borrow_mut();
            let displayed = ui
                .global::<TracksModel>()
                .get_columns()
                .iter()
                .find(|c| c.key == key)
                .map_or(COLUMNS[i].normal, |c| c.width);
            state.widths[i] = match width {
                0.0 => None,
                -12.0 => Some((displayed - 12.0).clamp(COLUMNS[i].small, 900.0)),
                -13.0 => Some((displayed + 12.0).clamp(COLUMNS[i].small, 900.0)),
                _ => Some(width.clamp(COLUMNS[i].small, 900.0)),
            };
            state.publish_columns(&ui);
            if save {
                state.save_columns(&ctx);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_move_column(move |key, step| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            let Some(old) =
                column_index(&key).and_then(|i| state.order.iter().position(|&p| p == i))
            else {
                return;
            };
            let next =
                (old as i32 + step).clamp(0, state.order.len().saturating_sub(1) as i32) as usize;
            let column = state.order.remove(old);
            state.order.insert(next, column);
            state.publish_columns(&ui);
            state.save_columns(&ctx);
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_place_column(move |key, x| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(index) = column_index(&key) else {
                return;
            };
            let columns = ui.global::<TracksModel>().get_columns();
            let before = columns.iter().find(|c| x < c.start + c.width / 2.0);
            if before.as_ref().is_some_and(|column| column.key == key) {
                return;
            }
            let mut state = state.borrow_mut();
            state.order.retain(|&c| c != index);
            let at = before
                .and_then(|c| column_index(&c.key))
                .and_then(|i| state.order.iter().position(|&c| c == i))
                .unwrap_or(state.order.len());
            state.order.insert(at, index);
            state.publish_columns(&ui);
            state.save_columns(&ctx);
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let ctx = ctx.clone();
        m.on_order(move |sort, direction| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            state.query.desc = if direction < 0 {
                sort == state.query.sort && !state.query.desc
            } else {
                direction == 1
            };
            state.query.sort = sort.to_string();
            let m = ui.global::<TracksModel>();
            m.set_sort(sort);
            m.set_descending(state.query.desc);
            state.save_browse(&ctx);
            state.invalidate(&ui);
            request(&ctx, &ui, &mut state, Duration::ZERO);
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        m.on_choose(move |index, control, shift| {
            let Some(ui) = weak.upgrade() else { return };
            if index < 0 || index >= ui.global::<TracksModel>().get_total() {
                return;
            }
            let mut state = state.borrow_mut();
            if shift {
                let anchor = *state.anchor.get_or_insert(index);
                if !state.selected_range {
                    state.before_range = if control {
                        state.selection.clone()
                    } else {
                        BTreeSet::new()
                    };
                    state.selected_range = true;
                }
                state.selection = state.before_range.clone();
                state
                    .selection
                    .extend(anchor.min(index)..=anchor.max(index));
            } else {
                state.selected_range = false;
                state.anchor = Some(index);
                if !control {
                    state.selection.clear();
                }
                if !state.selection.insert(index) {
                    state.selection.remove(&index);
                }
            }
            state.publish_selection(&ui);
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        m.on_clear_selection(move || {
            if let Some(ui) = weak.upgrade() {
                state.borrow_mut().clear_selection(&ui);
            }
        });
    }
    {
        let state = state.clone();
        m.on_selected(move |index, _revision| state.borrow().selection.contains(&index));
    }
    let ctx = ctx.clone();
    m.on_perform(move |index, command, before| {
        let state = state.borrow();
        if !state.loaded {
            return;
        }
        let mut chosen = state.selection.clone();
        if chosen.len() <= 1 || !chosen.contains(&index) {
            chosen.clear();
            chosen.insert(index.max(0));
        }
        let query = state.query.clone();
        let account = state.account.clone();
        ctx.submit(move |app, _| async move {
            if !super::albums::active(&app, &account) {
                return Ok(());
            }
            if command == 0 && chosen.len() == 1 {
                return app
                    .player()
                    .play_list(query.request(0, 1), index.max(0) as u32)
                    .await;
            }
            let ids = selected_ids(&app, query, chosen).await?;
            if command == 2 && !before.is_empty() {
                app.queue().add(ids, Some(before.to_string())).await
            } else {
                actions::play(&app, ids, command).await
            }
        });
    });
}
