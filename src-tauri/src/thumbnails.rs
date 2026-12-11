//! Thumbnail generation and on-disk cache.
//!
//! Strategy, in order:
//! 1. ask the device for a pre-rendered thumbnail (WPD/MTP provides one),
//! 2. otherwise download the original to the staging area (only for the item
//!    being viewed) and render a local thumbnail,
//! 3. decode with the Windows Shell thumbnail provider first (handles HEIC,
//!    RAW and video when the matching Windows codec is installed) and with the
//!    pure-Rust `image` decoder as a fallback,
//! 4. store a small JPEG in the cache keyed by media id + requested size.
//!
//! Originals are never modified. Temporary downloads are removed in all paths.

use crate::db::Db;
use crate::devices::{CancelToken, MediaBackend, ProgressFn};
use crate::errors::{AppError, AppResult};
use crate::metadata;
use crate::paths::AppPaths;
use image::{DynamicImage, RgbaImage};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

pub const DEFAULT_SIZE: u32 = 512;
/// At most this many originals are downloaded/decoded at once. The frontend may
/// display hundreds of tiles but thumbnails are requested lazily by the grid.
const THUMBNAIL_CONCURRENCY: usize = 3;

pub struct ThumbnailService {
    db: Arc<Db>,
    paths: Arc<AppPaths>,
    gate: Arc<Semaphore>,
    inflight: Mutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>,
}

struct InflightGuard<'a> {
    inflight: &'a Mutex<HashMap<PathBuf, Arc<AsyncMutex<()>>>>,
    key: PathBuf,
}

impl Drop for InflightGuard<'_> {
    fn drop(&mut self) {
        self.inflight.lock().remove(&self.key);
    }
}

impl ThumbnailService {
    pub fn new(db: Arc<Db>, paths: Arc<AppPaths>) -> Arc<Self> {
        Arc::new(Self {
            db,
            paths,
            gate: Arc::new(Semaphore::new(THUMBNAIL_CONCURRENCY)),
            inflight: Mutex::new(HashMap::new()),
        })
    }

    pub fn cached(&self, media_id: &str, size: u32) -> Option<PathBuf> {
        let path = self.paths.thumbnail_path(media_id, size);
        path.is_file().then_some(path)
    }

    /// Keep the on-disk thumbnail cache under `max_bytes` by evicting the least
    /// recently written files first. Returns the number of files removed.
    pub fn trim_to_bytes(&self, max_bytes: u64) -> u64 {
        let Ok(buckets) = std::fs::read_dir(&self.paths.thumbnails_dir) else {
            return 0;
        };
        let mut entries: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let mut total = 0u64;
        for bucket in buckets.flatten() {
            let path = bucket.path();
            if path.is_dir() {
                let Ok(files) = std::fs::read_dir(&path) else {
                    continue;
                };
                for file in files.flatten() {
                    let Ok(meta) = file.metadata() else { continue };
                    if !meta.is_file() {
                        continue;
                    }
                    entries.push((
                        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                        meta.len(),
                        file.path(),
                    ));
                    total += meta.len();
                }
            } else if let Ok(meta) = bucket.metadata() {
                if meta.is_file() {
                    entries.push((
                        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                        meta.len(),
                        path,
                    ));
                    total += meta.len();
                }
            }
        }
        if total <= max_bytes {
            return 0;
        }
        entries.sort_by_key(|(modified, _, _)| *modified);
        let mut removed = 0u64;
        for (_, size, path) in entries {
            if total <= max_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
                removed += 1;
            }
        }
        removed
    }

    /// Returns the cached thumbnail path, generating it if necessary. Concurrent
    /// requests for the same media/size share one generation task.
    pub async fn ensure(
        &self,
        backend: Arc<dyn MediaBackend>,
        media_id: &str,
        object_id: &str,
        name: &str,
        size: u32,
    ) -> AppResult<PathBuf> {
        let size = size.clamp(64, 1024);
        let target = self.paths.thumbnail_path(media_id, size);
        if target.is_file() {
            return Ok(target);
        }
        let lock = {
            let mut inflight = self.inflight.lock();
            inflight
                .entry(target.clone())
                .or_insert_with(|| Arc::new(AsyncMutex::new(())))
                .clone()
        };
        let guard = lock.lock().await;
        let _cleanup = InflightGuard {
            inflight: &self.inflight,
            key: target.clone(),
        };
        if target.is_file() {
            drop(guard);
            return Ok(target);
        }
        let permit = self
            .gate
            .acquire()
            .await
            .map_err(|_| AppError::internal("Thumbnail queue was closed"))?;
        let result = self
            .ensure_inner(backend, media_id, object_id, name, size, target)
            .await;
        drop(permit);
        result
    }

    async fn ensure_inner(
        &self,
        backend: Arc<dyn MediaBackend>,
        media_id: &str,
        object_id: &str,
        name: &str,
        size: u32,
        target: PathBuf,
    ) -> AppResult<PathBuf> {
        if target.is_file() {
            return Ok(target);
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // 1. Device-provided thumbnail, when available.
        if let Ok(Some(bytes)) = backend.device_thumbnail(object_id).await {
            if !bytes.is_empty() {
                if let Ok(jpeg) =
                    tokio::task::spawn_blocking(move || generate_from_bytes(&bytes, size))
                        .await
                        .unwrap_or_else(|e| Err(AppError::internal(e.to_string())))
                {
                    write_atomic(&target, &jpeg)?;
                    return Ok(target);
                }
            }
        }

        // 2. Download the original to a private staging file.
        let temp = self
            .paths
            .staging_dir
            .join(format!("thumb-{}.bin", crate::util::new_id()));
        if let Some(parent) = temp.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let progress: ProgressFn = Arc::new(|_| ());
        let download = backend
            .download(object_id, &temp, progress, CancelToken::new())
            .await;
        if let Err(err) = download {
            let _ = std::fs::remove_file(&temp);
            return Err(err);
        }

        let temp_for_task = temp.clone();
        let media_id_owned = media_id.to_string();
        let name_owned = name.to_string();
        let result = tokio::task::spawn_blocking(move || {
            let parsed = metadata::read_file(&temp_for_task);
            let jpeg = generate_from_file(&temp_for_task, size)?;
            Ok::<_, AppError>((parsed, jpeg))
        })
        .await;

        // Always remove the temporary original, even if decoding failed.
        let _ = std::fs::remove_file(&temp);

        let (parsed, jpeg) = match result {
            Ok(Ok(value)) => value,
            Ok(Err(err)) => return Err(err),
            Err(err) => return Err(AppError::internal(format!("Thumbnail task failed: {err}"))),
        };

        write_atomic(&target, &jpeg)?;
        self.record_metadata(&media_id_owned, &name_owned, &parsed);
        Ok(target)
    }

    /// Persist metadata discovered while rendering a thumbnail. Failures here
    /// must not break the thumbnail, so they are logged via the note path.
    fn record_metadata(&self, media_id: &str, _name: &str, parsed: &metadata::ParsedMetadata) {
        let _ = self.db.update_media_technical(
            media_id,
            parsed.width,
            parsed.height,
            parsed.taken_at,
            parsed.taken_tz,
            parsed.duration_ms,
        );
        let exif = if parsed.exif.is_null() {
            None
        } else {
            serde_json::to_string(&parsed.exif).ok()
        };
        let gps = match (parsed.gps_lat, parsed.gps_lon) {
            (Some(lat), Some(lon)) => Some((lat, lon)),
            _ => None,
        };
        let _ = self.db.update_media_exif(
            media_id,
            exif.as_deref(),
            parsed.camera.as_deref(),
            parsed.lens.as_deref(),
            gps,
        );
        if !parsed.notes.is_empty() {
            let _ = self.db.append_media_note(media_id, &parsed.notes.join(" "));
        }
    }

    /// Generate a thumbnail from an already staged local file (used by the
    /// transfer engine after copying).
    pub fn generate_local(&self, media_id: &str, file: &Path, size: u32) -> AppResult<PathBuf> {
        let size = size.clamp(64, 1024);
        let target = self.paths.thumbnail_path(media_id, size);
        if target.is_file() {
            return Ok(target);
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let parsed = metadata::read_file(file);
        let jpeg = generate_from_file(file, size)?;
        write_atomic(&target, &jpeg)?;
        let _ = self.db.update_media_technical(
            media_id,
            parsed.width,
            parsed.height,
            parsed.taken_at,
            parsed.taken_tz,
            parsed.duration_ms,
        );
        Ok(target)
    }
}

fn write_atomic(target: &Path, bytes: &[u8]) -> AppResult<()> {
    let parent = target
        .parent()
        .ok_or_else(|| AppError::io("Thumbnail path has no parent"))?;
    std::fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".{}.tmp", crate::util::new_id()));
    std::fs::write(&temp, bytes)?;
    if let Err(err) = std::fs::rename(&temp, target) {
        let _ = std::fs::remove_file(&temp);
        return Err(AppError::io(format!(
            "Cannot store thumbnail {}: {err}",
            target.display()
        )));
    }
    Ok(())
}

/// Decode a thumbnail-sized JPEG from a file.
pub fn generate_from_file(path: &Path, size: u32) -> AppResult<Vec<u8>> {
    #[cfg(windows)]
    if let Ok(image) = shell_thumbnail(path, size) {
        return encode_thumbnail(image, size);
    }
    let image = image::ImageReader::open(path)
        .map_err(|e| {
            AppError::io(format!(
                "Cannot open {} for a thumbnail: {e}",
                path.display()
            ))
        })?
        .with_guessed_format()
        .map_err(|e| AppError::io(format!("Unsupported image format: {e}")))?
        .decode()
        .map_err(|e| {
            AppError::new(
                "thumbnail_unsupported",
                format!(
                    "Windows and the built-in decoder cannot render {} ({e}). Install the HEIF \
                     image extension from the Microsoft Store for HEIC/HEIF files.",
                    path.display()
                ),
            )
        })?;
    encode_thumbnail(image, size)
}

pub fn generate_from_bytes(bytes: &[u8], size: u32) -> AppResult<Vec<u8>> {
    let image = image::load_from_memory(bytes).map_err(|e| {
        AppError::new(
            "thumbnail_unsupported",
            format!("The device thumbnail could not be decoded ({e})"),
        )
    })?;
    encode_thumbnail(image, size)
}

pub fn encode_thumbnail(image: DynamicImage, size: u32) -> AppResult<Vec<u8>> {
    let edge = size.clamp(64, 2048);
    let thumb = image.thumbnail(edge, edge);
    let rgb = thumb.to_rgb8();
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    encoder
        .encode_image(&DynamicImage::ImageRgb8(rgb))
        .map_err(|e| AppError::internal(format!("JPEG encoding failed: {e}")))?;
    Ok(out)
}

#[cfg(windows)]
fn shell_thumbnail(path: &Path, size: u32) -> AppResult<DynamicImage> {
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
        SIIGBF_THUMBNAILONLY,
    };

    struct Com(bool);
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let owned = !hr.is_err();
    if hr.is_err() && hr != RPC_E_CHANGED_MODE {
        return Err(AppError::internal(format!(
            "COM initialization failed: {hr}"
        )));
    }
    let _com = Com(owned);

    let factory: IShellItemImageFactory = unsafe {
        SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>)
            .map_err(|e| AppError::internal(format!("Shell thumbnail lookup failed: {e}")))?
    };
    let desired = size.clamp(64, 2048) as i32;
    let bitmap = unsafe {
        factory
            .GetImage(
                windows::Win32::Foundation::SIZE {
                    cx: desired,
                    cy: desired,
                },
                SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK,
            )
            .map_err(|e| {
                AppError::new(
                    "thumbnail_unsupported",
                    format!("Windows has no thumbnail provider for this file ({e})"),
                )
            })?
    };

    let mut info = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut info as *mut _ as *mut c_void),
        )
    };
    if got == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        return Err(AppError::new(
            "thumbnail_unsupported",
            "Invalid shell bitmap",
        ));
    }

    let width = info.bmWidth as u32;
    let height = info.bmHeight as u32;
    let mut header = BITMAPINFO::default();
    header.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    header.bmiHeader.biWidth = info.bmWidth;
    header.bmiHeader.biHeight = -info.bmHeight; // top-down
    header.bmiHeader.biPlanes = 1;
    header.bmiHeader.biBitCount = 32;
    header.bmiHeader.biCompression = BI_RGB.0;

    let hdc = unsafe { CreateCompatibleDC(None) };
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        GetDIBits(
            hdc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut header,
            DIB_RGB_COLORS,
        )
    };
    unsafe {
        let _ = DeleteDC(hdc);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
    }
    if lines == 0 {
        return Err(AppError::new(
            "thumbnail_unsupported",
            "Windows did not return thumbnail pixels",
        ));
    }

    // Shell returns BGRA; JPEG has no alpha, so flatten transparent pixels on
    // white instead of producing black borders.
    for chunk in pixels.chunks_exact_mut(4) {
        let alpha = chunk[3];
        if alpha == 0 {
            chunk[0] = 255;
            chunk[1] = 255;
            chunk[2] = 255;
        } else if alpha < 255 {
            let a = alpha as u16;
            for value in &mut chunk[..3] {
                *value = ((*value as u16 * a + 255 * (255 - a)) / 255) as u8;
            }
        }
        chunk.swap(0, 2);
        chunk[3] = 255;
    }
    let image = RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| AppError::internal("Invalid shell thumbnail buffer"))?;
    Ok(DynamicImage::ImageRgba8(image))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn encodes_small_jpeg() {
        let source: ImageBuffer<Rgba<u8>, _> =
            ImageBuffer::from_pixel(1200, 800, Rgba([200, 30, 40, 255]));
        let jpeg = encode_thumbnail(DynamicImage::ImageRgba8(source), 512).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        let decoded = image::load_from_memory(&jpeg).unwrap();
        assert!(decoded.width() <= 512);
        assert!(decoded.height() <= 512);
    }

    #[test]
    fn invalid_bytes_report_unsupported() {
        let err = generate_from_bytes(b"not an image", 256).unwrap_err();
        assert_eq!(err.code, "thumbnail_unsupported");
    }

    #[test]
    fn file_thumbnails_work_for_png() {
        let dir = std::env::temp_dir().join(format!("pb-thumb-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.png");
        let image: ImageBuffer<Rgba<u8>, _> =
            ImageBuffer::from_pixel(800, 600, Rgba([1, 2, 3, 255]));
        image.save(&path).unwrap();
        let jpeg = generate_from_file(&path, 256).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cache_paths_are_bucketed() {
        let base = std::env::temp_dir().join(format!("pb-thumb-{}", crate::util::new_id()));
        let paths = AppPaths::new(&base, None);
        paths.ensure().unwrap();
        let path = paths.thumbnail_path("some-media-id", 512);
        assert!(path.to_string_lossy().contains("thumbnails"));
        assert!(path.to_string_lossy().ends_with("-512.jpg"));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn cache_trim_evicts_until_under_limit() {
        let base = std::env::temp_dir().join(format!("pb-thumb-{}", crate::util::new_id()));
        let paths = Arc::new(AppPaths::new(&base, None));
        paths.ensure().unwrap();
        let db = Arc::new(Db::open_in_memory().unwrap());
        let service = ThumbnailService::new(db, paths.clone());
        for index in 0..3 {
            let path = paths.thumbnail_path(&format!("media-{index}"), 512);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, vec![0u8; 1_000]).unwrap();
        }
        let removed = service.trim_to_bytes(1_000);
        assert!(
            removed >= 2,
            "expected at least two files removed, got {removed}"
        );
        let mut total = 0u64;
        let mut files = 0u64;
        if let Ok(buckets) = std::fs::read_dir(&paths.thumbnails_dir) {
            for bucket in buckets.flatten() {
                if let Ok(entries) = std::fs::read_dir(bucket.path()) {
                    for entry in entries.flatten() {
                        if let Ok(meta) = entry.metadata() {
                            if meta.is_file() {
                                total += meta.len();
                                files += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(total <= 1_000, "cache still uses {total} bytes");
        assert_eq!(files, 1, "expected one file to remain, got {files}");
        std::fs::remove_dir_all(&base).ok();
    }
}
