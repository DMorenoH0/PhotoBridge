//! Local folder backend.
//!
//! Used as a safe transfer target ("Save to folder…") and as a source for
//! folder imports. Never modifies existing files, never deletes without an
//! explicit user request.

use super::{CancelToken, DownloadOutcome, MediaBackend, ProgressFn};
use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::util;
use async_trait::async_trait;
use parking_lot::RwLock;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct FolderBackend {
    root: PathBuf,
    info: RwLock<DeviceInfo>,
}

impl FolderBackend {
    pub fn new(path: &Path) -> AppResult<Arc<Self>> {
        let canonical = fs::canonicalize(path).map_err(|e| {
            AppError::invalid(format!("The folder {} cannot be used: {e}", path.display()))
        })?;
        if !canonical.is_dir() {
            return Err(AppError::invalid("The selected path is not a folder"));
        }
        let name = canonical
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Folder")
            .to_string();
        let id = util::stable_id("folder", &canonical.to_string_lossy().to_lowercase());
        let storage = vec![StorageInfo {
            id: "root".into(),
            description: name.clone(),
            capacity_bytes: None,
            free_bytes: None,
            storage_type: Some(3),
        }];
        let info = DeviceInfo {
            id: id.clone(),
            kind: DeviceKind::Folder,
            backend: "folder".into(),
            name,
            manufacturer: None,
            model: Some(canonical.display().to_string()),
            serial: None,
            status: DeviceStatus::Ready,
            status_message: None,
            connection: "local".into(),
            capabilities: Capabilities {
                read: true,
                write: true,
                delete: true,
                create_folders: true,
                device_thumbnails: false,
                write_photo_library: true,
            },
            storage,
            last_seen: util::now_unix(),
        };
        let backend = Arc::new(Self {
            root: canonical,
            info: RwLock::new(info),
        });
        Ok(backend)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve(&self, object_id: &str) -> AppResult<PathBuf> {
        if object_id.is_empty() {
            return Ok(self.root.clone());
        }
        util::safe_relative_join(&self.root, object_id)
            .ok_or_else(|| AppError::invalid("Invalid relative path for folder device"))
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .map(|p| util::normalize_relative_path(&p.to_string_lossy()))
            .unwrap_or_default()
    }

    fn disk_storage(&self) -> Option<StorageInfo> {
        disk_space(&self.root).map(|(free, total)| StorageInfo {
            id: "root".into(),
            description: self
                .root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Folder")
                .to_string(),
            capacity_bytes: Some(total),
            free_bytes: Some(free),
            storage_type: Some(3),
        })
    }
}

#[async_trait]
impl MediaBackend for FolderBackend {
    fn info(&self) -> DeviceInfo {
        let mut info = self.info.read().clone();
        if let Some(storage) = self.disk_storage() {
            info.storage = vec![storage];
        }
        info
    }

    async fn refresh_info(&self) -> AppResult<DeviceInfo> {
        let mut info = self.info.read().clone();
        if let Some(storage) = self.disk_storage() {
            info.storage = vec![storage];
        }
        info.last_seen = util::now_unix();
        *self.info.write() = info.clone();
        Ok(info)
    }

    async fn storages(&self) -> AppResult<Vec<StorageInfo>> {
        Ok(self.info().storage)
    }

    async fn list(&self, parent: &str) -> AppResult<Vec<DeviceEntry>> {
        let dir = self.resolve(parent)?;
        let mut entries = Vec::new();
        let read_dir = fs::read_dir(&dir)
            .map_err(|e| AppError::io(format!("Cannot read {}: {e}", dir.display())))?;
        for entry in read_dir.flatten() {
            let path = entry.path();
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            if file_name.is_empty() || file_name.starts_with('.') {
                continue;
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let is_folder = meta.is_dir();
            let media_type = util::media_type_from_name(&file_name);
            if !is_folder {
                let ext = util::ext_lower(&file_name).unwrap_or_default();
                if !util::is_media_ext(&ext) && !util::is_aux_ext(&ext) {
                    continue;
                }
            }
            let object_id = self.relative(&path);
            entries.push(DeviceEntry {
                object_id: object_id.clone(),
                parent_id: parent.to_string(),
                name: file_name.clone(),
                is_folder,
                size: if is_folder { None } else { Some(meta.len()) },
                media_type,
                mime: mime_guess::from_path(&path).first_raw().map(str::to_string),
                modified_at: meta.modified().ok().map(system_time_to_unix),
                created_at: meta.created().ok().map(system_time_to_unix),
                companion_key: Some(format!(
                    "{parent}/{}",
                    util::stem(&file_name).to_lowercase()
                )),
            });
        }
        entries.sort_by(|a, b| {
            b.is_folder
                .cmp(&a.is_folder)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }

    async fn download(
        &self,
        object_id: &str,
        dest: &Path,
        progress: ProgressFn,
        cancel: CancelToken,
    ) -> AppResult<DownloadOutcome> {
        let source = self.resolve(object_id)?;
        let mut input = File::open(&source)
            .map_err(|e| AppError::io(format!("Cannot open {}: {e}", source.display())))?;
        util::ensure_parent(dest)?;
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)
            .map_err(|e| AppError::io(format!("Cannot create {}: {e}", dest.display())))?;
        let mut output = BufWriter::with_capacity(1 << 20, output);
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            cancel.check()?;
            let read = input.read(&mut buf)?;
            if read == 0 {
                break;
            }
            output.write_all(&buf[..read])?;
            hasher.update(&buf[..read]);
            total += read as u64;
            progress(total);
        }
        output.flush()?;
        output.get_ref().sync_all()?;
        Ok(DownloadOutcome {
            bytes: total,
            blake3: hasher.finalize().to_hex().to_string(),
        })
    }

    async fn upload(
        &self,
        local: &Path,
        parent: &str,
        name: &str,
        progress: ProgressFn,
        cancel: CancelToken,
    ) -> AppResult<String> {
        let dir = self.resolve(parent)?;
        if !dir.is_dir() {
            return Err(AppError::invalid("Destination folder does not exist"));
        }
        let safe_name = util::sanitize_file_name(name, "file");
        let target = dir.join(&safe_name);
        let mut input = File::open(local)?;
        // create_new guarantees we never overwrite a user file silently.
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    AppError::new("conflict", format!("{safe_name} already exists"))
                } else {
                    AppError::io(format!("Cannot write {}: {e}", target.display()))
                }
            })?;
        let mut output = BufWriter::with_capacity(1 << 20, output);
        let mut total = 0u64;
        let mut buf = vec![0u8; 1 << 20];
        let result: AppResult<()> = (|| {
            loop {
                cancel.check()?;
                let read = input.read(&mut buf)?;
                if read == 0 {
                    break;
                }
                output.write_all(&buf[..read])?;
                total += read as u64;
                progress(total);
            }
            output.flush()?;
            output.get_ref().sync_all()?;
            Ok(())
        })();
        if let Err(err) = result {
            drop(output);
            let _ = fs::remove_file(&target);
            return Err(err);
        }
        Ok(self.relative(&target))
    }

    async fn create_folder(&self, parent: &str, name: &str) -> AppResult<String> {
        let dir = self.resolve(parent)?;
        let safe = util::sanitize_file_name(name, "New folder");
        let target = dir.join(safe);
        fs::create_dir(&target)
            .map_err(|e| AppError::io(format!("Cannot create {}: {e}", target.display())))?;
        Ok(self.relative(&target))
    }

    async fn delete(&self, object_ids: &[String]) -> AppResult<()> {
        let mut errors = Vec::new();
        for id in object_ids {
            match self.resolve(id) {
                Ok(path) => {
                    if let Err(e) = trash::delete(&path) {
                        errors.push(format!("{}: {e}", path.display()));
                    }
                }
                Err(e) => errors.push(e.message),
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(AppError::io(format!(
                "Some items could not be moved to the Recycle Bin: {}",
                errors.join("; ")
            )))
        }
    }

    async fn hash_object(&self, object_id: &str, cancel: CancelToken) -> AppResult<(u64, String)> {
        let path = self.resolve(object_id)?;
        hash_file(&path, &cancel)
    }

    fn writes_photo_library(&self) -> bool {
        true
    }
}

pub fn hash_file(path: &Path, cancel: &CancelToken) -> AppResult<(u64, String)> {
    let mut file = File::open(path)
        .map_err(|e| AppError::io(format!("Cannot open {}: {e}", path.display())))?;
    let mut hasher = blake3::Hasher::new();
    let mut total = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        cancel.check()?;
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        total += read as u64;
    }
    Ok((total, hasher.finalize().to_hex().to_string()))
}

fn system_time_to_unix(time: std::time::SystemTime) -> i64 {
    time.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(windows)]
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide = HSTRING::from(path);
    let mut free_to_caller = 0u64;
    let mut total = 0u64;
    let mut free_total = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(
            &wide,
            Some(&mut free_to_caller),
            Some(&mut total),
            Some(&mut free_total),
        )
        .ok()?;
    }
    Some((free_to_caller, total))
}

#[cfg(not(windows))]
fn disk_space(_path: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn folder_backend_roundtrip() {
        let dir = std::env::temp_dir().join(format!("pb-folder-{}", util::new_id()));
        let source_dir = dir.join("source");
        let dest_dir = dir.join("dest");
        fs::create_dir_all(&source_dir).unwrap();
        fs::create_dir_all(&dest_dir).unwrap();
        fs::write(source_dir.join("IMG_0001.JPG"), b"hello photo").unwrap();
        fs::create_dir_all(source_dir.join("Sub")).unwrap();
        fs::write(source_dir.join("Sub/VID_0001.mov"), b"video").unwrap();
        fs::write(source_dir.join("notes.txt"), b"ignore").unwrap();

        let source = FolderBackend::new(&source_dir).unwrap();
        let entries = source.list("").await.unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"IMG_0001.JPG"));
        assert!(names.contains(&"Sub"));
        assert!(!names.contains(&"notes.txt"));

        let dest = FolderBackend::new(&dest_dir).unwrap();
        let stage = dir.join("stage.jpg");
        let progress = Arc::new(|_| ()) as ProgressFn;
        let outcome = source
            .download("IMG_0001.JPG", &stage, progress, CancelToken::new())
            .await
            .unwrap();
        assert_eq!(outcome.bytes, 11);
        assert_eq!(
            outcome.blake3,
            blake3::hash(b"hello photo").to_hex().to_string()
        );

        let progress = Arc::new(|_| ()) as ProgressFn;
        dest.upload(&stage, "", "copy.jpg", progress, CancelToken::new())
            .await
            .unwrap();
        assert_eq!(fs::read(dest_dir.join("copy.jpg")).unwrap(), b"hello photo");
        let again = dest
            .upload(&stage, "", "copy.jpg", Arc::new(|_| ()), CancelToken::new())
            .await;
        assert!(again.is_err());

        let (bytes, hash) = dest
            .hash_object("copy.jpg", CancelToken::new())
            .await
            .unwrap();
        assert_eq!(bytes, 11);
        assert_eq!(hash, outcome.blake3);
        fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn folder_backend_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!("pb-folder-{}", util::new_id()));
        fs::create_dir_all(&dir).unwrap();
        let backend = FolderBackend::new(&dir).unwrap();
        assert!(backend.resolve("../other").is_err());
        fs::remove_dir_all(&dir).ok();
    }
}
