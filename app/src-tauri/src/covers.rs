//! Cover bytes stay on the Rust side. The webview receives only passive raster image responses.
use crate::server::{Accounts, Failure, blocking};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{AppHandle, Manager, UriSchemeContext, UriSchemeResponder, Wry, http};
use tokio::sync::Semaphore;

pub const SCHEME: &str = "patina-cover";
pub const SIZE: u32 = 320;
const MAX_BYTES: usize = 12 * 1024 * 1024;

pub struct Cache {
    dir: PathBuf,
    fetches: Arc<Semaphore>,
}

pub struct Cover {
    pub bytes: Vec<u8>,
    pub path: PathBuf,
    mime: &'static str,
}

impl Cache {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.join("covers"),
            fetches: Arc::new(Semaphore::new(8)),
        }
    }
}

impl Cache {
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// A cached cover is a regular file, directly in the cover folder, named by 64 lowercase hex digits.
/// Anything else in there was not put there by this cache and is never counted or deleted.
fn ours(entry: &fs::DirEntry) -> Option<u64> {
    let name = entry.file_name();
    let name = name.to_str()?;
    if name.len() != 64 || !name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    // `DirEntry::metadata` does not follow symlinks, so a link is not mistaken for a file.
    let meta = entry.metadata().ok()?;
    meta.is_file().then_some(meta.len())
}

pub fn usage(dir: &Path) -> (u64, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    entries
        .flatten()
        .filter_map(|entry| ours(&entry))
        .fold((0, 0), |(files, bytes), size| (files + 1, bytes + size))
}

/// Deletes cached covers one named file at a time. Never recursive, never a folder.
pub fn clear(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if ours(&entry).is_some() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn mime(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', 13, 10, 26, 10, ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

fn disk_cover(path: &Path) -> Option<Cover> {
    let bytes = fs::read(path).ok()?;
    let mime = mime(&bytes)?;
    Some(Cover {
        bytes,
        path: path.to_owned(),
        mime,
    })
}

pub async fn get(app: &AppHandle, cover_id: &str, size: u32) -> Result<Cover, Failure> {
    let accounts = app.state::<Accounts>();
    let account = accounts
        .id()
        .ok_or_else(|| Failure::new("signed-out", "Connect a music server first."))?;
    let cache = app.state::<Cache>();
    let mut digest = Sha256::new();
    digest.update(account.as_bytes());
    digest.update(size.to_be_bytes());
    digest.update(cover_id.as_bytes());
    let path = cache.dir.join(format!("{:x}", digest.finalize()));
    let fetches = cache.fetches.clone();
    let _permit = fetches
        .acquire_owned()
        .await
        .map_err(|_| Failure::new("cover", "The cover cache stopped."))?;
    let disk = path.clone();
    if let Some(cover) = blocking(move || Ok(disk_cover(&disk))).await? {
        return Ok(cover);
    }

    let (current, client) = accounts.client().await?;
    if current != account {
        return Err(Failure::new("cover", "The music server changed."));
    }
    let bytes = client.get_cover_art(cover_id, size).await?;
    let mime = mime(&bytes)
        .filter(|_| bytes.len() <= MAX_BYTES)
        .ok_or_else(|| Failure::new("cover", "The server returned an unsupported cover image."))?;
    blocking(move || {
        let write = || -> std::io::Result<()> {
            let dir = path.parent().expect("cover cache directory");
            fs::create_dir_all(dir)?;
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(&bytes)?;
            file.persist(&path)?;
            Ok(())
        };
        write().map_err(|_| Failure::new("cover", "Could not cache the cover image."))?;
        Ok(Cover { bytes, path, mime })
    })
    .await
}

fn decode_id(hex: &str) -> Option<String> {
    if hex.is_empty() || hex.len() > 2048 || !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = hex
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let digit = |c: u8| char::from(c).to_digit(16).map(|n| n as u8);
            Some(digit(pair[0])? << 4 | digit(pair[1])?)
        })
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}

pub fn protocol(
    ctx: UriSchemeContext<'_, Wry>,
    request: http::Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let uri = request.uri();
    let parts = uri
        .path()
        .trim_start_matches('/')
        .split('/')
        .collect::<Vec<_>>();
    let route = match parts.as_slice() {
        ["art", size, id] if request.method() == http::Method::GET => size
            .parse::<u32>()
            .ok()
            .filter(|size| matches!(*size, 96 | 160 | SIZE | 640 | 1024))
            .zip(decode_id(id)),
        _ => None,
    };
    if let ["mock", id] = parts.as_slice()
        && request.method() == http::Method::GET
        && let Some(bytes) = demo_image(id)
    {
        responder.respond(image_response("image/png", bytes.to_vec()));
        return;
    }
    tauri::async_runtime::spawn(async move {
        if let Some((size, id)) = route
            && let Ok(cover) = get(&app, &id, size).await
        {
            responder.respond(image_response(cover.mime, cover.bytes));
        } else {
            responder.respond(
                http::Response::builder()
                    .status(404)
                    .body(Vec::new())
                    .expect("static response"),
            );
        }
    });
}

fn image_response(mime: &'static str, bytes: Vec<u8>) -> http::Response<Vec<u8>> {
    http::Response::builder()
        .header("Content-Type", mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "private, max-age=3600")
        .body(bytes)
        .expect("static headers")
}

fn demo_image(id: &str) -> Option<&'static [u8]> {
    macro_rules! images {
        ($($name:literal),+ $(,)?) => {
            match id {
                $($name => Some(include_bytes!(concat!("../../src/lib/api/mock/covers/", $name, ".png"))),)+
                _ => None,
            }
        };
    }
    images!(
        "agaetis",
        "blue",
        "dummy",
        "eden",
        "green",
        "heaven",
        "idler",
        "illinois",
        "kind",
        "knives",
        "lamp",
        "melody",
        "mezzanine",
        "mhtrtc",
        "nothing",
        "plantasia",
        "promises",
        "satchidananda",
        "saw",
        "untrue",
        "vespertine"
    )
}

#[tauri::command]
pub async fn cover_bytes(
    app: AppHandle,
    cover_id: String,
) -> Result<tauri::ipc::Response, Failure> {
    Ok(tauri::ipc::Response::new(
        get(&app, &cover_id, SIZE).await?.bytes,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_passive_raster_images_and_bounded_encoded_ids() {
        assert_eq!(mime(demo_image("blue").unwrap()), Some("image/png"));
        assert_eq!(mime(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        assert_eq!(decode_id("612f23").as_deref(), Some("a/#"));
        assert!(decode_id("../file").is_none());
        assert!(decode_id(&"aa".repeat(1025)).is_none());
    }
}
