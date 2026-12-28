//! Paths as stored in the library. On Unix these are the file name's own bytes. On
//! Windows they are UTF-8, or WTF-8 for the rare name with unpaired surrogates, so
//! every name survives a round trip and byte order still groups a folder's contents.
use std::{
    borrow::Cow,
    path::{MAIN_SEPARATOR, Path, PathBuf},
};

/// Folders that the system keeps at the top of a drive. They hold deleted files or
/// refuse access, either of which would spoil a scan of the whole drive.
const SYSTEM_DIRS: &[&str] = if cfg!(windows) {
    &["$RECYCLE.BIN", "System Volume Information"]
} else if cfg!(target_os = "macos") {
    &[
        ".Trashes",
        ".Spotlight-V100",
        ".fseventsd",
        ".TemporaryItems",
        ".DocumentRevisions-V100",
    ]
} else {
    &[]
};

pub(super) fn in_system_dir(root: &Path, path: &Path) -> bool {
    in_top_dir(root, path, SYSTEM_DIRS)
}

fn in_top_dir(root: &Path, path: &Path, names: &[&str]) -> bool {
    path.strip_prefix(root)
        .ok()
        .and_then(|path| path.components().next()?.as_os_str().to_str())
        .is_some_and(|top| names.iter().any(|name| top.eq_ignore_ascii_case(name)))
}

/// The byte range holding everything below a directory: from the first value up to,
/// but not including, the second.
pub(super) fn descendants(directory: &Path) -> (Vec<u8>, Vec<u8>) {
    let separator = MAIN_SEPARATOR as u8;
    let mut lower = bytes(directory).into_owned();
    // A file system or drive root already ends in one.
    if lower.last() != Some(&separator) {
        lower.push(separator);
    }
    let mut upper = lower.clone();
    *upper.last_mut().expect("path prefix ends in a separator") = separator + 1;
    (lower, upper)
}

#[cfg(unix)]
pub(super) fn bytes(path: &Path) -> Cow<'_, [u8]> {
    use std::os::unix::ffi::OsStrExt;
    Cow::Borrowed(path.as_os_str().as_bytes())
}

#[cfg(unix)]
pub(super) fn path(raw: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(raw).into()
}

#[cfg(windows)]
pub(super) fn bytes(path: &Path) -> Cow<'_, [u8]> {
    use std::os::windows::ffi::OsStrExt;
    match path.to_str() {
        Some(text) => Cow::Borrowed(text.as_bytes()),
        None => Cow::Owned(wtf8::encode(path.as_os_str().encode_wide())),
    }
}

#[cfg(windows)]
pub(super) fn path(raw: Vec<u8>) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    match String::from_utf8(raw) {
        Ok(text) => text.into(),
        Err(error) => std::ffi::OsString::from_wide(&wtf8::decode(error.as_bytes())).into(),
    }
}

/// UTF-8 extended with three-byte forms for unpaired surrogates.
#[cfg(any(windows, test))]
mod wtf8 {
    pub fn encode(units: impl IntoIterator<Item = u16>) -> Vec<u8> {
        let mut raw = Vec::new();
        for unit in char::decode_utf16(units) {
            match unit {
                Ok(char) => raw.extend_from_slice(char.encode_utf8(&mut [0; 4]).as_bytes()),
                Err(error) => {
                    let unit = error.unpaired_surrogate();
                    let low = |bits: u16| 0x80 | (bits & 0x3F) as u8;
                    raw.extend([0xED, low(unit >> 6), low(unit)]);
                }
            }
        }
        raw
    }

    pub fn decode(mut raw: &[u8]) -> Vec<u16> {
        let mut units = Vec::with_capacity(raw.len());
        while !raw.is_empty() {
            let valid = match str::from_utf8(raw) {
                Ok(text) => text,
                Err(error) => str::from_utf8(&raw[..error.valid_up_to()]).unwrap_or_default(),
            };
            units.extend(valid.encode_utf16());
            raw = &raw[valid.len()..];
            match raw {
                [0xED, high @ 0xA0..=0xBF, low @ 0x80..=0xBF, rest @ ..] => {
                    units.push(0xD000 | u16::from(high & 0x3F) << 6 | u16::from(low & 0x3F));
                    raw = rest;
                }
                [_, rest @ ..] => {
                    units.push(0xFFFD);
                    raw = rest;
                }
                [] => (),
            }
        }
        units
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_paths_round_trip() {
        let text = Path::new("Björk").join("測試 🎵.flac");
        assert_eq!(*bytes(&text), *text.to_str().unwrap().as_bytes());
        assert_eq!(path(bytes(&text).into_owned()), text);

        #[cfg(unix)]
        let odd = {
            use std::os::unix::ffi::OsStringExt;
            PathBuf::from(std::ffi::OsString::from_vec(
                b"/music/\xff\xed\xa0\x80.mp3".into(),
            ))
        };
        #[cfg(windows)]
        let odd = {
            use std::os::windows::ffi::OsStringExt;
            let name: Vec<_> = "C:\\Music\\"
                .encode_utf16()
                .chain([0xD800, 0x41, 0xDC00])
                .collect();
            PathBuf::from(std::ffi::OsString::from_wide(&name))
        };
        assert!(odd.to_str().is_none());
        assert_eq!(path(bytes(&odd).into_owned()), odd);
    }

    #[test]
    fn wtf8_keeps_unpaired_surrogates() {
        for units in [
            vec![0xD800],
            vec![0xDFFF, 0xD800, 0x41],
            vec![0x41, 0xDBFF, 0x6E2C, 0xD83C, 0xDFB5, 0xDC00],
        ] {
            assert_eq!(wtf8::decode(&wtf8::encode(units.clone())), units);
        }
        assert_eq!(wtf8::encode([0xD800]), [0xED, 0xA0, 0x80]);
        assert_eq!(wtf8::encode("é🎵".encode_utf16()), "é🎵".as_bytes());
        assert_eq!(wtf8::decode(b"a\xffb"), [0x61, 0xFFFD, 0x62]);
    }

    #[test]
    fn descendants_exclude_the_folder_and_its_siblings() {
        let root = Path::new("music");
        let (lower, upper) = descendants(root);
        let inside = |path: &Path| {
            let raw = bytes(path);
            *raw >= *lower && *raw < *upper
        };
        assert!(inside(&root.join("a.mp3")));
        assert!(inside(&root.join("測試").join("a.mp3")));
        for outside in ["music", "music2", "music-old", "music.mp3", "musi"] {
            assert!(!inside(Path::new(outside)), "{outside}");
        }
        let drive = Path::new(if cfg!(windows) { "D:\\" } else { "/" });
        assert_eq!(descendants(drive).0, *bytes(drive));
    }

    #[test]
    fn system_folders_only_count_at_the_top() {
        let root = Path::new("drive");
        let names = &["$RECYCLE.BIN"];
        assert!(in_top_dir(root, &root.join("$Recycle.Bin"), names));
        assert!(in_top_dir(
            root,
            &root.join("$RECYCLE.BIN").join("a.mp3"),
            names
        ));
        assert!(!in_top_dir(root, root, names));
        assert!(!in_top_dir(
            root,
            &root.join("Album").join("$RECYCLE.BIN"),
            names
        ));
        assert_eq!(SYSTEM_DIRS.is_empty(), cfg!(target_os = "linux"));
    }
}
