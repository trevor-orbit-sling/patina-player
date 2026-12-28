use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use reqwest::blocking::{Client, Response};
use reqwest::header::{
    ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_RANGE, ETAG, HeaderMap, HeaderValue, IF_RANGE, RANGE,
};
use reqwest::{StatusCode, redirect};
use sha2::{Digest, Sha256};

use crate::{Download, Source, SourceReader, Waveform, WaveformCache, files};

pub use reqwest::{Url, header};

const PAGE: u64 = 64 * 1024;
const HEADER_SIZE: u64 = 9;
const UNKNOWN: u64 = u64::MAX;
const ATTEMPTS: usize = 3;
const SEEK_DISTANCE: u64 = 16 * PAGE;
const MAX_WAVEFORM_PAGES: u64 = 32_768;

/// A caller-resolved stream, including any authentication and transcoding options.
/// Cache keys must identify an immutable byte representation (server, account, track,
/// media revision and transcoding settings). Do not include credentials in the key.
/// Use a different key when a track is replaced or the server's encoding settings change.
#[derive(Clone)]
pub struct StreamRequest {
    pub url: Url,
    pub headers: HeaderMap,
    pub cache_key: String,
    pub extension: Option<String>,
}

/// A shared, on-disk cache of fixed-size byte ranges. Completed ranges survive restarts.
/// Open one cache per directory and share clones with all streams. Entries are evicted by
/// last access, including partial tracks. Ranges too large for the limit stay in memory
/// for the current read only. Pass a dedicated directory owned by the application.
#[derive(Clone)]
pub struct StreamCache {
    inner: Arc<Mutex<Disk>>,
    client: Client,
    directory: Arc<Path>,
    waveforms: WaveformCache,
}

impl StreamCache {
    /// Configure on a blocking thread. The client uses identity encoding, HTTPS validation,
    /// bounded requests, and does not follow redirects carrying stream credentials.
    pub fn new(directory: impl AsRef<Path>, limit_bytes: u64) -> io::Result<Self> {
        let directory = directory.as_ref();
        let inner = Disk::open(directory, limit_bytes)?;
        let waveforms = WaveformCache::new(directory.join("waveforms"))?;
        let client = Client::builder()
            .use_rustls_tls()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(10))
            .redirect(redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(http_error)?;
        Ok(Self {
            inner: Arc::new(Mutex::new(inner)),
            client,
            directory: Arc::from(directory),
            waveforms,
        })
    }

    pub fn source(&self, request: StreamRequest) -> StreamSource {
        let key = hash_key(&request.cache_key);
        StreamSource {
            cache: self.clone(),
            request: Arc::new(request),
            key,
            transfer: Arc::new(TransferState::default()),
            observer: None,
        }
    }

    pub fn local_file(&self, path: PathBuf, revision: String) -> crate::LocalFile {
        crate::LocalFile::new(path).with_waveform(self.waveforms.clone(), revision)
    }

    /// Whether streams are analysed for a waveform when they finish downloading. On by default.
    pub fn set_waveform_analysis(&self, enabled: bool) {
        self.waveforms.set_enabled(enabled);
    }

    /// Fetch a waveform using the same stable media key as StreamRequest.
    pub fn waveform(&self, key: &str) -> io::Result<Option<Waveform>> {
        self.waveforms.get(key)
    }

    /// Bytes of cached range files, including their length headers.
    pub fn stored_bytes(&self) -> u64 {
        self.inner.lock().unwrap().bytes
    }

    pub fn set_limit(&self, limit_bytes: u64) -> io::Result<()> {
        let mut disk = self.inner.lock().unwrap();
        disk.trim(limit_bytes)?;
        disk.limit = limit_bytes;
        Ok(())
    }

    fn load(&self, name: &str) -> io::Result<Option<Page>> {
        self.inner.lock().unwrap().load(name)
    }
}

struct Disk {
    dir: PathBuf,
    lock: File,
    limit: u64,
    bytes: u64,
    files: HashMap<String, (SystemTime, u64)>,
    lru: BTreeSet<(SystemTime, String)>,
}

impl Drop for Disk {
    fn drop(&mut self) {
        // Unlock explicitly: a concurrent process launch can temporarily
        // inherit the file description while its close-on-exec is pending.
        let _ = self.lock.unlock();
    }
}

impl Disk {
    fn open(dir: &Path, limit: u64) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(".lock"))?;
        lock.try_lock().map_err(io::Error::from)?;
        let mut disk = Self {
            dir: dir.to_owned(),
            lock,
            limit,
            bytes: 0,
            files: HashMap::new(),
            lru: BTreeSet::new(),
        };
        files::remove(&dir.join(".incoming"))?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.split_once('-').is_some_and(|(key, offset)| {
                key.len() == 64
                    && key.bytes().all(|byte| byte.is_ascii_hexdigit())
                    && offset.parse::<u64>().is_ok_and(|n| n % PAGE == 0)
            }) {
                let meta = entry.metadata()?;
                disk.record(name, meta.modified()?, meta.len());
            }
        }
        disk.trim(limit)?;
        Ok(disk)
    }

    fn record(&mut self, name: String, used: SystemTime, size: u64) {
        if let Some((old, previous_size)) = self.files.insert(name.clone(), (used, size)) {
            self.lru.remove(&(old, name.clone()));
            self.bytes -= previous_size;
        }
        self.lru.insert((used, name));
        self.bytes += size;
    }

    fn trim(&mut self, max: u64) -> io::Result<()> {
        while self.bytes > max {
            let (used, name) = self.lru.first().expect("indexed cache bytes").clone();
            let path = self.dir.join(&name);
            files::remove(&path)?;
            let (_, size) = self.files.remove(&name).expect("indexed LRU entry");
            self.lru.remove(&(used, name));
            self.bytes -= size;
            tracing::info!(
                bytes = size,
                remaining_bytes = self.bytes,
                "audio cache eviction"
            );
        }
        Ok(())
    }

    fn load(&mut self, name: &str) -> io::Result<Option<Page>> {
        let Some(&(_, size)) = self.files.get(name) else {
            return Ok(None);
        };
        let mut file = files::open_touchable(&self.dir.join(name))?;
        if !(HEADER_SIZE..=PAGE + HEADER_SIZE).contains(&size) || file.metadata()?.len() != size {
            return Err(invalid("invalid cached range size"));
        }
        let mut header = [0; HEADER_SIZE as usize];
        file.read_exact(&mut header)?;
        let mut data = vec![0; (size - HEADER_SIZE) as usize];
        file.read_exact(&mut data)?;
        let used = SystemTime::now();
        file.set_modified(used)?;
        self.record(name.to_owned(), used, size);
        Ok(Some(Page {
            data,
            total: known(u64::from_le_bytes(header[..8].try_into().unwrap())),
            ranged: header[8] != 0,
        }))
    }

    fn store(&mut self, name: String, page: &Page) -> io::Result<()> {
        let size = HEADER_SIZE + page.data.len() as u64;
        if size > self.limit || self.files.contains_key(&name) {
            return Ok(());
        }
        self.trim(self.limit - size)?;
        let path = self.dir.join(".incoming");
        let save = || -> io::Result<SystemTime> {
            let mut file = File::create(&path)?;
            file.write_all(&page.total.unwrap_or(UNKNOWN).to_le_bytes())?;
            file.write_all(&[u8::from(page.ranged)])?;
            file.write_all(&page.data)?;
            let modified = file.metadata()?.modified()?;
            drop(file);
            files::replace(&path, &self.dir.join(&name))?;
            Ok(modified)
        };
        match save() {
            Ok(used) => {
                self.record(name, used, size);
                Ok(())
            }
            Err(err) => {
                let _ = files::remove(&path);
                Err(err)
            }
        }
    }
}

struct TransferState {
    sequential_only: AtomicBool,
    sequential: Mutex<Weak<Mutex<Body>>>,
    validator: Mutex<Option<HeaderValue>>,
    foreground_reads: AtomicUsize,
    seek_hint: AtomicU64,
}

impl Default for TransferState {
    fn default() -> Self {
        Self {
            sequential_only: AtomicBool::new(false),
            sequential: Mutex::new(Weak::new()),
            validator: Mutex::new(None),
            foreground_reads: AtomicUsize::new(0),
            seek_hint: AtomicU64::new(UNKNOWN),
        }
    }
}

#[derive(Clone)]
pub struct StreamSource {
    cache: StreamCache,
    request: Arc<StreamRequest>,
    key: String,
    transfer: Arc<TransferState>,
    observer: Option<RequestObserver>,
}

type RequestObserver = Arc<dyn Fn(bool, Duration) + Send + Sync>;
impl StreamSource {
    /// Reports completed network requests (including retries), excluding disk cache hits.
    pub fn observe_requests(
        mut self,
        observer: impl Fn(bool, Duration) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(Arc::new(observer));
        self
    }

    /// Use an ordinary GET for a representation produced by a live transcoder.
    pub fn without_ranges(self) -> Self {
        self.transfer.sequential_only.store(true, Relaxed);
        self
    }

    fn name(&self, start: u64) -> String {
        format!("{}-{start}", self.key)
    }

    fn store(&self, start: u64, page: &Page) -> io::Result<()> {
        let stored = self
            .cache
            .inner
            .lock()
            .unwrap()
            .store(self.name(start), page);
        match stored {
            Ok(()) => (),
            // The caller has the bytes, so playback goes on without this cache entry.
            Err(error) if files::is_busy(&error) => {
                tracing::debug!(%error, "audio cache file is in use");
                return Ok(());
            }
            Err(error) => return Err(error),
        }
        if let Some(total) = page.total {
            self.request_waveform_if_complete(total);
        }
        Ok(())
    }

    fn request_waveform_if_complete(&self, total: u64) {
        let pages = total.div_ceil(PAGE);
        if (1..=MAX_WAVEFORM_PAGES).contains(&pages) {
            let disk = self.cache.inner.lock().unwrap();
            if disk.files.contains_key(&self.name((pages - 1) * PAGE))
                && self.first_missing(&disk, total) >= total
            {
                drop(disk);
                self.request_waveform();
            }
        }
    }

    fn request_waveform(&self) {
        self.cache
            .waveforms
            .request(&self.request.cache_key, Arc::new(self.clone()));
    }

    fn first_missing(&self, disk: &Disk, total: u64) -> u64 {
        self.first_missing_from(disk, 0, total)
    }

    fn first_missing_from(&self, disk: &Disk, from: u64, total: u64) -> u64 {
        (from..total)
            .step_by(PAGE as usize)
            .find(|&offset| !disk.files.contains_key(&self.name(offset)))
            .unwrap_or(total)
    }

    fn fits(disk: &Disk, bytes: u64) -> bool {
        bytes.saturating_add(bytes.div_ceil(PAGE).saturating_mul(HEADER_SIZE)) <= disk.limit
    }

    fn download(&self, cancelled: &AtomicBool) -> io::Result<()> {
        let mut reader = HttpReader::new(self.clone());
        if self.cache.inner.lock().unwrap().limit < PAGE + HEADER_SIZE || cancelled.load(Relaxed) {
            return Ok(());
        }
        reader.load(0)?;
        if reader.seekable {
            let total = reader
                .total
                .ok_or_else(|| invalid("missing ranged stream length"))?;
            return self.download_ranges(total, cancelled);
        }
        self.transfer.sequential_only.store(true, Relaxed);
        if self.open_cached().is_ok() {
            self.request_waveform();
            return Ok(());
        }

        // Follow the same live body as the decoder. The mutex covers one fragment,
        // so the decoder can still read bytes before the first page reaches disk.
        let mut buffer = [0; 8192];
        let mut failures = 0;
        if reader.sequential.is_none() {
            reader.sequential = self.transfer.sequential.lock().unwrap().upgrade();
            if reader.sequential.is_none() {
                reader.fetch(0)?;
            }
        }
        loop {
            if cancelled.load(Relaxed) {
                return Ok(());
            }
            let body = self.transfer.sequential.lock().unwrap().upgrade();
            if let Some(body) = body {
                reader.sequential = Some(body);
            }
            let Some(body) = &reader.sequential else {
                return Err(invalid("missing sequential stream body"));
            };
            let mut body = body.lock().unwrap();
            if !Self::fits(
                &self.cache.inner.lock().unwrap(),
                body.total.unwrap_or(body.position + 1),
            ) {
                return Ok(());
            }
            let result = body.read_fragment(&mut buffer);
            match result {
                Ok((count, page)) => {
                    if let Some((start, page)) = page {
                        self.store(start, &page)?;
                    }
                    if count == 0 {
                        return Ok(());
                    }
                }
                Err(error) => {
                    failures += 1;
                    if failures == ATTEMPTS {
                        return Err(error);
                    }
                    drop(body);
                    reader.abandon_sequential();
                    reader.fetch(0)?;
                }
            }
        }
    }

    fn download_ranges(&self, total: u64, cancelled: &AtomicBool) -> io::Result<()> {
        let mut failures = 0;
        let mut page = Page {
            data: Vec::with_capacity(PAGE as usize),
            total: Some(total),
            ranged: true,
        };
        let mut preferred = self.transfer.seek_hint.swap(UNKNOWN, Relaxed);
        loop {
            if !self.wait_for_foreground(cancelled) {
                return Ok(());
            }
            let (mut start, end) = {
                let disk = self.cache.inner.lock().unwrap();
                if !Self::fits(&disk, total) {
                    return Ok(());
                }
                let near_seek = self.first_missing_from(&disk, preferred, total);
                let start = if near_seek < total {
                    near_seek
                } else {
                    self.first_missing(&disk, total)
                };
                // Once a seek has filled the tail, the resumed prefix doesn't
                // need to download any of those contiguous pages again.
                let mut end = total;
                for index in (start / PAGE + 1..total.div_ceil(PAGE)).rev() {
                    let offset = index * PAGE;
                    if !disk.files.contains_key(&self.name(offset)) {
                        break;
                    }
                    end = offset;
                }
                (start, end)
            };
            if start == total {
                self.request_waveform_if_complete(total);
                return Ok(());
            }
            let validator = self.transfer.validator.lock().unwrap().clone();
            let range_end = if end == total { u64::MAX } else { end - 1 };
            let response = self.request(Some((start, range_end)), validator.as_ref());
            let mut response = match response {
                Ok(response) if response.status() == StatusCode::PARTIAL_CONTENT => response,
                Ok(response) if !response.status().is_server_error() => {
                    return Err(invalid("stream did not honor the background range"));
                }
                result => {
                    failures += 1;
                    if failures == ATTEMPTS {
                        return Err(result
                            .err()
                            .unwrap_or_else(|| invalid("background range failed")));
                    }
                    continue;
                }
            };
            let (_, actual_total) = content_range(&response, start, range_end)?;
            if total != actual_total {
                return Err(invalid("stream length changed"));
            }
            self.check_validator(&response)?;
            while start < end && self.wait_for_foreground(cancelled) {
                let hint = self.transfer.seek_hint.swap(UNKNOWN, Relaxed);
                if hint < total && start.abs_diff(hint) >= SEEK_DISTANCE {
                    preferred = hint;
                    break;
                }
                let count = (end - start).min(PAGE) as usize;
                page.data.resize(count, 0);
                let mut filled = 0;
                while filled < count && !cancelled.load(Relaxed) {
                    match response.read(&mut page.data[filled..]) {
                        Ok(bytes) if bytes != 0 => filled += bytes,
                        _ => break,
                    }
                }
                if cancelled.load(Relaxed) {
                    return Ok(());
                }
                preferred = start;
                if filled != count {
                    failures += 1;
                    if failures == ATTEMPTS {
                        return Err(invalid("background range was interrupted"));
                    }
                    break;
                }
                let mut disk = self.cache.inner.lock().unwrap();
                if !Self::fits(&disk, total) {
                    return Ok(());
                }
                disk.store(self.name(start), &page)?;
                start += count as u64;
                failures = 0;
            }
        }
    }

    fn wait_for_foreground(&self, cancelled: &AtomicBool) -> bool {
        while !cancelled.load(Relaxed) && self.transfer.foreground_reads.load(Relaxed) != 0 {
            thread::sleep(Duration::from_millis(2));
        }
        !cancelled.load(Relaxed)
    }

    fn check_validator(&self, response: &TrackedResponse) -> io::Result<()> {
        if let Some(tag) = response
            .headers()
            .get(ETAG)
            .filter(|tag| tag.as_bytes().first() == Some(&b'"'))
        {
            let mut validator = self.transfer.validator.lock().unwrap();
            if validator.as_ref().is_some_and(|old| old != tag) {
                return Err(invalid("stream validator changed"));
            }
            *validator = Some(tag.clone());
        }
        Ok(())
    }
    fn request(
        &self,
        span: Option<(u64, u64)>,
        validator: Option<&HeaderValue>,
    ) -> io::Result<TrackedResponse> {
        let started = Instant::now();
        let endpoint = match self.request.url.path().rsplit('/').next() {
            Some("stream.view") => "stream",
            Some("download.view") => "download",
            _ => "media",
        };
        let mut headers = self.request.headers.clone();
        headers.remove(RANGE);
        if let Some((from, end)) = span {
            let range = if end == u64::MAX {
                format!("bytes={from}-")
            } else {
                format!("bytes={from}-{end}")
            };
            headers.insert(RANGE, HeaderValue::from_str(&range).unwrap());
        }
        headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        headers.remove(IF_RANGE);
        if let Some(validator) = validator {
            headers.insert(IF_RANGE, validator.clone());
        }
        self.cache
            .client
            .get(self.request.url.clone())
            .headers(headers)
            .send()
            .map_err(|error| {
                tracing::warn!(
                    http_method = "GET",
                    endpoint,
                    duration_ms = started.elapsed().as_millis(),
                    bytes = 0,
                    "Subsonic HTTP request failed"
                );
                if let Some(observe) = &self.observer {
                    observe(false, started.elapsed());
                }
                http_error(error)
            })
            .map(|response| TrackedResponse {
                observer: self.observer.clone(),
                failed: false,
                response,
                started,
                bytes: 0,
                endpoint,
            })
            .and_then(|response| {
                if response
                    .headers()
                    .get(CONTENT_ENCODING)
                    .is_some_and(|encoding| encoding != "identity")
                {
                    return Err(invalid("stream returned an unexpected content encoding"));
                }
                Ok(response)
            })
    }
}

impl Source for StreamSource {
    fn open(&self) -> io::Result<Box<dyn SourceReader>> {
        let mut reader = HttpReader::new(self.clone());
        reader.load(0)?;
        Ok(Box::new(reader))
    }

    fn extension(&self) -> Option<&str> {
        self.request.extension.as_deref()
    }

    fn background_io(&self) -> bool {
        true
    }

    fn open_cached(&self) -> io::Result<Box<dyn SourceReader>> {
        Ok(Box::new(CachedReader::open(
            Arc::clone(&self.cache.directory),
            self.key.clone(),
        )?))
    }

    fn start_download(&self) -> io::Result<Option<Download>> {
        let source = self.clone();
        Download::spawn(move |cancelled| {
            if let Err(error) = source.download(cancelled) {
                tracing::debug!(%error, "audio background download stopped");
            }
        })
        .map(Some)
    }

    fn waveform_target(&self) -> Option<(&WaveformCache, &str)> {
        Some((&self.cache.waveforms, &self.request.cache_key))
    }
}

struct Page {
    data: Vec<u8>,
    total: Option<u64>,
    ranged: bool,
}

struct TrackedResponse {
    observer: Option<RequestObserver>,
    failed: bool,
    response: Response,
    started: Instant,
    bytes: u64,
    endpoint: &'static str,
}
impl std::ops::Deref for TrackedResponse {
    type Target = Response;
    fn deref(&self) -> &Response {
        &self.response
    }
}
impl Read for TrackedResponse {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self
            .response
            .read(buf)
            .inspect_err(|_| self.failed = true)?;
        self.bytes += n as u64;
        Ok(n)
    }
}
impl Drop for TrackedResponse {
    fn drop(&mut self) {
        if let Some(observe) = &self.observer {
            observe(
                !self.failed && self.status().is_success(),
                self.started.elapsed(),
            );
        }
        tracing::info!(
            http_method = "GET",
            endpoint = self.endpoint,
            status = self.response.status().as_u16(),
            duration_ms = self.started.elapsed().as_millis(),
            bytes = self.bytes,
            "Subsonic HTTP request"
        );
    }
}
struct Body {
    response: TrackedResponse,
    position: u64,
    total: Option<u64>,
    partial_page: Vec<u8>,
}

impl Body {
    fn page_start(&self) -> u64 {
        self.position - self.partial_page.len() as u64
    }

    fn read_fragment(&mut self, dst: &mut [u8]) -> io::Result<(usize, Option<(u64, Page)>)> {
        let start = self.page_start();
        let limit = dst.len().min(PAGE as usize - self.partial_page.len());
        let limit = self.total.map_or(limit, |total| {
            (total - self.position).min(limit as u64) as usize
        });
        let count = if limit == 0 {
            0
        } else {
            self.response
                .read(&mut dst[..limit])
                .map_err(|_| invalid("sequential stream was interrupted"))?
        };
        if count == 0 {
            if self.total.is_some_and(|total| self.position < total) {
                return Err(invalid(
                    "sequential body ended before the advertised length",
                ));
            }
            self.total = Some(self.position);
        }
        self.position += count as u64;
        self.partial_page.extend_from_slice(&dst[..count]);
        let complete = self.partial_page.len() as u64 == PAGE || self.total == Some(self.position);
        let page = complete.then(|| {
            (
                start,
                Page {
                    data: std::mem::take(&mut self.partial_page),
                    total: self.total,
                    ranged: false,
                },
            )
        });
        Ok((count, page))
    }
}

struct HttpReader {
    source: StreamSource,
    position: u64,
    total: Option<u64>,
    page_start: u64,
    page: Vec<u8>,
    sequential: Option<Arc<Mutex<Body>>>,
    seekable: bool,
}

struct ForegroundRead<'a>(&'a AtomicUsize);

impl Drop for ForegroundRead<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

impl HttpReader {
    fn new(source: StreamSource) -> Self {
        Self {
            source,
            position: 0,
            total: None,
            page_start: UNKNOWN,
            page: Vec::new(),
            sequential: None,
            seekable: true,
        }
    }

    fn use_page(&mut self, start: u64, page: Page) -> io::Result<()> {
        self.set_total(page.total)?;
        if !page.ranged {
            self.source.transfer.sequential_only.store(true, Relaxed);
        }
        self.seekable = !self.source.transfer.sequential_only.load(Relaxed);
        self.page_start = start;
        self.page = page.data;
        Ok(())
    }

    fn load(&mut self, start: u64) -> io::Result<()> {
        if self.page_start == start {
            return Ok(());
        }
        let name = self.source.name(start);
        if let Some(page) = self.source.cache.load(&name)? {
            return self.use_page(start, page);
        }
        if self.sequential.is_none() {
            self.sequential = self.source.transfer.sequential.lock().unwrap().upgrade();
        }
        if self.sequential.is_some() {
            self.seekable = false;
            return Ok(());
        }
        let transfer = Arc::clone(&self.source.transfer);
        transfer.foreground_reads.fetch_add(1, Relaxed);
        let _priority = ForegroundRead(&transfer.foreground_reads);
        // The background worker may have committed the page while we took priority.
        if let Some(page) = self.source.cache.load(&name)? {
            return self.use_page(start, page);
        }
        if let Some(page) = self.fetch(start)? {
            self.source.store(start, &page)?;
            // A distant cache miss is served immediately. Then let speculative
            // reads continue near it so playback doesn't have to keep missing.
            if page.ranged
                && self.page_start != UNKNOWN
                && start.abs_diff(self.page_start) >= SEEK_DISTANCE
                && page
                    .total
                    .is_some_and(|total| total - start.min(total) > PAGE)
            {
                transfer.seek_hint.store(start + PAGE, Relaxed);
            }
            self.use_page(start, page)?;
        }
        Ok(())
    }

    fn set_total(&mut self, total: Option<u64>) -> io::Result<()> {
        if let Some(total) = total {
            if self.total.is_some_and(|previous| previous != total) {
                return Err(invalid("stream length changed"));
            }
            self.total = Some(total);
        }
        Ok(())
    }

    fn fetch(&mut self, start: u64) -> io::Result<Option<Page>> {
        let end = start.saturating_add(PAGE - 1);
        let mut data = Vec::with_capacity(PAGE as usize);
        let mut failure = invalid("range transfer was interrupted");
        for _ in 0..ATTEMPTS {
            let from = start + data.len() as u64;
            let validator = self.source.transfer.validator.lock().unwrap().clone();
            let span = (!self.source.transfer.sequential_only.load(Relaxed)).then_some((from, end));
            let response = match self.source.request(span, validator.as_ref()) {
                Ok(response) => response,
                Err(err) => {
                    failure = err;
                    continue;
                }
            };
            match response.status() {
                StatusCode::PARTIAL_CONTENT if span.is_some() => {
                    let (last, total) = content_range(&response, from, end)?;
                    self.set_total(Some(total))?;
                    self.source.check_validator(&response)?;
                    let count = last + 1 - from;
                    let mut limited = response.take(count);
                    match limited.read_to_end(&mut data) {
                        Ok(read) if read as u64 == count => {
                            return Ok(Some(Page {
                                data,
                                total: self.total,
                                ranged: true,
                            }));
                        }
                        _ => failure = invalid("range body ended before the advertised length"),
                    }
                }
                StatusCode::OK if data.is_empty() && validator.is_none() => {
                    // Transcoded responses may ignore Range. Keep the streaming response and
                    // read it progressively. Returning from an earlier offset can require a replay.
                    let total = response.content_length();
                    self.set_total(total)?;
                    self.seekable = false;
                    self.source.transfer.sequential_only.store(true, Relaxed);
                    let body = Arc::new(Mutex::new(Body {
                        response,
                        position: 0,
                        total,
                        partial_page: Vec::with_capacity(PAGE as usize),
                    }));
                    *self.source.transfer.sequential.lock().unwrap() = Arc::downgrade(&body);
                    self.sequential = Some(body);
                    return Ok(None);
                }
                StatusCode::RANGE_NOT_SATISFIABLE if span.is_some() => {
                    let total = response
                        .headers()
                        .get(CONTENT_RANGE)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.strip_prefix("bytes */"))
                        .and_then(|len| len.parse::<u64>().ok())
                        .filter(|&len| from >= len)
                        .ok_or_else(|| invalid("invalid unsatisfied range response"))?;
                    return Ok(Some(Page {
                        data,
                        total: Some(total),
                        ranged: true,
                    }));
                }
                status if status.is_server_error() => {
                    failure = io::Error::other(format!("stream returned HTTP {}", status.as_u16()));
                }
                status => {
                    return Err(io::Error::other(format!(
                        "stream returned HTTP {}",
                        status.as_u16()
                    )));
                }
            }
        }
        Err(failure)
    }

    fn abandon_sequential(&mut self) {
        if let Some(body) = self.sequential.take() {
            let mut shared = self.source.transfer.sequential.lock().unwrap();
            if shared.ptr_eq(&Arc::downgrade(&body)) {
                *shared = Weak::new();
            }
        }
    }

    fn read_sequential(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let shared = Arc::clone(self.sequential.as_ref().expect("active sequential body"));
        let mut body = shared.lock().unwrap();
        let start = self.position / PAGE * PAGE;
        if let Some(page) = self.source.cache.load(&self.source.name(start))? {
            drop(body);
            self.use_page(start, page)?;
            return if self.total.is_some_and(|total| self.position >= total) {
                Ok(0)
            } else {
                self.copy_page(start, dst)
            };
        }
        if self.position < body.page_start() {
            return Err(invalid("sequential stream must replay an evicted page"));
        }
        if self.position < body.position {
            let offset = (self.position - body.page_start()) as usize;
            let cached = &body.partial_page[offset..];
            let count = cached.len().min(dst.len());
            dst[..count].copy_from_slice(&cached[..count]);
            return Ok(count);
        }

        // If a prior request ended or a cache page was evicted, an endpoint
        // without Range support may need to replay bytes to reach this position.
        let mut skip_buffer = [0; 8192];
        while let Some(skip) = self.position.checked_sub(body.position).filter(|&n| n != 0) {
            let limit = skip.min(skip_buffer.len() as u64) as usize;
            let (count, page) = body.read_fragment(&mut skip_buffer[..limit])?;
            if let Some((start, page)) = page {
                self.source.store(start, &page)?;
            }
            if count == 0 {
                let total = body.total;
                self.set_total(total)?;
                return Ok(0);
            }
        }

        let (count, page) = body.read_fragment(dst)?;
        let total = body.total;
        self.set_total(total)?;
        if let Some((start, page)) = page {
            self.source.store(start, &page)?;
        }
        Ok(count)
    }

    fn copy_page(&self, start: u64, dst: &mut [u8]) -> io::Result<usize> {
        let offset = (self.position - start) as usize;
        if offset >= self.page.len() {
            return Err(invalid("cache range ended before the stream length"));
        }
        let count = dst.len().min(self.page.len() - offset);
        dst[..count].copy_from_slice(&self.page[offset..offset + count]);
        Ok(count)
    }
}

fn content_range(response: &TrackedResponse, from: u64, end: u64) -> io::Result<(u64, u64)> {
    fn parse(value: &str) -> Option<(u64, u64, u64)> {
        let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
        let (start, last) = range.split_once('-')?;
        Some((start.parse().ok()?, last.parse().ok()?, total.parse().ok()?))
    }
    let (start, last, total) = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|range| range.to_str().ok())
        .and_then(parse)
        .filter(|&(start, last, total)| {
            start == from && start <= last && total > last && last == end.min(total - 1)
        })
        .ok_or_else(|| invalid("unexpected Content-Range"))?;
    debug_assert_eq!(start, from);
    Ok((last, total))
}

impl Read for HttpReader {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if dst.is_empty() || self.total.is_some_and(|len| self.position >= len) {
            return Ok(0);
        }
        let start = self.position / PAGE * PAGE;
        let mut failure = invalid("sequential stream was interrupted");
        for _ in 0..ATTEMPTS {
            self.load(start)?;
            if self.total.is_some_and(|len| self.position >= len) {
                return Ok(0);
            }
            let result = if self.page_start == start {
                self.copy_page(start, dst)
            } else {
                self.read_sequential(dst)
            };
            match result {
                Ok(count) => {
                    self.position += count as u64;
                    return Ok(count);
                }
                Err(err) if self.sequential.is_some() => {
                    self.abandon_sequential();
                    failure = err;
                }
                Err(err) => return Err(err),
            }
        }
        Err(failure)
    }
}

impl Seek for HttpReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let position = match position {
            SeekFrom::Start(start) => Some(start),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.total.and_then(|len| len.checked_add_signed(offset)),
        };
        self.position = position.ok_or_else(|| invalid("invalid stream seek position"))?;
        Ok(self.position)
    }
}

impl SourceReader for HttpReader {
    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn byte_len(&self) -> Option<u64> {
        self.total
    }
}

pub(crate) fn hash_key(key: &str) -> String {
    let mut result = String::with_capacity(64);
    for byte in Sha256::digest(key.as_bytes()) {
        write!(result, "{byte:02x}").expect("formatting to a String is infallible");
    }
    result
}

fn known(value: u64) -> Option<u64> {
    (value != UNKNOWN).then_some(value)
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn http_error(error: reqwest::Error) -> io::Error {
    // The URL may contain access tokens. Never retain the reqwest error as a source.
    if error.is_timeout() {
        io::Error::new(io::ErrorKind::TimedOut, "audio stream request timed out")
    } else {
        io::Error::other("audio stream request failed")
    }
}

/// Independent read-only view used by waveform analysis. Analysis does not
/// hold the playback cache lock or refresh its eviction order.
struct CachedReader {
    dir: Arc<Path>,
    key: String,
    len: u64,
    position: u64,
    page: Option<(u64, File)>,
}

impl CachedReader {
    fn open(dir: Arc<Path>, key: String) -> io::Result<Self> {
        let mut offset = 0;
        let mut total = None;
        // Inspect complete ranges up front so a cold stream doesn't repeatedly
        // start decoding from the beginning. The limit caps filesystem work.
        for _ in 0..=MAX_WAVEFORM_PAGES {
            let mut file = File::open(dir.join(format!("{key}-{offset}")))?;
            let mut header = [0; HEADER_SIZE as usize];
            file.read_exact(&mut header)?;
            let length = known(u64::from_le_bytes(header[..8].try_into().unwrap()));
            if let Some(length) = length {
                if total.is_some_and(|previous| previous != length) || length < offset {
                    return Err(invalid("inconsistent cached stream length"));
                }
                total = Some(length);
            }
            let page_bytes = total.map_or(PAGE, |len| (len - offset).min(PAGE));
            if file.metadata()?.len() != HEADER_SIZE + page_bytes {
                return Err(invalid("incomplete cached audio range"));
            }
            if let Some(len) = total.filter(|&len| len == offset + page_bytes) {
                return Ok(Self {
                    dir,
                    key,
                    len,
                    position: 0,
                    page: None,
                });
            }
            offset += PAGE;
        }
        Err(invalid("cached audio exceeds waveform size limit"))
    }
}

impl Read for CachedReader {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if dst.is_empty() || self.position >= self.len {
            return Ok(0);
        }
        let offset = self.position % PAGE;
        let start = self.position - offset;
        if self
            .page
            .as_ref()
            .is_none_or(|(cached, _)| *cached != start)
        {
            let file = File::open(self.dir.join(format!("{}-{start}", self.key)))?;
            self.page = Some((start, file));
        }
        let (_, file) = self.page.as_mut().expect("cached page is open");
        file.seek(SeekFrom::Start(HEADER_SIZE + offset))?;
        let limit = dst
            .len()
            .min((PAGE - offset).min(self.len - self.position) as usize);
        file.read_exact(&mut dst[..limit])?;
        self.position += limit as u64;
        Ok(limit)
    }
}

impl Seek for CachedReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.position = match from {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.len.checked_add_signed(offset),
        }
        .ok_or_else(|| invalid("invalid cached seek position"))?;
        Ok(self.position)
    }
}

impl SourceReader for CachedReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}
