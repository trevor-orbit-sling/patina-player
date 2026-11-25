//! Stable Tauri command names and wire types for the existing Svelte UI.
use pp_app::{
    App, Failure,
    desktop::{PanelWidths, Preferences},
    info::Info,
    library::{
        Album, AlbumDetail, Artist, ArtistDetail, Browse, Counts, Genre, HomeShelf, Kind, Page,
        Playlist, Search, Track,
    },
    lyrics::TrackLyrics,
    player::{Device, PlayerState, QueueItem, Repeat, Waveform},
    prefs::{CacheUsage, Document},
    quality::{Offers, Source},
    server::{ConnectionInfo, Credentials, ServerProfile, SyncStatus, Writes},
    theme::{ThemePayload, ThemeSettings},
};
use serde_json::Value;
use tauri::{AppHandle, Manager};

macro_rules! commands {
    ($($area:ident { $($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = $method:ident;)* })*) => {
        $($(
            #[tauri::command]
            pub async fn $name(app: AppHandle, $($arg: $ty),*) -> $ret {
                app.state::<App>().$area().$method($($arg),*).await
            }
        )*)*
    };
}

macro_rules! sync_commands {
    ($($area:ident { $($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = $method:ident;)* })*) => {
        $($(
            #[tauri::command]
            pub fn $name(app: AppHandle, $($arg: $ty),*) -> $ret {
                app.state::<App>().$area().$method($($arg),*)
            }
        )*)*
    };
}

commands! {
    server {
        server_writes(id: String) -> Result<Writes, Failure> = writes;
        server_set_writes(id: String, writes: Writes) -> Result<(), Failure> = set_writes;
        server_rename(id: String, name: String) -> Result<ServerProfile, Failure> = rename;
        server_test(input: Credentials) -> Result<ConnectionInfo, Failure> = test;
        server_save(input: Credentials) -> Result<ServerProfile, Failure> = save;
        server_remove(id: String) -> Result<(), Failure> = remove;
        server_set_active(id: String) -> Result<(), Failure> = set_active;
    }
    library {
        library_sync() -> Result<(), Failure> = sync;
        library_counts() -> Result<Counts, Failure> = counts;
        library_home() -> Result<Vec<HomeShelf>, Failure> = home;
        library_search(query: String, limit: Option<u32>) -> Result<Search, Failure> = search;
        library_record_jump(kind: Kind, id: String) -> Result<(), Failure> = record_jump;
        library_album(id: String) -> Result<Option<AlbumDetail>, Failure> = album;
        library_artist(id: String) -> Result<Option<ArtistDetail>, Failure> = artist;
        library_playlist(id: String) -> Result<Option<Playlist>, Failure> = playlist;
        library_genre(id: String) -> Result<Option<Genre>, Failure> = genre;
        library_track_ids(request: Option<Browse>) -> Result<Vec<String>, Failure> = track_ids;
        player_album_track_ids(album_id: String) -> Result<Vec<String>, Failure> = album_track_ids;
        library_albums(request: Option<Browse>) -> Result<Page<Album>, Failure> = albums;
        library_artists(request: Option<Browse>) -> Result<Page<Artist>, Failure> = artists;
        library_album_artists(request: Option<Browse>) -> Result<Page<Artist>, Failure> = album_artists;
        library_genres(request: Option<Browse>) -> Result<Page<Genre>, Failure> = genres;
        library_tracks(request: Option<Browse>) -> Result<Page<Track>, Failure> = tracks;
        library_playlists(request: Option<Browse>) -> Result<Page<Playlist>, Failure> = playlists;
    }
    queue {
        player_restore(track_ids: Vec<String>, index: usize, position_secs: f64) -> Result<(), Failure> = restore;
        player_queue() -> Result<Vec<QueueItem>, Failure> = items;
        player_play_next(track_ids: Vec<String>) -> Result<(), Failure> = play_next;
        player_add_to_queue(track_ids: Vec<String>, before_queue_id: Option<String>) -> Result<(), Failure> = add;
        player_play_queue_item(queue_id: String) -> Result<(), Failure> = play_item;
        player_move_queue_item(queue_id: String, before_queue_id: Option<String>) -> Result<(), Failure> = move_item;
        player_remove_queue_item(queue_id: String) -> Result<(), Failure> = remove_item;
        player_clear_queue() -> Result<(), Failure> = clear;
    }
    player {
        player_seek(position_secs: f64, queue_id: Option<String>) -> Result<PlayerState, Failure> = seek;
        player_apply_quality(queue_id: String) -> Result<PlayerState, Failure> = apply_quality;
        player_play_now(track_ids: Vec<String>, start_index: Option<usize>) -> Result<(), Failure> = play_now;
        player_set_favourite(track_id: String, favourite: bool) -> Result<(), Failure> = set_favourite;
        player_output_devices() -> Result<Vec<Device>, Failure> = output_devices;
        player_set_output_device(device_id: Option<String>) -> Result<(), Failure> = set_output_device;
        player_play_list(request: Browse, start_index: u32) -> Result<(), Failure> = play_list;
        player_shuffle_all() -> Result<(), Failure> = shuffle_all;
        player_waveform(queue_id: String) -> Result<Option<Waveform>, Failure> = waveform;
        quality_formats(server_id: String, refresh: bool) -> Result<Option<Offers>, Failure> = quality_formats;
        quality_source(track_id: String) -> Result<Option<Source>, Failure> = quality_source;
        player_play() -> Result<(), Failure> = play;
        player_pause() -> Result<(), Failure> = pause;
        player_next() -> Result<(), Failure> = next;
        player_previous() -> Result<(), Failure> = previous;
        player_set_volume(volume: f32) -> Result<(), Failure> = set_volume;
        player_set_muted(muted: bool) -> Result<(), Failure> = set_muted;
        player_set_shuffle(shuffle: bool) -> Result<(), Failure> = set_shuffle;
        player_set_repeat(repeat: Repeat) -> Result<(), Failure> = set_repeat;
    }
    theme {
        theme_get(system_dark: Option<bool>) -> Result<ThemePayload, String> = get;
        theme_set(settings: ThemeSettings) -> Result<ThemePayload, String> = set;
        theme_system(dark: bool) -> Result<ThemePayload, String> = system;
    }
    lyrics {
        player_lyrics(queue_id: String) -> Result<Option<TrackLyrics>, Failure> = get;
        player_adjust_lyrics(queue_id: String, delta_ms: i64) -> Result<i64, Failure> = adjust;
    }
    prefs {
        prefs_set(document: Document) -> Result<Document, Failure> = set;
        cache_usage() -> Result<CacheUsage, Failure> = cache_usage;
        cache_clear() -> Result<CacheUsage, Failure> = cache_clear;
    }
    settings {
        settings_set(key: String, value: Value) -> Result<(), Failure> = set;
    }
    info {
        artist_top_songs(artist_id: String, count: u32) -> Result<Vec<Track>, Failure> = artist_top_songs;
        similar_songs(track_id: String, count: u32) -> Result<Vec<Track>, Failure> = similar_songs;
    }
    desktop {
        desktop_set_panel_widths(sidebar: u32, queue: u32) -> Result<(), Failure> = set_panel_widths;
        desktop_set_notifications(enabled: bool) -> Result<(), Failure> = set_notifications;
    }
}

sync_commands! {
    server {
        server_list() -> Vec<ServerProfile> = list;
    }
    library {
        library_sync_status() -> SyncStatus = sync_status;
    }
    player {
        player_state() -> PlayerState = state;
    }
    prefs {
        prefs_get() -> Document = get;
    }
    settings {
        settings_get(key: String) -> Option<Value> = get;
    }
    desktop {
        window_button_layout() -> String = button_layout;
        desktop_panel_widths() -> PanelWidths = panel_widths;
        desktop_preferences() -> Preferences = preferences;
    }
}

use pp_app::spectrum::SpectrumFrame;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::ipc::{Channel, InvokeBody, Request, Response};

#[derive(Default)]
pub struct MockMode(AtomicBool);

#[tauri::command]
pub async fn frontend_ready(app: AppHandle, mock: bool) {
    app.state::<MockMode>().0.store(mock, Ordering::Relaxed);
    if !mock {
        let _ = app.state::<App>().activate().await;
    }
}

#[tauri::command]
pub async fn diagnostics_snapshot(app: AppHandle) -> Result<Value, String> {
    app.state::<App>().diagnostics().snapshot().await
}

#[tauri::command]
pub async fn debug_bundle_export(app: AppHandle, path: String) -> Result<(), String> {
    app.state::<App>().diagnostics().export(path.into()).await
}

#[tauri::command]
pub async fn log_tail(app: AppHandle, lines: usize) -> Result<Vec<String>, String> {
    app.state::<App>().diagnostics().log_tail(lines).await
}

#[tauri::command]
pub fn log_open_folder(app: AppHandle) -> Result<(), String> {
    app.state::<App>().diagnostics().log_open_folder()
}

#[tauri::command]
pub fn frontend_log(level: String, message: String) {
    pp_app::diagnostics::frontend_log(level, message);
}

#[tauri::command]
pub async fn theme_cover(app: AppHandle, request: Request<'_>) -> Result<ThemePayload, String> {
    let core = app.state::<App>();
    if !app.state::<MockMode>().0.load(Ordering::Relaxed) {
        return core.theme().get(None).await;
    }
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("theme_cover takes the image bytes as a raw body".into());
    };
    core.theme().cover(bytes.clone()).await
}

#[tauri::command(async)]
pub fn theme_applied(
    rev: u64,
    reason: String,
    applied_ms: f64,
    painted_ms: f64,
    compute_micros: u64,
) {
    pp_app::theme::theme_applied(rev, reason, applied_ms, painted_ms, compute_micros);
}

#[tauri::command]
pub fn spectrum_subscribe(
    app: AppHandle,
    bands: usize,
    stream: Channel<SpectrumFrame>,
) -> Result<u32, Failure> {
    app.state::<App>()
        .spectrum()
        .subscribe(bands, move |frame| stream.send(frame).is_ok())
}

#[tauri::command]
pub fn spectrum_unsubscribe(app: AppHandle, subscription_id: u32) {
    app.state::<App>().spectrum().unsubscribe(subscription_id);
}

#[tauri::command]
pub async fn cover_bytes(app: AppHandle, cover_id: String) -> Result<Response, Failure> {
    let cover = app
        .state::<App>()
        .covers()
        .bytes(&cover_id, pp_app::covers::SIZE)
        .await?;
    Ok(Response::new(cover.bytes))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoResponse {
    #[serde(flatten)]
    info: Info,
    image_url: Option<String>,
}

impl From<Info> for InfoResponse {
    fn from(info: Info) -> Self {
        let image_url = info.image.as_ref().map(|image| {
            format!(
                "{}://localhost/info/{}?v={}",
                crate::covers::SCHEME,
                image.cache_key(),
                image.revision
            )
        });
        Self { info, image_url }
    }
}

#[tauri::command]
pub async fn artist_info(app: AppHandle, artist_id: String) -> Result<InfoResponse, Failure> {
    app.state::<App>()
        .info()
        .artist(artist_id)
        .await
        .map(Into::into)
}

#[tauri::command]
pub async fn album_info(app: AppHandle, album_id: String) -> Result<InfoResponse, Failure> {
    app.state::<App>()
        .info()
        .album(album_id)
        .await
        .map(Into::into)
}

#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> Result<(), Failure> {
    app.state::<App>().info().open_external(url)
}
