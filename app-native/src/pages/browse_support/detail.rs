use super::super::albums::{self, Entry, actions};
use crate::{Context, View, model, raster};
use pp_app::{App, Failure};
use pp_ui::{CatalogItem, Connection, DetailHeader, Details, MainWindow, Shell};
use slint::{ComponentHandle, Model};
use std::hash::{BuildHasher, RandomState};

pub struct Header {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub artist: Option<(String, String)>,
    pub genre: Option<(String, String)>,
    pub albums: Vec<Entry>,
    pub reveal: Option<usize>,
}
pub type HeaderResult = Result<Option<Header>, Failure>;

impl Header {
    pub fn new(title: String, subtitle: String) -> Self {
        Self {
            title,
            subtitle,
            cover: None,
            artist: None,
            genre: None,
            albums: Vec::new(),
            reveal: None,
        }
    }
}

#[derive(Clone)]
pub struct DetailRequest {
    pub route: &'static str,
    pub raw: String,
    pub account: String,
}

impl DetailRequest {
    pub fn begin(ui: &MainWindow, route: &'static str, raw: String) -> Self {
        let m = ui.global::<Details>();
        m.set_header(DetailHeader::default());
        m.set_albums(Default::default());
        m.set_loading(true);
        m.set_error("".into());
        m.set_reveal_index(-1);
        m.set_bio("".into());
        m.set_links(Default::default());
        m.set_similar(Default::default());
        m.set_info_error("".into());
        m.set_info_loading(false);
        Self {
            route,
            raw,
            account: ui.global::<Connection>().get_active_id().to_string(),
        }
    }
    pub fn current(&self, ui: &MainWindow) -> bool {
        let s = ui.global::<Shell>();
        s.get_page() == self.route
            && s.get_page_id() == self.raw
            && ui.global::<Connection>().get_active_id() == self.account
    }
    pub async fn finish(self, app: App, view: View, result: HeaderResult) {
        let (header, error) = match result {
            Ok(header) => (header, String::new()),
            Err(error) => (None, error.message),
        };
        let art = header.as_ref().and_then(|h| h.cover.clone());
        let strip = header
            .iter()
            .flat_map(|h| &h.albums)
            .enumerate()
            .filter_map(|(i, album)| Some((i, album.id.clone(), album.cover_id.clone()?)))
            .collect::<Vec<_>>();
        let check = self.clone();
        view.update(move |ui| {
            if !check.current(&ui) {
                return;
            }
            let m = ui.global::<Details>();
            if let Some(h) = header {
                let (artist_id, artist) = h.artist.unwrap_or_default();
                let (genre_id, genre) = h.genre.unwrap_or_default();
                m.set_header(DetailHeader {
                    title: h.title.into(),
                    subtitle: h.subtitle.into(),
                    art: Default::default(),
                    artist: artist.into(),
                    artist_id: artist_id.into(),
                    genre: genre.into(),
                    genre_id: genre_id.into(),
                });
                m.set_albums(model(
                    h.albums
                        .into_iter()
                        .map(|a| CatalogItem {
                            id: a.id.into(),
                            title: a.title.into(),
                            subtitle: a.subtitle.into(),
                            favourite: a.favourite,
                            ..Default::default()
                        })
                        .collect(),
                ));
                m.set_reveal_index(h.reveal.map_or(-1, |n| n as i32));
            }
            m.set_loading(false);
            m.set_error(error.into());
        });
        if let Some(cover) = art
            && albums::active(&app, &self.account)
            && let Ok(pixels) = app.covers().player_rgba(&cover, 320).await
        {
            let check = self.clone();
            view.update(move |ui| {
                if !check.current(&ui) {
                    return;
                }
                let m = ui.global::<Details>();
                let mut header = m.get_header();
                header.art = raster(pixels);
                m.set_header(header);
            });
        }
        for (index, id, cover) in strip {
            if !albums::active(&app, &self.account) {
                break;
            }
            if let Ok(pixels) = app.covers().rgba(&cover, 128).await {
                let check = self.clone();
                view.update(move |ui| {
                    if !check.current(&ui) {
                        return;
                    }
                    let rows = ui.global::<Details>().get_albums();
                    if let Some(mut row) = rows.row_data(index)
                        && row.id == id
                    {
                        row.art = raster(pixels);
                        rows.set_row_data(index, row);
                    }
                });
            }
        }
    }
}

pub fn actions(ui: &MainWindow, ctx: &Context) {
    let weak = ui.as_weak();
    let ctx = ctx.clone();
    ui.global::<Details>().on_action(move |kind, id, command| {
        let Some(ui) = weak.upgrade() else { return };
        let kind = kind.to_string();
        let id = actions::split_album(&id).0.to_owned();
        let account = ui.global::<Connection>().get_active_id().to_string();
        ctx.submit(move |app, _| async move {
            if !albums::active(&app, &account) {
                return Ok(());
            }
            if command == 0 && kind != "Album" {
                let request = pp_app::library::Browse {
                    filter: actions::filter(&kind, id),
                    sort: (kind == "Artist").then(|| pp_app::library::Sort {
                        key: "album".into(),
                        descending: false,
                    }),
                    ..Default::default()
                };
                return app.player().play_list(request, 0).await;
            }
            let mut ids = actions::tracks(&app, &kind, id).await?;
            if command == 3 {
                let random = RandomState::new();
                ids.sort_by_cached_key(|id| random.hash_one(id));
            }
            actions::play(&app, ids, command).await
        });
    });
}
