//! iOS backend: safe layer on top of the isolated native bindings.
//!
//! Design decisions:
//! * **Read-only by construction.** The trait implementation below has no call
//!   path to any AFC write/delete/create symbol; `ffi.rs` does not even resolve
//!   those symbols. Even if the UI asked, Rust returns `unsupported`.
//! * **One worker thread per iPhone**, because libimobiledevice handles are not
//!   thread-safe. Blocking USB I/O never runs on the async runtime.
//! * **Standard AFC only** (`/DCIM` and the other folders exposed by the
//!   media partition). No AFC2, no jailbreak, no root filesystem access.
//! * **Honest limitation:** AFC gives access to the camera roll files, not to
//!   the Photos database. Items that only exist in iCloud (optimized storage)
//!   may be absent from `/DCIM`; that is reported, never invented.

mod ffi;

use super::{CancelToken, DownloadOutcome, MediaBackend, ProgressFn};
use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::util;
use async_trait::async_trait;
use parking_lot::RwLock;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

pub type IosRuntime = ffi::IosLibrary;

pub fn missing_status(error: &str) -> IosRuntimeStatus {
    ffi::missing_status(error)
}

pub fn install_hint() -> String {
    ffi::install_hint()
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

struct IosSession {
    native: ffi::NativeSession,
    identity: ffi::NativeIdentity,
    udid: String,
}

impl IosSession {
    fn open(runtime: &Arc<IosRuntime>, udid: &str) -> AppResult<Self> {
        let native = runtime.open(udid)?;
        let identity = native.identity();
        Ok(Self {
            native,
            identity,
            udid: udid.to_string(),
        })
    }

    fn info(&self, device_id: &str) -> DeviceInfo {
        let model = match (&self.identity.product_type, &self.identity.version) {
            (Some(model), Some(version)) => Some(format!("{model} · iOS {version}")),
            (Some(model), None) => Some(model.clone()),
            (None, Some(version)) => Some(format!("iOS {version}")),
            (None, None) => self.identity.hardware_model.clone(),
        };
        DeviceInfo {
            id: device_id.to_string(),
            kind: DeviceKind::Ios,
            backend: "ios".into(),
            name: self
                .identity
                .name
                .clone()
                .unwrap_or_else(|| ffi::short_name(&self.udid)),
            manufacturer: Some("Apple".into()),
            model,
            serial: self.identity.serial.clone(),
            status: DeviceStatus::Ready,
            status_message: None,
            connection: "usb".into(),
            capabilities: Capabilities {
                read: true,
                write: false,
                delete: false,
                create_folders: false,
                device_thumbnails: false,
                write_photo_library: false,
            },
            storage: vec![self.native.storage()],
            last_seen: util::now_unix(),
        }
    }

    fn list(&self, parent: &str) -> AppResult<Vec<DeviceEntry>> {
        let path = afc_path(parent)?;
        let names = self.native.directory(&path)?;
        let mut entries = Vec::new();
        for name in names {
            if name.starts_with('.') {
                continue;
            }
            let child = join_afc_path(&path, &name)?;
            let info = self.native.file_info(&child).unwrap_or_default();
            let is_folder = info.is_folder;
            if !is_folder {
                let ext = util::ext_lower(&name).unwrap_or_default();
                if !util::is_media_ext(&ext) && !util::is_aux_ext(&ext) {
                    continue;
                }
            }
            entries.push(DeviceEntry {
                object_id: child,
                parent_id: path.clone(),
                name: name.clone(),
                is_folder,
                size: if is_folder { None } else { info.size },
                media_type: util::media_type_from_name(&name),
                mime: mime_guess::from_path(&name).first_raw().map(str::to_string),
                modified_at: info.modified_at,
                created_at: info.created_at,
                companion_key: if is_folder {
                    None
                } else {
                    Some(format!("{path}/{}", util::stem(&name).to_lowercase()))
                },
            });
        }
        entries.sort_by(|a, b| {
            b.is_folder
                .cmp(&a.is_folder)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }

    fn download(
        &self,
        object_id: &str,
        dest: &Path,
        progress: &ProgressFn,
        cancel: &CancelToken,
    ) -> AppResult<DownloadOutcome> {
        let path = afc_path(object_id)?;
        let handle = self.native.open_read(&path)?;
        util::ensure_parent(dest)?;
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)
            .map_err(|e| AppError::io(format!("Cannot create staging file: {e}")))?;
        let mut writer = BufWriter::with_capacity(1 << 20, file);
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        let mut buf = vec![0u8; 1 << 20];

        let result: AppResult<()> = (|| {
            loop {
                cancel.check()?;
                let (read, eof) = self.native.read_block(handle, &mut buf)?;
                if eof || read == 0 {
                    break;
                }
                writer.write_all(&buf[..read as usize])?;
                hasher.update(&buf[..read as usize]);
                total += read as u64;
                progress(total);
            }
            writer.flush()?;
            writer.get_ref().sync_all()?;
            Ok(())
        })();

        self.native.close_file(handle);
        if let Err(err) = result {
            drop(writer);
            let _ = std::fs::remove_file(dest);
            return Err(err);
        }
        Ok(DownloadOutcome {
            bytes: total,
            blake3: hasher.finalize().to_hex().to_string(),
        })
    }

    fn hash(&self, object_id: &str, cancel: &CancelToken) -> AppResult<(u64, String)> {
        let path = afc_path(object_id)?;
        let handle = self.native.open_read(&path)?;
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        let mut buf = vec![0u8; 1 << 20];
        let mut failure = None;
        loop {
            if cancel.is_canceled() {
                failure = Some(AppError::canceled());
                break;
            }
            match self.native.read_block(handle, &mut buf) {
                Ok((read, eof)) => {
                    if eof || read == 0 {
                        break;
                    }
                    hasher.update(&buf[..read as usize]);
                    total += read as u64;
                }
                Err(err) => {
                    failure = Some(err);
                    break;
                }
            }
        }
        self.native.close_file(handle);
        if let Some(err) = failure {
            return Err(err);
        }
        Ok((total, hasher.finalize().to_hex().to_string()))
    }
}

/// Validates an absolute AFC path and removes empty/`.` components.
fn afc_path(value: &str) -> AppResult<String> {
    if !value.starts_with('/') {
        return Err(AppError::invalid("iPhone paths must be absolute"));
    }
    let mut parts = Vec::new();
    for part in value.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\\') || part.contains('\0') {
            return Err(AppError::invalid("Invalid iPhone path"));
        }
        parts.push(part);
    }
    Ok(format!("/{}", parts.join("/")))
}

fn join_afc_path(parent: &str, name: &str) -> AppResult<String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        return Err(AppError::invalid("Invalid file name on the iPhone"));
    }
    let parent = afc_path(parent)?;
    if parent == "/" {
        Ok(format!("/{name}"))
    } else {
        Ok(format!("{parent}/{name}"))
    }
}

// ---------------------------------------------------------------------------
// Worker + backend
// ---------------------------------------------------------------------------

enum IosRequest {
    Info {
        resp: oneshot::Sender<AppResult<DeviceInfo>>,
    },
    List {
        path: String,
        resp: oneshot::Sender<AppResult<Vec<DeviceEntry>>>,
    },
    Download {
        object_id: String,
        dest: PathBuf,
        progress: ProgressFn,
        cancel: CancelToken,
        resp: oneshot::Sender<AppResult<DownloadOutcome>>,
    },
    Hash {
        object_id: String,
        cancel: CancelToken,
        resp: oneshot::Sender<AppResult<(u64, String)>>,
    },
}

pub struct IosBackend {
    id: String,
    udid: String,
    _runtime: Arc<IosRuntime>,
    tx: mpsc::Sender<IosRequest>,
    info: RwLock<DeviceInfo>,
}

impl IosBackend {
    pub fn new(runtime: Arc<IosRuntime>, udid: &str) -> Arc<Self> {
        let id = util::stable_id("ios", udid);
        let info = DeviceInfo {
            id: id.clone(),
            kind: DeviceKind::Ios,
            backend: "ios".into(),
            name: ffi::short_name(udid),
            manufacturer: Some("Apple".into()),
            model: None,
            serial: None,
            status: DeviceStatus::Ready,
            status_message: None,
            connection: "usb".into(),
            capabilities: Capabilities {
                read: true,
                write: false,
                delete: false,
                create_folders: false,
                device_thumbnails: false,
                write_photo_library: false,
            },
            storage: Vec::new(),
            last_seen: util::now_unix(),
        };
        let (tx, rx) = mpsc::channel(16);
        let worker_runtime = runtime.clone();
        let worker_udid = udid.to_string();
        let worker_id = id.clone();
        std::thread::Builder::new()
            .name(format!("ios-{}", &id[id.len().saturating_sub(6)..]))
            .spawn(move || ios_worker(worker_runtime, worker_udid, worker_id, rx))
            .ok();
        Arc::new(Self {
            id,
            udid: udid.to_string(),
            _runtime: runtime,
            tx,
            info: RwLock::new(info),
        })
    }

    async fn call<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<AppResult<T>>) -> IosRequest,
    ) -> AppResult<T> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(build(tx))
            .await
            .map_err(|_| AppError::device_offline(&self.info.read().name))?;
        rx.await
            .map_err(|_| AppError::device_offline(&self.info.read().name))?
    }

    pub fn udid(&self) -> &str {
        &self.udid
    }
}

fn ios_worker(
    runtime: Arc<IosRuntime>,
    udid: String,
    device_id: String,
    mut rx: mpsc::Receiver<IosRequest>,
) {
    let mut session: Option<IosSession> = None;
    while let Some(request) = rx.blocking_recv() {
        match request {
            IosRequest::Info { resp } => {
                let _ = resp.send(with_session(&mut session, &runtime, &udid, |s| {
                    Ok(s.info(&device_id))
                }));
            }
            IosRequest::List { path, resp } => {
                let _ = resp.send(with_session(&mut session, &runtime, &udid, |s| {
                    s.list(&path)
                }));
            }
            IosRequest::Download {
                object_id,
                dest,
                progress,
                cancel,
                resp,
            } => {
                let _ = resp.send(with_session(&mut session, &runtime, &udid, |s| {
                    s.download(&object_id, &dest, &progress, &cancel)
                }));
            }
            IosRequest::Hash {
                object_id,
                cancel,
                resp,
            } => {
                let _ = resp.send(with_session(&mut session, &runtime, &udid, |s| {
                    s.hash(&object_id, &cancel)
                }));
            }
        }
    }
    drop(session);
}

fn with_session<T>(
    slot: &mut Option<IosSession>,
    runtime: &Arc<IosRuntime>,
    udid: &str,
    operation: impl FnOnce(&mut IosSession) -> AppResult<T>,
) -> AppResult<T> {
    if slot.is_none() {
        *slot = Some(IosSession::open(runtime, udid)?);
    }
    match operation(slot.as_mut().expect("session just created")) {
        Ok(value) => Ok(value),
        Err(err) => {
            if matches!(
                err.code,
                "device_error"
                    | "device_offline"
                    | "unauthorized"
                    | "backend_unavailable"
                    | "integrity"
            ) {
                *slot = None;
            }
            Err(err)
        }
    }
}

#[async_trait]
impl MediaBackend for IosBackend {
    fn info(&self) -> DeviceInfo {
        self.info.read().clone()
    }

    async fn refresh_info(&self) -> AppResult<DeviceInfo> {
        let mut info = match self.call(|resp| IosRequest::Info { resp }).await {
            Ok(info) => info,
            Err(err) => {
                let mut info = self.info.read().clone();
                info.status = match err.code {
                    "unauthorized" => DeviceStatus::Unauthorized,
                    "backend_unavailable" => DeviceStatus::BackendUnavailable,
                    "device_offline" => DeviceStatus::Disconnected,
                    _ => DeviceStatus::Error,
                };
                info.status_message = Some(err.message.clone());
                info.last_seen = util::now_unix();
                *self.info.write() = info;
                return Err(err);
            }
        };
        info.id = self.id.clone();
        info.last_seen = util::now_unix();
        info.status = DeviceStatus::Ready;
        info.status_message = None;
        *self.info.write() = info.clone();
        Ok(info)
    }

    async fn storages(&self) -> AppResult<Vec<StorageInfo>> {
        Ok(self.call(|resp| IosRequest::Info { resp }).await?.storage)
    }

    async fn list(&self, parent: &str) -> AppResult<Vec<DeviceEntry>> {
        let parent = parent.to_string();
        self.call(|resp| IosRequest::List { path: parent, resp })
            .await
    }

    async fn download(
        &self,
        object_id: &str,
        dest: &Path,
        progress: ProgressFn,
        cancel: CancelToken,
    ) -> AppResult<DownloadOutcome> {
        let object_id = object_id.to_string();
        let dest = dest.to_path_buf();
        self.call(|resp| IosRequest::Download {
            object_id,
            dest,
            progress,
            cancel,
            resp,
        })
        .await
    }

    async fn upload(
        &self,
        _local: &Path,
        _parent: &str,
        _name: &str,
        _progress: ProgressFn,
        _cancel: CancelToken,
    ) -> AppResult<String> {
        Err(AppError::unsupported(
            "PhotoBridge cannot import photos into the iPhone Photos library. Free, documented \
             tools only expose the camera roll read-only. Use AirDrop, the Files app or the \
             Apple Devices app to add photos to an iPhone.",
        ))
    }

    async fn create_folder(&self, _parent: &str, _name: &str) -> AppResult<String> {
        Err(AppError::unsupported(
            "The iPhone file service is used read-only by PhotoBridge",
        ))
    }

    async fn delete(&self, _object_ids: &[String]) -> AppResult<()> {
        Err(AppError::unsupported(
            "Deleting photos from an iPhone is disabled to protect the library. Use the Photos \
             app on the iPhone.",
        ))
    }

    async fn hash_object(&self, object_id: &str, cancel: CancelToken) -> AppResult<(u64, String)> {
        let object_id = object_id.to_string();
        self.call(|resp| IosRequest::Hash {
            object_id,
            cancel,
            resp,
        })
        .await
    }

    fn writes_photo_library(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn afc_paths_are_absolute_and_safe() {
        assert_eq!(
            afc_path("/DCIM/100APPLE/IMG_0001.JPG").unwrap(),
            "/DCIM/100APPLE/IMG_0001.JPG"
        );
        assert_eq!(afc_path("/").unwrap(), "/");
        assert_eq!(afc_path("///DCIM//100APPLE//").unwrap(), "/DCIM/100APPLE");
        assert!(afc_path("DCIM/100APPLE").is_err());
        assert!(afc_path("/DCIM/../private").is_err());
        assert!(afc_path("/DCIM/..\\private").is_err());
        assert!(join_afc_path("/", "DCIM").is_ok());
        assert!(join_afc_path("/DCIM", "../x").is_err());
        assert!(join_afc_path("/DCIM", "a/b").is_err());
        assert!(join_afc_path("/DCIM", "a\0b").is_err());
    }
}
