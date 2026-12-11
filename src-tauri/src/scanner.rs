//! Device scanner: walks media folders and indexes them in SQLite.
//!
//! Scanning is deliberately metadata-light: device timestamps and sizes are
//! available without transferring files. EXIF/GPS/dimensions are filled in
//! lazily when a thumbnail is generated or a detail panel is opened, so a
//! gallery of tens of thousands of items does not become a massive download.
//!
//! Live Photos / Motion Photos / AAE sidecars are paired by folder + stem.
//! The photo keeps `MediaType::LivePhoto`; companion files get `companion_of`.

use crate::db::Db;
use crate::devices::{CancelToken, MediaBackend};
use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::util;
use std::collections::HashMap;
use std::sync::Arc;

pub type ScanNotify = Arc<dyn Fn(ScanProgress) + Send + Sync>;

const MAX_DEPTH: usize = 12;
const MAX_ITEMS: usize = 300_000;

#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    pub device_id: String,
    pub scanned: u64,
    pub media_found: u64,
    pub folders_visited: u64,
    pub canceled: bool,
    pub errors: Vec<String>,
}

pub struct Scanner {
    db: Arc<Db>,
}

impl Scanner {
    pub fn new(db: Arc<Db>) -> Arc<Self> {
        Arc::new(Self { db })
    }

    pub async fn scan(
        &self,
        backend: Arc<dyn MediaBackend>,
        cancel: CancelToken,
        notify: ScanNotify,
    ) -> AppResult<ScanReport> {
        let info = backend.info();
        if !info.can_read() {
            return Err(AppError::device(format!(
                "{} cannot be read right now ({})",
                info.name,
                info.status_message.unwrap_or_else(|| "not ready".into())
            )));
        }
        let scan_token = self.db.begin_scan_token()?;
        let mut report = ScanReport {
            device_id: info.id.clone(),
            ..Default::default()
        };
        let mut entries = Vec::new();
        let roots = discover_roots(&backend, &info, &mut report).await;
        notify(progress(
            &info.id,
            "discovering",
            0,
            0,
            Some("Media folders"),
            false,
        ));

        let mut stack: Vec<(String, String, usize)> = roots
            .into_iter()
            .map(|(id, label)| (id, label, 0usize))
            .collect();
        let mut scanned = 0u64;
        let mut last_notify = std::time::Instant::now();

        while let Some((folder_id, display, depth)) = stack.pop() {
            if cancel.is_canceled() {
                report.canceled = true;
                break;
            }
            if depth > MAX_DEPTH {
                report
                    .errors
                    .push(format!("Skipped deep folder {display} (depth limit)"));
                continue;
            }
            match backend.list(&folder_id).await {
                Ok(children) => {
                    report.folders_visited += 1;
                    for child in children {
                        scanned += 1;
                        if scanned as usize > MAX_ITEMS {
                            report.errors.push(format!(
                                "Stopped after {MAX_ITEMS} entries; narrow the scan or use folders."
                            ));
                            stack.clear();
                            break;
                        }
                        let child_display = if display.is_empty() {
                            child.name.clone()
                        } else {
                            format!("{display}/{}", child.name)
                        };
                        if child.is_folder {
                            stack.push((child.object_id.clone(), child_display, depth + 1));
                            continue;
                        }
                        if let Some(item) =
                            build_item(&info.id, &child, &child_display, &scan_token)
                        {
                            entries.push(item);
                        }
                    }
                    if last_notify.elapsed().as_millis() > 200 {
                        notify(progress(
                            &info.id,
                            "scanning",
                            scanned,
                            entries.len() as u64,
                            Some(&display),
                            false,
                        ));
                        last_notify = std::time::Instant::now();
                    }
                }
                Err(err) => {
                    // A locked / vendor-protected folder should not abort the
                    // whole import; record the reason and continue.
                    report.errors.push(format!("{display}: {}", err.message));
                }
            }
        }

        pair_companions(&mut entries);
        report.scanned = scanned;
        report.media_found = entries.len() as u64;

        if !report.canceled {
            for chunk in entries.chunks(250) {
                self.db.upsert_media_batch(chunk, &scan_token)?;
            }
            let removed = self.db.finish_scan(&info.id, &scan_token)?;
            if removed > 0 {
                report
                    .errors
                    .push(format!("{removed} item(s) no longer exist on the device"));
            }
            let _ = self.db.upsert_device(&info);
        }

        notify(progress(
            &info.id,
            if report.canceled { "canceled" } else { "done" },
            report.scanned,
            report.media_found,
            None,
            !report.canceled,
        ));
        Ok(report)
    }
}

fn progress(
    device_id: &str,
    phase: &str,
    scanned: u64,
    found: u64,
    path: Option<&str>,
    done: bool,
) -> ScanProgress {
    ScanProgress {
        device_id: device_id.to_string(),
        phase: phase.to_string(),
        scanned,
        media_found: found,
        current_path: path.map(str::to_string),
        done,
        canceled: false,
        error: None,
    }
}

fn build_item(
    device_id: &str,
    entry: &DeviceEntry,
    display: &str,
    scan_token: &str,
) -> Option<MediaItem> {
    let ext = util::ext_lower(&entry.name);
    let media_type = if entry.media_type != MediaType::Other {
        entry.media_type
    } else if let Some(ext) = &ext {
        if util::is_media_ext(ext) {
            util::media_type_from_name(&entry.name)
        } else if util::is_aux_ext(ext) {
            MediaType::Other
        } else {
            return None;
        }
    } else {
        return None;
    };
    // Auxiliary files are indexed only when they can belong to a photo
    // (AAE sidecars); unrelated files are ignored.
    if media_type == MediaType::Other && ext.as_deref() != Some("aae") {
        return None;
    }
    let id = Db::media_id(device_id, &entry.object_id);
    Some(MediaItem {
        id,
        device_id: device_id.to_string(),
        object_id: entry.object_id.clone(),
        parent_id: Some(entry.parent_id.clone()),
        path: Some(display.to_string()),
        name: entry.name.clone(),
        ext,
        mime: entry.mime.clone(),
        media_type,
        size: entry.size,
        width: None,
        height: None,
        duration_ms: None,
        taken_at: entry.created_at.or(entry.modified_at),
        taken_tz: None,
        created_at: entry.created_at,
        modified_at: entry.modified_at,
        hash: None,
        camera: None,
        lens: None,
        gps_lat: None,
        gps_lon: None,
        exif_json: None,
        companion_of: None,
        indexed_at: util::now_unix(),
        has_thumbnail: false,
        is_duplicate: false,
        // scan_token is not part of MediaItem; upsert_media_batch receives it.
        // (kept here as a compile-time reminder)
    })
    .map(|mut item| {
        let _ = scan_token;
        item.is_duplicate = false;
        item
    })
}

/// Pair photos with their companions by folder + stem.
///
/// * `.HEIC`/`.JPG` + `.MOV` = Live Photo (iPhone) or Motion Photo companion.
/// * `.AAE` sidecar = non-destructive edit descriptor.
/// * Motion Photos embedded in a single JPEG are detected later by nom-exif.
pub fn pair_companions(items: &mut [MediaItem]) {
    let mut photos: HashMap<String, usize> = HashMap::new();
    let mut videos: HashMap<String, Vec<usize>> = HashMap::new();
    let mut sidecars: HashMap<String, Vec<usize>> = HashMap::new();

    for (index, item) in items.iter().enumerate() {
        let key = companion_key(item);
        match item.ext.as_deref() {
            Some("aae") => sidecars.entry(key).or_default().push(index),
            Some("mov" | "mp4" | "m4v") => videos.entry(key).or_default().push(index),
            Some("heic" | "heif" | "jpg" | "jpeg" | "jpe") => {
                photos.entry(key).or_insert(index);
            }
            _ => {}
        }
    }

    for (key, photo_index) in photos {
        let photo_id = items[photo_index].id.clone();
        if let Some(video_indices) = videos.remove(&key) {
            items[photo_index].media_type = MediaType::LivePhoto;
            for video_index in video_indices {
                items[video_index].companion_of = Some(photo_id.clone());
                if items[video_index].media_type == MediaType::Video {
                    // Keep Video: the gallery can still play it, and the
                    // companion link prevents double counting in transfers.
                }
            }
        }
        if let Some(sidecar_indices) = sidecars.remove(&key) {
            for index in sidecar_indices {
                items[index].companion_of = Some(photo_id.clone());
            }
        }
    }
}

fn companion_key(item: &MediaItem) -> String {
    let folder = item
        .path
        .as_deref()
        .and_then(|p| p.rsplit_once('/').map(|(folder, _)| folder))
        .unwrap_or("");
    format!("{folder}/{}", util::stem(&item.name).to_lowercase())
}

async fn discover_roots(
    backend: &Arc<dyn MediaBackend>,
    info: &DeviceInfo,
    report: &mut ScanReport,
) -> Vec<(String, String)> {
    match info.kind {
        DeviceKind::Folder => vec![("".to_string(), String::new())],
        DeviceKind::Ios => {
            // Standard AFC exposes the camera roll under /DCIM. The Photos
            // database is intentionally not touched.
            if backend.list("/DCIM").await.is_ok() {
                vec![("/DCIM".to_string(), "DCIM".to_string())]
            } else {
                report
                    .errors
                    .push("The iPhone did not expose /DCIM. Unlock it and tap Trust.".to_string());
                Vec::new()
            }
        }
        _ => {
            let mut roots = Vec::new();
            let storages = backend.storages().await.unwrap_or_default();
            let mut storage_ids: Vec<String> = storages.iter().map(|s| s.id.clone()).collect();
            if storage_ids.is_empty() {
                if let Ok(entries) = backend.list("").await {
                    for entry in entries.into_iter().filter(|e| e.is_folder) {
                        storage_ids.push(entry.object_id);
                    }
                }
            }
            for storage_id in storage_ids {
                if let Ok(entries) = backend.list(&storage_id).await {
                    for entry in entries.into_iter().filter(|e| e.is_folder) {
                        let name = entry.name.to_lowercase();
                        if name == "dcim" || name == "pictures" || name == "camera" {
                            roots.push((entry.object_id, entry.name));
                        }
                    }
                }
            }
            if roots.is_empty() {
                // Cameras sometimes expose DCIM at the top level without a
                // storage object. Fall back to the device root.
                roots.push((String::new(), String::new()));
                report.errors.push(
                    "No DCIM/Pictures folder was found; scanning the device root.".to_string(),
                );
            }
            roots
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::folder::FolderBackend;

    #[tokio::test]
    async fn scans_nested_folders_and_pairs_live_photos() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let dir = std::env::temp_dir().join(format!("pb-scan-{}", util::new_id()));
        let photos = dir.join("DCIM").join("100APPLE");
        std::fs::create_dir_all(&photos).unwrap();
        std::fs::write(photos.join("IMG_0001.HEIC"), b"heic").unwrap();
        std::fs::write(photos.join("IMG_0001.MOV"), b"mov").unwrap();
        std::fs::write(photos.join("IMG_0001.AAE"), b"aae").unwrap();
        std::fs::write(photos.join("IMG_0002.JPG"), b"jpg").unwrap();
        std::fs::write(photos.join("VID_0003.MP4"), b"mp4").unwrap();
        std::fs::write(photos.join("ignore.txt"), b"ignore").unwrap();

        let backend = FolderBackend::new(&dir).unwrap();
        let scanner = Scanner::new(db.clone());
        let report = scanner
            .scan(backend, CancelToken::new(), Arc::new(|_| {}))
            .await
            .unwrap();

        assert_eq!(report.media_found, 5);
        assert!(report.scanned >= 4);
        let page = db
            .query_media(&MediaFilter {
                device_ids: Vec::new(),
                media_type: None,
                year: None,
                month: None,
                search: None,
                album_path: None,
                sort: "name_asc".into(),
                limit: Some(100),
                offset: Some(0),
                only_duplicates: false,
            })
            .unwrap();
        assert_eq!(page.total, 5);
        let live = page
            .items
            .iter()
            .find(|m| m.name == "IMG_0001.HEIC")
            .unwrap();
        assert_eq!(live.media_type, MediaType::LivePhoto);
        let video = page
            .items
            .iter()
            .find(|m| m.name == "IMG_0001.MOV")
            .unwrap();
        assert_eq!(video.companion_of.as_deref(), Some(live.id.as_str()));
        let aae = page
            .items
            .iter()
            .find(|m| m.name == "IMG_0001.AAE")
            .unwrap();
        assert_eq!(aae.media_type, MediaType::Other);
        assert_eq!(aae.companion_of.as_deref(), Some(live.id.as_str()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn canceled_scan_does_not_delete_existing_rows() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let dir = std::env::temp_dir().join(format!("pb-scan-{}", util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jpg"), b"a").unwrap();
        let backend = FolderBackend::new(&dir).unwrap();
        let scanner = Scanner::new(db.clone());
        scanner
            .scan(backend.clone(), CancelToken::new(), Arc::new(|_| {}))
            .await
            .unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        let report = scanner
            .scan(backend, cancel, Arc::new(|_| {}))
            .await
            .unwrap();
        assert!(report.canceled);
        let page = db
            .query_media(&MediaFilter {
                device_ids: Vec::new(),
                media_type: None,
                year: None,
                month: None,
                search: None,
                album_path: None,
                sort: "name_asc".into(),
                limit: Some(10),
                offset: Some(0),
                only_duplicates: false,
            })
            .unwrap();
        assert_eq!(page.total, 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
