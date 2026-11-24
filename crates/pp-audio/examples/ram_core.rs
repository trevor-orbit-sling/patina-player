//! Headless Rust-only memory probe. Run against a worktree-local COPY of the dev mirror.
#![forbid(unsafe_code)]

#[cfg(all(debug_assertions, feature = "ram-instrumentation"))]
#[global_allocator]
static ALLOC: &stats_alloc::StatsAlloc<std::alloc::System> = &stats_alloc::INSTRUMENTED_SYSTEM;

use pp_audio::{
    DeviceOutput, DeviceSelection, QueueItem, Repeat, Spectrum, StreamCache, StreamRequest, Url,
    header,
};
use pp_library::{Filter, Kind, Library, Page, Sort};
use std::{
    error::Error,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn sample(phase: &str, start: Instant) -> Result<(), Box<dyn Error>> {
    let rollup = fs::read_to_string("/proc/self/smaps_rollup")?;
    let status = fs::read_to_string("/proc/self/status")?;
    let field = |text: &str, key: &str| -> u64 {
        text.lines()
            .find_map(|line| line.strip_prefix(key))
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let load = fs::read_to_string("/proc/loadavg")?;
    let load = load.split_whitespace().next().ok_or("missing load")?;
    #[cfg(all(debug_assertions, feature = "ram-instrumentation"))]
    let rust_live = {
        let stats = ALLOC.stats();
        stats.bytes_allocated as i128 - stats.bytes_deallocated as i128
            + stats.bytes_reallocated as i128
    };
    #[cfg(not(all(debug_assertions, feature = "ram-instrumentation")))]
    let rust_live: i128 = -1;
    let fds = fs::read_dir("/proc/self/fd")?
        .flatten()
        .filter_map(|entry| fs::read_link(entry.path()).ok())
        .filter(|path| path.to_string_lossy().contains("library.sqlite"))
        .count();
    println!(
        "{:.2},{phase},{load},{},{},{},{rust_live},{fds}",
        start.elapsed().as_secs_f64(),
        field(&rollup, "Pss:"),
        field(&rollup, "SwapPss:"),
        field(&status, "Threads:")
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let db = PathBuf::from(std::env::var_os("PP_CORE_DB").ok_or("PP_CORE_DB required")?)
        .canonicalize()?;
    let cache = PathBuf::from(std::env::var_os("PP_CORE_CACHE").ok_or("PP_CORE_CACHE required")?)
        .canonicalize()?;
    if !db.starts_with(&root) || !cache.starts_with(&root) {
        return Err("the mirror copy and cache must be inside this worktree".into());
    }
    let sink = std::env::var("PP_PROOF_SINK")?;
    let seconds: u64 = std::env::var("PP_CORE_SECONDS")
        .unwrap_or_else(|_| "60".into())
        .parse()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let library = Library::open(&db)?;
    let reader = library.reader()?;
    let servers = reader.servers()?;
    let server = servers.first().ok_or("no server in mirror")?;
    let counts = reader.counts(&server.id)?;
    if counts.tracks < 100_000 {
        return Err("expected at least 100,000 tracks".into());
    }
    let albums = reader.browse(
        &server.id,
        Kind::Album,
        Sort::Title,
        false,
        &Filter::default(),
        Page::default(),
    )?;
    eprintln!(
        "CORE_SETUP tracks={} albums={} initial_page={} tokio_workers={}",
        counts.tracks,
        counts.albums,
        albums.len(),
        runtime.metrics().num_workers()
    );
    let sqlite =
        rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let cache_size: i64 = sqlite.pragma_query_value(None, "cache_size", |r| r.get(0))?;
    let track_id: String = sqlite.query_row(
        "SELECT id FROM items WHERE kind='track' AND title='Continuous Sine Part 1' LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    eprintln!(
        "CORE_SQLITE probe_connections=2 default_cache_size={cache_size} (negative is KiB per connection); file descriptors do not equal connections"
    );
    let start = Instant::now();
    println!("elapsed_s,phase,load_1m,pss_kib,swap_pss_kib,threads,rust_live_bytes,sqlite_fds");
    for _ in 0..seconds.div_ceil(5) {
        sample("idle", start)?;
        thread::sleep(Duration::from_secs(5));
    }

    let spectrum = Spectrum::default();
    let frames = Arc::new(AtomicU64::new(0));
    let frame_count = frames.clone();
    let subscription = spectrum.subscribe(64, move |_| {
        frame_count.fetch_add(1, Ordering::Relaxed);
        true
    })?;
    let selection = DeviceSelection::Device(format!("pipewire:{sink}").parse()?);
    let (mut player, mut output) =
        DeviceOutput::open_with_spectrum(8192, selection, spectrum.clone())?;
    // The endpoint and credentials are fixed to the local dev container.
    let salt = format!("{:016x}", fastrand::u64(..));
    let token = format!("{:x}", md5::compute(format!("patina-dev-only{salt}")));
    let mut url = Url::parse("http://127.0.0.1:4533/rest/stream.view")?;
    url.query_pairs_mut()
        .append_pair("id", &track_id)
        .append_pair("u", "admin")
        .append_pair("t", &token)
        .append_pair("s", &salt)
        .append_pair("v", "1.16.1")
        .append_pair("c", "patina-core-ram-proof");
    let cache = StreamCache::new(cache.join("audio"), 512 * 1024 * 1024)?;
    let source = cache.source(StreamRequest {
        url,
        headers: header::HeaderMap::new(),
        cache_key: format!("core-proof-{track_id}"),
        extension: None,
    });
    let item = QueueItem::new(source);
    player.add(item);
    player.set_repeat(Repeat::One);
    while player.buffered_frames() < 4096 && !player.input_finished() {
        output.pump(&mut player)?;
        thread::sleep(Duration::from_millis(2));
    }
    output.play()?;
    spectrum.set_playing(true);
    let until = Instant::now() + Duration::from_secs(seconds);
    let mut next_sample = Instant::now();
    while Instant::now() < until {
        output.pump(&mut player)?;
        if Instant::now() >= next_sample {
            sample("playing_spectrum", start)?;
            next_sample += Duration::from_secs(5);
        }
        thread::sleep(Duration::from_millis(2));
    }
    spectrum.unsubscribe(subscription);
    let seen = frames.load(Ordering::Relaxed);
    eprintln!(
        "CORE_PLAYBACK spectrum_frames={seen} audio_output={} cached_disk_bytes={}",
        output.description(),
        cache.stored_bytes()
    );
    if seen < 10 {
        return Err("spectrum did not receive enough frames".into());
    }
    Ok(())
}
