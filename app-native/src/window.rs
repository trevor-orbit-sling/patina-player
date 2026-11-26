use crate::{Context, model};
use pp_app::desktop::WindowState;
use pp_ui::{MainWindow, Theme, WindowChrome};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString, winit_030::WinitWindowAccessor,
};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub fn buttons(ui: &MainWindow, layout: &str) {
    let side = |s: &str| {
        model(
            s.split(',')
                .map(str::trim)
                .filter(|b| matches!(*b, "maximize" | "minimize" | "close"))
                .map(SharedString::from)
                .collect(),
        )
    };
    let (left, right) = layout.split_once(':').unwrap_or(("", "close"));
    ui.global::<WindowChrome>().set_left_buttons(side(left));
    ui.global::<WindowChrome>().set_right_buttons(side(right));
}
pub fn install(ui: &MainWindow, ctx: &Context, state: WindowState, layout: &str) {
    buttons(ui, layout);
    ui.global::<Theme>().set_sidebar(state.sidebar_width as f32);
    ui.global::<Theme>().set_queue(state.queue_width as f32);
    ui.window()
        .set_size(LogicalSize::new(state.width as f32, state.height as f32));
    if let (Some(x), Some(y)) = (state.x, state.y) {
        ui.window()
            .set_position(LogicalPosition::new(x as f32, y as f32));
    }
    ui.window().set_maximized(state.maximised);
    ui.global::<WindowChrome>().set_maximised(state.maximised);
    let weak = ui.as_weak();
    let previous = Cell::new(None::<(slint::PhysicalSize, bool)>);
    let mini_pending = std::rc::Rc::new(Cell::new(false));
    let wait_for_restore = mini_pending.clone();
    ui.global::<WindowChrome>().on_mini(move |mini| {
        if let Some(ui) = weak.upgrade() {
            if mini {
                previous.set(Some((ui.window().size(), ui.window().is_maximized())));
                // Wayland accepts a client size only after the unmaximize configure.
                wait_for_restore.set(ui.window().is_maximized());
                ui.window().set_maximized(false);
                if !wait_for_restore.get() {
                    ui.window().set_size(LogicalSize::new(400., 160.));
                }
            } else if let Some((size, maximized)) = previous.take() {
                wait_for_restore.set(false);
                ui.window().set_size(size);
                ui.window().set_maximized(maximized);
            }
        }
    });
    let weak = ui.as_weak();
    let last = Cell::new(None::<(Instant, f32, f32)>);
    ui.global::<WindowChrome>().on_drag(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            let now = Instant::now();
            if last.get().is_some_and(|(t, px, py)| {
                now.duration_since(t) < Duration::from_millis(400)
                    && (x - px).abs() < 5.
                    && (y - py).abs() < 5.
            }) {
                last.set(None);
                ui.window().set_maximized(!ui.window().is_maximized());
            } else {
                last.set(Some((now, x, y)));
                ui.window().with_winit_window(|w| w.drag_window());
            }
        }
    });
    let weak = ui.as_weak();
    ui.global::<WindowChrome>().on_window_menu(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            ui.window().with_winit_window(|w| {
                w.show_window_menu(slint::winit_030::winit::dpi::LogicalPosition::new(x, y))
            });
        }
    });
    let weak = ui.as_weak();
    ui.global::<WindowChrome>().on_window_action(move |name| {
        if let Some(ui) = weak.upgrade() {
            match name.as_str() {
                "close" => ui.global::<WindowChrome>().invoke_close_app(),
                "minimize" => {
                    ui.global::<WindowChrome>().set_shown(false);
                    ui.window().set_minimized(true);
                }
                "maximize" => ui.window().set_maximized(!ui.window().is_maximized()),
                _ => {}
            }
        }
    });
    // Keep the last normal geometry when closing a maximised window. Wayland owns position.
    let ctx_events = ctx.clone();
    let weak = ui.as_weak();
    let mut modifiers = slint::winit_030::winit::keyboard::ModifiersState::empty();
    ui.window().on_winit_window_event(move |window, event| {
        use slint::winit_030::{EventResult, winit::event::WindowEvent};
        if let Some(ui) = weak.upgrade() {
            match event {
                WindowEvent::MouseInput { state, .. } if state.is_pressed() => {
                    ui.global::<pp_ui::PointerInput>().set_keyboard(false)
                }
                WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                    ui.global::<pp_ui::PointerInput>().set_keyboard(true)
                }
                _ => {}
            }
        }
        match event {
            WindowEvent::Resized(_) if mini_pending.get() && !window.is_maximized() => {
                mini_pending.set(false);
                let weak = weak.clone();
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(ui) = weak.upgrade()
                        && ui.global::<pp_ui::Shell>().get_page() == "Mini"
                    {
                        ui.window().set_size(LogicalSize::new(400., 160.));
                    }
                });
            }
            WindowEvent::ModifiersChanged(value) => modifiers = value.state(),
            WindowEvent::Focused(false) => modifiers = Default::default(),
            WindowEvent::Occluded(occluded) => {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<WindowChrome>().set_shown(!occluded);
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if modifiers.control_key()
                    && modifiers.shift_key()
                    && !modifiers.alt_key()
                    && event.state.is_pressed()
                    && !event.repeat
                    && event
                        .logical_key
                        .to_text()
                        .is_some_and(|s| s.eq_ignore_ascii_case("d")) =>
            {
                if let Some(ui) = weak.upgrade() {
                    let dev = ui.global::<pp_ui::Developer>();
                    if dev.get_enabled() || dev.get_development() {
                        dev.invoke_toggle();
                        return EventResult::PreventDefault;
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if modifiers.control_key()
                    && event.state.is_pressed()
                    && event
                        .logical_key
                        .to_text()
                        .is_some_and(|s| s.eq_ignore_ascii_case("k")) =>
            {
                if let Some(ui) = weak.upgrade()
                    && ui.global::<pp_ui::Shell>().get_step() < 0
                {
                    ui.global::<WindowChrome>().set_jump_open(true);
                    return EventResult::PreventDefault;
                }
            }
            _ => {}
        }
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_))
            && weak
                .upgrade()
                .is_some_and(|ui| ui.global::<pp_ui::Shell>().get_page() != "Mini")
        {
            window.with_winit_window(|w| {
                let scale = w.scale_factor();
                let size = w.inner_size().to_logical::<u32>(scale);
                let pos = w
                    .outer_position()
                    .ok()
                    .map(|p| p.to_logical::<i32>(scale))
                    .map(|p| (p.x, p.y));
                let max = w.is_maximized();
                if let Some(ui) = weak.upgrade() {
                    ui.global::<WindowChrome>().set_maximised(max);
                }
                ctx_events.submit(move |app, _| async move {
                    app.desktop()
                        .window_changed(max, Some((size.width, size.height)), pos);
                    Ok(())
                });
            });
        }
        EventResult::Propagate
    });
    let ctx = ctx.clone();
    ui.global::<WindowChrome>().on_close_app(move || {
        ctx.submit(|app, view| async move {
            let hide = app.desktop().request_close();
            view.update(move |ui| {
                if hide {
                    ui.global::<WindowChrome>().set_shown(false);
                    let _ = ui.hide();
                } else {
                    let _ = slint::quit_event_loop();
                }
            });
            Ok(())
        })
    });
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<WindowChrome>().invoke_close_app();
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
}
