#![forbid(unsafe_code)]
use crate::generated::RiskWindow;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

fn buttons(side: &str) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        side.split(',')
            .filter(|s| matches!(*s, "minimize" | "maximize" | "close"))
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .select()?;
    let ui = RiskWindow::new()?;
    let layout = std::env::var("PP_WINDOW_BUTTON_LAYOUT")
        .unwrap_or_else(|_| ":minimize,maximize,close".into());
    let (left, right) = layout
        .split_once(':')
        .unwrap_or(("", "minimize,maximize,close"));
    if std::env::var_os("PP_TILING_WM").is_none() {
        ui.set_left_buttons(buttons(left));
        ui.set_right_buttons(buttons(right));
    }
    let weak = ui.as_weak();
    ui.on_action(move |action| {
        if let Some(ui) = weak.upgrade() {
            match action.as_str() {
                "minimize" => ui.window().set_minimized(true),
                "maximize" => ui.window().set_maximized(!ui.window().is_maximized()),
                "close" => {
                    let _ = slint::quit_event_loop();
                }
                "accessibility" => println!("accessibility button activated"),
                _ => (),
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_drag(move || {
        if let Some(ui) = weak.upgrade() {
            let _ = ui.window().with_winit_window(|w| w.drag_window());
        }
    });
    let weak = ui.as_weak();
    ui.on_title_click(move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().set_maximized(!ui.window().is_maximized());
        }
    });
    let weak = ui.as_weak();
    ui.on_window_menu(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            let _ = ui.window().with_winit_window(|w| {
                w.show_window_menu(slint::winit_030::winit::dpi::LogicalPosition::new(x, y));
            });
        }
    });
    ui.run()?;
    Ok(())
}
