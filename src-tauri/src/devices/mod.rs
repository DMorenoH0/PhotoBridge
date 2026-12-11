//! Device abstraction: one trait implemented by MTP (Windows WPD), iOS (AFC)
//! and local folder targets. All backends return plain data so they can be
//! moved across async tasks safely.

pub mod folder;
pub mod ios;
pub mod registry;
pub mod wpd;

use crate::errors::{AppError, AppResult};
use crate::models::{DeviceEntry, DeviceInfo, MediaItem, StorageInfo};
use async_trait::async_trait;
use parking_lot::RwLock;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub type ProgressFn = Arc<dyn Fn(u64) + Send + Sync>;

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_canceled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
    pub fn check(&self) -> AppResult<()> {
        if self.is_canceled() {
            Err(AppError::canceled())
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub bytes: u64,
    pub blake3: String,
}

/// A connected device (or local folder target).
#[async_trait]
pub trait MediaBackend: Send + Sync {
    fn info(&self) -> DeviceInfo;

    /// Re-probe the device for fresher identity/storage information.
    async fn refresh_info(&self) -> AppResult<DeviceInfo> {
        Ok(self.info())
    }

    async fn storages(&self) -> AppResult<Vec<StorageInfo>> {
        Ok(self.info().storage)
    }

    /// List one folder. `parent` is a backend object id.
    async fn list(&self, parent: &str) -> AppResult<Vec<DeviceEntry>>;

    /// Copy one object into a local file, hashing while writing.
    async fn download(
        &self,
        object_id: &str,
        dest: &Path,
        progress: ProgressFn,
        cancel: CancelToken,
    ) -> AppResult<DownloadOutcome>;

    /// Copy a local file into the device. Returns the created object id when
    /// the backend can determine it.
    async fn upload(
        &self,
        local: &Path,
        parent: &str,
        name: &str,
        progress: ProgressFn,
        cancel: CancelToken,
    ) -> AppResult<String>;

    async fn create_folder(&self, parent: &str, name: &str) -> AppResult<String>;

    /// Delete objects only after an explicit user confirmation.
    async fn delete(&self, object_ids: &[String]) -> AppResult<()>;

    /// Hash a remote object without keeping it.
    async fn hash_object(&self, object_id: &str, cancel: CancelToken) -> AppResult<(u64, String)>;

    /// Optional pre-rendered thumbnail supplied by the device.
    async fn device_thumbnail(&self, _object_id: &str) -> AppResult<Option<Vec<u8>>> {
        Ok(None)
    }

    async fn find_child(&self, parent: &str, name: &str) -> AppResult<Option<DeviceEntry>> {
        let entries = self.list(parent).await?;
        Ok(entries
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(name)))
    }

    /// Resolve an object id to an entry (used for transfer companions).
    async fn resolve(&self, parent: &str, object_id: &str) -> AppResult<Option<DeviceEntry>> {
        Ok(self
            .list(parent)
            .await?
            .into_iter()
            .find(|e| e.object_id == object_id))
    }

    /// True when this backend can write into the photo library as a normal
    /// gallery item (not just as an opaque file).
    fn writes_photo_library(&self) -> bool {
        false
    }
}

#[derive(Clone)]
pub struct BackendSlot {
    pub backend: Arc<dyn MediaBackend>,
    pub info: Arc<RwLock<DeviceInfo>>,
}

impl BackendSlot {
    pub fn new(backend: Arc<dyn MediaBackend>) -> Self {
        let info = Arc::new(RwLock::new(backend.info()));
        Self { backend, info }
    }
    pub fn snapshot(&self) -> DeviceInfo {
        self.info.read().clone()
    }
    pub fn update(&self, info: DeviceInfo) {
        *self.info.write() = info;
    }
}

/// Media companion pairing helper shared by backends/scanner.
pub fn live_pair_id(folder: &str, name: &str) -> Option<String> {
    let key = crate::util::companion_key(name)?;
    Some(format!("{folder}/{key}"))
}

/// Map a backend id to the media database identity.
pub fn media_identity(device_id: &str, entry: &DeviceEntry, folder_path: &str) -> String {
    let _ = entry;
    crate::db::Db::media_id(device_id, folder_path)
}

pub fn item_media_id(device_id: &str, item: &MediaItem) -> String {
    crate::db::Db::media_id(device_id, &item.object_id)
}
