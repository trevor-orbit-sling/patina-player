#![forbid(unsafe_code)]
// Release builds on Windows are not console programs. Debug builds keep their console for logs.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod events;
mod input_debug;
mod navigation;
mod renderer;
mod transport;
mod window;
mod pages {
    include!(concat!(env!("OUT_DIR"), "/pages.rs"));
}

use pp_app::{App, BuildInfo, Failure, desktop::StartupCommand};
use pp_ui::{MainWindow, Shell};
use renderer::Renderer;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{env, future::Future, path::PathBuf, pin::Pin, sync::Mutex, time::Duration};
use tokio::{runtime::Handle, sync::mpsc};

/// Why the window could not be shown, for systems where nobody sees standard error.
static WINDOW_ERROR: Mutex<Option<String>> = Mutex::new(None);
type Job =
    Box<dyn FnOnce(App, View) -> Pin<Box<dyn Future<Output = Result<(), Failure>> + Send>> + Send>;
#[derive(Clone)]
struct Context(mpsc::UnboundedSender<(&'static std::panic::Location<'static>, Job)>);

/// Intent order matters for quick consecutive edits to the same preference.
impl Context {
    #[track_caller]
    fn submit<F, Fut>(&self, action: F)
    where
        F: FnOnce(App, View) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), Failure>> + Send + 'static,
    {
        let _ = self.0.send((
            std::panic::Location::caller(),
            Box::new(move |app, view| Box::pin(action(app, view))),
        ));
    }
}

#[derive(Clone)]
struct View(slint::Weak<MainWindow>);
impl View {
    fn update(&self, apply: impl FnOnce(MainWindow) + Send + 'static) {
        let _ = self.0.upgrade_in_event_loop(apply);
    }
    fn error(&self, error: impl ToString) {
        let message = error.to_string();
        self.update(move |ui| ui.global::<Shell>().set_notice(message.into()));
    }
}
fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}
fn raster(pixels: pp_app::covers::RgbaImage) -> slint::Image {
    slint::Image::from_rgba8(
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &pixels.pixels,
            pixels.width,
            pixels.height,
        ),
    )
}

fn directories() -> Result<(PathBuf, PathBuf), Failure> {
    use pp_app::desktop::{cache_dir, config_dir};
    config_dir()
        .zip(cache_dir())
        .ok_or_else(|| Failure::new("profile", "No profile directory available."))
}

async fn bootstrap(
    view: View,
    renderer: Renderer,
    #[cfg(not(target_os = "linux"))] opened_app: std::sync::Arc<std::sync::OnceLock<App>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let runtime = Handle::current();
    let opened = tokio::task::spawn_blocking(move || -> Result<_, Failure> {
        let startup = StartupCommand::from_args(env::args().skip(1));
        if startup.forward() {
            return Ok(None);
        }
        let build = BuildInfo {
            components: renderer.components(),
            ..Default::default()
        };
        pp_app::diagnostics::init_logging(build);
        let (config, cache) = directories()?;
        let app = App::open(&config, &cache, runtime, build)?;
        let events = app.subscribe();
        Ok(app.desktop().start(startup).then_some((app, events)))
    })
    .await??;
    let Some((app, receiver)) = opened else {
        let _ = slint::quit_event_loop();
        return Ok(());
    };
    #[cfg(not(target_os = "linux"))]
    let _ = opened_app.set(app.clone());
    let theme = app.theme().get(None).await?;
    let geometry = app.desktop().window_state();
    let layout = app.desktop().button_layout();
    let first = app.library().source_id().is_none();
    let syncing = !app.local().is_active()
        && app.settings().get("native.onboarding".into()) == Some(true.into());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let ctx = Context(tx);
    let worker = app.clone();
    let destination = view.clone();
    tokio::spawn(async move {
        while let Some((site, job)) = rx.recv().await {
            let started = std::time::Instant::now();
            let result = job(worker.clone(), destination.clone()).await;
            pages::developer::record(site, started.elapsed(), result.is_err());
            if let Err(error) = result {
                destination.error(error);
            }
        }
    });
    let prefs = app.prefs().get();
    let rev = theme.rev;
    let top_bar = pages::top_bar::Layout::saved(&app);
    view.update(move |ui| {
        pp_ui::install_menu_navigation(&ui.global::<pp_ui::MenuNavigation>());
        let input_debug = input_debug::install(&ui, &ctx);
        top_bar.display(&ui);
        pages::install(&ui, &ctx);
        navigation::install(&ui);
        transport::install(&ui, &ctx);
        window::install(&ui, &ctx, geometry, &layout, input_debug);
        pages::appearance::paint(&ui, &theme, &prefs);
        ui.global::<Shell>().set_step(if first {
            0
        } else if syncing {
            2
        } else {
            -1
        });
        ui.global::<Shell>().set_ready(true);
        renderer::opening();
        if let Err(error) = ui.show() {
            eprintln!("Window: {error}");
            *WINDOW_ERROR.lock().unwrap() = Some(error.to_string());
            let _ = slint::quit_event_loop();
        }
    });
    pages::onboarding::accounts(&app, &view).await;
    let events_app = app.clone();
    let events_view = view.clone();
    tokio::spawn(async move {
        events::listen(events_app, events_view, receiver, rev).await;
    });
    if !first && let Err(error) = transport::restore(&app).await {
        view.error(error);
    }
    if let Err(error) = app.activate().await {
        view.error(error);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let renderer = renderer::choose();
    let result = run(renderer);
    if let Err(error) = &result {
        renderer::recover(&error.to_string());
        #[cfg(not(target_os = "linux"))]
        pp_app::desktop::show_error("Patina Player has to close", &error.to_string());
    }
    result
}

fn backend(renderer: Renderer) -> slint::BackendSelector {
    let selector = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(renderer.slint_name().into());
    #[cfg(target_os = "linux")]
    let selector = selector.with_winit_window_attributes_hook(|attributes| {
        use slint::winit_030::winit::platform::wayland::WindowAttributesExtWayland;
        attributes.with_name("io.github.trevororbitsling.PatinaPlayer", "Patina Player")
    });
    // Slint takes the system title bar away after making the window, and then macOS will not
    // minimise it. Never having one keeps that working.
    #[cfg(target_os = "macos")]
    let selector =
        selector.with_winit_window_attributes_hook(|attributes| attributes.with_decorations(false));
    selector
}

fn run(renderer: Renderer) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let selector = backend(renderer);
    #[cfg(not(target_os = "linux"))]
    let quit_app = std::sync::Arc::new(std::sync::OnceLock::new());
    #[cfg(not(target_os = "linux"))]
    let selector =
        selector.with_winit_custom_application_handler(window::Watcher::new(quit_app.clone()));
    selector.select()?;
    let ui = MainWindow::new()?;
    // The software renderer has no rendering notifier; `renderer::redraw` answers the probe.
    if renderer == Renderer::OpenGl && env::var_os("PATINA_FRAME_PROBE").is_some() {
        let mut first = true;
        ui.window().set_rendering_notifier(move |state, _| {
            if first && matches!(state, slint::RenderingState::AfterRendering) {
                first = false;
                eprintln!("PATINA_FIRST_FRAME");
            }
        })?;
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let view = View(ui.as_weak());
    let task = rt.spawn(async move {
        let result = bootstrap(
            view,
            renderer,
            #[cfg(not(target_os = "linux"))]
            quit_app,
        )
        .await;
        if result.is_err() {
            let _ = slint::quit_event_loop();
        }
        result
    });
    slint::run_event_loop_until_quit()?;
    if cfg!(any(not(target_os = "linux"), feature = "software-renderer"))
        && let Some(error) = WINDOW_ERROR.lock().unwrap().take()
    {
        return Err(error.into());
    }
    rt.block_on(task)??;
    rt.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}
