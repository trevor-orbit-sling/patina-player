//! Chooses the renderer, and recovers when OpenGL cannot draw the window.
//!
//! Some Windows systems have no usable OpenGL: old or missing graphics drivers, virtual
//! machines, and some remote desktops. Slint only finds out while it opens the window, and by
//! then it cannot change renderer or start a second event loop. Some drivers even take the
//! process down. So until OpenGL has drawn a frame on this computer, a first process that opens
//! nothing itself runs Patina in a second one, and runs it again with Slint's software renderer
//! if OpenGL fails. A note in the cache directory records the result, so later starts need only
//! one process.
//!
//! Other systems always use OpenGL and never write the note.
use pp_ui::MainWindow;
use slint::{ComponentHandle, Timer, TimerMode, winit_030::WinitWindowAccessor};
use std::{
    cell::Cell,
    env, fs,
    io::{self, Read},
    path::PathBuf,
    process::{Child, Command, Stdio, exit},
    rc::Rc,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const FALLBACK: bool = cfg!(any(windows, feature = "software-renderer"));
/// `opengl` or `software` overrides the choice.
const CHOICE: &str = "PATINA_RENDERER";
/// Tells a second process what the end of its input means. The first holds the other end.
const PARENT: &str = "PATINA_RENDERER_PARENT";
/// The first process is going away. Wait for that before opening the profile.
const REPLACE: &str = "replace";
/// The first process is supervising. Close when it goes.
const FOLLOW: &str = "follow";
/// Exit status that tells the supervisor to use software.
const NO_OPENGL: i32 = 75;

/// OpenGL has drawn a window here.
const WORKS: &str = "works";
/// OpenGL reported a failure. Trying again costs a second, so do it daily in case it was fixed.
const FAILED: &str = "failed";
/// Patina never reported back. Trying again may crash again, so wait longer.
const OPENING: &str = "opening";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

static CHOSEN: OnceLock<Renderer> = OnceLock::new();
/// The note before this start, while a failure to open the window can still be OpenGL's fault.
static BEFORE: Mutex<Option<Option<String>>> = Mutex::new(None);
static DRAWN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    OpenGl,
    Software,
}

impl Renderer {
    pub fn slint_name(self) -> &'static str {
        match self {
            Self::OpenGl => "femtovg",
            Self::Software => "software",
        }
    }
    /// Version details for the log and the diagnostic report.
    pub fn components(self) -> &'static [(&'static str, Option<&'static str>)] {
        const SLINT: (&str, Option<&str>) = ("slint", Some("1.17.1"));
        match self {
            _ if !FALLBACK => &[SLINT],
            Self::OpenGl => &[SLINT, ("renderer", Some("OpenGL"))],
            Self::Software => &[SLINT, ("renderer", Some("Software"))],
        }
    }
}

fn note() -> Option<PathBuf> {
    pp_app::desktop::cache_dir().map(|dir| dir.join("renderer"))
}

fn write_note(state: &str) {
    if let Some(path) = note() {
        let _ = path.parent().map(fs::create_dir_all);
        let _ = fs::write(path, format!("{state} {}", env!("CARGO_PKG_VERSION")));
    }
}

fn read_note() -> Option<(String, Duration)> {
    let path = note()?;
    let age = fs::metadata(&path).ok()?.modified().ok()?.elapsed();
    Some((fs::read_to_string(path).ok()?, age.unwrap_or_default()))
}

/// The state in a note, unless another version wrote it: a new version may behave differently.
fn state(note: &str) -> Option<&str> {
    match note.split_once(' ') {
        Some((state, env!("CARGO_PKG_VERSION"))) => Some(state),
        _ => None,
    }
}

/// None when OpenGL has to be tried under supervision.
fn decide(choice: Option<&str>, note: Option<(&str, Duration)>) -> Option<Renderer> {
    match choice {
        Some("software") => return Some(Renderer::Software),
        Some("opengl") => return Some(Renderer::OpenGl),
        _ => {}
    }
    let (note, age) = note?;
    match state(note)? {
        WORKS => Some(Renderer::OpenGl),
        FAILED if age < DAY => Some(Renderer::Software),
        OPENING if age < 7 * DAY => Some(Renderer::Software),
        _ => None,
    }
}

/// Start Patina again. The child keeps the write end of its input open until it is dropped.
fn second(renderer: &str, parent: &str) -> io::Result<Child> {
    Command::new(env::current_exe()?)
        .args(env::args_os().skip(1))
        .env(CHOICE, renderer)
        .env(PARENT, parent)
        .stdin(Stdio::piped())
        .spawn()
}

/// Run Patina to its end and return its exit status. None when it could not start.
fn supervise(renderer: &str) -> Option<i32> {
    let mut child = second(renderer, FOLLOW).ok()?;
    // `wait` would close the input first, which means that this process has gone.
    let input = child.stdin.take();
    let status = child.wait().ok()?;
    drop(input);
    Some(status.code().unwrap_or(1))
}

/// Call first in `main`. Does not return in a process that only supervises.
pub fn choose() -> Renderer {
    if !FALLBACK {
        return Renderer::OpenGl;
    }
    let until_parent_goes = || {
        let _ = io::stdin().read_to_end(&mut Vec::new());
    };
    match env::var(PARENT).as_deref() {
        Ok(REPLACE) => until_parent_goes(),
        Ok(FOLLOW) => {
            std::thread::spawn(move || {
                until_parent_goes();
                if slint::quit_event_loop().is_err() {
                    exit(1);
                }
            });
        }
        _ => {}
    }
    let choice = env::var(CHOICE).ok();
    let note = read_note();
    let note = note.as_ref().map(|(text, age)| (text.as_str(), *age));
    let renderer = decide(choice.as_deref(), note).unwrap_or_else(|| {
        let status = match supervise("opengl") {
            Some(0) => 0,
            Some(status) => {
                let crashed = read_note().is_some_and(|(note, _)| state(&note) == Some(OPENING));
                if status == NO_OPENGL || crashed {
                    supervise("software").unwrap_or(1)
                } else {
                    status
                }
            }
            // A second process is not possible, so take the chance in this one.
            None => return Renderer::OpenGl,
        };
        exit(status)
    });
    *CHOSEN.get_or_init(|| renderer)
}

/// Slint notes a window that could not be created, but keeps running without one until its event
/// loop ends. End it, so that the reason reaches `main`.
fn end_without_window(ui: &MainWindow) {
    let ui = ui.as_weak();
    let checks = Cell::new(0);
    let timer = Rc::new(Timer::default());
    let running = timer.clone();
    timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
        checks.set(checks.get() + 1);
        let created = ui.upgrade().is_none_or(|ui| ui.window().has_winit_window());
        // The window is made in the first turn of the loop after it is shown.
        if created || checks.get() == 10 {
            running.stop();
        }
        if !created && checks.get() == 10 {
            crate::window_failed("The system did not create a window.");
        }
    });
}

/// Call on the main thread before the window is first shown.
pub fn opening(ui: &MainWindow) {
    if cfg!(any(not(target_os = "linux"), feature = "software-renderer")) {
        end_without_window(ui);
    }
}

/// Call on the main thread just before the event loop. Slint makes the window, still hidden, as
/// soon as the loop starts. That can be long before the profile is open and `opening` is called.
pub fn starting() {
    if !FALLBACK {
        return;
    }
    let before = note().and_then(|path| fs::read_to_string(path).ok());
    *BEFORE.lock().unwrap() = Some(before);
    if CHOSEN.get() == Some(&Renderer::OpenGl) {
        write_note(OPENING);
    }
    // Slint panics on some of these failures. Unwinding through a half-made window can abort,
    // so replace this process from the hook.
    let main = std::thread::current().id();
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        if std::thread::current().id() == main {
            recover(&info.to_string());
        }
    }));
}

/// Call when the event loop ended without a window failure. A start that never drew, because it
/// handed its command to a running Patina or could not open the profile, says nothing about OpenGL.
pub fn ended() {
    let before = BEFORE.lock().unwrap().take();
    if DRAWN.load(Ordering::Relaxed) || CHOSEN.get() != Some(&Renderer::OpenGl) {
        return;
    }
    if let (Some(before), Some(path)) = (before, note()) {
        let _ = match before {
            Some(text) => fs::write(path, text),
            None => fs::remove_file(path),
        };
    }
}

/// Call for each redraw request. The first one that completes proves the renderer works.
pub fn redraw() {
    if DRAWN.load(Ordering::Relaxed) {
        return;
    }
    // The timer runs after Slint has drawn.
    Timer::single_shot(Duration::ZERO, || {
        if DRAWN.swap(true, Ordering::Relaxed) {
            return;
        }
        if FALLBACK && CHOSEN.get() == Some(&Renderer::OpenGl) {
            write_note(WORKS);
        }
        // Every renderer can answer this, and the developer overlay owns the rendering notifier.
        if env::var_os("PATINA_FRAME_PROBE").is_some() {
            eprintln!("PATINA_FIRST_FRAME");
        }
    });
}

/// Handle a failure that stopped the window from opening. Does not return if another process
/// takes over. Later failures, and failures before the window, are left to the caller.
pub fn recover(error: &str) {
    let armed = BEFORE.try_lock().is_ok_and(|before| before.is_some());
    if !FALLBACK || !armed || DRAWN.load(Ordering::Relaxed) {
        return;
    }
    if CHOSEN.get() == Some(&Renderer::OpenGl) {
        tracing::warn!(error, "OpenGL is unavailable; starting again without it");
        write_note(FAILED);
        if env::var(PARENT).as_deref() == Ok(FOLLOW) {
            exit(NO_OPENGL);
        }
        match second("software", REPLACE) {
            // Exiting without dropping the child keeps its input open until we are gone.
            Ok(_child) => exit(0),
            Err(error) => tracing::error!(%error, "could not start again"),
        }
    }
    pp_app::desktop::show_error(
        "Patina Player could not open its window",
        &format!("Updating the graphics driver may help.\n\n{error}"),
    );
    exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn noted(state: &str, age: Duration) -> Option<Renderer> {
        let note = format!("{state} {}", env!("CARGO_PKG_VERSION"));
        decide(None, Some((&note, age)))
    }

    #[test]
    fn the_note_decides_until_it_is_too_old() {
        assert_eq!(noted(WORKS, 365 * DAY), Some(Renderer::OpenGl));
        assert_eq!(noted(FAILED, HOUR), Some(Renderer::Software));
        assert_eq!(noted(FAILED, DAY), None);
        assert_eq!(noted(OPENING, 6 * DAY), Some(Renderer::Software));
        assert_eq!(noted(OPENING, 7 * DAY), None);
    }

    #[test]
    fn opengl_is_tried_again_without_a_note_from_this_version() {
        for note in ["", "works", "works 0.0.0", "failed 0.0.0"] {
            assert_eq!(decide(None, Some((note, HOUR))), None);
        }
        assert_eq!(decide(None, None), None);
    }

    #[test]
    fn the_environment_overrides_the_note() {
        let failed = format!("{FAILED} {}", env!("CARGO_PKG_VERSION"));
        let recent = Some((failed.as_str(), HOUR));
        assert_eq!(decide(Some("opengl"), recent), Some(Renderer::OpenGl));
        assert_eq!(decide(Some("software"), None), Some(Renderer::Software));
        assert_eq!(decide(Some("other"), None), None);
    }
}
