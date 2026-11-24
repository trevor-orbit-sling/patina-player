//! Deliberately allowlisted diagnostics: never serialize account URLs or credentials.
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use tauri::{AppHandle, Manager};

#[tauri::command]
pub async fn diagnostics_snapshot(app: AppHandle) -> Result<Value, String> {
    let profiles = crate::server::server_list(app.state());
    let profiles = serde_json::to_value(profiles).map_err(|e| e.to_string())?;
    let active = profiles
        .as_array()
        .and_then(|p| p.iter().find(|p| p["active"] == true));
    let server = active.map(|p| json!({"type": p["probe"]["serverType"], "version": p["probe"]["serverVersion"], "openSubsonic": p["probe"]["openSubsonic"], "extensions": p["probe"]["extensions"]}));
    let cache = crate::prefs::cache_usage(app.clone())
        .await
        .map_err(|e| e.message)?;
    let cache = serde_json::to_value(cache).map_err(|e| e.to_string())?;
    let memory = process_memory();
    let (output, stream_format) = app
        .try_state::<crate::player::Control>()
        .map(|control| {
            let view = control.view();
            let snapshot = view.borrow();
            (
                snapshot.output.clone(),
                snapshot.stream_spec.map(|spec| {
                    let stream = snapshot.state.stream;
                    json!({
                        "sampleRate": spec.rate,
                        "channels": spec.channels,
                        "codec": stream.map(|info| info.codec),
                        "bitDepth": stream.and_then(|info| info.bit_depth),
                        "bitrateKbps": stream.and_then(|info| info.bitrate_kbps),
                    })
                }),
            )
        })
        .unwrap_or_default();
    let last_sync = crate::server::diagnostics_last_sync(&app.state());
    Ok(
        json!({"appVersion": env!("CARGO_PKG_VERSION"), "gitCommit": option_env!("PATINA_GIT_COMMIT"), "webkitGtkVersion": option_env!("PATINA_WEBKIT_VERSION"), "gtkVersion": option_env!("PATINA_GTK_VERSION"), "server": server, "lastSync": last_sync, "cache": {"bytes": cache["audioBytes"].as_u64().unwrap_or(0) + cache["coverBytes"].as_u64().unwrap_or(0), "limitBytes": cache["audioLimitBytes"]}, "memory": memory, "audio": {"output": output, "streamFormat": stream_format}}),
    )
}

fn process_memory() -> Vec<Value> {
    let mut pending = vec![std::process::id()];
    let mut result = Vec::new();
    while let Some(pid) = pending.pop() {
        if let Ok(children) = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) {
            pending.extend(
                children
                    .split_whitespace()
                    .filter_map(|v| v.parse::<u32>().ok()),
            );
        }
        let process = if pid == std::process::id() {
            "patina-player".to_owned()
        } else {
            fs::read_to_string(format!("/proc/{pid}/comm"))
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let pss = fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("Pss:"))
                    .and_then(|l| l.split_whitespace().nth(1))
                    .and_then(|n| n.parse::<u64>().ok())
            })
            .map(|n| n * 1024);
        result.push(json!({"process": process, "pid": pid, "pssBytes": pss}));
    }
    result
}

#[tauri::command]
pub fn log_tail(lines: usize) -> Result<Vec<String>, String> {
    let dir = crate::logging::directory().ok_or("No state directory")?;
    let text = fs::read_to_string(dir.join("patina.log")).unwrap_or_default();
    let mut result: Vec<_> = text
        .lines()
        .rev()
        .take(lines.min(10_000))
        .map(str::to_owned)
        .collect();
    result.reverse();
    Ok(result)
}

#[tauri::command]
pub fn log_open_folder() -> Result<(), String> {
    let dir = crate::logging::directory().ok_or("No state directory")?;
    std::process::Command::new("xdg-open")
        .arg(dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn debug_bundle_export(app: AppHandle, path: String) -> Result<(), String> {
    let snapshot = diagnostics_snapshot(app).await?;
    let dir = crate::logging::directory().ok_or("No state directory")?;
    let file = fs::File::create(Path::new(&path)).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("diagnostics.json", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(
        serde_json::to_string_pretty(&snapshot)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    for n in 0..=4 {
        let name = if n == 0 {
            "patina.log".to_owned()
        } else {
            format!("patina.log.{n}")
        };
        if let Ok(mut input) = fs::File::open(dir.join(&name)) {
            let mut contents = Vec::new();
            input
                .read_to_end(&mut contents)
                .map_err(|e| e.to_string())?;
            zip.start_file(name, options).map_err(|e| e.to_string())?;
            let clean = pp_subsonic::redact_text(&String::from_utf8_lossy(&contents));
            zip.write_all(clean.as_bytes()).map_err(|e| e.to_string())?;
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn frontend_log(level: String, message: String) {
    let clean = pp_subsonic::redact_text(&message);
    let clean: String = clean.chars().take(8192).collect();
    if level == "warn" {
        tracing::warn!(message = %clean, "webview console warning");
    } else {
        tracing::error!(message = %clean, "webview console error or unhandled rejection");
    }
}
