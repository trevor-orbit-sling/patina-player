//! Cover bytes stay on the Rust side. The webview receives only passive raster image responses.
use crate::server::{Accounts, Failure, blocking};
use image::{ImageFormat, ImageReader, Limits, imageops::FilterType};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Write},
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
            fetches: Arc::new(Semaphore::new(2)),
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
    // Version the key so older, potentially full-sized cached files are not reused.
    digest.update(b"thumbnail-v1");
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
    blocking(move || {
        let (bytes, mime) = thumbnail(bytes, size)?;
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

fn mime_for_format(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("image/png"),
        ImageFormat::Jpeg => Some("image/jpeg"),
        ImageFormat::WebP => Some("image/webp"),
        _ => None,
    }
}

// Even servers that ignore the Subsonic size parameter must not send full-resolution
// images to WebKit. Keep a strict decode budget and cache the resized result on disk.
fn thumbnail(bytes: Vec<u8>, size: u32) -> Result<(Vec<u8>, &'static str), Failure> {
    let invalid = || Failure::new("cover", "The server returned an unsupported cover image.");
    if bytes.len() > MAX_BYTES || mime(&bytes).is_none() {
        return Err(invalid());
    }
    let format = image::guess_format(&bytes).map_err(|_| invalid())?;
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| invalid())?;
    if image.width() <= size && image.height() <= size {
        return Ok((bytes, mime_for_format(format).ok_or_else(invalid)?));
    }
    let output_format = if image.color().has_alpha() {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    let image = image.resize(size, size, FilterType::Triangle);
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, output_format)
        .map_err(|_| invalid())?;
    Ok((
        output.into_inner(),
        mime_for_format(output_format).ok_or_else(invalid)?,
    ))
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
        .header("Cache-Control", "no-store")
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
    fn cover_responses_are_not_reused_across_accounts() {
        let response = image_response("image/png", Vec::new());
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    #[test]
    fn oversized_images_are_resized_and_small_images_are_preserved() {
        let image = image::DynamicImage::new_rgba8(800, 400);
        let mut source = Cursor::new(Vec::new());
        image.write_to(&mut source, ImageFormat::Png).unwrap();
        let source = source.into_inner();
        let (resized, kind) = thumbnail(source.clone(), 160).unwrap();
        assert_eq!(kind, "image/png");
        let decoded = image::load_from_memory(&resized).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (160, 80));
        assert_eq!(thumbnail(source.clone(), 1024).unwrap().0, source);
        assert!(thumbnail(vec![0; MAX_BYTES + 1], 160).is_err());
    }

    #[test]
    fn only_passive_raster_images_and_bounded_encoded_ids() {
        assert_eq!(mime(demo_image("blue").unwrap()), Some("image/png"));
        assert_eq!(mime(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        assert_eq!(decode_id("612f23").as_deref(), Some("a/#"));
        assert!(decode_id("../file").is_none());
        assert!(decode_id(&"aa".repeat(1025)).is_none());
    }
}
