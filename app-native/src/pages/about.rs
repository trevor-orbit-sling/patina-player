use super::general::size;
use crate::{Context, model};
use pp_app::{Failure, server::SyncStatus};
use pp_ui::{About, DiagnosticRow, MainWindow, Shell};
use serde_json::Value;
use slint::ComponentHandle;
use std::path::{Path, PathBuf};

pub(super) fn fail(error: impl ToString) -> Failure {
    Failure::new("diagnostics", error.to_string())
}
fn word(v: &Value) -> String {
    v.as_str().unwrap_or("Not reported").to_owned()
}
fn rows(data: Vec<(&str, String)>) -> slint::ModelRc<DiagnosticRow> {
    model(
        data.into_iter()
            .map(|(name, value)| DiagnosticRow {
                name: name.into(),
                value: value.into(),
            })
            .collect(),
    )
}

pub(super) fn destination(path: &str) -> Result<PathBuf, Failure> {
    let path = path.trim();
    if let Some(rest) = path.strip_prefix("~/") {
        return pp_app::desktop::home_dir()
            .map(|home| home.join(rest))
            .ok_or_else(|| fail("No home directory available."));
    }
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(fail("Enter an absolute path or a path beginning with ~/."));
    }
    Ok(p.to_path_buf())
}
pub fn install(ui: &MainWindow, ctx: &Context) {
    let c = ctx.clone();
    let weak = ui.as_weak();
    let g = ui.global::<About>();
    g.set_export_path("~/Downloads/patina-debug.zip".into());
    g.on_load(move || {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.global::<About>().set_busy(true);
        c.submit(|app, view| async move {
            let diagnostics = app.diagnostics();
            let (result, log) = tokio::join!(diagnostics.snapshot(), diagnostics.log_tail(200));
            let mut errors = Vec::new();
            let snap = result.unwrap_or_else(|e| {
                errors.push(e);
                Value::Null
            });
            let accounts = app.server().list();
            let redact = |s: &str| {
                let mut s = pp_subsonic::redact_text(s);
                for account in &accounts {
                    s = s.replace(&account.url, "[server address]");
                }
                s
            };
            let logs = log
                .unwrap_or_else(|e| {
                    errors.push(e);
                    vec![]
                })
                .iter()
                .map(|s| redact(s))
                .collect::<Vec<_>>()
                .join("\n");
            let active = accounts.iter().find(|s| s.active);
            let server = active
                .map(|s| {
                    format!(
                        "{} {}",
                        s.probe.server_type.as_deref().unwrap_or("Subsonic"),
                        s.probe.server_version.as_deref().unwrap_or("")
                    )
                })
                .unwrap_or_else(|| "No server connected".into());
            let last = &snap["lastSync"];
            let sync = match app.library().sync_status() {
                SyncStatus::Error { error } => format!("Stopped · {}", redact(&error.message)),
                SyncStatus::Running { progress } => {
                    format!("Syncing · {} albums", progress.albums_seen)
                }
                _ if last["ok"] == false => format!("Stopped · {}", word(&last["error"])),
                _ if last["ok"] == true => format!(
                    "Finished · {} albums and {} tracks fetched",
                    last["albums"], last["tracks"]
                ),
                _ => "Not synced yet".into(),
            };
            let timestamp = last["at"]
                .as_i64()
                .and_then(|t| time::OffsetDateTime::from_unix_timestamp(t).ok())
                .and_then(|t| {
                    t.format(&time::format_description::well_known::Rfc3339)
                        .ok()
                })
                .or_else(|| active.and_then(|s| s.last_synced_at.clone()));
            let sync = match timestamp {
                Some(stamp) => format!("{sync} · {stamp}"),
                None => sync,
            };
            let st = &snap["audio"]["streamFormat"];
            let stream = if st.is_null() {
                "Nothing is playing".into()
            } else {
                [
                    st["codec"].as_str().map(str::to_uppercase),
                    st["sampleRate"]
                        .as_u64()
                        .map(|n| format!("{} kHz", n as f64 / 1000.)),
                    st["channels"].as_u64().map(|n| format!("{n} channels")),
                    st["bitDepth"].as_u64().map(|n| format!("{n} bit")),
                    st["bitrateKbps"].as_u64().map(|n| format!("{n} kbps")),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
            };
            let mut facts = vec![
                (
                    "Patina Player",
                    match snap["gitCommit"].as_str() {
                        Some(commit) => format!("{} · {commit}", word(&snap["appVersion"])),
                        None => word(&snap["appVersion"]),
                    },
                ),
                ("Slint", word(&snap["slint"])),
                ("Server", server),
            ];
            if let Some(renderer) = snap["renderer"].as_str() {
                facts.insert(2, ("Graphics", renderer.to_owned()));
            }
            if let Some(s) = active {
                facts.push((
                    "Subsonic API",
                    format!(
                        "{}{}",
                        s.probe.api_version,
                        if s.probe.open_subsonic {
                            " · OpenSubsonic"
                        } else {
                            ""
                        }
                    ),
                ));
                let ext = s
                    .probe
                    .extensions
                    .iter()
                    .map(|e| e.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                facts.push((
                    "Extensions",
                    if ext.is_empty() {
                        "None reported".into()
                    } else {
                        ext
                    },
                ));
            }
            facts.extend([
                ("Last sync", sync),
                (
                    "Cache",
                    snap["cache"]["bytes"]
                        .as_u64()
                        .map(|n| {
                            format!(
                                "{} used · {} audio limit",
                                size(n),
                                size(snap["cache"]["limitBytes"].as_u64().unwrap_or(0))
                            )
                        })
                        .unwrap_or_else(|| "Not reported".into()),
                ),
                ("Audio output", word(&snap["audio"]["output"])),
                ("Stream", stream),
            ]);
            let mut memory = vec![];
            let mut total = 0;
            for proc in snap["memory"].as_array().into_iter().flatten() {
                let pss = proc["pssBytes"].as_u64();
                total += pss.unwrap_or(0);
                memory.push((
                    format!("{} ({})", word(&proc["process"]), proc["pid"]),
                    pss.map(size).unwrap_or_else(|| "Not reported".into()),
                ));
            }
            if memory.is_empty() {
                memory.push(("Memory".into(), "Not reported".into()));
            } else {
                memory.push(("Total PSS".into(), size(total)));
            }
            let mut report = String::from("Patina Player diagnostics\n");
            for (k, v) in &facts {
                report.push_str(&format!("{k}: {v}\n"));
            }
            for (k, v) in &memory {
                report.push_str(&format!("{k}: {v}\n"));
            }
            report.push_str("\nLast 200 log lines\n");
            report.push_str(&logs);
            view.update(move |ui| {
                let g = ui.global::<About>();
                g.set_facts(rows(facts));
                g.set_memory(model(
                    memory
                        .into_iter()
                        .map(|(k, v)| DiagnosticRow {
                            name: k.into(),
                            value: v.into(),
                        })
                        .collect(),
                ));
                g.set_busy(false);
                g.set_error(errors.join("\n").into());
                g.set_logs(logs.into());
                g.set_report(report.into());
            });
            Ok(())
        });
    });
    let c = ctx.clone();
    g.on_folder(move || {
        c.submit(|app, _| async move { app.diagnostics().log_open_folder().map_err(fail) })
    });
    let c = ctx.clone();
    let weak = ui.as_weak();
    g.on_save(move |path| {
        let Some(ui) = weak.upgrade() else {
            return;
        };
        ui.global::<About>().set_exporting(true);
        let path = path.to_string();
        c.submit(move |app, view| async move {
            let result = async {
                let path = destination(&path)?;
                let dir = path.parent().ok_or_else(|| fail("Choose a filename."))?;
                let tmp = tempfile::NamedTempFile::new_in(dir).map_err(fail)?;
                app.diagnostics()
                    .export(tmp.path().into())
                    .await
                    .map_err(fail)?;
                tmp.persist_noclobber(&path).map_err(fail)?;
                Ok::<_, Failure>(path)
            }
            .await;
            view.update(move |ui| {
                let g = ui.global::<About>();
                g.set_exporting(false);
                match result {
                    Ok(p) => {
                        g.set_error(Default::default());
                        ui.global::<Shell>()
                            .set_notice(format!("Debug bundle saved to {}", p.display()).into());
                    }
                    Err(e) => g.set_error(e.message.into()),
                }
            });
            Ok(())
        });
    });
}
