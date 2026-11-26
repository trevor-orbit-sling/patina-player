use crate::{Context, model};
use pp_ui::{MainWindow, SpectrumModel};
use slint::{ComponentHandle, Model};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

fn use_30_hz(override_hz: Option<&str>) -> bool {
    override_hz != Some("60")
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    // Keep the model identity stable so changing a band only invalidates its row.
    ui.global::<SpectrumModel>().set_bands(model(vec![0.; 64]));
    let generation = Arc::new(AtomicU64::new(0));
    let subscription = Arc::new(Mutex::new(None));
    let worker = ctx.clone();
    let generation_for_active = generation.clone();
    ui.global::<SpectrumModel>().on_active(move |active| {
        let version = generation_for_active.fetch_add(1, Ordering::SeqCst) + 1;
        let generation = generation_for_active.clone();
        let subscription = subscription.clone();
        worker.submit(move |app, view| async move {
            if let Some(id) = subscription.lock().unwrap().take() {
                app.spectrum().unsubscribe(id);
            }
            if !active {
                view.update(|ui| {
                    let bands = ui.global::<SpectrumModel>().get_bands();
                    for i in 0..bands.row_count() {
                        if bands.row_data(i) != Some(0.) {
                            bands.set_row_data(i, 0.);
                        }
                    }
                });
                return Ok(());
            }
            let pending = Arc::new(AtomicBool::new(false));
            // Default to 30 Hz; the override supports a controlled 60 Hz proof.
            let limit_30 = use_30_hz(std::env::var("PATINA_NATIVE_SPECTRUM_HZ").ok().as_deref());
            let trace = std::env::var_os("PATINA_NATIVE_SPECTRUM_TRACE").is_some();
            let mut previous = Vec::new();
            let mut changed = 0u32;
            let id = app.spectrum().subscribe(64, move |frame| {
                if generation.load(Ordering::SeqCst) != version {
                    return false;
                }
                if trace {
                    if previous != frame.bands {
                        changed += 1;
                        previous.clone_from(&frame.bands);
                    }
                    if frame.sequence % 60 == 59 {
                        tracing::info!(frames = 60, changing = changed, "Spectrum input sample");
                        changed = 0;
                    }
                }
                if limit_30 && frame.sequence % 2 != 0 {
                    return true;
                }
                if pending.swap(true, Ordering::AcqRel) {
                    return true;
                }
                let pending = pending.clone();
                let generation = generation.clone();
                view.update(move |ui| {
                    if generation.load(Ordering::SeqCst) == version {
                        let bands = ui.global::<SpectrumModel>().get_bands();
                        for (i, value) in
                            frame.bands.into_iter().enumerate().take(bands.row_count())
                        {
                            let value = f32::from(value) / 255.;
                            if bands.row_data(i) != Some(value) {
                                bands.set_row_data(i, value);
                            }
                        }
                    }
                    pending.store(false, Ordering::Release);
                });
                true
            })?;
            *subscription.lock().unwrap() = Some(id);
            Ok(())
        });
    });
    let worker = ctx.clone();
    ui.global::<SpectrumModel>().on_choose(move |on| {
        worker.submit(move |app, _| async move {
            let preferences = super::now_playing::patch_ui(
                app.settings().get("ui".into()),
                "spectrum",
                "on",
                serde_json::json!(on),
            );
            app.settings().set("ui".into(), preferences).await
        });
    });
    let worker = ctx.clone();
    worker.submit(|app, view| async move {
        let saved = app
            .settings()
            .get("ui".into())
            .and_then(|v| v.get("spectrum")?.get("on")?.as_bool());
        view.update(move |ui| {
            let reduced = ui.global::<pp_ui::Theme>().get_reduced_motion();
            let spectrum = ui.global::<SpectrumModel>();
            spectrum.set_explicit_choice(saved.is_some());
            spectrum.set_on(saved.unwrap_or(!reduced));
        });
        Ok(())
    });
    // GNOME exposes this preference through GSettings. Poll off the UI thread so
    // a desktop preference change also stops the visualizer in an open window.
    let weak = ui.as_weak();
    let _ = std::thread::Builder::new()
        .name("patina-motion-preference".into())
        .spawn(move || {
            let mut previous = None;
            loop {
                let reduced = std::process::Command::new("gsettings")
                    .args(["get", "org.gnome.desktop.interface", "enable-animations"])
                    .output()
                    .ok()
                    .filter(|out| out.status.success())
                    .and_then(|out| match out.stdout.trim_ascii() {
                        b"true" => Some(false),
                        b"false" => Some(true),
                        _ => None,
                    });
                if let Some(reduced) = reduced
                    && previous != Some(reduced)
                {
                    previous = Some(reduced);
                    if weak
                        .upgrade_in_event_loop(move |ui| {
                            ui.global::<pp_ui::Theme>().set_reduced_motion(reduced);
                            let spectrum = ui.global::<SpectrumModel>();
                            if !spectrum.get_explicit_choice() {
                                spectrum.set_on(!reduced);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                } else if weak.upgrade_in_event_loop(|_| {}).is_err() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::use_30_hz;

    #[test]
    fn spectrum_defaults_to_30_hz_with_a_60_hz_proof_override() {
        assert!(use_30_hz(None));
        assert!(use_30_hz(Some("30")));
        assert!(use_30_hz(Some("invalid")));
        assert!(!use_30_hz(Some("60")));
    }
}
