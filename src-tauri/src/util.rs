//! Small, dependency-free helpers used across the application.

use crate::models::MediaType;
use std::path::{Path, PathBuf};

pub const PHOTO_EXTS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "heic", "heif", "avif", "webp", "gif", "bmp", "tif",
    "tiff",
];

pub const RAW_EXTS: &[&str] = &[
    "dng", "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "raf", "rw2", "orf", "srw", "pef",
    "raw", "3fr", "erf", "kdc", "mrw", "x3f",
];

pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "mov", "m4v", "3gp", "3g2", "avi", "mkv", "webm", "wmv", "asf", "mts", "m2ts", "mpeg",
    "mpg", "insv", "lrv",
];

pub const AUDIO_EXTS: &[&str] = &[
    "m4a", "mp3", "aac", "wav", "flac", "ogg", "oga", "opus", "amr",
];

/// Sidecars that must travel with a photo to keep the original library semantics.
pub const AUX_EXTS: &[&str] = &["aae", "xmp", "thm", "lrv", "dop", "pp3"];

pub fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Stable, privacy-preserving identifier derived from user/device data.
pub fn stable_id(prefix: &str, material: &str) -> String {
    let hash = blake3::hash(material.as_bytes());
    let short = hash.to_hex();
    format!("{prefix}:{}", &short[..24])
}

pub fn ext_lower(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

pub fn stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name)
        .to_string()
}

pub fn media_type_from_name(name: &str) -> MediaType {
    let Some(ext) = ext_lower(name) else {
        return MediaType::Other;
    };
    if PHOTO_EXTS.contains(&ext.as_str()) {
        // A photo whose stem is shared with a .MOV is still classified as a photo;
        // the scanner marks Live Photo pairs explicitly.
        MediaType::Photo
    } else if RAW_EXTS.contains(&ext.as_str()) {
        MediaType::Raw
    } else if VIDEO_EXTS.contains(&ext.as_str()) {
        MediaType::Video
    } else if AUDIO_EXTS.contains(&ext.as_str()) {
        MediaType::Audio
    } else {
        MediaType::Other
    }
}

pub fn is_media_ext(ext: &str) -> bool {
    PHOTO_EXTS.contains(&ext)
        || RAW_EXTS.contains(&ext)
        || VIDEO_EXTS.contains(&ext)
        || AUDIO_EXTS.contains(&ext)
}

pub fn is_aux_ext(ext: &str) -> bool {
    AUX_EXTS.contains(&ext)
}

pub fn companion_key(name: &str) -> Option<String> {
    let ext = ext_lower(name)?;
    if !(PHOTO_EXTS.contains(&ext.as_str())
        || VIDEO_EXTS.contains(&ext.as_str())
        || RAW_EXTS.contains(&ext.as_str()))
    {
        return None;
    }
    Some(stem(name).to_lowercase())
}

/// Sanitize a file name for the Windows filesystem while preserving Unicode,
/// the extension and the original bytes of the file itself.
pub fn sanitize_file_name(input: &str, fallback: &str) -> String {
    let mut name: String = input
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();

    name = name.trim().trim_matches(['.', ' ']).to_string();
    if name.is_empty() {
        name = fallback.to_string();
    }

    let upper = name.to_ascii_uppercase();
    let stem_upper = upper.split('.').next().unwrap_or("").to_string();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if reserved.contains(&stem_upper.as_str()) {
        name = format!("_{name}");
    }

    truncate_utf8(&name, 180)
}

/// Truncate on a char boundary, keeping the extension when possible.
pub fn truncate_utf8(name: &str, max_chars: usize) -> String {
    if name.chars().count() <= max_chars {
        return name.to_string();
    }
    let path = Path::new(name);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let stem_part = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let keep = max_chars.saturating_sub(ext.chars().count() + 1);
    let mut out: String = stem_part.chars().take(keep).collect();
    if !ext.is_empty() {
        out.push('.');
        out.push_str(ext);
    }
    out
}

/// `photo.jpg` -> `photo (1).jpg`, avoiding collisions on disk.
pub fn unique_path_in(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    for i in 1..10_000u32 {
        let candidate = dir.join(unique_name(name, i));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(unique_name(name, 10_000))
}

/// Generate a non-colliding name: `photo.jpg` + 1 -> `photo (1).jpg`.
/// The extension and Unicode characters are preserved.
pub fn unique_name(name: &str, attempt: u32) -> String {
    if attempt == 0 {
        return name.to_string();
    }
    let path = Path::new(name);
    let stem_part = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.is_empty() {
        format!("{stem_part} ({attempt})")
    } else {
        format!("{stem_part} ({attempt}).{ext}")
    }
}

/// Ensure a relative object id cannot escape the base directory.
pub fn safe_relative_join(base: &Path, relative: &str) -> Option<PathBuf> {
    let cleaned = relative.replace('\\', "/");
    let mut out = base.to_path_buf();
    for part in cleaned.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        // Reject Windows drive/UNC tricks inside a relative path.
        if part.contains(':') {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

pub fn normalize_relative_path(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches('/').to_string()
}

pub fn parse_ext_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|v| v.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .collect()
}

/// Format bytes for logs (the UI formats numbers itself).
pub fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn ensure_parent(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_invalid_windows_characters() {
        assert_eq!(sanitize_file_name("a:b*c?.jpg", "x"), "a_b_c_.jpg");
        assert_eq!(sanitize_file_name("CON.txt", "x"), "_CON.txt");
        assert_eq!(sanitize_file_name("  ..  ", "fallback.jpg"), "fallback.jpg");
    }

    #[test]
    fn keeps_unicode_names() {
        let name = "Fotos_Álbum_日本語_📷.jpeg";
        assert_eq!(sanitize_file_name(name, "x"), name);
    }

    #[test]
    fn truncates_while_keeping_extension() {
        let long = format!("{}.jpg", "ü".repeat(400));
        let out = sanitize_file_name(&long, "x");
        assert!(out.ends_with(".jpg"));
        assert!(out.chars().count() <= 180);
    }

    #[test]
    fn classifies_media_types() {
        assert_eq!(media_type_from_name("IMG_0001.HEIC"), MediaType::Photo);
        assert_eq!(media_type_from_name("clip.MP4"), MediaType::Video);
        assert_eq!(media_type_from_name("IMG_0001.DNG"), MediaType::Raw);
        assert_eq!(media_type_from_name("notes.txt"), MediaType::Other);
    }

    #[test]
    fn rejects_path_traversal() {
        let base = Path::new("C:/photos");
        assert!(safe_relative_join(base, "../../windows/system32").is_none());
        assert_eq!(
            safe_relative_join(base, "DCIM/100APPLE/IMG_1.JPG").unwrap(),
            Path::new("C:/photos/DCIM/100APPLE/IMG_1.JPG")
        );
    }

    #[test]
    fn unique_path_adds_counter() {
        let dir = std::env::temp_dir().join(format!("pb-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jpg"), b"x").unwrap();
        let p = unique_path_in(&dir, "a.jpg");
        assert_eq!(p.file_name().unwrap(), "a (1).jpg");
        std::fs::remove_dir_all(&dir).ok();
    }
}
