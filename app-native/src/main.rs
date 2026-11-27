#![forbid(unsafe_code)]
mod events;
mod input_debug;
mod navigation;
mod transport;
mod window;
mod pages {
    include!(concat!(env!("OUT_DIR"), "/pages.rs"));
}

use pp_app::{App, BuildInfo, Failure, desktop::StartupCommand};
use pp_ui::{MainWindow, Shell};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{env, future::Future, path::PathBuf, pin::Pin, time::Duration};
use tokio::{runtime::Handle, sync::mpsc};

const ID: &str = "io.github.trevororbitsling.PatinaPlayer";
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
    if let Some(dir) = env::var_os("PATINA_CONFIG_DIR").map(PathBuf::from) {
        return Ok((dir.clone(), dir.join("cache")));
    }
    let xdg = |var, fallback: &str| {
        env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(fallback)))
            .map(|dir| dir.join(ID))
            .ok_or_else(|| Failure::new("profile", "No profile directory available."))
    };
    Ok((
        xdg("XDG_CONFIG_HOME", ".config")?,
        xdg("XDG_CACHE_HOME", ".cache")?,
    ))
}

async fn bootstrap(view: View) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let runtime = Handle::current();
    let opened = tokio::task::spawn_blocking(move || -> Result<_, Failure> {
        let startup = StartupCommand::from_args(env::args().skip(1));
        if startup.forward() {
            return Ok(None);
        }
        let build = BuildInfo {
            components: &[("slint", Some("1.17.1"))],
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
        if let Err(error) = ui.show() {
            eprintln!("Window: {error}");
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
    use slint::winit_030::winit::platform::wayland::WindowAttributesExtWayland;
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .with_winit_window_attributes_hook(|a| a.with_name(ID, "Patina Player"))
        .select()?;
    let ui = MainWindow::new()?;
    if env::var_os("PATINA_FRAME_PROBE").is_some() {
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
        let result = bootstrap(view).await;
        if result.is_err() {
            let _ = slint::quit_event_loop();
        }
        result
    });
    slint::run_event_loop_until_quit()?;
    rt.block_on(task)??;
    rt.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}
