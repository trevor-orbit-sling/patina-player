#![forbid(unsafe_code)]
use crate::proof::{Frame, snapshot};
use pp_ui::{Gallery, Theme};
use slint::{
    ComponentHandle, LogicalPosition, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{error::Error, path::Path};

fn click(ui: &Gallery, x: f32, y: f32, button: PointerEventButton) {
    let position = LogicalPosition::new(x, y);
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
}

fn key(ui: &Gallery, text: impl Into<SharedString>) {
    let text = text.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn verify(condition: bool, description: &str) -> Result<(), Box<dyn Error>> {
    if !condition {
        return Err(format!("Interaction failed: {description}").into());
    }
    println!("PASS {description}");
    Ok(())
}

/// Exercise the actual controls at the capture viewport. Each tick gives Slint a
/// turn to lay out any newly shown sheet or popup before delivering the next event.
pub fn exercise(
    ui: &Gallery,
    stage: usize,
    out: &Path,
    frame: &Frame,
) -> Result<bool, Box<dyn Error>> {
    use PointerEventButton::{Left, Right};
    match stage {
        0 => {
            click(ui, 850., 27., Left);
            verify(ui.get_mode_index() == 0, "pointer selects Light")?;
            key(ui, Key::RightArrow);
            verify(ui.get_mode_index() == 1, "arrow selects Dark")?;
            click(ui, 1147., 27., Left);
            verify(ui.get_seed_index() == 1, "pointer selects Rose")?;
            click(ui, 190., 207., Left);
            verify(ui.get_notice() == "Shuffle all", "primary button activates")?;
            let count = ui.get_activation_count();
            click(ui, 884., 207., Left);
            click(ui, 1228., 207., Left);
            verify(
                ui.get_activation_count() == count,
                "disabled and busy samples reject activation",
            )?;
            ui.window().dispatch_event(WindowEvent::KeyPressed {
                text: Key::Control.into(),
            });
            key(ui, "k");
            ui.window().dispatch_event(WindowEvent::KeyReleased {
                text: Key::Control.into(),
            });
        }
        1 => {
            verify(ui.get_page() == 1, "Ctrl+K opens Inputs")?;
            key(ui, "青");
            verify(ui.get_query() == "青", "Ctrl+K focuses editable search")?;
            click(ui, 1195., 85., Left);
            verify(ui.get_page() == 2, "pointer opens Library")?;
        }
        2 => {
            click(ui, 110., 460., Right);
        }
        3 => {
            snapshot(frame, &out.join("interaction-context.png"))?;
            key(ui, Key::DownArrow);
            key(ui, Key::Return);
            verify(
                ui.get_notice().starts_with("Play next"),
                "context menu accepts keyboard selection",
            )?;
            click(ui, 1280., 85., Left);
        }
        4 => {
            verify(ui.get_page() == 3, "pointer opens Feedback")?;
            // Open dialog appears in the middle column after the pinned body.
            click(ui, 406., 560., Left);
            verify(ui.get_dialog_open(), "opens modal confirmation")?;
        }
        5 => {
            snapshot(frame, &out.join("interaction-dialog.png"))?;
            key(ui, Key::Escape);
            verify(!ui.get_dialog_open(), "Escape dismisses dialog")?;
            click(ui, 1256., 27., Left);
        }
        6 => {
            for _ in 0..5 {
                key(ui, Key::DownArrow);
            }
            key(ui, Key::Return);
            verify(
                ui.get_font_index() == 5,
                "font picker selects JetBrains Mono",
            )?;
        }
        7 => {
            verify(
                ui.global::<Theme>().get_font_ui() == "JetBrains Mono",
                "font applied to Theme",
            )?;
            snapshot(frame, &out.join("interaction-font.png"))?;
            ui.set_font_index(0);
            ui.set_page(0);
            ui.window().set_size(slint::LogicalSize::new(900., 600.));
        }
        8 => {
            let size = ui.window().size();
            verify(
                size.width == 900
                    && size.height == 600
                    && frame
                        .borrow()
                        .as_ref()
                        .is_some_and(|img| img.width() == 900 && img.height() == 600),
                "900 × 600 native window",
            )?;
            snapshot(frame, &out.join("interaction-900.png"))?;
            ui.invoke_reset_samples();
            ui.window().set_size(slint::LogicalSize::new(1360., 860.));
            ui.window().dispatch_event(WindowEvent::PointerExited);
        }
        _ => return Ok(true),
    }
    Ok(false)
}
