use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use pp_audio::{Decoder, Source, SourceReader, SymphoniaDecoder};

use super::{CHANNELS, album, max_error};

const BLOCK: usize = 16_384;
const TIMEOUT: Duration = Duration::from_secs(3);

struct RangeServer {
    addr: SocketAddr,
    job: Option<JoinHandle<()>>,
}

impl RangeServer {
    fn start(data: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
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
                assert!(line.starts_with("GET /album.wav HTTP/1.1"));
                let span = loop {
                    line.clear();
                    assert_ne!(request.read_line(&mut line).unwrap(), 0);
                    if let Some(span) = line.strip_prefix("Range: bytes=") {
                        break span.trim();
                    }
                    assert_ne!(line, "\r\n", "missing Range");
                };
                let (start, end) = span.split_once('-').unwrap();
                let start: usize = start.parse().unwrap();
                let end: usize = end.parse().unwrap();
                let body = &data[start..=end];
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nConnection: close\r\n\r\n",
                    body.len(), data.len()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        Self {
            addr,
            job: Some(job),
        }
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

struct Cache {
    addr: SocketAddr,
    path: PathBuf,
    len: usize,
    blocks: Mutex<Vec<bool>>,
}

impl Cache {
    fn fetch(&self, file: &mut File, block: usize) -> io::Result<()> {
        let mut blocks = self.blocks.lock().unwrap();
        if blocks[block] {
            return Ok(());
        }
        let start = block * BLOCK;
        let end = (start + BLOCK).min(self.len) - 1;
        let mut socket = TcpStream::connect_timeout(&self.addr, TIMEOUT)?;
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        write!(
            socket,
            "GET /album.wav HTTP/1.1\r\nHost: {}\r\nRange: bytes={start}-{end}\r\n\r\n",
            self.addr
        )?;
        let mut response = BufReader::new(socket);
        let mut line = String::new();
        response.read_line(&mut line)?;
        if !line.starts_with("HTTP/1.1 206 ") {
            return Err(io::Error::other(line));
        }
        let wanted = format!("Content-Range: bytes {start}-{end}/{}", self.len);
        let mut matched_range = false;
        loop {
            line.clear();
            if response.read_line(&mut line)? == 0 {
                return Err(io::Error::other("truncated HTTP response"));
            }
            if line == "\r\n" {
                break;
            }
            matched_range |= line.trim() == wanted;
        }
        if !matched_range {
            return Err(io::Error::other("incorrect Content-Range"));
        }
        let mut bytes = vec![0; end - start + 1];
        response.read_exact(&mut bytes)?;
        file.seek(SeekFrom::Start(start as u64))?;
        file.write_all(&bytes)?;
        blocks[block] = true;
        Ok(())
    }

    fn fetched_blocks(&self) -> usize {
        self.blocks
            .lock()
            .unwrap()
            .iter()
            .filter(|&&fetched| fetched)
            .count()
    }
}

struct CacheSource(Arc<Cache>);

impl Source for CacheSource {
    fn open(&self) -> io::Result<Box<dyn SourceReader>> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.0.path)?;
        Ok(Box::new(CacheReader {
            cache: Arc::clone(&self.0),
            file,
            position: 0,
        }))
    }

    fn extension(&self) -> Option<&str> {
        Some("wav")
    }
}

struct CacheReader {
    cache: Arc<Cache>,
    file: File,
    position: u64,
}

impl Seek for CacheReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = self.file.seek(match to {
            SeekFrom::Start(position) => SeekFrom::Start(position),
            SeekFrom::End(delta) => SeekFrom::Start(
                (self.cache.len as u64)
                    .checked_add_signed(delta)
                    .ok_or(io::ErrorKind::InvalidInput)?,
            ),
            SeekFrom::Current(delta) => SeekFrom::Start(
                self.position
                    .checked_add_signed(delta)
                    .ok_or(io::ErrorKind::InvalidInput)?,
            ),
        })?;
        Ok(self.position)
    }
}

impl Read for CacheReader {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let start = self.position.min(self.cache.len as u64) as usize;
        let end = start + dst.len().min(self.cache.len - start);
        if start == end {
            return Ok(0);
        }
        for block in start / BLOCK..=(end - 1) / BLOCK {
            self.cache.fetch(&mut self.file, block)?;
        }
        self.file.seek(SeekFrom::Start(self.position))?;
        self.file.read_exact(&mut dst[..end - start])?;
        self.position = end as u64;
        Ok(end - start)
    }
}

impl SourceReader for CacheReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.cache.len as u64)
    }
}

#[test]
fn decodes_before_http_cache_finishes_and_seeks_to_an_unfetched_range() {
    let album = album();
    let bytes = std::fs::read(album.path("whole.wav")).unwrap();
    let len = bytes.len();
    let total_blocks = len.div_ceil(BLOCK);
    let server = RangeServer::start(bytes);

    let file = tempfile::NamedTempFile::new().unwrap();
    let cache = Arc::new(Cache {
        addr: server.addr,
        path: file.path().to_path_buf(),
        len,
        blocks: Mutex::new(vec![false; total_blocks]),
    });
    let source = CacheSource(Arc::clone(&cache));
    let mut decoder = SymphoniaDecoder::open(&source).unwrap();
    let mut pcm = Vec::new();
    assert!(decoder.decode(&mut pcm).unwrap());
    assert_eq!(max_error(&pcm, &album.reference[..pcm.len()]), 0.0);
    let before_seek = cache.fetched_blocks();
    assert!(before_seek > 0 && before_seek < total_blocks);

    let frame = album.reference.len() / CHANNELS - 1_500;
    decoder.seek(frame as u64).unwrap();
    assert!(decoder.decode(&mut pcm).unwrap());
    let start = frame * CHANNELS;
    assert_eq!(
        max_error(&pcm, &album.reference[start..start + pcm.len()]),
        0.0
    );
    let after_seek = cache.fetched_blocks();
    assert!(after_seek > before_seek && after_seek < total_blocks);
    println!(
        "Loopback HTTP cache: decoded with {before_seek}/{total_blocks} blocks, distant seek left only {after_seek}/{total_blocks} fetched"
    );
}
