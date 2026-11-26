//! Process logging. A single lock keeps rotation and writes atomic within this process.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock},
};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

const LIMIT: u64 = 5 * 1024 * 1024;
static LOCK: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn directory() -> Option<&'static PathBuf> {
    DIR.get()
}

pub fn init(build: crate::BuildInfo) {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")));
    if let Some(base) = base {
        let dir = base.join("patina-player/logs");
        if fs::create_dir_all(&dir).is_ok() {
            let _ = DIR.set(dir);
        }
    }
    let default = if cfg!(debug_assertions) {
        "debug"
    } else {
        "info"
    };
    let mut filter =
        EnvFilter::try_from_env("PATINA_LOG").unwrap_or_else(|_| EnvFilter::new(default));
    if std::env::var("PATINA_DEBUG_INPUT").as_deref() == Ok("1") {
        filter = filter.add_directive("input=info".parse().expect("valid input trace directive"));
    }
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Writer),
        )
        .try_init();
    std::panic::set_hook(Box::new(|info| tracing::error!(panic = %info, "panic")));
    tracing::info!(
        version = build.version,
        debug = cfg!(debug_assertions),
        git_commit = build.git_commit.unwrap_or("unknown"),
        runtime_versions = ?build.components,
        "starting Patina Player"
    );
}

#[derive(Clone)]
struct Writer;
impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Writer {
    type Writer = Output;
    fn make_writer(&'a self) -> Output {
        Output
    }
}
struct Output;
impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let original_len = buf.len();
        let clean = pp_subsonic::redact_text(&String::from_utf8_lossy(buf));
        let buf = clean.as_bytes();
        let _ = io::stderr().write_all(buf);
        if let Some(dir) = directory() {
            let path = dir.join("patina.log");
            if fs::metadata(&path).is_ok_and(|m| m.len().saturating_add(buf.len() as u64) > LIMIT) {
                for n in (1..=3).rev() {
                    let _ = fs::rename(
                        dir.join(format!("patina.log.{n}")),
                        dir.join(format!("patina.log.{}", n + 1)),
                    );
                }
                let _ = fs::rename(&path, dir.join("patina.log.1"));
            }
            if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
                let _ = file.write_all(buf);
            }
        }
        Ok(original_len)
    }
    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}
