use std::io::{BufRead, BufReader, Read, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pp_audio::{
    AudioSpec, Player, PlayerEvent, Source, StreamCache, StreamRequest, StreamSource, Url, header,
};

use super::{CHANNELS, RATE, max_error, sweep, wait_for_buffer, write_wav};

const PAGE: usize = 65_536;
const TIMEOUT: Duration = Duration::from_secs(4);

struct RangeServer {
    addr: SocketAddr,
    job: Option<JoinHandle<()>>,
    requests: Arc<Mutex<Vec<usize>>>,
}

enum Reply {
    Range,
    Interrupted(usize),
    Unranged(Option<mpsc::Receiver<()>>),
}

impl RangeServer {
    fn start(data: Vec<u8>, mut reply: impl FnMut(usize) -> Reply + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);
        let job = thread::spawn(move || {
            for connection in listener.incoming() {
                let mut stream = connection.unwrap();
                stream.set_read_timeout(Some(TIMEOUT)).unwrap();
                stream.set_write_timeout(Some(TIMEOUT)).unwrap();
                let mut request = BufReader::new(&mut stream);
                let mut line = String::new();
                if request.read_line(&mut line).unwrap() == 0 {
                    return;
                }
                assert!(line.starts_with("GET /track HTTP/1.1"));
                let mut range = None;
                let mut authorized = false;
                loop {
                    line.clear();
                    assert_ne!(request.read_line(&mut line).unwrap(), 0);
                    let header = line.trim().to_ascii_lowercase();
                    if let Some(span) = header.strip_prefix("range: bytes=") {
                        let (start, end) = span.split_once('-').unwrap();
                        range = Some((
                            start.parse::<usize>().unwrap(),
                            end.parse::<usize>().unwrap(),
                        ));
                    }
                    authorized |= header == "authorization: bearer test";
                    if header.is_empty() {
                        break;
                    }
                }
                assert!(authorized);
                let (start, requested_end) = range.expect("missing Range");
                log.lock().unwrap().push(start);
                let reply = reply(start);
                if let Reply::Unranged(mut gate) = reply {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                    for chunk in data.chunks(4096) {
                        if write!(stream, "{:x}\r\n", chunk.len()).is_err()
                            || stream.write_all(chunk).is_err()
                            || stream.write_all(b"\r\n").is_err()
                        {
                            break;
                        }
                        if let Some(gate) = gate.take() {
                            let _ = gate.recv_timeout(TIMEOUT);
                        }
                    }
                    let _ = stream.write_all(b"0\r\n\r\n");
                    continue;
                }
                if start >= data.len() {
                    write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", data.len()).unwrap();
                    continue;
                }
                let end = requested_end.min(data.len() - 1);
                let body = &data[start..=end];
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nETag: \"fixture\"\r\nConnection: close\r\n\r\n",
                    body.len(), data.len()).unwrap();
                let body = match reply {
                    Reply::Interrupted(count) => &body[..count],
                    _ => body,
                };
                let _ = stream.write_all(body);
            }
        });
        Self {
            addr,
            job: Some(job),
            requests,
        }
    }

    fn source(&self, cache: &StreamCache, key: &str) -> StreamSource {
        let mut headers = header::HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            header::HeaderValue::from_static("Bearer test"),
        );
        cache.source(StreamRequest {
            url: Url::parse(&format!("http://{}/track", self.addr)).unwrap(),
            headers,
            extension: Some("wav".into()),
            cache_key: key.into(),
        })
    }

    fn requests(&self) -> Vec<usize> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for RangeServer {
    fn drop(&mut self) {
        // An empty connection ends the test server, including after a test assertion.
        drop(TcpStream::connect(self.addr));
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}

#[test]
fn plays_before_download_finishes_and_seeks_to_an_unfetched_range() {
    let dir = tempfile::tempdir().unwrap();
    let frames = 12 * RATE as usize;
    let samples = sweep(RATE, frames);
    let path = dir.path().join("track.wav");
    write_wav(&path, RATE, &samples);
    let bytes = std::fs::read(path).unwrap();
    let total_pages = bytes.len().div_ceil(PAGE);
    let server = RangeServer::start(bytes, |_| Reply::Range);
    let cache = StreamCache::new(dir.path().join("cache"), 16 * 1024 * 1024).unwrap();
    let (mut player, mut output) = Player::new(
        AudioSpec {
            rate: RATE,
            channels: CHANNELS,
        },
        2048,
    )
    .unwrap();
    player.enqueue(server.source(&cache, "wav"));
    wait_for_buffer(&mut player, 2048);
    let mut pcm = [0.0; 256 * CHANNELS];
    assert_eq!(output.render(&mut pcm), 256);
    let reference = |frame: usize| {
        samples[frame * CHANNELS..frame * CHANNELS + 256 * CHANNELS]
            .iter()
            .map(|&sample| sample as f32 / super::WAV_SCALE)
            .collect::<Vec<_>>()
    };
    assert_eq!(max_error(&pcm, &reference(0)), 0.0);
    let before = server.requests();
    let target = Duration::from_millis(10_211);
    let frame = (target.as_millis() as usize * RATE as usize) / 1000;
    let page = ((44 + frame * 6) / PAGE) * PAGE;
    assert!(!before.contains(&page));

    player.seek(target).unwrap();
    let mut captured = Vec::new();
    let deadline = Instant::now() + TIMEOUT;
    while captured.len() < pcm.len() {
        player.pump().unwrap();
        let remaining = pcm.len() - captured.len();
        let rendered = output.render(&mut pcm[..remaining]);
        captured.extend_from_slice(&pcm[..rendered * CHANNELS]);
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(max_error(&captured, &reference(frame)), 0.0);
    assert_eq!(player.position().unwrap().frame, frame as u64 + 256);
    let after = server.requests();
    assert!(after.contains(&page) && after.len() < total_pages);
    println!(
        "HTTP capture: started after {}/{} range requests, sought to {} ms with exact PCM after {} requests",
        before.len(),
        total_pages,
        target.as_millis(),
        after.len()
    );
}

#[test]
fn retries_short_bodies_and_reuses_completed_ranges_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let bytes: Vec<_> = (0..PAGE * 3).map(|n| (n / 37 % 253) as u8).collect();
    let server = RangeServer::start(bytes.clone(), |start| {
        if start == 0 {
            Reply::Interrupted(7_193)
        } else {
            Reply::Range
        }
    });
    {
        let cache = StreamCache::new(dir.path(), (PAGE * 4) as u64).unwrap();
        let mut reader = server.source(&cache, "resume").open().unwrap();
        let mut first = vec![0; PAGE];
        reader.read_exact(&mut first).unwrap();
        assert_eq!(first, bytes[..PAGE]);
        assert_eq!(server.requests(), [0, 7_193]);
    }
    let cache = StreamCache::new(dir.path(), (PAGE * 4) as u64).unwrap();
    let mut reader = server.source(&cache, "resume").open().unwrap();
    let mut result = Vec::new();
    reader.read_to_end(&mut result).unwrap();
    assert_eq!(result, bytes);
    assert_eq!(server.requests(), [0, 7_193, PAGE, PAGE * 2]);
    println!(
        "HTTP resume: retried byte 7193, reopened with cached page zero, and fetched the remaining pages"
    );
}

#[test]
fn evicts_least_recently_used_ranges_and_enforces_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = vec![91; PAGE * 5];
    let server = RangeServer::start(bytes, |_| Reply::Range);
    let limit = ((PAGE + 9) * 2) as u64;
    let cache = StreamCache::new(dir.path(), limit).unwrap();
    let source = server.source(&cache, "lru");
    let mut reader = source.open().unwrap();
    let mut one = [0; 1];
    let mut read_at = |offset| {
        reader.seek(SeekFrom::Start(offset as u64)).unwrap();
        reader.read_exact(&mut one).unwrap();
        assert_eq!(one[0], 91);
        assert!(cache.stored_bytes() <= limit);
    };
    for offset in [PAGE, 0, 2 * PAGE, 0, PAGE] {
        read_at(offset);
    }
    assert_eq!(server.requests(), [0, PAGE, 2 * PAGE, PAGE]);
    assert_eq!(cache.stored_bytes(), limit);
    cache.set_limit(1).unwrap();
    assert_eq!(cache.stored_bytes(), 0);
    let mut no_disk = Vec::new();
    source.open().unwrap().read_to_end(&mut no_disk).unwrap();
    assert_eq!(no_disk.len(), PAGE * 5);
    assert_eq!(cache.stored_bytes(), 0);
    println!(
        "LRU: capped at {limit} bytes, touched page survived eviction, a one-byte limit still allowed playback reads"
    );
}

#[test]
fn plays_sequential_chunked_transcodes_without_advertising_byte_seeks() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = vec![23; PAGE * 2 + 19];
    let (release, gate) = mpsc::channel();
    let mut gate = Some(gate);
    let server = RangeServer::start(bytes.clone(), move |_| Reply::Unranged(gate.take()));
    let cache = StreamCache::new(dir.path(), (PAGE * 3) as u64).unwrap();
    let source = server.source(&cache, "transcode");
    let start = Instant::now();
    let mut reader = source.open().unwrap();
    assert!(!reader.is_seekable());
    assert_eq!(reader.byte_len(), None);
    let mut result = vec![0; 1024];
    reader.read_exact(&mut result).unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "waited for a full cache page"
    );
    assert_eq!(cache.stored_bytes(), 0);
    release.send(()).unwrap();
    reader.read_to_end(&mut result).unwrap();
    assert_eq!(result, bytes);
    assert_eq!(reader.byte_len(), Some(bytes.len() as u64));
    let mut offline = Vec::new();
    source.open().unwrap().read_to_end(&mut offline).unwrap();
    assert_eq!(offline, bytes);
    assert_eq!(server.requests(), [0]);
}

#[test]
fn stalled_network_does_not_block_the_pump_or_hide_buffering() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("track.wav");
    write_wav(&path, RATE, &sweep(RATE, RATE as usize));
    let bytes = std::fs::read(path).unwrap();
    let delayed_page = PAGE;
    let (blocked, notified) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let server = RangeServer::start(bytes, move |start| {
        if start == delayed_page {
            let _ = blocked.send(());
            let _ = gate.recv_timeout(TIMEOUT);
        }
        Reply::Range
    });
    let cache = StreamCache::new(dir.path().join("cache"), (PAGE * 8) as u64).unwrap();
    let (mut player, mut output) = Player::new(
        AudioSpec {
            rate: RATE,
            channels: CHANNELS,
        },
        1024,
    )
    .unwrap();
    let events = player.events();
    player.enqueue(server.source(&cache, "stalled"));
    let mut pcm = [0.0; 256 * CHANNELS];
    let mut consumed = 0;
    let mut stalled = false;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        player.pump().unwrap();
        consumed += output.render(&mut pcm);
        stalled |= notified.try_recv().is_ok();
        if stalled && consumed > 0 {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(
        events
            .try_iter()
            .any(|event| matches!(event, PlayerEvent::NowPlaying(_)))
    );
    let until = Instant::now() + Duration::from_millis(1_050);
    while Instant::now() < until {
        player.pump().unwrap();
        output.render(&mut pcm);
        thread::sleep(Duration::from_millis(2));
    }
    let observed: Vec<_> = events.try_iter().collect();
    assert!(observed.contains(&PlayerEvent::Buffering(true)));
    let positions = observed
        .iter()
        .filter(|event| matches!(event, PlayerEvent::Position(_)))
        .count();
    assert!(positions >= 5, "received only {positions} position events");
    release.send(()).unwrap();
    wait_for_buffer(&mut player, 1024);
    assert_eq!(output.render(&mut pcm), 256);
    println!(
        "Slow HTTP: {positions} position events in 1.05 s during the gated range, then playback resumed"
    );
}
