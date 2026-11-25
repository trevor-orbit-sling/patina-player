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
fn portal_layout() -> Option<String> {
    let output = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "2",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.gnome.desktop.wm.preferences",
            "button-layout",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let value = text.split(char::from(39)).nth(1)?;
    if !value.contains(':') {
        return None;
    }
    Some(value.to_owned())
}
fn gsettings_layout() -> Option<String> {
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", "button-layout"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let value = text.trim().trim_matches(char::from(39));
    if !value.contains(':') {
        return None;
    }
    Some(value.to_owned())
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .select()?;
    let ui = RiskWindow::new()?;
    let mode = std::env::var("PP_SPECTRUM_MODE").unwrap_or_else(|_| "rect".into());
    ui.set_spectrum_mode(mode.into());
    let weak = ui.as_weak();
    ui.on_phase_changed(move |phase| {
        if let Some(ui) = weak.upgrade() {
            let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(640, 160);
            let color = ui.get_spectrum_color();
            let pixels = buffer.make_mut_slice();
            for band in 0..64 {
                let angle = std::f32::consts::TAU * phase + (band as f32 * 13.0).to_radians();
                let height = (15.0 + 120.0 * angle.sin().abs()) as usize;
                for y in (160 - height)..160 {
                    pixels[y * 640 + band * 10..y * 640 + band * 10 + 7].fill(
                        slint::Rgba8Pixel::new(
                            color.red(),
                            color.green(),
                            color.blue(),
                            color.alpha(),
                        ),
                    );
                }
            }
            ui.set_spectrum_image(slint::Image::from_rgba8(buffer));
        }
    });
    let layout = std::env::var("PP_WINDOW_BUTTON_LAYOUT")
        .ok()
        .or_else(portal_layout)
        .or_else(gsettings_layout)
        .unwrap_or_else(|| ":minimize,maximize,close".into());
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
    let last_press = std::cell::Cell::new(None::<(std::time::Instant, f32, f32)>);
    ui.on_drag(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            let now = std::time::Instant::now();
            let double = last_press.get().is_some_and(|(previous, px, py)| {
                now.duration_since(previous) < std::time::Duration::from_millis(400)
                    && (x - px).abs() < 5.0
                    && (y - py).abs() < 5.0
            });
            if double {
                last_press.set(None);
                ui.window().set_maximized(!ui.window().is_maximized());
            } else {
                last_press.set(Some((now, x, y)));
                let _ = ui.window().with_winit_window(|w| w.drag_window());
            }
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
    if let Some(path) = std::env::var_os("PP_SNAPSHOT") {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_secs(2), move || {
            if let Some(ui) = weak.upgrade() {
                let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                    use std::io::Write;
                    let image = ui.window().take_snapshot()?;
                    let mut output = std::io::BufWriter::new(std::fs::File::create(path)?);
                    write!(output, "P6\n{} {}\n255\n", image.width(), image.height())?;
                    for pixel in image.as_slice() {
                        output.write_all(&[pixel.r, pixel.g, pixel.b])?;
                    }
                    output.flush()?;
                    Ok(())
                })();
                if let Err(error) = result {
                    eprintln!("snapshot failed: {error}");
                }
            }
            let _ = slint::quit_event_loop();
        });
    }
    ui.run()?;
    Ok(())
}
