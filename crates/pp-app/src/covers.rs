//! Account-scoped cover cache with bounded raster decoding.
use crate::App;
use crate::server::{Failure, blocking};
use image::{GenericImageView, ImageFormat, ImageReader, Limits, imageops::FilterType};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

pub const SIZE: u32 = 320;
const MAX_BYTES: usize = 12 * 1024 * 1024;
const MISSING_TTL: Duration = Duration::from_secs(300);
const MISSING_LIMIT: usize = 4096;

type Flight = tokio::sync::Mutex<HashMap<u32, Failure>>;

pub(crate) struct Cache {
    dir: PathBuf,
    fetches: Semaphore,
    decodes: Arc<Semaphore>,
    flights: Mutex<HashMap<PathBuf, Weak<Flight>>>,
    missing: Mutex<HashMap<PathBuf, (Instant, Failure)>>,
    rasters: Mutex<RasterCache>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TintState {
    revision: u64,
    ramp: TintRamp,
    strength: u8,
    enabled: bool,
    everywhere: bool,
}

fn raster_key(path: PathBuf, size: u32, state: Option<TintState>) -> (PathBuf, u32, u64, u8) {
    (
        path,
        size,
        state.map_or(0, |s| s.revision.saturating_add(1)),
        state.map_or(0, |s| s.strength),
    )
}

#[derive(Default)]
struct RasterCache {
    theme: Option<TintState>,
    images: HashMap<(PathBuf, u32, u64, u8), RgbaImage>,
    bytes: usize,
}

impl RasterCache {
    fn put(&mut self, key: (PathBuf, u32, u64, u8), image: RgbaImage) {
        const LIMIT: usize = 64 * 1024 * 1024;
        let size = image.pixels.len();
        if size > LIMIT {
            return;
        }
        if let Some(old) = self.images.remove(&key) {
            self.bytes -= old.pixels.len();
        }
        while self.bytes + size > LIMIT {
            let victim = self
                .images
                .keys()
                .find(|key| key.2 != 0)
                .or_else(|| self.images.keys().next())
                .cloned();
            let Some(victim) = victim else { break };
            if let Some(old) = self.images.remove(&victim) {
                self.bytes -= old.pixels.len();
            }
        }
        self.images.insert(key, image);
        self.bytes += size;
    }
}

pub struct Cover {
    pub bytes: Vec<u8>,
    pub path: PathBuf,
    pub mime: &'static str,
}

impl Cache {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.join("covers"),
            fetches: Semaphore::new(2),
            decodes: Arc::new(Semaphore::new(2)),
            flights: Mutex::default(),
            missing: Mutex::default(),
            rasters: Mutex::default(),
        }
    }

    pub fn set_theme(&self, payload: &crate::theme::ThemePayload) {
        let colour = |role| {
            let value = payload.role_argb(role).unwrap_or_default();
            [(value >> 16) as u8, (value >> 8) as u8, value as u8]
        };
        let state = TintState {
            revision: payload.rev,
            ramp: TintRamp {
                background: colour("surface"),
                accent: colour("primary"),
                foreground: colour("on-surface"),
            },
            strength: payload.settings.tint_strength,
            enabled: payload.settings.tint_artwork,
            everywhere: payload.settings.tint_everywhere,
        };
        let mut cache = self.rasters.lock().unwrap();
        if cache.theme.is_none_or(|old| state.revision >= old.revision) {
            cache.theme = Some(state);
        }
    }

    pub fn warm_tints(app: &App) {
        let state = app.core.covers.tint_state(false);
        let Some(state) = state else { return };
        let app = app.clone();
        app.clone().core.runtime.spawn(async move {
            let Ok(permit) = app.core.covers.decodes.clone().acquire_owned().await else {
                return;
            };
            if app.core.covers.tint_state(false) != Some(state) {
                return;
            }
            let _ = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let originals: Vec<_> = {
                    let rasters = app.core.covers.rasters.lock().unwrap();
                    rasters
                        .images
                        .iter()
                        .filter(|(key, _)| key.2 == 0)
                        .map(|(key, image)| (key.clone(), image.clone()))
                        .collect()
                };
                for (key, mut image) in originals {
                    if app.core.covers.tint_state(false) != Some(state) {
                        break;
                    }
                    tint(&mut image, state.ramp, state.strength);
                    let mut rasters = app.core.covers.rasters.lock().unwrap();
                    if rasters.theme != Some(state) {
                        break;
                    }
                    rasters.put(raster_key(key.0, key.1, Some(state)), image);
                }
            })
            .await;
        });
    }

    fn tint_state(&self, player: bool) -> Option<TintState> {
        self.rasters
            .lock()
            .unwrap()
            .theme
            .filter(|s| s.enabled && s.strength > 0 && (!player || s.everywhere))
    }

    fn flight(&self, key: &Path) -> Arc<Flight> {
        let mut flights = self.flights.lock().unwrap();
        if let Some(flight) = flights.get(key).and_then(Weak::upgrade) {
            return flight;
        }
        if flights.len() >= 256 {
            flights.retain(|_, flight| flight.strong_count() > 0);
        }
        let flight = Arc::new(Flight::default());
        flights.insert(key.to_owned(), Arc::downgrade(&flight));
        flight
    }

    fn missing(&self, key: &Path) -> Result<(), Failure> {
        let mut missing = self.missing.lock().unwrap();
        if let Some((until, failure)) = missing.get(key) {
            if *until > Instant::now() {
                return Err(failure.clone());
            }
            missing.remove(key);
        }
        Ok(())
    }

    fn remember_missing(&self, key: PathBuf, failure: &Failure) {
        let now = Instant::now();
        let mut missing = self.missing.lock().unwrap();
        if missing.len() >= MISSING_LIMIT {
            missing.retain(|_, (until, _)| *until > now);
            if missing.len() >= MISSING_LIMIT
                && let Some(oldest) = missing
                    .iter()
                    .min_by_key(|(_, (until, _))| *until)
                    .map(|(path, _)| path.clone())
            {
                missing.remove(&oldest);
            }
        }
        missing.insert(key, (now + MISSING_TTL, failure.clone()));
    }

    pub fn clear_missing(&self) {
        self.missing.lock().unwrap().clear();
        let mut rasters = self.rasters.lock().unwrap();
        rasters.images.clear();
        rasters.bytes = 0;
    }
}

impl Cache {
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub async fn decode_slot(&self, size: u32) -> Result<OwnedSemaphorePermit, Failure> {
        valid_size(size)?;
        self.decodes
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Failure::new("cover", "The image decoder stopped."))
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

pub(crate) fn usage(dir: &Path) -> (u64, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    entries
        .flatten()
        .filter_map(|entry| ours(&entry))
        .fold((0, 0), |(files, bytes), size| (files + 1, bytes + size))
}

/// Deletes cached covers one named file at a time. Never recursive, never a folder.
pub(crate) fn clear(dir: &Path) {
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

fn cache_path(dir: &Path, account: &str, cover_id: &str, size: u32) -> PathBuf {
    let mut digest = Sha256::new();
    digest.update(b"thumbnail-v1");
    digest.update(account.as_bytes());
    digest.update(size.to_be_bytes());
    digest.update(cover_id.as_bytes());
    dir.join(format!("{:x}", digest.finalize()))
}

pub(crate) async fn get(app: &App, cover_id: &str, size: u32) -> Result<Cover, Failure> {
    let account = app
        .core
        .accounts
        .id()
        .ok_or_else(|| Failure::new("signed-out", "Connect a music server first."))?;
    let cache = &app.core.covers;
    // The single flight is by account and art ID. A missing source applies to
    // every requested size, while valid thumbnails keep their own disk keys.
    let key = cache_path(&cache.dir, &account, cover_id, 0);
    let flight = cache.flight(&key);
    let mut failed = flight.lock().await;
    if let Some(failure) = failed.get(&size) {
        return Err(failure.clone());
    }
    let result = fetch(app, cover_id, size, account, key).await;
    if let Err(failure) = &result {
        // Share even transient errors with callers already waiting for the
        // same thumbnail. The weak entry cannot retain them after the flight.
        failed.insert(size, failure.clone());
    }
    result
}

async fn fetch(
    app: &App,
    cover_id: &str,
    size: u32,
    account: String,
    key: PathBuf,
) -> Result<Cover, Failure> {
    let accounts = &app.core.accounts;
    let cache = &app.core.covers;
    let path = cache_path(&cache.dir, &account, cover_id, size);
    let disk = path.clone();
    if let Some(cover) = blocking(move || Ok(disk_cover(&disk))).await? {
        return Ok(cover);
    }
    let _permit = cache
        .fetches
        .acquire()
        .await
        .map_err(|_| Failure::new("cover", "The cover cache stopped."))?;

    // Small track rows can reuse art the album page or transport already fetched.
    // Decode and store the bounded thumbnail off the UI thread, including offline.
    let larger = if size <= 48 {
        let paths =
            [96, 144, 256, SIZE, 1024].map(|edge| cache_path(&cache.dir, &account, cover_id, edge));
        blocking(move || Ok(paths.iter().find_map(|p| disk_cover(p).map(|c| c.bytes)))).await?
    } else {
        None
    };
    let fetched = larger.is_none();
    let bytes = if let Some(bytes) = larger {
        bytes
    } else if account == pp_library::local::SOURCE_ID {
        cache.missing(&key)?;
        let mirror = accounts.library.clone();
        let id = cover_id.to_owned();
        let found = blocking(move || Ok(mirror.reader()?.local_cover(&id)?)).await?;
        let Some(bytes) = found else {
            let failure = Failure::new("cover-missing", "This track has no cover image.");
            cache.remember_missing(key, &failure);
            return Err(failure);
        };
        bytes
    } else {
        // A missing network source must not hide a valid on-disk thumbnail
        // that can satisfy this request at another size.
        cache.missing(&key)?;
        let (current, client) = accounts.client().await?;
        if current != account {
            return Err(Failure::new("cover", "The music server changed."));
        }
        match client.get_cover_art(cover_id, size).await {
            Ok(bytes) if navidrome_placeholder(&bytes) => {
                let failure = Failure::new("cover-missing", "The server has no cover image.");
                cache.remember_missing(key, &failure);
                return Err(failure);
            }
            Ok(bytes) => bytes,
            Err(error) => {
                let missing = matches!(
                    &error,
                    pp_subsonic::Error::Server { code: 70 | 404, .. }
                        | pp_subsonic::Error::Protocol("expected cover art")
                );
                let failure = Failure::from(error);
                if missing {
                    cache.remember_missing(key, &failure);
                }
                return Err(failure);
            }
        }
    };
    let result = blocking(move || {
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
    .await;
    if let Err(failure) = &result
        && fetched
        && failure.code == "cover-invalid"
    {
        cache.remember_missing(key, failure);
    }
    result
}

fn mime_for_format(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Png => Some("image/png"),
        ImageFormat::Jpeg => Some("image/jpeg"),
        ImageFormat::WebP => Some("image/webp"),
        _ => None,
    }
}

fn invalid() -> Failure {
    Failure::new(
        "cover-invalid",
        "The server returned an unsupported cover image.",
    )
}

// The bundled Navidrome album and artist fallbacks are returned unchanged at
// every requested size. Match their bytes so small real covers still work.
fn navidrome_placeholder(bytes: &[u8]) -> bool {
    let expected = match bytes.len() {
        546 => "521259c652af6d43cb124876106258d93b6b6f7fbe7ad2c73e8345875afe4dcf",
        69_228 => "273a4dbd61dfbb0a12d5d8ffe780eb7a3d4d000bc9771c5411cc70ae4dfa8a1f",
        _ => return false,
    };
    format!("{:x}", Sha256::digest(bytes)) == expected
}

fn decode(bytes: &[u8]) -> Result<image::DynamicImage, Failure> {
    if bytes.len() > MAX_BYTES || mime(bytes).is_none() {
        return Err(invalid());
    }
    let format = image::guess_format(bytes).map_err(|_| invalid())?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|_| invalid())
}

// Bound cover dimensions even when the server ignores the requested size.
fn thumbnail(bytes: Vec<u8>, size: u32) -> Result<(Vec<u8>, &'static str), Failure> {
    let image = decode(&bytes)?;
    // Servers sometimes send a transparent tracking-sized raster for missing
    // art. Preserve small real covers and persist any other valid raster.
    if image.dimensions() == (1, 1) && image.get_pixel(0, 0).0[3] == 0 {
        return Err(invalid());
    }
    if image.width() <= size && image.height() <= size {
        let mime = mime(&bytes).ok_or_else(invalid)?;
        return Ok((bytes, mime));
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

/// Unpremultiplied sRGB RGBA8 pixels in row-major order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Three resolved theme colours, ordered by source luminance. For a light
/// theme the first stop is intentionally lighter than the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TintRamp {
    pub background: [u8; 3],
    pub accent: [u8; 3],
    pub foreground: [u8; 3],
}

/// Recolour unpremultiplied sRGB pixels in place. Alpha is preserved.
pub fn tint(image: &mut RgbaImage, ramp: TintRamp, strength: u8) {
    let strength = u32::from(strength.min(100));
    if strength == 0 {
        return;
    }
    // Rec. 709 relative luminance uses linear light. Decode sRGB once into a
    // table so a cover never pays for a power function per channel per pixel.
    static LINEAR: OnceLock<[f32; 256]> = OnceLock::new();
    let linear = LINEAR.get_or_init(|| {
        std::array::from_fn(|i| {
            let value = i as f32 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        let luminance = 0.2126 * linear[usize::from(pixel[0])]
            + 0.7152 * linear[usize::from(pixel[1])]
            + 0.0722 * linear[usize::from(pixel[2])];
        let (from, to, t) = if luminance <= 0.5 {
            (ramp.background, ramp.accent, luminance * 2.0)
        } else {
            (ramp.accent, ramp.foreground, (luminance - 0.5) * 2.0)
        };
        for channel in 0..3 {
            let mapped =
                (f32::from(from[channel]) * (1.0 - t) + f32::from(to[channel]) * t).round() as u32;
            pixel[channel] =
                ((u32::from(pixel[channel]) * (100 - strength) + mapped * strength + 50) / 100)
                    as u8;
        }
    }
}

fn valid_size(size: u32) -> Result<(), Failure> {
    if (1..=2048).contains(&size) {
        Ok(())
    } else {
        Err(Failure::new(
            "cover-size",
            "Choose an image size between 1 and 2048 pixels.",
        ))
    }
}

pub(crate) fn rgba(bytes: Vec<u8>, size: u32) -> Result<RgbaImage, Failure> {
    valid_size(size)?;
    let image = decode(&bytes)?;
    let image = if image.width() > size || image.height() > size {
        image.resize(size, size, FilterType::Triangle)
    } else {
        image
    }
    .into_rgba8();
    Ok(RgbaImage {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
    })
}

/// Prepare a bounded background raster from encoded cover art. Run on a worker thread.
pub fn blur_background(bytes: &[u8]) -> Result<RgbaImage, Failure> {
    let image = decode(bytes)?.resize(256, 256, FilterType::Triangle);
    let mut image = image
        .blur(14.0)
        .resize(512, 512, FilterType::Triangle)
        .into_rgba8();
    // Fine, stable grain breaks up the few visible levels left after the dark
    // scrim. Bake it into the uploaded texture once, never on animation frames.
    let mut noise = 0x89ab_cdef_u32;
    for pixel in image.pixels_mut() {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let delta = ((noise >> 29) as i16) - 4;
        for channel in &mut pixel.0[..3] {
            *channel = (i16::from(*channel) + delta).clamp(0, 255) as u8;
        }
    }
    Ok(RgbaImage {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
    })
}

impl crate::CoversApi<'_> {
    /// Return encoded raster bytes and MIME type from the account-scoped cache.
    /// Size caps the longest edge while preserving the aspect ratio.
    pub async fn bytes(&self, id: &str, size: u32) -> Result<Cover, Failure> {
        valid_size(size)?;
        get(self.0, id, size).await
    }

    /// Return a softly blurred cover for a native immersive background. The blur is
    /// computed away from the UI thread and the raster remains account-scoped.
    pub async fn blurred_rgba(&self, id: &str) -> Result<RgbaImage, Failure> {
        const SIZE: u32 = 256;
        let permit = self.0.core.covers.decode_slot(SIZE).await?;
        let cover = get(self.0, id, SIZE).await?;
        let state = self.0.core.covers.tint_state(true);
        blocking(move || {
            let _permit = permit;
            let mut image = blur_background(&cover.bytes)?;
            if let Some(state) = state {
                tint(&mut image, state.ramp, state.strength);
            }
            Ok(image)
        })
        .await
    }

    /// Offline shelves reuse any cached rendition without connecting to the server.
    pub async fn cached_rgba(
        &self,
        account: &str,
        id: &str,
        size: u32,
    ) -> Result<Option<RgbaImage>, Failure> {
        let cache = &self.0.core.covers;
        let paths = [size, 192, 256, SIZE, 144, 96, 48, 1024]
            .map(|edge| cache_path(&cache.dir, account, id, edge));
        valid_size(size)?;
        let cover = blocking(move || Ok(paths.iter().find_map(|path| disk_cover(path)))).await?;
        let Some(cover) = cover else { return Ok(None) };
        let path = cover.path;
        let source = Arc::new(cover.bytes);
        let original_key = raster_key(path.clone(), size, None);
        loop {
            let state = cache.tint_state(false);
            let key = raster_key(path.clone(), size, state);
            let (hit, original) = {
                let rasters = cache.rasters.lock().unwrap();
                (
                    rasters.images.get(&key).cloned(),
                    rasters.images.get(&original_key).cloned(),
                )
            };
            if let Some(image) = hit {
                if cache.tint_state(false) == state {
                    return Ok(Some(image));
                }
                continue;
            }
            let permit = cache.decode_slot(size).await?;
            let source = source.clone();
            let (original, result) = blocking(move || {
                let _permit = permit;
                let original = match original {
                    Some(image) => image,
                    None => rgba((*source).clone(), size)?,
                };
                let mut result = original.clone();
                if let Some(state) = state {
                    tint(&mut result, state.ramp, state.strength);
                }
                Ok((original, result))
            })
            .await?;
            {
                let mut rasters = cache.rasters.lock().unwrap();
                rasters.put(original_key.clone(), original);
                if state.is_some() {
                    rasters.put(key, result.clone());
                }
            }
            if cache.tint_state(false) == state {
                return Ok(Some(result));
            }
        }
    }

    /// Return a decoded cover for native image widgets.
    pub async fn rgba(&self, id: &str, size: u32) -> Result<RgbaImage, Failure> {
        self.rgba_for(id, size, false).await
    }

    /// Now Playing honours the grids-and-lists-only setting.
    pub async fn player_rgba(&self, id: &str, size: u32) -> Result<RgbaImage, Failure> {
        self.rgba_for(id, size, true).await
    }

    async fn rgba_for(&self, id: &str, size: u32, player: bool) -> Result<RgbaImage, Failure> {
        valid_size(size)?;
        let cache = &self.0.core.covers;
        let account = self
            .0
            .core
            .accounts
            .id()
            .ok_or_else(|| Failure::new("signed-out", "Connect a music server first."))?;
        let path = cache_path(&cache.dir, &account, id, size);
        let original_key = (path.clone(), size, 0, 0);
        loop {
            let state = cache.tint_state(player);
            let key = raster_key(path.clone(), size, state);
            let (hit, original) = {
                let rasters = cache.rasters.lock().unwrap();
                (
                    rasters.images.get(&key).cloned(),
                    rasters.images.get(&original_key).cloned(),
                )
            };
            if self.0.core.accounts.id().as_deref() != Some(account.as_str()) {
                return Err(Failure::new("cover", "The music server changed."));
            }
            if let Some(image) = hit {
                if cache.tint_state(player) == state {
                    return Ok(image);
                }
                continue;
            }
            let permit = cache.decode_slot(size).await?;
            let bytes = if original.is_none() {
                let cover = get(self.0, id, size).await?;
                if cover.path != path {
                    return Err(Failure::new("cover", "The music server changed."));
                }
                Some(cover.bytes)
            } else {
                None
            };
            let (original, result) = blocking(move || {
                let _permit = permit;
                let original = match original {
                    Some(image) => image,
                    None => rgba(bytes.expect("missing raster has source"), size)?,
                };
                let mut result = original.clone();
                if let Some(state) = state {
                    tint(&mut result, state.ramp, state.strength);
                }
                Ok((original, result))
            })
            .await?;
            {
                let mut rasters = cache.rasters.lock().unwrap();
                rasters.put(original_key.clone(), original);
                if state.is_some() {
                    rasters.put(key, result.clone());
                }
            }
            if self.0.core.accounts.id().as_deref() != Some(account.as_str()) {
                return Err(Failure::new("cover", "The music server changed."));
            }
            if cache.tint_state(player) == state {
                return Ok(result);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_maps_stops_and_preserves_alpha_and_original_at_zero() {
        let ramp = TintRamp {
            background: [240, 230, 220],
            accent: [120, 80, 40],
            foreground: [10, 20, 30],
        };
        let original = RgbaImage {
            width: 3,
            height: 1,
            pixels: vec![0, 0, 0, 7, 188, 188, 188, 128, 255, 255, 255, 255],
        };
        let mut zero = original.clone();
        tint(&mut zero, ramp, 0);
        assert_eq!(zero, original);
        let mut mapped = original.clone();
        tint(&mut mapped, ramp, 100);
        assert_eq!(&mapped.pixels[..4], &[240, 230, 220, 7]);
        assert!((i16::from(mapped.pixels[4]) - 120).abs() <= 1);
        assert_eq!(&mapped.pixels[8..], &[10, 20, 30, 255]);
        let mut half = original;
        tint(&mut half, ramp, 50);
        assert_eq!(&half.pixels[..4], &[120, 115, 110, 7]);
    }

    #[test]
    fn tint_uses_linear_rec709_luminance() {
        let ramp = TintRamp {
            background: [0; 3],
            accent: [128; 3],
            foreground: [255; 3],
        };
        let mut image = RgbaImage {
            width: 2,
            height: 1,
            pixels: vec![128, 128, 128, 255, 0, 255, 0, 255],
        };
        tint(&mut image, ramp, 100);
        assert_eq!(&image.pixels[..4], &[55, 55, 55, 255]);
        assert_eq!(&image.pixels[4..], &[183, 183, 183, 255]);
    }

    #[test]
    fn raster_cache_keys_include_revision_and_strength() {
        let mut cache = RasterCache::default();
        let source = PathBuf::from("account-cover");
        let original = RgbaImage {
            width: 1,
            height: 1,
            pixels: vec![1, 2, 3, 255],
        };
        let mut state = TintState {
            revision: 1,
            strength: 50,
            enabled: true,
            everywhere: true,
            ramp: TintRamp {
                background: [1; 3],
                accent: [2; 3],
                foreground: [3; 3],
            },
        };
        cache.put(raster_key(source.clone(), 48, None), original.clone());
        cache.put(
            raster_key(source.clone(), 48, Some(state)),
            original.clone(),
        );
        assert!(
            cache
                .images
                .contains_key(&raster_key(source.clone(), 48, Some(state)))
        );
        state.revision += 1;
        assert!(
            !cache
                .images
                .contains_key(&raster_key(source.clone(), 48, Some(state)))
        );
        state.revision -= 1;
        state.strength += 1;
        assert!(
            !cache
                .images
                .contains_key(&raster_key(source.clone(), 48, Some(state)))
        );
        assert_eq!(
            cache.images.get(&raster_key(source, 48, None)),
            Some(&original)
        );
    }

    #[tokio::test]
    async fn offline_cached_cover_reloads_for_new_theme_revision() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(
            dir.path(),
            &dir.path().join("cache"),
            tokio::runtime::Handle::current(),
            crate::BuildInfo::default(),
        )
        .unwrap();
        let cache = &app.core.covers;
        fs::create_dir_all(cache.dir()).unwrap();
        let image = image::RgbaImage::from_pixel(1, 1, image::Rgba([100, 120, 140, 200]));
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png).unwrap();
        fs::write(
            cache_path(cache.dir(), "account", "cover", 48),
            png.into_inner(),
        )
        .unwrap();
        let original = app
            .covers()
            .cached_rgba("account", "cover", 48)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(original.pixels, vec![100, 120, 140, 200]);
        let mut state = TintState {
            revision: 1,
            strength: 100,
            enabled: true,
            everywhere: true,
            ramp: TintRamp {
                background: [255, 0, 0],
                accent: [255, 0, 0],
                foreground: [255, 0, 0],
            },
        };
        cache.rasters.lock().unwrap().theme = Some(state);
        let red = app
            .covers()
            .cached_rgba("account", "cover", 48)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(red.pixels, vec![255, 0, 0, 200]);
        state.revision += 1;
        state.ramp = TintRamp {
            background: [0, 0, 255],
            accent: [0, 0, 255],
            foreground: [0, 0, 255],
        };
        cache.rasters.lock().unwrap().theme = Some(state);
        let blue = app
            .covers()
            .cached_rgba("account", "cover", 48)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(blue.pixels, vec![0, 0, 255, 200]);
        state.strength = 0;
        cache.rasters.lock().unwrap().theme = Some(state);
        assert_eq!(
            app.covers()
                .cached_rgba("account", "cover", 48)
                .await
                .unwrap(),
            Some(original)
        );
    }

    #[test]
    fn grid_only_scope_leaves_player_and_blur_untinted() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::new(directory.path());
        cache.rasters.lock().unwrap().theme = Some(TintState {
            revision: 1,
            strength: 100,
            enabled: true,
            everywhere: false,
            ramp: TintRamp {
                background: [0; 3],
                accent: [128; 3],
                foreground: [255; 3],
            },
        });
        assert!(cache.tint_state(false).is_some());
        assert!(cache.tint_state(true).is_none());
    }

    #[test]
    fn negative_entries_are_account_scoped_and_expire() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path());
        let first = cache_path(cache.dir(), "a", "shared-id", 0);
        let other = cache_path(cache.dir(), "b", "shared-id", 0);
        let failure = Failure::new("cover-missing", "No cover");
        {
            let flight = cache.flight(&first);
            assert!(Arc::ptr_eq(&flight, &cache.flight(&first)));
            assert!(!Arc::ptr_eq(&flight, &cache.flight(&other)));
        }
        assert!(
            cache
                .flights
                .lock()
                .unwrap()
                .get(&first)
                .unwrap()
                .upgrade()
                .is_none()
        );
        cache.remember_missing(first.clone(), &failure);
        assert_eq!(cache.missing(&first).unwrap_err().code, failure.code);
        assert!(cache.missing(&other).is_ok());
        cache
            .missing
            .lock()
            .unwrap()
            .insert(first.clone(), (Instant::now(), failure));
        assert!(cache.missing(&first).is_ok());
    }

    #[test]
    fn transparent_placeholder_is_negative_but_a_small_cover_survives() {
        let encode = |alpha| {
            let raster = image::RgbaImage::from_pixel(1, 1, image::Rgba([16, 32, 64, alpha]));
            let mut result = Cursor::new(Vec::new());
            raster.write_to(&mut result, ImageFormat::Png).unwrap();
            result.into_inner()
        };
        assert_eq!(thumbnail(encode(0), 48).unwrap_err().code, "cover-invalid");
        assert!(thumbnail(encode(255), 48).is_ok());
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
    fn blurred_background_keeps_aspect_and_softens_edges() {
        let mut image = image::RgbaImage::from_pixel(100, 50, image::Rgba([0, 0, 0, 255]));
        for x in 50..100 {
            for y in 0..50 {
                image.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let mut source = Cursor::new(Vec::new());
        image.write_to(&mut source, ImageFormat::Png).unwrap();
        let result = blur_background(source.get_ref()).unwrap();
        assert_eq!((result.width, result.height), (512, 256));
        let edge = result.pixels[((128 * result.width + 256) * 4) as usize];
        assert!(edge > 0 && edge < 255);
    }

    #[test]
    fn native_rgba_preserves_aspect_and_alpha() {
        let image = image::RgbaImage::from_pixel(80, 40, image::Rgba([16, 32, 64, 127]));
        let mut source = Cursor::new(Vec::new());
        image.write_to(&mut source, ImageFormat::Png).unwrap();
        let resized = rgba(source.into_inner(), 20).unwrap();
        assert_eq!((resized.width, resized.height), (20, 10));
        assert_eq!(resized.pixels.len(), 20 * 10 * 4);
        assert_eq!(&resized.pixels[..4], &[16, 32, 64, 127]);
        assert!(rgba(Vec::new(), 0).is_err());
        assert!(decode(b"<svg/>").is_err());
    }
}
