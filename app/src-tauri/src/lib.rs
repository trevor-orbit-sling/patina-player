#![forbid(unsafe_code)]

mod commands;
mod covers;
mod desktop;
mod spike_list;

use pp_app::{App, BuildInfo, Event, desktop::StartupCommand};
use std::{path::PathBuf, time::Duration};
use tauri::{Emitter, Manager};

const BUILD: BuildInfo = BuildInfo {
    version: env!("CARGO_PKG_VERSION"),
    git_commit: option_env!("PATINA_GIT_COMMIT"),
    components: &[
        ("webkitGtkVersion", option_env!("PATINA_WEBKIT_VERSION")),
        ("gtkVersion", option_env!("PATINA_GTK_VERSION")),
    ],
};

fn forward_events(app: tauri::AppHandle, core: &App) {
    let mut events = core.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "Tauri event bridge fell behind");
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            let _ = match event {
                Event::LibrarySync(status) => app.emit("library:sync", status),
                Event::PlayerState(state) => app.emit("player:state", state.as_ref()),
                Event::PlayerPosition(position) => app.emit("player:position", position),
                Event::PlayerQueue(revision) => app.emit("player:queue", revision),
                Event::PlayerError(error) => app.emit("player:error", error),
                Event::PlayerWaveform(update) => app.emit("player:waveform", update),
                Event::ThemeChanged(theme) => app.emit("theme:changed", theme.as_ref()),
                Event::InfoUpdated(update) => app.emit("info-updated", update),
                Event::ButtonLayout(layout) => app.emit("desktop:button-layout", layout),
                Event::ShowWindow => desktop::show_main(&app),
                _ => Ok(()),
            };
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    pp_app::diagnostics::init_logging(BUILD);
    let startup = StartupCommand::from_args(std::env::args().skip(1));
    if startup.forward() {
        return;
    }

    let mut context = tauri::generate_context!();
    // Images in both the real and mock Tauri sessions use the narrow, raster-only handler.
    // Leave the config file shared with the shell and replace its image source at runtime.
    let security = &mut context.config_mut().app.security;
    security.csp = Some(tauri::utils::config::Csp::Policy(format!(
        "default-src 'self'; img-src {}:; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost; font-src 'self'; script-src 'self'",
        covers::SCHEME,
    )));
    security.dev_csp.clone_from(&security.csp);

    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol(covers::SCHEME, covers::protocol)
        .on_window_event(desktop::window_event)
        .setup(move |app| {
            // Proof runners can supply a scratch profile before any app file is opened.
            let override_dir = std::env::var_os("PATINA_CONFIG_DIR").map(PathBuf::from);
            let dir = override_dir
                .clone()
                .map_or_else(|| app.path().app_config_dir(), Ok)?;
            let cache = override_dir
                .map_or_else(|| app.path().app_cache_dir(), |dir| Ok(dir.join("cache")))?;
            let runtime = tauri::async_runtime::handle();
            let core = App::open(&dir, &cache, runtime.inner().clone(), BUILD)?;
            forward_events(app.handle().clone(), &core);
            app.manage(core.clone());
            app.manage(commands::MockMode::default());
            if !core.desktop().start(startup) {
                app.handle().exit(0);
                return Ok(());
            }
            if let Some(window) = app.get_webview_window("main") {
                desktop::restore(&window, core.desktop().window_state());
                use webkit2gtk::{SettingsExt, WebViewExt};
                let _ = window.with_webview(|webview| {
                    if let Some(settings) = webview.inner().settings() {
                        tracing::info!(
                            enabled = settings.enables_developer_extras(),
                            "WebKit inspector"
                        );
                    }
                });
            }

            // Give the UI time to paint the first theme, with a fallback for webview failures.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || {
                    if !core.desktop().close_requested()
                        && let Some(window) = app.get_webview_window("main")
                        && !window.is_visible().unwrap_or(true)
                    {
                        let _ = window.show();
                    }
                });
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::diagnostics_snapshot,
            commands::log_tail,
            commands::log_open_folder,
            commands::debug_bundle_export,
            commands::frontend_log,
            commands::frontend_ready,
            commands::window_button_layout,
            commands::desktop_panel_widths,
            commands::desktop_set_panel_widths,
            commands::desktop_preferences,
            commands::desktop_set_notifications,
            commands::theme_get,
            commands::theme_set,
            commands::theme_system,
            commands::theme_cover,
            commands::theme_applied,
            commands::server_list,
            commands::server_remove,
            commands::server_set_active,
            commands::server_rename,
            commands::server_writes,
            commands::server_set_writes,
            commands::library_sync_status,
            commands::settings_get,
            commands::settings_set,
            commands::server_test,
            commands::server_save,
            commands::library_sync,
            commands::library_counts,
            commands::library_home,
            commands::library_albums,
            commands::library_artists,
            commands::library_album_artists,
            commands::library_genres,
            commands::library_tracks,
            commands::library_playlists,
            commands::library_search,
            commands::library_record_jump,
            commands::library_album,
            commands::library_artist,
            commands::library_playlist,
            commands::library_genre,
            commands::library_track_ids,
            commands::player_album_track_ids,
            commands::player_state,
            commands::player_queue,
            commands::player_play,
            commands::player_pause,
            commands::player_next,
            commands::player_previous,
            commands::player_seek,
            commands::player_set_volume,
            commands::player_set_muted,
            commands::player_set_shuffle,
            commands::player_set_repeat,
            commands::player_play_queue_item,
            commands::player_move_queue_item,
            commands::player_remove_queue_item,
            commands::player_play_now,
            commands::player_play_next,
            commands::player_add_to_queue,
            commands::player_clear_queue,
            commands::player_play_list,
            commands::player_shuffle_all,
            commands::player_waveform,
            commands::spectrum_subscribe,
            commands::spectrum_unsubscribe,
            commands::player_apply_quality,
            commands::quality_formats,
            commands::quality_source,
            commands::player_lyrics,
            commands::player_adjust_lyrics,
            commands::player_set_favourite,
            commands::player_output_devices,
            commands::player_set_output_device,
            commands::cover_bytes,
            commands::artist_info,
            commands::album_info,
            commands::artist_top_songs,
            commands::similar_songs,
            commands::open_external,
            commands::player_restore,
            commands::prefs_get,
            commands::prefs_set,
            commands::cache_usage,
            commands::cache_clear,
            spike_list::spike_list_page,
            spike_list::spike_list_save
        ])
        .run(context)
        .expect("error while running tauri application");
}
