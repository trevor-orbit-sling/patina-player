//! Main-thread window operations for the Tauri shell.
use pp_app::{App, desktop::WindowState};
use tauri::{AppHandle, Manager, WebviewWindow, Window, WindowEvent};

pub fn restore(window: &WebviewWindow, state: WindowState) {
    let _ = window.set_size(tauri::LogicalSize::new(state.width, state.height));
    if let (Some(x), Some(y)) = (state.x, state.y) {
        let _ = window.set_position(tauri::LogicalPosition::new(x, y));
    }
    if state.maximised {
        let _ = window.maximize();
    }
}

pub fn show_main(handle: &AppHandle) -> tauri::Result<()> {
    let app = handle.clone();
    handle.run_on_main_thread(move || {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    })
}

pub fn window_event(window: &Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let Some(core) = window.try_state::<App>() else {
        return;
    };
    let desktop = core.desktop();
    let maximised = window.is_maximized().unwrap_or(false);
    let scale = window.scale_factor().unwrap_or(1.0);
    let size = match event {
        WindowEvent::Resized(size) => {
            let size = size.to_logical::<u32>(scale);
            Some((size.width, size.height))
        }
        _ => None,
    };
    let position = match event {
        WindowEvent::Moved(position) if std::env::var_os("WAYLAND_DISPLAY").is_none() => {
            let pos = position.to_logical::<i32>(scale);
            Some((pos.x, pos.y))
        }
        _ => None,
    };
    desktop.window_changed(maximised, size, position);
    if let WindowEvent::CloseRequested { api, .. } = event
        && desktop.request_close()
    {
        api.prevent_close();
        let _ = window.hide();
    }
}
