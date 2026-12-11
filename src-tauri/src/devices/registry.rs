//! Central device registry.
//!
//! The rest of PhotoBridge (commands, scanner, transfer engine, UI) only knows
//! this module. It never imports WPD or libimobiledevice directly.
//!
//! Discovery model:
//! * WPD enumerates every Windows Portable Device (Android/MTP phones, cameras).
//! * libimobiledevice enumerates USB iPhones when the optional runtime exists.
//! * Local folders are registered explicitly by the user.
//!
//! Each backend advertises its real capabilities. The registry never upgrades
//! them: an iPhone is a read-only source and can never be selected as a direct
//! write destination.

use crate::db::Db;
use crate::devices::folder::FolderBackend;
use crate::devices::ios::{self, IosBackend, IosRuntime};
use crate::devices::wpd::{self, WpdBackend, WpdHub};
use crate::devices::{BackendSlot, MediaBackend};
use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::util;
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const OPEN_TIMEOUT: Duration = Duration::from_secs(12);

pub struct Registry {
    db: Arc<Db>,
    wpd_hub: Arc<WpdHub>,
    ios: Option<Arc<IosRuntime>>,
    slots: RwLock<HashMap<String, BackendSlot>>,
    ios_status: RwLock<IosRuntimeStatus>,
    wpd_message: RwLock<String>,
    wpd_ok: RwLock<bool>,
    last_refresh: RwLock<Option<i64>>,
}

impl Registry {
    pub fn new(db: Arc<Db>) -> Arc<Self> {
        let ios = IosRuntime::load().ok();
        let ios_status = match &ios {
            Some(runtime) => {
                let mut status = ios::missing_status("The iPhone runtime is available");
                status.available = true;
                status.core_library = Some(runtime.core_path().to_string());
                status.afc_library = Some(runtime.core_path().to_string());
                status.message =
                    "libimobiledevice loaded. No iPhone has been probed yet.".to_string();
                status
            }
            None => ios::missing_status(
                "libimobiledevice was not found, so iPhone support is unavailable. \
                 Android/MTP and folders still work.",
            ),
        };
        let registry = Arc::new(Self {
            db,
            wpd_hub: WpdHub::new(),
            ios,
            slots: RwLock::new(HashMap::new()),
            ios_status: RwLock::new(ios_status),
            wpd_message: RwLock::new("Windows Portable Devices has not been probed yet".into()),
            wpd_ok: RwLock::new(true),
            last_refresh: RwLock::new(None),
        });
        registry.ios_status.write().installed_devices = Vec::new();
        registry
    }

    // ------------------------------------------------------------------ reads

    pub fn ios_status(&self) -> IosRuntimeStatus {
        self.ios_status.read().clone()
    }

    pub fn wpd_available(&self) -> bool {
        *self.wpd_ok.read()
    }

    pub fn wpd_message(&self) -> String {
        self.wpd_message.read().clone()
    }

    pub fn has_ios_runtime(&self) -> bool {
        self.ios.is_some()
    }

    pub fn last_refresh_at(&self) -> Option<i64> {
        *self.last_refresh.read()
    }

    /// A snapshot of every currently connected device/folder.
    pub fn list(&self) -> Vec<DeviceInfo> {
        let mut items: Vec<DeviceInfo> = self
            .slots
            .read()
            .values()
            .map(|slot| slot.snapshot())
            .collect();
        items.sort_by(|a, b| {
            kind_rank(a.kind)
                .cmp(&kind_rank(b.kind))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        items
    }

    pub fn get(&self, id: &str) -> AppResult<BackendSlot> {
        self.slots
            .read()
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::device_not_found(id))
    }

    /// Compatibility query used by the transfer planner and the UI.
    pub fn can_be_source(&self, id: &str) -> bool {
        self.slots
            .read()
            .get(id)
            .map(|s| s.snapshot().can_read())
            .unwrap_or(false)
    }

    /// Only a backend that explicitly supports writing can be a destination.
    /// In particular, an iPhone never reports `true`.
    pub fn can_be_destination(&self, id: &str) -> bool {
        self.slots
            .read()
            .get(id)
            .map(|s| {
                let info = s.snapshot();
                info.can_write() && info.capabilities.write
            })
            .unwrap_or(false)
    }

    pub fn require_source(&self, id: &str) -> AppResult<BackendSlot> {
        let slot = self.get(id)?;
        if !self.can_be_source(id) {
            let info = slot.snapshot();
            return Err(AppError::unsupported(format!(
                "{} cannot be read right now ({})",
                info.name,
                info.status_message
                    .unwrap_or_else(|| format!("{:?}", info.status))
            )));
        }
        Ok(slot)
    }

    pub fn require_destination(&self, id: &str) -> AppResult<BackendSlot> {
        let slot = self.get(id)?;
        if !self.can_be_destination(id) {
            let info = slot.snapshot();
            return Err(AppError::unsupported(format!(
                "{} cannot receive files directly. iPhone libraries are read-only; choose a \
                 folder, an Android device or another writable target.",
                info.name
            )));
        }
        Ok(slot)
    }

    pub fn destinations(&self) -> Vec<DeviceInfo> {
        self.list()
            .into_iter()
            .filter(|info| info.can_write())
            .collect()
    }

    pub fn sources(&self) -> Vec<DeviceInfo> {
        self.list()
            .into_iter()
            .filter(|info| info.can_read())
            .collect()
    }

    // -------------------------------------------------------------- discovery

    /// Probe every backend, reuse existing connections and drop devices that
    /// disappeared. Returns the new snapshot.
    pub async fn refresh(&self) -> Vec<DeviceInfo> {
        let mut discovered: HashMap<String, BackendSlot> = HashMap::new();

        let wpd_result = tokio::task::spawn_blocking(wpd::enumerate_devices).await;
        match wpd_result {
            Ok(Ok(references)) => {
                let wpd_seen = references.len();
                for reference in references {
                    let id = reference.device_id.clone();
                    let existing = self.slots.read().get(&id).cloned();
                    let slot = match existing {
                        Some(existing) => existing,
                        None => self.open_wpd(reference).await,
                    };
                    discovered.insert(id, slot);
                }
                *self.wpd_ok.write() = true;
                *self.wpd_message.write() = if wpd_seen == 0 {
                    "Windows Portable Devices works; no MTP device is connected.".to_string()
                } else {
                    format!("{wpd_seen} MTP device(s) detected.")
                };
            }
            Ok(Err(err)) => {
                *self.wpd_ok.write() = false;
                *self.wpd_message.write() = format!(
                    "Windows Portable Devices could not enumerate devices: {} \
                     (Android phones may still appear after reconnecting the cable).",
                    err.message
                );
            }
            Err(err) => {
                *self.wpd_ok.write() = false;
                *self.wpd_message.write() = format!("The device enumeration task failed: {err}");
            }
        }

        if let Some(runtime) = &self.ios {
            let runtime_for_task = runtime.clone();
            let result = tokio::task::spawn_blocking(move || runtime_for_task.list_udids()).await;
            match result {
                Ok(Ok(udids)) => {
                    for udid in &udids {
                        let id = util::stable_id("ios", udid);
                        let existing = self.slots.read().get(&id).cloned();
                        let slot = match existing {
                            Some(existing) => existing,
                            None => self.open_ios(runtime.clone(), udid).await,
                        };
                        discovered.insert(id, slot);
                    }
                    let message = if udids.is_empty() {
                        "libimobiledevice loaded; no iPhone is connected or trusted.".to_string()
                    } else {
                        format!(
                            "{} iPhone(s) detected through libimobiledevice.",
                            udids.len()
                        )
                    };
                    let mut status = self.ios_status.write();
                    status.available = true;
                    status.core_library = Some(runtime.core_path().to_string());
                    status.afc_library = Some(runtime.core_path().to_string());
                    status.device_count = udids.len();
                    status.installed_devices = udids.clone();
                    status.message = message;
                }
                Ok(Err(err)) => {
                    let mut status = self.ios_status.write();
                    status.available = true;
                    status.device_count = 0;
                    status.message = format!(
                        "libimobiledevice is installed but could not list iPhones: {}",
                        err.message
                    );
                }
                Err(err) => {
                    self.ios_status.write().message =
                        format!("The iPhone enumeration task failed: {err}");
                }
            }
        }

        // Folders are explicit user choices; they survive a phone refresh.
        for (id, slot) in self.slots.read().iter() {
            if slot.snapshot().kind == DeviceKind::Folder {
                discovered.insert(id.clone(), slot.clone());
            }
        }

        let mut known = HashSet::new();
        for info in discovered.values().map(|s| s.snapshot()) {
            known.insert(info.id.clone());
            let _ = self.db.upsert_device(&info);
        }
        let old = self.slots.read().clone();
        for id in old.keys() {
            if !known.contains(id) {
                self.wpd_hub.forget(id);
            }
        }
        *self.slots.write() = discovered;
        *self.last_refresh.write() = Some(util::now_unix());

        self.list()
    }

    async fn open_wpd(&self, reference: wpd::WpdReference) -> BackendSlot {
        let backend: Arc<dyn MediaBackend> = WpdBackend::new(self.wpd_hub.clone(), &reference);
        let slot = BackendSlot::new(backend);
        match tokio::time::timeout(OPEN_TIMEOUT, slot.backend.refresh_info()).await {
            Ok(Ok(info)) => slot.update(info),
            Ok(Err(err)) => mark_slot(&slot, &err),
            Err(_) => {
                let mut info = slot.snapshot();
                info.status = DeviceStatus::Error;
                info.status_message = Some(
                    "The phone did not open in time. Unlock it, keep the screen on, set USB mode \
                     to File transfer/MTP and use Refresh."
                        .to_string(),
                );
                slot.update(info);
            }
        }
        slot
    }

    async fn open_ios(&self, runtime: Arc<IosRuntime>, udid: &str) -> BackendSlot {
        let backend: Arc<dyn MediaBackend> = IosBackend::new(runtime, udid);
        let slot = BackendSlot::new(backend);
        match tokio::time::timeout(OPEN_TIMEOUT, slot.backend.refresh_info()).await {
            Ok(Ok(info)) => slot.update(info),
            Ok(Err(err)) => mark_slot(&slot, &err),
            Err(_) => {
                let mut info = slot.snapshot();
                info.status = DeviceStatus::Unauthorized;
                info.status_message = Some(
                    "The iPhone did not answer. Unlock it, tap Trust on the phone and retry."
                        .to_string(),
                );
                slot.update(info);
            }
        }
        slot
    }

    /// Re-open/re-probe one device on demand (used by the Devices page).
    pub async fn refresh_device(&self, id: &str) -> AppResult<DeviceInfo> {
        let slot = self.get(id)?;
        let result = tokio::time::timeout(OPEN_TIMEOUT, slot.backend.refresh_info()).await;
        match result {
            Ok(Ok(info)) => {
                slot.update(info.clone());
                let _ = self.db.upsert_device(&info);
                Ok(info)
            }
            Ok(Err(err)) => {
                mark_slot(&slot, &err);
                Err(err)
            }
            Err(_) => {
                let mut info = slot.snapshot();
                info.status = DeviceStatus::Error;
                info.status_message = Some("The device did not answer in time.".into());
                slot.update(info);
                Err(AppError::device("The device did not answer in time"))
            }
        }
    }

    // ---------------------------------------------------------------- folders

    pub fn register_folder(&self, path: &Path) -> AppResult<DeviceInfo> {
        let backend = FolderBackend::new(path)?;
        let info = backend.info();
        let slot = BackendSlot::new(backend);
        slot.update(info.clone());
        self.slots.write().insert(info.id.clone(), slot);
        let _ = self.db.upsert_device(&info);
        Ok(info)
    }

    /// Remove an explicitly registered folder. Physical devices are only
    /// removed by unplugging them (the next refresh drops them).
    pub fn forget_folder(&self, id: &str) -> AppResult<()> {
        let mut slots = self.slots.write();
        match slots.get(id) {
            Some(slot) if slot.snapshot().kind == DeviceKind::Folder => {
                slots.remove(id);
                Ok(())
            }
            Some(_) => Err(AppError::invalid(
                "Only folders can be forgotten; unplug a phone to disconnect it",
            )),
            None => Err(AppError::device_not_found(id)),
        }
    }

    /// Test hook: inject a backend so registry behaviour (disconnect,
    /// reconnection, deduplication) can be tested without hardware.
    #[cfg(test)]
    pub fn insert_for_test(&self, backend: Arc<dyn MediaBackend>) {
        let slot = BackendSlot::new(backend);
        slot.update(slot.backend.info());
        let id = slot.snapshot().id;
        self.slots.write().insert(id, slot);
    }

    #[cfg(test)]
    pub fn slot_count(&self) -> usize {
        self.slots.read().len()
    }
}

fn mark_slot(slot: &BackendSlot, err: &AppError) {
    let mut info = slot.snapshot();
    info.status = status_for_error(err);
    info.status_message = Some(err.message.clone());
    info.last_seen = util::now_unix();
    slot.update(info);
}

fn status_for_error(err: &AppError) -> DeviceStatus {
    match err.code {
        "unauthorized" => DeviceStatus::Unauthorized,
        "backend_unavailable" => DeviceStatus::BackendUnavailable,
        "device_offline" => DeviceStatus::Disconnected,
        _ => DeviceStatus::Error,
    }
}

fn kind_rank(kind: DeviceKind) -> u8 {
    match kind {
        DeviceKind::Android => 0,
        DeviceKind::Ios => 1,
        DeviceKind::Other => 2,
        DeviceKind::Folder => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use parking_lot::RwLock as PlRwLock;
    use std::path::PathBuf;

    struct FakePhone {
        info: PlRwLock<DeviceInfo>,
        writable: bool,
    }

    #[async_trait]
    impl MediaBackend for FakePhone {
        fn info(&self) -> DeviceInfo {
            self.info.read().clone()
        }
        async fn list(&self, _parent: &str) -> AppResult<Vec<DeviceEntry>> {
            Ok(Vec::new())
        }
        async fn download(
            &self,
            _object_id: &str,
            _dest: &Path,
            _progress: crate::devices::ProgressFn,
            _cancel: crate::devices::CancelToken,
        ) -> AppResult<crate::devices::DownloadOutcome> {
            Err(AppError::unsupported("fake"))
        }
        async fn upload(
            &self,
            _local: &Path,
            _parent: &str,
            _name: &str,
            _progress: crate::devices::ProgressFn,
            _cancel: crate::devices::CancelToken,
        ) -> AppResult<String> {
            if self.writable {
                Ok("fake".into())
            } else {
                Err(AppError::unsupported("read only"))
            }
        }
        async fn create_folder(&self, _parent: &str, _name: &str) -> AppResult<String> {
            Err(AppError::unsupported("fake"))
        }
        async fn delete(&self, _ids: &[String]) -> AppResult<()> {
            Err(AppError::unsupported("fake"))
        }
        async fn hash_object(
            &self,
            _object_id: &str,
            _cancel: crate::devices::CancelToken,
        ) -> AppResult<(u64, String)> {
            Err(AppError::unsupported("fake"))
        }
    }

    fn fake_android(id: &str, writable: bool) -> Arc<dyn MediaBackend> {
        Arc::new(FakePhone {
            info: PlRwLock::new(DeviceInfo {
                id: id.into(),
                kind: DeviceKind::Android,
                backend: "fake".into(),
                name: "Fake phone".into(),
                manufacturer: Some("Test".into()),
                model: None,
                serial: None,
                status: DeviceStatus::Ready,
                status_message: None,
                connection: "usb".into(),
                capabilities: Capabilities {
                    read: true,
                    write: writable,
                    delete: writable,
                    create_folders: writable,
                    device_thumbnails: false,
                    write_photo_library: writable,
                },
                storage: Vec::new(),
                last_seen: util::now_unix(),
            }),
            writable,
        })
    }

    fn registry() -> Arc<Registry> {
        let db = Arc::new(Db::open_in_memory().unwrap());
        Registry::new(db)
    }

    #[tokio::test]
    async fn folders_are_registered_once_and_survive_refresh() {
        let registry = registry();
        let dir = std::env::temp_dir().join(format!("pb-reg-{}", util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = registry.register_folder(&dir).unwrap();
        let second = registry.register_folder(&dir).unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(registry.slot_count(), 1);
        assert!(registry.can_be_source(&first.id));
        assert!(registry.can_be_destination(&first.id));

        let snapshot = registry.refresh().await;
        assert!(snapshot.iter().any(|d| d.id == first.id));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn disconnected_phone_is_dropped_and_can_come_back() {
        let registry = registry();
        registry.insert_for_test(fake_android("fake-android", true));
        assert!(registry.get("fake-android").is_ok());
        // No WPD device exists in the test environment, so refresh drops it.
        let after = registry.refresh().await;
        assert!(!after.iter().any(|d| d.id == "fake-android"));
        assert!(registry.get("fake-android").is_err());

        registry.insert_for_test(fake_android("fake-android", true));
        assert!(registry.get("fake-android").is_ok());
    }

    #[tokio::test]
    async fn read_only_backend_is_never_a_destination() {
        let registry = registry();
        registry.insert_for_test(fake_android("fake-ios", false));
        assert!(registry.can_be_source("fake-ios"));
        assert!(!registry.can_be_destination("fake-ios"));
        let err = registry.require_destination("fake-ios").err().unwrap();
        assert!(err.message.contains("read-only"));
        let destinations = registry.destinations();
        assert!(!destinations.iter().any(|d| d.id == "fake-ios"));
    }

    #[test]
    fn missing_ios_runtime_is_reported_without_crashing() {
        let registry = registry();
        let status = registry.ios_status();
        // Either the DLL is installed on this machine or it is not; both are
        // valid. What matters is that the app started and the message exists.
        assert!(!status.message.is_empty());
        assert!(!status.install_hint.is_empty());
        let _ = PathBuf::from(".");
    }
}
