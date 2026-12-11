//! Minimal local file logging. No telemetry, no network.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn init(dir: &Path) {
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let path = dir.join("photobridge.log");
    let _ = LOG_PATH.set(path);
    info("PhotoBridge logging initialized");
}

fn write(level: &str, message: &str) {
    let Some(path) = LOG_PATH.get() else {
        eprintln!("[{level}] {message}");
        return;
    };
    // Keep the log bounded (5 MB) without extra dependencies.
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > 5 * 1024 * 1024 {
            let rotated = path.with_extension("log.1");
            let _ = fs::rename(path, rotated);
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "{stamp} [{level}] {message}");
    }
    if cfg!(debug_assertions) {
        eprintln!("[{level}] {message}");
    }
}

pub fn info(message: impl AsRef<str>) {
    write("INFO", message.as_ref());
}

pub fn warn(message: impl AsRef<str>) {
    write("WARN", message.as_ref());
}

pub fn error(message: impl AsRef<str>) {
    write("ERROR", message.as_ref());
}
