mod desktop;
mod spike_list;
mod theme;

use std::{path::PathBuf, time::Duration};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // `PATINA_CONFIG_DIR` points the app at a scratch settings folder (tests, proof runs).
            let dir = std::env::var_os("PATINA_CONFIG_DIR")
                .map(PathBuf::from)
                .or_else(|| app.path().app_config_dir().ok());
            app.manage(theme::ThemeState::load(
                dir.as_deref(),
                &desktop::GsettingsHints,
            ));

            // The window starts hidden and the UI shows it once the first theme is on screen, so
            // a light-mode user never sees a dark flash. If the UI never gets that far, show the
            // window anyway: a broken app must not be an invisible one.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                for window in handle.webview_windows().values() {
                    if !window.is_visible().unwrap_or(true) {
                        let _ = window.show();
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            desktop::window_button_layout,
            theme::theme_get,
            theme::theme_set,
            theme::theme_system,
            theme::theme_cover,
            theme::theme_applied,
            spike_list::spike_list_page,
            spike_list::spike_list_save
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
