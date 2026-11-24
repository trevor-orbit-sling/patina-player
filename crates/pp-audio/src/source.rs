use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::WaveformCache;

/// Opens independent readers at byte zero for playback, prefetch and seek.
///
/// A growing cache can schedule missing byte ranges when read. Its reader must wait
/// for the requested data (or return a terminal I/O error), since returning zero
/// for a nonempty read signals permanent EOF to the demuxer. Use bounded waits
/// and propagate download failures to all readers.
pub trait Source: Send + Sync {
    fn open(&self) -> io::Result<Box<dyn SourceReader>>;

    fn extension(&self) -> Option<&str> {
        None
    }

    /// Open independently readable, fully cached media for low-priority analysis.
    /// Return an error without issuing a network request when data is missing.
    fn open_cached(&self) -> io::Result<Box<dyn SourceReader>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Give a small, partially cached source a chance to finish in the waveform worker.
    fn finish_waveform_input(&self) -> io::Result<()> {
        Ok(())
    }

    /// Default waveform destination and stable media key for this source.
    fn waveform_target(&self) -> Option<(&WaveformCache, &str)> {
        None
    }

    /// Schedule open and decoding on background workers for slow sources.
    fn background_io(&self) -> bool {
        false
    }
}

pub trait SourceReader: Read + Seek + Send + Sync {
    fn is_seekable(&self) -> bool;

    /// Total object length, when known. A cache reports the eventual length,
    /// never the bytes fetched so far. Use None if reading the tail should wait
    /// until the total size is known.
    fn byte_len(&self) -> Option<u64>;
}

#[derive(Clone, Debug)]
pub struct LocalFile(PathBuf);

impl LocalFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Source for LocalFile {
    fn open(&self) -> io::Result<Box<dyn SourceReader>> {
        let file = File::open(&self.0)?;
        let len = file.metadata()?.len();
        Ok(Box::new(FileReader { file, len }))
    }

    fn extension(&self) -> Option<&str> {
        self.0.extension()?.to_str()
    }

    fn open_cached(&self) -> io::Result<Box<dyn SourceReader>> {
        self.open()
    }
}

struct FileReader {
    file: File,
    len: u64,
}

impl Read for FileReader {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        self.file.read(dst)
    }
}

impl Seek for FileReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

impl SourceReader for FileReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

pub(crate) struct MediaReader(pub Box<dyn SourceReader>);

impl Read for MediaReader {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        self.0.read(dst)
    }
}

impl Seek for MediaReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.0.seek(position)
    }
}

impl symphonia::core::io::MediaSource for MediaReader {
    fn is_seekable(&self) -> bool {
        self.0.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.0.byte_len()
    }
}
