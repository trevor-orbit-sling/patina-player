use crate::Context;
use pp_app::Event;
use pp_ui::{Developer, MainWindow};
use slint::ComponentHandle;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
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
    calls: Vec<u128>,
    since: Option<Instant>,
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
    let weak = ui.as_weak();
    let instrumented = ui
        .window()
        .set_rendering_notifier(move |state, _| {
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
    g.on_reset(move || {
        *f.borrow_mut() = Frames::default();
        t.set(Instant::now());
        let c = c.clone();
        r.submit(move |app, _| async move {
            *c.lock().unwrap() = Counters {
                events: Some(app.subscribe()),
                since: Some(Instant::now()),
                calls: vec![],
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
            let mut counts = counts.lock().unwrap();
            counts.calls.push(start.elapsed().as_micros());
            if counts.calls.len() > 120 {
                counts.calls.remove(0);
            }
            let mut times = counts.calls.clone();
            times.sort_unstable();
            let call = format!(
                "{} · p50 {:.1} · p95 {:.1} ms",
                times.len(),
                times[(times.len() - 1) / 2] as f64 / 1000.,
                times[(times.len() - 1) * 95 / 100] as f64 / 1000.
            );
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
                    g.set_calls(call.into());
                    g.set_events(format!("{:.0} /s", f64::from(events) / dt).into());
                }
            });
            Ok(())
        });
    });
}
