//! Application state shared by every Tauri command.
//!
//! The UI never touches WPD, AFC or the database directly: commands go through
//! `AppState` and the central [`Registry`].

use crate::db::Db;
use crate::devices::registry::Registry;
use crate::devices::CancelToken;
use crate::errors::{AppError, AppResult};
use crate::models::Settings;
use crate::paths::AppPaths;
use crate::scanner::Scanner;
use crate::thumbnails::ThumbnailService;
use crate::transfer::TransferEngine;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

pub struct AppState {
    pub db: Arc<Db>,
    pub paths: Arc<AppPaths>,
    pub registry: Arc<Registry>,
    pub thumbs: Arc<ThumbnailService>,
    pub scanner: Arc<Scanner>,
    pub transfer: Arc<TransferEngine>,
    /// One cancellation token per device currently being scanned.
    pub scans: Mutex<HashMap<String, CancelToken>>,
    /// Preview (original download) cache, cleaned up on startup.
    pub previews_dir: PathBuf,
    settings: RwLock<Settings>,
    /// Unix time of the last thumbnail cache trim.
    last_thumb_trim: AtomicI64,
    pub hardware_verified: bool,
}

impl AppState {
    pub fn new(db: Arc<Db>, paths: Arc<AppPaths>) -> AppResult<Arc<Self>> {
        paths.ensure()?;
        let previews_dir = paths.data_dir.join("previews");
        std::fs::create_dir_all(&previews_dir)?;
        let registry = Registry::new(db.clone());
        let thumbs = ThumbnailService::new(db.clone(), paths.clone());
        let scanner = Scanner::new(db.clone());
        let transfer =
            TransferEngine::new(registry.clone(), db.clone(), paths.clone(), thumbs.clone());
        let settings = db.load_settings()?;
        transfer.set_concurrency(settings.max_parallel_transfers as usize);
        let _ = transfer.recover_interrupted();
        // Startup is a good moment to enforce the cache limit without racing
        // thumbnail generation.
        let _ = thumbs.trim_to_bytes((settings.thumbnail_cache_mb as u64) * 1024 * 1024);
        Ok(Arc::new(Self {
            db,
            paths,
            registry,
            thumbs,
            scanner,
            transfer,
            scans: Mutex::new(HashMap::new()),
            previews_dir,
            settings: RwLock::new(settings),
            last_thumb_trim: AtomicI64::new(crate::util::now_unix()),
            hardware_verified: false,
        }))
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().clone()
    }

    pub fn set_settings(&self, settings: Settings) -> AppResult<()> {
        self.db.save_settings(&settings)?;
        self.transfer
            .set_concurrency(settings.max_parallel_transfers as usize);
        let limit = (settings.thumbnail_cache_mb as u64) * 1024 * 1024;
        *self.settings.write() = settings;
        self.thumbs.trim_to_bytes(limit);
        Ok(())
    }

    /// Trim the thumbnail cache at most once every 30 minutes. Called from the
    /// device polling loop so long sessions stay inside the configured limit
    /// without rescanning the cache on every tick.
    pub fn maybe_trim_thumbnails(&self) {
        let now = crate::util::now_unix();
        let last = self.last_thumb_trim.load(Ordering::Relaxed);
        if now.saturating_sub(last) < 1_800 {
            return;
        }
        self.last_thumb_trim.store(now, Ordering::Relaxed);
        let limit = (self.settings.read().thumbnail_cache_mb as u64) * 1024 * 1024;
        self.thumbs.trim_to_bytes(limit);
    }

    /// Resolve a registered device or return a typed "not connected" error.
    pub fn slot(&self, device_id: &str) -> AppResult<crate::devices::BackendSlot> {
        self.registry.get(device_id)
    }

    pub fn preview_path(&self, device_id: &str, object_id: &str, name: &str) -> PathBuf {
        let key = format!("{device_id}\u{1f}{object_id}");
        let hash = blake3::hash(key.as_bytes()).to_hex().to_string();
        let ext = crate::util::ext_lower(name)
            .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && e.len() <= 5)
            .unwrap_or_else(|| "bin".into());
        self.previews_dir.join(format!("{hash}.{ext}"))
    }

    pub fn clear_previews(&self) -> std::io::Result<u64> {
        let mut removed = 0u64;
        if let Ok(entries) = std::fs::read_dir(&self.previews_dir) {
            for entry in entries.flatten() {
                if entry.path().is_file() && std::fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    /// Delete previews that were not touched recently, keeping the cache small.
    pub fn prune_previews(&self, max_age_secs: u64) {
        let now = std::time::SystemTime::now();
        if let Ok(entries) = std::fs::read_dir(&self.previews_dir) {
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else { continue };
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                let age = now
                    .duration_since(modified)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if age > max_age_secs {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }

    pub fn begin_scan(&self, device_id: &str) -> AppResult<CancelToken> {
        let token = CancelToken::new();
        self.scans
            .lock()
            .insert(device_id.to_string(), token.clone());
        Ok(token)
    }

    pub fn finish_scan(&self, device_id: &str) {
        self.scans.lock().remove(device_id);
    }

    pub fn cancel_scan(&self, device_id: &str) -> bool {
        if let Some(token) = self.scans.lock().get(device_id) {
            token.cancel();
            true
        } else {
            false
        }
    }

    pub fn is_scanning(&self, device_id: &str) -> bool {
        self.scans.lock().contains_key(device_id)
    }

    pub fn err_not_scanning() -> AppError {
        AppError::invalid("This device is not currently being scanned")
    }
}
