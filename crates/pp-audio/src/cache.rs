use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use reqwest::blocking::{Client, Response};
use reqwest::header::{
    ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_RANGE, ETAG, HeaderMap, HeaderValue, IF_RANGE, RANGE,
};
use reqwest::{StatusCode, redirect};
use sha2::{Digest, Sha256};

use crate::{Source, SourceReader};

pub use reqwest::{Url, header};

const PAGE: u64 = 64 * 1024;
const HEADER_SIZE: u64 = 9;
const UNKNOWN: u64 = u64::MAX;
const ATTEMPTS: usize = 3;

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
}

impl StreamCache {
    /// Configure on a blocking thread. The client uses identity encoding, HTTPS validation,
    /// bounded requests, and does not follow redirects carrying stream credentials.
    pub fn new(directory: impl AsRef<Path>, limit_bytes: u64) -> io::Result<Self> {
        let inner = Disk::open(directory.as_ref(), limit_bytes)?;
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(10))
            .redirect(redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(http_error)?;
        Ok(Self {
            inner: Arc::new(Mutex::new(inner)),
            client,
        })
    }

    pub fn source(&self, request: StreamRequest) -> StreamSource {
        let mut key = String::with_capacity(64);
        for byte in Sha256::digest(request.cache_key.as_bytes()) {
            write!(key, "{byte:02x}").expect("formatting to a String is infallible");
        }
        StreamSource {
            cache: self.clone(),
            request: Arc::new(request),
            key,
        }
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

    fn store(&self, name: String, page: &Page) -> io::Result<()> {
        self.inner.lock().unwrap().store(name, page)
    }
}

struct Disk {
    dir: PathBuf,
    _lock: File,
    limit: u64,
    bytes: u64,
    files: HashMap<String, (SystemTime, u64)>,
    lru: BTreeSet<(SystemTime, String)>,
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
            _lock: lock,
            limit,
            bytes: 0,
            files: HashMap::new(),
            lru: BTreeSet::new(),
        };
        match fs::remove_file(dir.join(".incoming")) {
            Ok(()) => (),
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            Err(err) => return Err(err),
        }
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
            match fs::remove_file(path) {
                Ok(()) => (),
                Err(err) if err.kind() == io::ErrorKind::NotFound => (),
                Err(err) => return Err(err),
            }
            let (_, size) = self.files.remove(&name).expect("indexed LRU entry");
            self.lru.remove(&(used, name));
            self.bytes -= size;
        }
        Ok(())
    }

    fn load(&mut self, name: &str) -> io::Result<Option<Page>> {
        let Some(&(_, size)) = self.files.get(name) else {
            return Ok(None);
        };
        let mut file = File::open(self.dir.join(name))?;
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
            fs::rename(&path, self.dir.join(&name))?;
            Ok(modified)
        };
        match save() {
            Ok(used) => {
                self.record(name, used, size);
                Ok(())
            }
            Err(err) => {
                let _ = fs::remove_file(path);
                Err(err)
            }
        }
    }
}

#[derive(Clone)]
pub struct StreamSource {
    cache: StreamCache,
    request: Arc<StreamRequest>,
    key: String,
}

impl Source for StreamSource {
    fn open(&self) -> io::Result<Box<dyn SourceReader>> {
        let mut reader = HttpReader {
            source: self.clone(),
            position: 0,
            total: None,
            page_start: UNKNOWN,
            page: Vec::new(),
            sequential: None,
            validator: None,
            seekable: true,
        };
        reader.load(0)?;
        Ok(Box::new(reader))
    }

    fn extension(&self) -> Option<&str> {
        self.request.extension.as_deref()
    }

    fn background_io(&self) -> bool {
        true
    }
}

struct Page {
    data: Vec<u8>,
    total: Option<u64>,
    ranged: bool,
}

struct Body {
    response: Response,
    position: u64,
    total: Option<u64>,
}

struct HttpReader {
    source: StreamSource,
    position: u64,
    total: Option<u64>,
    page_start: u64,
    page: Vec<u8>,
    sequential: Option<Body>,
    validator: Option<HeaderValue>,
    seekable: bool,
}

impl HttpReader {
    fn name(&self, start: u64) -> String {
        format!("{}-{start}", self.source.key)
    }

    fn load(&mut self, start: u64) -> io::Result<()> {
        if self.page_start == start {
            return Ok(());
        }
        let name = self.name(start);
        let page = match self.source.cache.load(&name)? {
            Some(page) => page,
            None => {
                let page = self.fetch(start)?;
                self.source.cache.store(name, &page)?;
                page
            }
        };
        self.set_total(page.total)?;
        self.seekable = page.ranged;
        self.page_start = start;
        self.page = page.data;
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

    fn request(&self, from: u64, end: u64) -> io::Result<Response> {
        let mut headers = self.source.request.headers.clone();
        headers.insert(
            RANGE,
            HeaderValue::from_str(&format!("bytes={from}-{end}")).unwrap(),
        );
        headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        headers.remove(IF_RANGE);
        if let Some(validator) = &self.validator {
            headers.insert(IF_RANGE, validator.clone());
        }
        self.source
            .cache
            .client
            .get(self.source.request.url.clone())
            .headers(headers)
            .send()
            .map_err(http_error)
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

    fn fetch(&mut self, start: u64) -> io::Result<Page> {
        let end = start.saturating_add(PAGE - 1);
        let mut data = Vec::with_capacity(PAGE as usize);
        let mut failure = invalid("range transfer was interrupted");
        for _ in 0..ATTEMPTS {
            if self
                .sequential
                .as_ref()
                .is_some_and(|body| body.position <= start)
                && let Ok(page) = self.sequential_page(start)
            {
                return Ok(page);
            }
            self.sequential = None;

            let from = start + data.len() as u64;
            let response = match self.request(from, end) {
                Ok(response) => response,
                Err(err) => {
                    failure = err;
                    continue;
                }
            };
            match response.status() {
                StatusCode::PARTIAL_CONTENT => {
                    let (last, total) = content_range(&response, from, end)?;
                    self.set_total(Some(total))?;
                    if let Some(tag) = response
                        .headers()
                        .get(ETAG)
                        .filter(|tag| tag.as_bytes().first() == Some(&b'"'))
                    {
                        if self.validator.as_ref().is_some_and(|old| old != tag) {
                            return Err(invalid("stream validator changed"));
                        }
                        self.validator = Some(tag.clone());
                    }
                    let count = last + 1 - from;
                    let mut limited = response.take(count);
                    match limited.read_to_end(&mut data) {
                        Ok(read) if read as u64 == count => {
                            return Ok(Page {
                                data,
                                total: self.total,
                                ranged: true,
                            });
                        }
                        _ => failure = invalid("range body ended before the advertised length"),
                    }
                }
                StatusCode::OK if data.is_empty() && self.validator.is_none() => {
                    // Transcoded responses may ignore Range. Keep the streaming response and
                    // read it progressively. Returning from an earlier offset can require a replay.
                    let total = response.content_length();
                    self.set_total(total)?;
                    self.sequential = Some(Body {
                        response,
                        position: 0,
                        total,
                    });
                    match self.sequential_page(start) {
                        Ok(page) => return Ok(page),
                        Err(err) => failure = err,
                    }
                    self.sequential = None;
                }
                StatusCode::RANGE_NOT_SATISFIABLE => {
                    let total = response
                        .headers()
                        .get(CONTENT_RANGE)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.strip_prefix("bytes */"))
                        .and_then(|len| len.parse::<u64>().ok())
                        .filter(|&len| from >= len)
                        .ok_or_else(|| invalid("invalid unsatisfied range response"))?;
                    return Ok(Page {
                        data,
                        total: Some(total),
                        ranged: true,
                    });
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

    fn sequential_page(&mut self, start: u64) -> io::Result<Page> {
        let body = self.sequential.as_mut().expect("active sequential body");
        while body.position <= start {
            let position = body.position;
            let limit = body
                .total
                .map_or(PAGE, |total| (total - position).min(PAGE));
            let mut data = Vec::with_capacity(limit as usize);
            (&mut body.response)
                .take(limit)
                .read_to_end(&mut data)
                .map_err(|_| invalid("sequential stream was interrupted"))?;
            if (data.len() as u64) < limit {
                if body.total.is_some() {
                    return Err(invalid(
                        "sequential body ended before the advertised length",
                    ));
                }
                body.total = Some(position + data.len() as u64);
            }
            body.position += data.len() as u64;
            let page = Page {
                data,
                total: body.total,
                ranged: false,
            };
            if position == start {
                return Ok(page);
            }
            self.source
                .cache
                .store(format!("{}-{position}", self.source.key), &page)?;
            if body.total == Some(body.position) {
                return Ok(Page {
                    data: Vec::new(),
                    total: body.total,
                    ranged: false,
                });
            }
        }
        Err(invalid("unaligned sequential range"))
    }
}

fn content_range(response: &Response, from: u64, end: u64) -> io::Result<(u64, u64)> {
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
        self.load(start)?;
        if self.total.is_some_and(|len| self.position >= len) {
            return Ok(0);
        }
        let offset = (self.position - start) as usize;
        if offset >= self.page.len() {
            return Err(invalid("cache range ended before the stream length"));
        }
        let count = dst.len().min(self.page.len() - offset);
        dst[..count].copy_from_slice(&self.page[offset..offset + count]);
        self.position += count as u64;
        Ok(count)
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
