use crate::Context;
use pp_app::Event;
use pp_ui::{Developer, MainWindow};
use slint::ComponentHandle;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Frames {
    last: Option<Instant>,
    count: u32,
    longest: Duration,
}
#[derive(Default)]
struct Counters {
    events: Option<tokio::sync::broadcast::Receiver<Event>>,
    last_memory: Option<(Instant, String)>,
    since: Option<Instant>,
}
#[derive(Default)]
struct Timing {
    count: u64,
    errors: u64,
    recent: std::collections::VecDeque<u128>,
}
type CallSite = &'static std::panic::Location<'static>;
static TIMINGS: LazyLock<Mutex<std::collections::HashMap<CallSite, Timing>>> =
    LazyLock::new(Default::default);

pub(crate) fn record(site: CallSite, elapsed: Duration, failed: bool) {
    let mut all = TIMINGS.lock().unwrap();
    let entry = all.entry(site).or_default();
    entry.count += 1;
    entry.errors += u64::from(failed);
    if entry.recent.len() == 120 {
        entry.recent.pop_front();
    }
    entry.recent.push_back(elapsed.as_micros());
}

fn timings() -> Vec<(String, String, String, String)> {
    let all = TIMINGS.lock().unwrap();
    let mut rows = all
        .iter()
        .map(|(site, t)| {
            let mut times = t.recent.iter().copied().collect::<Vec<_>>();
            times.sort_unstable();
            let percentile = |p: usize| times[(p * times.len()).div_ceil(100) - 1];
            let file = std::path::Path::new(site.file())
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let label = format!("{file}:{}", site.line());
            let count = if t.errors > 0 {
                format!("{} ({} failed)", t.count, t.errors)
            } else {
                t.count.to_string()
            };
            (percentile(95), label, count, percentile(50))
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| std::cmp::Reverse(row.0));
    rows.into_iter()
        .take(8)
        .map(|(p95, label, count, p50)| {
            (
                label,
                count,
                format!("{:.1}", p50 as f64 / 1000.),
                format!("{:.1}", p95 as f64 / 1000.),
            )
        })
        .collect()
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let g = ui.global::<Developer>();
    g.set_development(cfg!(debug_assertions));
    ctx.submit(|app, view| async move {
        let enabled = app
            .settings()
            .get("debug".into())
            .is_some_and(|v| v["overlay"] == true);
        view.update(move |ui| ui.global::<Developer>().set_enabled(enabled));
        Ok(())
    });
    let c = ctx.clone();
    g.on_enable(move |on| {
        c.submit(move |app, view| async move {
            app.settings()
                .set("debug".into(), serde_json::json!({"overlay":on}))
                .await?;
            view.update(move |ui| {
                let g = ui.global::<Developer>();
                g.set_enabled(on);
                if !on && !g.get_development() {
                    g.set_open(false);
                }
            });
            Ok(())
        })
    });
    let frames = Rc::new(RefCell::new(Frames::default()));
    let f = frames.clone();
    let frame_trace = std::env::var_os("PATINA_FRAME_TRACE").is_some();
    let mut trace_last = None;
    let weak = ui.as_weak();
    let instrumented = ui
        .window()
        .set_rendering_notifier(move |state, _| {
            if matches!(state, slint::RenderingState::AfterRendering) && frame_trace {
                let now = Instant::now();
                if let Some(last) = trace_last.replace(now) {
                    eprintln!("PATINA_FRAME_US {}", now.duration_since(last).as_micros());
                }
            }
            if matches!(state, slint::RenderingState::AfterRendering)
                && weak
                    .upgrade()
                    .is_some_and(|ui| ui.global::<Developer>().get_open())
            {
                let mut f = f.borrow_mut();
                let now = Instant::now();
                if let Some(previous) = f.last.replace(now) {
                    f.longest = f.longest.max(now - previous);
                }
                f.count += 1;
            }
        })
        .is_ok();
    let counts = Arc::new(Mutex::new(Counters::default()));
    let last = Rc::new(Cell::new(Instant::now()));
    let (c, r, f, t) = (counts.clone(), ctx.clone(), frames.clone(), last.clone());
    g.on_reset(|| TIMINGS.lock().unwrap().clear());
    g.on_monitor(move |open| {
        *f.borrow_mut() = Frames::default();
        t.set(Instant::now());
        let c = c.clone();
        r.submit(move |app, _| async move {
            *c.lock().unwrap() = Counters {
                events: open.then(|| app.subscribe()),
                since: Some(Instant::now()),
                last_memory: None,
            };
            Ok(())
        });
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_sample(move || {
        let now = Instant::now();
        let elapsed = (now - last.replace(now)).as_secs_f64().max(0.001);
        let frame = frames.take();
        if let Some(ui) = weak.upgrade() {
            ui.global::<Developer>().set_frames(if instrumented {
                format!(
                    "{:.0} fps · longest {} ms",
                    f64::from(frame.count) / elapsed,
                    frame.longest.as_millis()
                )
                .into()
            } else {
                "Unavailable".into()
            });
        }
        let counts = counts.clone();
        c.submit(move |app, view| async move {
            let start = Instant::now();
            let cached = counts
                .lock()
                .unwrap()
                .last_memory
                .clone()
                .filter(|(at, _)| at.elapsed() < Duration::from_secs(5));
            let memory = if let Some((_, s)) = cached {
                s
            } else {
                let snapshot = app.diagnostics().snapshot().await;
                let memory = snapshot
                    .ok()
                    .and_then(|s| {
                        s["memory"]
                            .as_array()
                            .map(|m| m.iter().filter_map(|p| p["pssBytes"].as_u64()).sum())
                    })
                    .map(super::general::size)
                    .unwrap_or_else(|| "Not reported".into());
                counts.lock().unwrap().last_memory = Some((start, memory.clone()));
                memory
            };
            let calls = timings();
            let mut counts = counts.lock().unwrap();
            let mut events = 0;
            if let Some(rx) = &mut counts.events {
                loop {
                    match rx.try_recv() {
                        Ok(
                            Event::PlayerState(_)
                            | Event::PlayerPosition(_)
                            | Event::PlayerQueue(_),
                        ) => events += 1,
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            }
            let dt = counts
                .since
                .replace(start)
                .map(|t| (start - t).as_secs_f64())
                .unwrap_or(1.)
                .max(0.001);
            view.update(move |ui| {
                let g = ui.global::<Developer>();
                if g.get_open() {
                    g.set_memory(memory.into());
                    g.set_calls(crate::model(
                        calls
                            .into_iter()
                            .map(|(name, n, p50, p95)| pp_ui::CallTiming {
                                name: name.into(),
                                n: n.into(),
                                p50: p50.into(),
                                p95: p95.into(),
                            })
                            .collect(),
                    ));
                    g.set_events(format!("{:.0} /s", f64::from(events) / dt).into());
                }
            });
            Ok(())
        });
    });
}
