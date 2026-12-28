use crate::{Context, model};
use pp_app::desktop::WindowState;
use pp_ui::{MainWindow, Theme, WindowChrome};
use slint::{
    ComponentHandle, LogicalPosition, LogicalSize, SharedString, winit_030::WinitWindowAccessor,
};
use std::{
    cell::Cell,
    rc::Rc,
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
#[cfg(not(target_os = "linux"))]
mod desktop;
#[cfg(any(not(target_os = "linux"), test))]
mod fit;
#[cfg(not(target_os = "linux"))]
pub use desktop::Watcher;

/// Slint's `control` modifier already means Command on a Mac. This is the same for winit's.
fn command_key(modifiers: slint::winit_030::winit::keyboard::ModifiersState) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.super_key()
    } else {
        modifiers.control_key()
    }
}

pub fn install(
    ui: &MainWindow,
    ctx: &Context,
    state: WindowState,
    layout: &str,
    input: crate::input_debug::Monitor,
) {
    buttons(ui, layout);
    ui.global::<Theme>().set_sidebar(state.sidebar_width as f32);
    ui.global::<Theme>().set_queue(state.queue_width as f32);
    let size = LogicalSize::new(state.width.max(900) as f32, state.height.max(600) as f32);
    let position = state.x.zip(state.y);
    #[cfg(not(target_os = "linux"))]
    let (size, position) = desktop::fit(ui, size, position);
    ui.window().set_size(size);
    if let Some((x, y)) = position {
        ui.window()
            .set_position(LogicalPosition::new(x as f32, y as f32));
    }
    ui.window().set_maximized(state.maximised);
    ui.global::<WindowChrome>().set_maximised(state.maximised);
    let weak = ui.as_weak();
    let last_title_click = Rc::new(Cell::new(None::<(Instant, f32, f32)>));
    let last = last_title_click.clone();
    ui.global::<WindowChrome>().on_title_click(move |x, y| {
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
            }
        }
    });
    let cancel_chrome_grab = Rc::new(Cell::new(false));
    let cancel = cancel_chrome_grab.clone();
    let last = last_title_click.clone();
    let weak = ui.as_weak();
    ui.global::<WindowChrome>().on_drag(move || {
        if let Some(ui) = weak.upgrade() {
            last.set(None);
            cancel.set(true);
            ui.window().with_winit_window(|w| w.drag_window());
        }
    });
    let cancel = cancel_chrome_grab.clone();
    let weak = ui.as_weak();
    ui.global::<WindowChrome>().on_window_menu(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            cancel.set(true);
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
    let weak = ui.as_weak();
    ui.global::<WindowChrome>().on_keep_bar_visible(move || {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        let window = i_slint_core::window::WindowInner::from_pub(ui.window());
        if !window.active_popups().is_empty() {
            return true;
        }
        ui.global::<pp_ui::PointerInput>().get_keyboard()
            && window.active()
            && window.focus_item.borrow().upgrade().is_some_and(|item| {
                let bounds = item.geometry();
                let bottom = item.map_to_native_window(bounds.origin).y + bounds.size.height;
                bottom > 0. && bottom <= ui.global::<WindowChrome>().get_bar_height()
            })
    });
    // Keep the last normal geometry when closing a maximised window. Wayland owns position.
    let ctx_events = ctx.clone();
    let weak = ui.as_weak();
    let mut modifiers = slint::winit_030::winit::keyboard::ModifiersState::empty();
    ui.window().on_winit_window_event(move |window, event| {
        use slint::winit_030::{
            EventResult,
            winit::event::{ElementState, MouseButton, WindowEvent},
        };
        if let Some(ui) = weak.upgrade() {
            if ui.global::<pp_ui::InputDebug>().get_enabled() {
                input.observe(&ui, event);
            }
            let chrome = ui.global::<WindowChrome>();
            // Observe activity without putting a second input surface over the player.
            match event {
                WindowEvent::RedrawRequested => crate::renderer::redraw(),
                WindowEvent::CursorMoved { position, .. } => {
                    let y = position.y as f32 / window.scale_factor();
                    chrome.set_pointer_over_bar(y >= 0. && y < chrome.get_bar_height());
                    ui.invoke_window_activity();
                }
                WindowEvent::CursorLeft { .. } => {
                    chrome.set_pointer_over_bar(false);
                    ui.invoke_window_activity();
                }
                WindowEvent::Focused(true)
                | WindowEvent::MouseInput { .. }
                | WindowEvent::KeyboardInput { .. } => ui.invoke_window_activity(),
                _ => {}
            }
            let leaving = matches!(
                event,
                WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. }
            );
            if leaving
                || matches!(event, WindowEvent::MouseInput { button, state, .. }
                    if *button != MouseButton::Left
                        || (*state == ElementState::Released && !chrome.get_title_pressed()))
            {
                last_title_click.set(None);
            }
            // Mutter can take the matching release for a native move or menu.
            // Exit cancels Slint's grab without activating a click. Dispatch it
            // after the TouchArea callback has returned, before the next event
            // reaches Slint. Edge resize is handled by winit before Slint's press.
            if cancel_chrome_grab.replace(false) || (leaving && chrome.get_title_pressed()) {
                window.dispatch_event(slint::platform::WindowEvent::PointerExited);
            }
            match event {
                // Mouse side buttons (4/5) step through page history like a browser.
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: button @ (MouseButton::Back | MouseButton::Forward),
                    ..
                } => {
                    let delta = if *button == MouseButton::Back { -1 } else { 1 };
                    ui.global::<pp_ui::Shell>().invoke_history(delta);
                }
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
            WindowEvent::ModifiersChanged(value) => modifiers = value.state(),
            WindowEvent::Focused(false) => modifiers = Default::default(),
            WindowEvent::Occluded(occluded) => {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<WindowChrome>().set_shown(!occluded);
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if command_key(modifiers)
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
                        input.shortcut("Developer overlay");
                        dev.invoke_toggle();
                        return EventResult::PreventDefault;
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if command_key(modifiers)
                    && event.state.is_pressed()
                    && event
                        .logical_key
                        .to_text()
                        .is_some_and(|s| s.eq_ignore_ascii_case("k")) =>
            {
                if let Some(ui) = weak.upgrade()
                    && ui.global::<pp_ui::Shell>().get_step() < 0
                {
                    input.shortcut("Jump");
                    let weak = ui.as_weak();
                    slint::Timer::single_shot(Duration::ZERO, move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<WindowChrome>().set_jump_open(true);
                        }
                    });
                    return EventResult::PreventDefault;
                }
            }
            _ => {}
        }
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
            window.with_winit_window(|w| {
                // Windows parks a minimised window off screen with no size. It also never
                // reports a window as covered, so this is where drawing pauses and resumes.
                if cfg!(windows) {
                    let minimised = w.is_minimized() == Some(true);
                    if let Some(ui) = weak.upgrade() {
                        ui.global::<WindowChrome>().set_shown(!minimised);
                    }
                    if minimised {
                        return;
                    }
                }
                let scale = w.scale_factor();
                let size = w.inner_size().to_logical::<u32>(scale);
                let pos = w
                    .outer_position()
                    .ok()
                    .map(|p| p.to_logical::<i32>(scale))
                    .map(|p| (p.x, p.y));
                // Asking winit on macOS changes the window for a moment, which sends more events.
                let max = if cfg!(target_os = "macos") {
                    window.is_maximized()
                } else {
                    w.is_maximized()
                };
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
                    // The Dock can bring back a minimised window, but not a hidden one.
                    if cfg!(target_os = "macos") {
                        ui.window().set_minimized(true);
                    } else {
                        let _ = ui.hide();
                    }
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
