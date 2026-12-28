//! Cache file operations that differ on Windows, where a virus scanner or indexer can
//! briefly hold a new file open without allowing it to be renamed or deleted.
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

/// Open for reading with permission to update the modification time. Unix allows the
/// file's owner to do that through any handle. Windows needs the access requested, and
/// asking for attributes only does not conflict with other readers.
pub(crate) fn open_touchable(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const GENERIC_READ: u32 = 0x8000_0000;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x0100;
        options.access_mode(GENERIC_READ | FILE_WRITE_ATTRIBUTES);
    }
    options.open(path)
}

/// Move a closed file into place, replacing any existing one.
pub(crate) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    retry(|| fs::rename(from, to))
}

/// Delete a file. One that is already gone counts as deleted.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    match retry(|| fs::remove_file(path)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Another program holds the file. Never true outside Windows.
pub(crate) fn is_busy(error: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

fn retry(operation: impl Fn() -> io::Result<()>) -> io::Result<()> {
    for delay in [1, 4, 16, 64] {
        match operation() {
            Err(error) if is_busy(&error) => thread::sleep(Duration::from_millis(delay)),
            result => return result,
        }
    }
    operation()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_entries_can_be_touched_replaced_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let (new, entry) = (dir.path().join("new"), dir.path().join("entry"));
        fs::write(&entry, "old").unwrap();
        let reader = open_touchable(&entry).unwrap();
        let time = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        reader.set_modified(time).unwrap();
        assert_eq!(fs::metadata(&entry).unwrap().modified().unwrap(), time);

        fs::write(&new, "new").unwrap();
        replace(&new, &entry).unwrap();
        assert_eq!(fs::read(&entry).unwrap(), b"new");
        let _reader = File::open(&entry).unwrap();
        remove(&entry).unwrap();
        remove(&entry).unwrap();
        assert!(!entry.exists());
    }
}
