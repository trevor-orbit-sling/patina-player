#![forbid(unsafe_code)]
use crate::MainWindow;
use slint::{ComponentHandle, platform::WindowEvent};

/// End the active gesture before replacing its model. Slint delivers Cancel
/// to the original TouchArea while it still exists, including inside a Flickable.
pub fn cancel_pointer(ui: &MainWindow) {
    ui.window().dispatch_event(WindowEvent::PointerExited);
}
