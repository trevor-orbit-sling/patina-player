//! Window behaviour that Windows and macOS leave to the application.
use super::fit::{Screen, fit as fit_to};
use pp_app::App;
use pp_ui::{MainWindow, WindowChrome};
use slint::{
    ComponentHandle, LogicalSize,
    winit_030::{CustomApplicationHandler, EventResult, winit::event_loop::ActiveEventLoop},
};
use std::{
    cell::RefCell,
    sync::{Arc, OnceLock},
};

thread_local! {
    /// The screens at start-up, main screen first. Only the event loop can list them.
    static SCREENS: RefCell<Vec<Screen>> = const { RefCell::new(Vec::new()) };
}

/// Follows the application itself, which exists before and after the window.
pub struct Watcher(Arc<OnceLock<App>>);

impl Watcher {
    pub fn new(app: Arc<OnceLock<App>>) -> Self {
        Self(app)
    }
}

impl CustomApplicationHandler for Watcher {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) -> EventResult {
        let main = event_loop.primary_monitor();
        let others = event_loop
            .available_monitors()
            .filter(|monitor| Some(monitor) != main.as_ref());
        let screens = main.iter().cloned().chain(others).map(|monitor| {
            let scale = monitor.scale_factor();
            let position = monitor.position().to_logical::<f32>(scale);
            let size = monitor.size().to_logical::<f32>(scale);
            Screen {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
            }
        });
        let screens = screens.collect();
        SCREENS.with(|known| known.replace(screens));
        EventResult::Propagate
    }

    /// Quit in the Mac menu bar and Dock ends the event loop without closing the window.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) -> EventResult {
        if let Some(app) = self.0.get() {
            app.desktop().request_close();
        }
        EventResult::Propagate
    }
}

/// Fit the saved window to the screens, and let it be smaller than usual if a screen needs it.
pub fn fit(
    ui: &MainWindow,
    size: LogicalSize,
    position: Option<(i32, i32)>,
) -> (LogicalSize, Option<(i32, i32)>) {
    let fitted = SCREENS.with(|screens| {
        fit_to(
            (size.width, size.height),
            position,
            screens.borrow().as_slice(),
        )
    });
    let (width, height) = fitted.size;
    let chrome = ui.global::<WindowChrome>();
    chrome.set_min_width(chrome.get_min_width().min(width));
    chrome.set_min_height(chrome.get_min_height().min(height));
    (LogicalSize::new(width, height), fitted.position)
}
