use super::*;

fn desktop_view(v: &Value) -> Option<View> {
    Some(match v.as_i64()? {
        0 | 1 => View::List,
        2..=15 => View::Grid,
        _ => return None,
    })
}
fn info(v: &Value) -> Option<Field> {
    Some(match v.as_i64()? {
        0 => Field::None,
        1 => Field::Duration,
        2 => Field::Rating,
        5 => Field::Format,
        7 => Field::PlayCount,
        _ => return None,
    })
}
fn landscape(
    base: Node,
    wide: Node,
    r: &mut Report,
    note: &'static str,
    lo: i32,
    hi: i32,
) -> Option<i32> {
    if let Some(value) = wide.number(r, note, lo, hi) {
        if !base.v.is_null() {
            r.mark(
                &base,
                Outcome::Skipped,
                "landscape setting takes precedence",
            );
        }
        Some(value)
    } else {
        base.number(r, note, lo, hi)
    }
}
pub(super) fn lists(n: &Node, r: &mut Report) -> Result<Lists> {
    if !n.v.is_null() && !n.v.is_object() {
        return Err(Error::invalid("expected display settings object"));
    }
    let mut pages = BTreeMap::new();
    for (page, prefix) in [
        (PageId::Albums, "albums.list"),
        (PageId::Artists, "artists.list"),
        (PageId::Genres, "genres.list"),
        (PageId::Playlists, "playlist.list"),
        (PageId::Tracks, "songs.list"),
        (PageId::Playlist, "playlist.content"),
    ] {
        let base = format!("{prefix}.display");
        let val = Page {
            view: n.at(&base).approx(
                r,
                "Android display preset reduced to desktop list or grid",
                desktop_view,
            ),
            grid_columns: landscape(
                n.at(&format!("{base}.columns")),
                n.at(&format!("{base}.columns.landscape")),
                r,
                "grid column count",
                1,
                24,
            ),
            spacing: landscape(
                n.at(&format!("{base}.spacing")),
                n.at(&format!("{base}.spacing.landscape")),
                r,
                "item spacing",
                0,
                64,
            ),
            ..Page::default()
        };
        if val != Page::default() {
            pages.insert(page, val);
        }
    }
    for (page, key) in [
        (PageId::Album, "album"),
        (PageId::Artist, "artist"),
        (PageId::Genre, "genre"),
        (PageId::Playlist, "playlist"),
    ] {
        let detail = n.at(&format!("{key}.page.configuration"));
        if detail.v.is_null() {
            continue;
        }
        if !detail.v.is_object() {
            return Err(Error::invalid(format!(
                "{}: expected page object",
                detail.path
            )));
        }
        let pg = pages.entry(page).or_default();
        pg.show_about = detail.at("showAboutSection").flag(r, "about section");
        pg.show_album_quality = detail.at("showAlbumQuality").flag(r, "album audio quality");
        pg.show_similar_albums = detail.at("showSimilarAlbums").flag(r, "similar albums");
        pg.group_by_release_type = detail
            .at("groupAlbumsByReleaseType")
            .flag(r, "group albums by release type");
        pg.header_width_percent =
            detail
                .at("landscapeHeaderWidthPercent")
                .number(r, "desktop header width", 5, 95);
        pg.center_text = detail.at("centerText").flag(r, "centre item text");
        pg.show_track_number = detail.at("showTrackNumber").flag(r, "track numbers");
        pg.show_track_thumbnails = detail.at("showTrackThumbnails").flag(r, "track thumbnails");
        pg.multiline_title = detail.at("multilineSongTitle").flag(r, "multiline titles");
        pg.show_albums = detail.at("showAlbums").flag(r, "albums section");
        pg.show_artists = detail.at("showArtists").flag(r, "artists section");
        pg.show_album_artists = detail
            .at("showAlbumArtists")
            .flag(r, "album artists section");
        pg.show_top_tracks = detail.at("showTopTracks").flag(r, "top tracks section");
        pg.top_tracks_count = detail
            .at("topTracksCount")
            .number(r, "top track count", 1, 250);
        pg.show_composer = detail.at("showComposer").flag(r, "composer");
        pg.two_pane = detail
            .at("twoPaneLandscape")
            .flag(r, "two-pane detail view");
        if let Some(count) = landscape(
            detail.at("albumGridColumns"),
            detail.at("albumGridLandscapeColumns"),
            r,
            "album grid columns",
            1,
            24,
        ) {
            pg.grid_columns = Some(count);
        }
        pg.grid_size = detail
            .at("dataItemSizeCustom")
            .number(r, "custom item size", 32, 512);
        if let Some(spacing) = detail
            .at("dataItemSpacing")
            .number(r, "item spacing", 0, 64)
        {
            pg.spacing = Some(spacing);
        }
        if let Some(view) = detail.at("albumStyle").approx(
            r,
            "album shelf preset reduced to list or grid",
            desktop_view,
        ) {
            pg.view = Some(view);
        }
    }
    for (id, key) in [(PageId::Artist, "artist"), (PageId::Genre, "genre")] {
        let collapsed = |section: &str, r: &mut Report| {
            n.at(&format!("collapsed.{key}.{section}"))
                .flag(r, "collapsed page section")
        };
        let albums = collapsed("albums", r);
        let artists = collapsed("artists", r);
        let tracks = collapsed("songs", r);
        if albums.is_some() || artists.is_some() || tracks.is_some() {
            let page = pages.entry(id).or_default();
            page.collapse_albums = albums;
            page.collapse_artists = artists;
            page.collapse_tracks = tracks;
        }
    }
    Ok(Lists {
        pages: (!pages.is_empty()).then_some(pages),
        show_count: n.at("show.item.count").flag(r, "item counts"),
        show_filters: n.at("always.show.filter").flag(r, "filter bar"),
        smart_filter_chips: n
            .at("show.smart.filters.chips")
            .flag(r, "smart filter chips"),
        invert_sort_arrows: n.at("inverted.sort.arrows").flag(r, "sort arrow direction"),
        center_grid_text: n.at("list.grid.center").flag(r, "centred grid text"),
        single_line: n
            .at("list.text.only.single.line")
            .flag(r, "single-line text"),
        favorite_overlay: n.at("show.favorite.overlay").flag(r, "favourite overlay"),
        offline_overlay: n.at("show.offline.overlay").flag(r, "offline overlay"),
        extra_info: n
            .at("song.additional.info")
            .approx(r, "nearest track information field", info),
        extra_info2: n.at("song.additional.info2").approx(
            r,
            "nearest second track information field",
            info,
        ),
        show_favorite_button: n
            .at("hide.favorite.button")
            .flag(r, "favourite button visibility")
            .map(|hide| !hide),
    })
}
