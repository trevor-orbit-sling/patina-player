#![forbid(unsafe_code)]
use crate::{MainWindow, PointerInput};
use slint::{ComponentHandle, platform::WindowEvent};

/// End the active gesture before replacing its model. Slint delivers Cancel
/// to the original TouchArea while it still exists, including inside a Flickable.
pub fn cancel_pointer(ui: &MainWindow) {
    ui.global::<PointerInput>()
        .set_pressed_model(Default::default());
    ui.window().dispatch_event(WindowEvent::PointerExited);
}

pub fn replacing_pointer_model(ui: &MainWindow, previous: &str) {
    if !previous.is_empty() && ui.global::<PointerInput>().get_pressed_model() == previous {
        cancel_pointer(ui);
    }
}
