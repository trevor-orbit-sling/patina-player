mod covers;
mod desktop;
mod diagnostics;
mod info;
mod library;
mod logging;
mod lyrics;
mod player;
mod prefs;
mod quality;
mod server;
mod settings;
mod spectrum;
mod spike_list;
mod theme;

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::Manager;

#[derive(Default)]
struct MockMode(AtomicBool);

impl MockMode {
    fn enabled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[tauri::command]
fn frontend_ready(app: tauri::AppHandle, mode: tauri::State<'_, MockMode>, mock: bool) {
    mode.0.store(mock, Ordering::Relaxed);
    if !mock && app.state::<server::Accounts>().id().is_some() {
        player::warm(&app);
        let _ = server::start_sync(&app);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::init();
    let intent = desktop::startup_command();
    if pp_desktop::forward(intent.0).is_ok() {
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
        .register_asynchronous_uri_scheme_protocol(covers::SCHEME, info::protocol)
        .on_window_event(desktop::window_event)
        .setup(move |app| {
            // A scratch profile keeps desktop proofs away from the operator's application files.
            let override_dir = std::env::var_os("PATINA_CONFIG_DIR").map(PathBuf::from);
            let dir = override_dir
                .clone()
                .map_or_else(|| app.path().app_config_dir(), Ok)?;
            let cache = override_dir
                .map_or_else(|| app.path().app_cache_dir(), |dir| Ok(dir.join("cache")))?;
            let accounts = server::Accounts::open(&dir)?;
            let mirror =
                library::Mirror::new(&dir).map_err(|err| std::io::Error::other(err.message))?;
            app.manage(accounts);
            app.manage(mirror);
            app.manage(covers::Cache::new(&cache));
            app.manage(info::InfoCache::new(&cache));
            let prefs = prefs::Prefs::load(&dir);
            app.manage(player::AudioCache::new(cache, prefs.get().audio_cache_mb));
            app.manage(prefs);
            app.manage(MockMode::default());
            app.manage(quality::Probes::default());
            app.manage(pp_audio::Spectrum::default());
            app.manage(theme::ThemeState::load(
                Some(&dir),
                desktop::DesktopHints::default(),
            ));
            app.manage(desktop::Settings::load(&dir));
            app.manage(settings::Settings::load(&dir));
            if !desktop::start(app.handle(), intent.clone())? {
                app.handle().exit(0);
                return Ok(());
            }
            if let Some(window) = app.get_webview_window("main") {
                app.state::<desktop::Settings>().restore(&window);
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
            prefs::apply_gain(app.handle());

            desktop::watch_portal(app.handle().clone());
            if let Some(current) = pp_desktop::omarchy_current_dir() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    if let Ok(changes) = pp_desktop::watch_omarchy(current.clone()) {
                        handle
                            .state::<theme::ThemeState>()
                            .update_omarchy(&handle, pp_desktop::read_omarchy_palette(&current));
                        for palette in changes {
                            handle
                                .state::<theme::ThemeState>()
                                .update_omarchy(&handle, palette);
                        }
                    }
                });
            }

            // Give the UI time to paint the first theme, with a fallback for webview failures.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || {
                    if !app.state::<desktop::Settings>().close_requested()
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
            diagnostics::diagnostics_snapshot,
            diagnostics::log_tail,
            diagnostics::log_open_folder,
            diagnostics::debug_bundle_export,
            diagnostics::frontend_log,
            frontend_ready,
            desktop::window_button_layout,
            desktop::desktop_panel_widths,
            desktop::desktop_set_panel_widths,
            desktop::desktop_preferences,
            desktop::desktop_set_notifications,
            theme::theme_get,
            theme::theme_set,
            theme::theme_system,
            theme::theme_cover,
            theme::theme_applied,
            server::server_list,
            server::server_remove,
            server::server_set_active,
            server::server_rename,
            server::server_writes,
            server::server_set_writes,
            server::library_sync_status,
            settings::settings_get,
            settings::settings_set,
            server::server_test,
            server::server_save,
            server::library_sync,
            library::library_counts,
            library::library_home,
            library::library_albums,
            library::library_artists,
            library::library_album_artists,
            library::library_genres,
            library::library_tracks,
            library::library_playlists,
            library::library_search,
            library::library_record_jump,
            library::library_album,
            library::library_artist,
            library::library_playlist,
            library::library_genre,
            library::library_track_ids,
            library::player_album_track_ids,
            player::player_state,
            player::player_queue,
            player::player_play,
            player::player_pause,
            player::player_next,
            player::player_previous,
            player::player_seek,
            player::player_set_volume,
            player::player_set_muted,
            player::player_set_shuffle,
            player::player_set_repeat,
            player::player_play_queue_item,
            player::player_move_queue_item,
            player::player_remove_queue_item,
            player::player_play_now,
            player::player_play_next,
            player::player_add_to_queue,
            player::player_clear_queue,
            player::player_play_list,
            player::player_shuffle_all,
            player::player_waveform,
            spectrum::spectrum_subscribe,
            spectrum::spectrum_unsubscribe,
            player::player_apply_quality,
            quality::quality_formats,
            quality::quality_source,
            lyrics::player_lyrics,
            lyrics::player_adjust_lyrics,
            player::player_set_favourite,
            player::player_output_devices,
            player::player_set_output_device,
            covers::cover_bytes,
            info::artist_info,
            info::album_info,
            info::artist_top_songs,
            info::similar_songs,
            info::open_external,
            player::player_restore,
            prefs::prefs_get,
            prefs::prefs_set,
            prefs::cache_usage,
            prefs::cache_clear,
            spike_list::spike_list_page,
            spike_list::spike_list_save
        ])
        .run(context)
        .expect("error while running tauri application");
}
