use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{Decoder, Error, Result, Source, SymphoniaDecoder};

const BUCKETS: usize = 1500;
const MAGIC: &[u8] = b"PPWF\x01";
const WORK: Duration = Duration::from_millis(12);
const REST: Duration = Duration::from_millis(3);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaveformBucket {
    pub peak: u8,
    pub rms: u8,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Waveform {
    pub buckets: Vec<WaveformBucket>,
}

/// One low-priority, bounded analysis worker for this cache. Use the same cache
/// handle across players. Cached waveforms survive reopening the cache.
#[derive(Clone)]
pub struct WaveformCache {
    directory: Arc<Path>,
    send: mpsc::SyncSender<Job>,
    pending: Arc<Mutex<HashSet<PathBuf>>>,
    /// Off: `request` queues nothing, so no audio is decoded and no file is written.
    enabled: Arc<std::sync::atomic::AtomicBool>,
}

struct Job {
    path: PathBuf,
    source: Arc<dyn Source>,
}

impl WaveformCache {
    pub fn new(directory: impl AsRef<Path>) -> io::Result<Self> {
        let directory = directory.as_ref();
        fs::create_dir_all(directory)?;
        let (send, receive) = mpsc::sync_channel::<Job>(4);
        let pending = Arc::new(Mutex::new(HashSet::new()));
        let worker_pending = Arc::clone(&pending);
        thread::Builder::new()
            .name("pp-audio-waveform".into())
            .spawn(move || {
                // Only Linux applies this to one thread. On macOS it would slow the
                // whole process, audio included.
                #[cfg(target_os = "linux")]
                let _ = rustix::process::nice(10);
                while let Ok(job) = receive.recv() {
                    if !read_entry(&job.path).is_ok_and(|entry| entry.is_some())
                        && let Ok(waveform) = analyze(&*job.source)
                    {
                        let _ = waveform.save(&job.path);
                    }
                    worker_pending.lock().unwrap().remove(&job.path);
                }
            })?;
        Ok(Self {
            directory: Arc::from(directory),
            send,
            pending,
            enabled: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        })
    }

    /// Queue cached audio for analysis without waiting for the worker. A key
    /// should include the server and media revision if those can differ.
    pub fn request(&self, key: &str, source: Arc<dyn Source>) -> bool {
        if !self.enabled.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let path = self.path(key);
        let mut pending = self.pending.lock().unwrap();
        if !pending.insert(path.clone()) {
            return true;
        }
        if self
            .send
            .try_send(Job {
                path: path.clone(),
                source,
            })
            .is_err()
        {
            pending.remove(&path);
            return false;
        }
        true
    }

    /// Stop or resume analysis for every handle on this cache. Waveforms already saved stay
    /// readable; a job already running finishes.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn get(&self, key: &str) -> io::Result<Option<Waveform>> {
        read_entry(&self.path(key))
    }

    fn path(&self, key: &str) -> PathBuf {
        let hash = crate::cache::hash_key(key);
        self.directory.join(format!("{hash}.waveform"))
    }
}

fn read_entry(path: &Path) -> io::Result<Option<Waveform>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take((MAGIC.len() + 2 * BUCKETS + 1) as u64)
        .read_to_end(&mut bytes)?;
    let body = bytes
        .strip_prefix(MAGIC)
        .filter(|body| {
            !body.is_empty() && body.len() <= 2 * BUCKETS && body.len().is_multiple_of(2)
        })
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "invalid waveform cache entry")
        })?;
    let buckets = body
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[peak, rms]| WaveformBucket { peak, rms })
        .collect();
    Ok(Some(Waveform { buckets }))
}

impl Waveform {
    fn save(&self, path: &Path) -> io::Result<()> {
        let temporary = path.with_extension(format!("{:016x}.incoming", fastrand::u64(..)));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            let mut bytes = Vec::with_capacity(MAGIC.len() + self.buckets.len() * 2);
            bytes.extend_from_slice(MAGIC);
            bytes.extend(
                self.buckets
                    .iter()
                    .flat_map(|bucket| [bucket.peak, bucket.rms]),
            );
            file.write_all(&bytes)?;
            drop(file);
            crate::files::replace(&temporary, path)
        })();
        if result.is_err() {
            let _ = crate::files::remove(&temporary);
        }
        result
    }
}

#[derive(Clone, Copy, Default)]
struct Energy {
    samples: u64,
    peak: f32,
    square_sum: f64,
}

impl Energy {
    fn add(&mut self, pcm: &[f32]) {
        self.samples += pcm.len() as u64;
        for &sample in pcm {
            let sample = if sample.is_finite() { sample } else { 0.0 };
            self.peak = self.peak.max(sample.abs());
            self.square_sum += f64::from(sample) * f64::from(sample);
        }
    }

    fn combine(self, other: Self) -> Self {
        Self {
            samples: self.samples + other.samples,
            peak: self.peak.max(other.peak),
            square_sum: self.square_sum + other.square_sum,
        }
    }

    fn quantize(self) -> WaveformBucket {
        let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        WaveformBucket {
            peak: byte(f64::from(self.peak)),
            rms: byte((self.square_sum / self.samples as f64).sqrt()),
        }
    }
}

fn analyze(source: &dyn Source) -> Result<Waveform> {
    let mut decoder = SymphoniaDecoder::open_cached(source)?;
    let spec = decoder.spec();
    let rate = u64::from(spec.rate);
    // Known lengths establish uniform bucket widths up front. If the estimate
    // is short, fold adjacent buckets before adding more samples.
    let mut width = decoder
        .duration()
        .map_or(rate.div_ceil(5), |duration| {
            (duration.as_nanos() * u128::from(rate)).div_ceil(1_000_000_000 * BUCKETS as u128)
                as u64
        })
        .max(1);
    let mut pcm = Vec::new();
    let mut buckets = Vec::with_capacity(BUCKETS);
    let mut current = Energy::default();
    let mut used = 0;
    let mut slice = Instant::now();
    while decoder.decode(&mut pcm)? {
        if !pcm.len().is_multiple_of(spec.channels) {
            return Err(Error::FormatChanged);
        }
        let mut left = pcm.as_slice();
        while !left.is_empty() {
            if used == 0 && buckets.len() == BUCKETS {
                for i in 0..BUCKETS / 2 {
                    buckets[i] = Energy::combine(buckets[i * 2], buckets[i * 2 + 1]);
                }
                buckets.truncate(BUCKETS / 2);
                width *= 2;
            }
            let take = (width - used).min((left.len() / spec.channels) as u64);
            let (data, rest) = left.split_at(take as usize * spec.channels);
            current.add(data);
            left = rest;
            used += take;
            if used == width {
                buckets.push(std::mem::take(&mut current));
                used = 0;
            }
        }
        if slice.elapsed() >= WORK {
            thread::sleep(REST);
            slice = Instant::now();
        }
    }
    if current.samples != 0 {
        buckets.push(current);
    }
    if buckets.is_empty() {
        return Err(Error::NoTrack);
    }
    Ok(Waveform {
        buckets: buckets.into_iter().map(Energy::quantize).collect(),
    })
}
