#![forbid(unsafe_code)]
use pp_ui::{Gallery, Theme};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::{Cell, RefCell},
    error::Error,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

const MODES: [&str; 3] = ["light", "dark", "black"];
const SEEDS: [&str; 2] = ["verdigris", "rose"];
const PAGES: [&str; 4] = ["controls", "inputs", "library", "feedback"];

pub type Frame = RefCell<Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>>;

pub(super) fn snapshot(frame: &Frame, path: &Path) -> Result<(), Box<dyn Error>> {
    let borrowed = frame.borrow();
    let frame = borrowed.as_ref().ok_or("no rendered frame")?;
    image::save_buffer(
        path,
        frame.as_bytes(),
        frame.width(),
        frame.height(),
        image::ColorType::Rgba8,
    )?;
    println!("{} × {}  {}", frame.width(), frame.height(), path.display());
    Ok(())
}

pub fn run(ui: &Gallery, out: PathBuf) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(&out)?;
    ui.global::<Theme>().set_reduced_motion(true);
    // FemtoVG reads the current back buffer. AfterRendering is the last point
    // before buffer swap, so the read cannot return the previous popup or sheet.
    let frame = Rc::new(Frame::default());
    let latest = frame.clone();
    let frames = Rc::new(Cell::new(0u64));
    let rendered = frames.clone();
    let window = ui.as_weak();
    ui.window().set_rendering_notifier(move |state, _| {
        if matches!(state, slint::RenderingState::AfterRendering)
            && let Some(ui) = window.upgrade()
        {
            latest.replace(ui.window().take_snapshot().ok());
            rendered.set(rendered.get() + 1);
        }
    })?;
    ui.show()?;
    let interaction = Cell::new(0usize);
    let step = Cell::new(0usize);
    let checkpoint = Cell::new(0);
    let retries = Cell::new(0);
    let weak = ui.as_weak();
    let failure = Rc::new(Cell::new(None));
    let reported = failure.clone();
    let timer = Timer::default();
    // Separate changing a specimen from capturing its presented contents.
    timer.start(TimerMode::Repeated, Duration::from_millis(250), move || {
        let Some(ui) = weak.upgrade() else { return };
        // Winit may coalesce several changes (including a compositor resize).
        // Wait for two actual renders, irrespective of machine load.
        if frames.get() < checkpoint.get() + 2 {
            retries.set(retries.get() + 1);
            if retries.get() > 100 {
                reported.set(Some("renderer stopped producing proof frames".to_string()));
                slint::quit_event_loop().expect("running gallery");
            }
            ui.window().request_redraw();
            return;
        }
        checkpoint.set(frames.get());
        retries.set(0);
        if interaction.get() < 10 {
            match crate::interaction::exercise(&ui, interaction.get(), &out, &frame) {
                Ok(true) => interaction.set(10),
                Ok(false) => interaction.set(interaction.get() + 1),
                Err(error) => {
                    reported.set(Some(error.to_string()));
                    slint::quit_event_loop().expect("running gallery");
                }
            }
            return;
        }
        let n = step.get();
        let specimen = n / 2;
        let page = specimen % PAGES.len();
        let mode = specimen / PAGES.len() % MODES.len();
        let seed = specimen / (PAGES.len() * MODES.len());
        if seed == SEEDS.len() {
            slint::quit_event_loop().expect("running gallery");
            return;
        }
        if n.is_multiple_of(2) {
            ui.set_mode_index(mode as i32);
            ui.set_seed_index(seed as i32);
            ui.invoke_palette_requested(mode as i32, seed as i32);
            ui.set_page(page as i32);
            ui.window().request_redraw();
        } else {
            let path = out.join(format!(
                "native-{}-{}-{}.png",
                SEEDS[seed], MODES[mode], PAGES[page]
            ));
            if let Err(error) = snapshot(&frame, &path) {
                reported.set(Some(error.to_string()));
                slint::quit_event_loop().expect("running gallery");
                return;
            }
        }
        step.set(n + 1);
    });
    slint::run_event_loop()?;
    failure.take().map_or(Ok(()), |err| Err(err.into()))
}
