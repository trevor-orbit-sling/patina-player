//! Deliberately allowlisted diagnostics: never serialize account URLs or credentials.
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

/// Build metadata supplied by the shell for its diagnostic snapshot.
#[derive(Clone, Copy)]
pub struct BuildInfo {
    pub version: &'static str,
    pub git_commit: Option<&'static str>,
    /// Named runtime version fields for this shell.
    pub components: &'static [(&'static str, Option<&'static str>)],
}

impl Default for BuildInfo {
    fn default() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION"),
            git_commit: None,
            components: &[],
        }
    }
}

pub use crate::logging::directory as log_directory;
pub use crate::logging::init as init_logging;

/// Memory per process, from Linux's process files. Other systems report nothing, which the
/// shell shows as "Not reported", rather than a number that means something else.
fn process_memory() -> Vec<Value> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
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

fn log_tail(lines: usize) -> Result<Vec<String>, String> {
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

fn log_open_folder() -> Result<(), String> {
    let dir = crate::logging::directory().ok_or("No state directory")?;
    pp_desktop::open(dir).map_err(|e| e.to_string())
}

pub fn frontend_log(level: String, message: String) {
    let clean = pp_subsonic::redact_text(&message);
    let clean: String = clean.chars().take(8192).collect();
    if level == "warn" {
        tracing::warn!(message = %clean, "frontend console warning");
    } else {
        tracing::error!(message = %clean, "frontend console error or unhandled rejection");
    }
}

impl crate::DiagnosticsApi<'_> {
    pub async fn snapshot(&self) -> Result<Value, String> {
        let app = self.0;
        let server = app.server().list().into_iter().find(|p| p.active).map(|p| {
            json!({"type": p.probe.server_type, "version": p.probe.server_version,
                "openSubsonic": p.probe.open_subsonic, "extensions": p.probe.extensions})
        });
        let cache = app.prefs().cache_usage().await.map_err(|e| e.message)?;
        let memory = tokio::task::spawn_blocking(process_memory)
            .await
            .map_err(|e| e.to_string())?;
        let view = app.core.control.view();
        let playback = view.borrow();
        let stream_format = playback.stream_spec.map(|spec| {
            let stream = playback.state.stream;
            json!({
                "sampleRate": spec.rate,
                "channels": spec.channels,
                "codec": stream.map(|info| info.codec),
                "bitDepth": stream.and_then(|info| info.bit_depth),
                "bitrateKbps": stream.and_then(|info| info.bitrate_kbps),
            })
        });
        let last_sync = crate::server::diagnostics_last_sync(&app.core.accounts);
        let build = app.core.build;
        let mut snapshot = json!({
            "appVersion": build.version, "gitCommit": build.git_commit, "server": server,
            "lastSync": last_sync, "memory": memory,
            "cache": {"bytes": cache.audio_bytes + cache.cover_bytes, "limitBytes": cache.audio_limit_bytes},
            "audio": {"output": playback.output, "streamFormat": stream_format}
        });
        let fields = snapshot.as_object_mut().expect("diagnostic object");
        for &(key, version) in build.components {
            fields.entry(key).or_insert_with(|| json!(version));
        }
        Ok(snapshot)
    }

    pub async fn export(&self, path: std::path::PathBuf) -> Result<(), String> {
        let snapshot = self.snapshot().await?;
        tokio::task::spawn_blocking(move || export(&snapshot, &path))
            .await
            .map_err(|error| error.to_string())?
    }

    pub async fn log_tail(&self, lines: usize) -> Result<Vec<String>, String> {
        tokio::task::spawn_blocking(move || log_tail(lines))
            .await
            .map_err(|error| error.to_string())?
    }

    pub fn log_open_folder(&self) -> Result<(), String> {
        log_open_folder()
    }
}

fn export(snapshot: &Value, path: &Path) -> Result<(), String> {
    let dir = crate::logging::directory().ok_or("No state directory")?;
    let file = fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("diagnostics.json", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(
        serde_json::to_string_pretty(snapshot)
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
