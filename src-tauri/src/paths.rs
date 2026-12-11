//! Filesystem locations used by PhotoBridge.
//!
//! Everything is local; nothing is uploaded. Tests can build paths from a
//! temporary directory without starting Tauri.

use crate::errors::{AppError, AppResult};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub staging_dir: PathBuf,
    pub thumbnails_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl AppPaths {
    pub fn new(base: impl Into<PathBuf>, staging_override: Option<PathBuf>) -> Self {
        let base = base.into();
        let staging_dir = staging_override.unwrap_or_else(|| base.join("staging"));
        Self {
            db_path: base.join("photobridge.db"),
            thumbnails_dir: base.join("thumbnails"),
            logs_dir: base.join("logs"),
            staging_dir,
            data_dir: base,
        }
    }

    pub fn ensure(&self) -> AppResult<()> {
        for dir in [
            &self.data_dir,
            &self.staging_dir,
            &self.thumbnails_dir,
            &self.logs_dir,
        ] {
            std::fs::create_dir_all(dir)
                .map_err(|e| AppError::io(format!("Cannot create {}: {e}", dir.display())))?;
        }
        Ok(())
    }

    pub fn thumbnail_path(&self, media_id: &str, size: u32) -> PathBuf {
        let hash = blake3::hash(media_id.as_bytes()).to_hex().to_string();
        let (bucket, rest) = hash.split_at(2);
        self.thumbnails_dir
            .join(bucket)
            .join(format!("{rest}-{size}.jpg"))
    }

    pub fn staging_file(&self, transfer_id: &str, name: &str) -> PathBuf {
        let safe = crate::util::sanitize_file_name(name, "media");
        self.staging_dir.join(format!(
            "{}-{safe}",
            &transfer_id[..transfer_id.len().min(12)]
        ))
    }

    pub fn is_inside_data_dir(&self, path: &Path) -> bool {
        let Ok(path) = path.canonicalize() else {
            return false;
        };
        let Ok(base) = self.data_dir.canonicalize() else {
            return false;
        };
        path.starts_with(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_created_and_stable() {
        let base = std::env::temp_dir().join(format!("pb-paths-{}", crate::util::new_id()));
        let paths = AppPaths::new(&base, None);
        paths.ensure().unwrap();
        assert!(base.join("staging").is_dir());
        assert!(base.join("thumbnails").is_dir());
        let a = paths.thumbnail_path("media-1", 512);
        let b = paths.thumbnail_path("media-1", 512);
        let c = paths.thumbnail_path("media-2", 512);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.to_string_lossy().ends_with("-512.jpg"));
        let staging = paths.staging_file("0123456789abcdef", "../weird/name.jpg");
        assert_eq!(staging.parent().unwrap(), paths.staging_dir);
        assert!(!staging.to_string_lossy().contains(".."));
        std::fs::remove_dir_all(&base).ok();
    }
}
