//! Metadata extraction with `nom-exif`.
//!
//! Rules from the product requirements:
//! * never re-encode or rewrite originals,
//! * keep EXIF/IPTC/XMP/GPS/QuickTime untouched (they travel byte-for-byte),
//! * distinguish **capture** date (EXIF `DateTimeOriginal`), **modification**
//!   date and **creation** date; the scanner stores each separately,
//! * a metadata failure is recorded, never fatal, and never invented.
//!
//! `nom-exif` reads JPEG, HEIC/HEIF, AVIF, PNG, TIFF, WebP, CR3, RAF, MOV/MP4.
//! RAW files that are TIFF-based (DNG, NEF, ARW, CR2, ORF...) are parsed as
//! TIFF; unsupported RAW variants simply report a note.

use crate::models::MediaItem;
use nom_exif::{EntryValue, ExifTag, Metadata, TrackInfoTag};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedMetadata {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<i64>,
    pub taken_at: Option<i64>,
    pub taken_tz: Option<i32>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
    pub orientation: Option<u32>,
    pub exif: Value,
    pub has_embedded_track: bool,
    pub notes: Vec<String>,
}

impl ParsedMetadata {
    pub fn apply_to(&self, item: &mut MediaItem) {
        if self.width.is_some() {
            item.width = self.width;
        }
        if self.height.is_some() {
            item.height = self.height;
        }
        if self.duration_ms.is_some() {
            item.duration_ms = self.duration_ms;
        }
        if self.taken_at.is_some() {
            item.taken_at = self.taken_at;
        }
        if self.taken_tz.is_some() {
            item.taken_tz = self.taken_tz;
        }
        if self.camera.is_some() {
            item.camera = self.camera.clone();
        }
        if self.lens.is_some() {
            item.lens = self.lens.clone();
        }
        if self.gps_lat.is_some() {
            item.gps_lat = self.gps_lat;
        }
        if self.gps_lon.is_some() {
            item.gps_lon = self.gps_lon;
        }
        if !self.exif.is_null() {
            item.exif_json = serde_json::to_string(&self.exif).ok();
        }
    }

    pub fn merge_file_dates(&mut self, path: &Path) {
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        if self.taken_at.is_none() {
            if let Ok(modified) = meta.modified() {
                self.taken_at = modified
                    .duration_since(UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_secs() as i64);
                self.notes
                    .push("Capture date was unknown; file modification time used.".into());
            }
        }
    }
}

/// Best-effort read. Never fails the gallery/transfer: the caller receives an
/// empty struct with a note instead.
pub fn read_file(path: &Path) -> ParsedMetadata {
    let mut parsed = match nom_exif::read_metadata(path) {
        Ok(metadata) => from_metadata(metadata),
        Err(err) => {
            let mut parsed = ParsedMetadata::default();
            parsed
                .notes
                .push(format!("Metadata could not be read: {err}"));
            parsed
        }
    };
    // PNG (and some simple formats) carry dimensions outside EXIF. The image
    // decoder knows them without touching the original bytes.
    if parsed.width.is_none() || parsed.height.is_none() {
        if let Ok((width, height)) = image::image_dimensions(path) {
            parsed.width.get_or_insert(width);
            parsed.height.get_or_insert(height);
        }
    }
    if parsed.taken_at.is_none() {
        parsed.merge_file_dates(path);
    }
    parsed
}

#[allow(clippy::field_reassign_with_default)]
pub fn from_metadata(metadata: Metadata) -> ParsedMetadata {
    match metadata {
        Metadata::Exif(exif) => {
            let mut out = ParsedMetadata::default();
            out.has_embedded_track = exif.has_embedded_track();

            out.camera = text(&exif, ExifTag::Make).or_else(|| text(&exif, ExifTag::Model));
            if let (Some(make), Some(model)) =
                (text(&exif, ExifTag::Make), text(&exif, ExifTag::Model))
            {
                out.camera = Some(format!("{make} {model}"));
            }
            out.lens = text(&exif, ExifTag::LensModel);
            out.width = exif
                .get(ExifTag::ExifImageWidth)
                .or_else(|| exif.get(ExifTag::ImageWidth))
                .and_then(EntryValue::as_u32)
                .filter(|v| *v > 0);
            out.height = exif
                .get(ExifTag::ExifImageHeight)
                .or_else(|| exif.get(ExifTag::ImageHeight))
                .and_then(EntryValue::as_u32)
                .filter(|v| *v > 0);
            out.orientation = exif
                .get(ExifTag::Orientation)
                .and_then(EntryValue::as_u16)
                .map(u32::from);
            if let Some(dt) = exif
                .get(ExifTag::DateTimeOriginal)
                .or_else(|| exif.get(ExifTag::CreateDate))
                .or_else(|| exif.get(ExifTag::ModifyDate))
                .and_then(EntryValue::as_datetime)
            {
                set_datetime(&mut out, dt);
            }
            if let Some(gps) = exif.gps_info() {
                out.gps_lat = gps.latitude_decimal();
                out.gps_lon = gps.longitude_decimal();
            }

            let mut map = Map::new();
            for (key, value) in [
                ("Make", text(&exif, ExifTag::Make)),
                ("Model", text(&exif, ExifTag::Model)),
                ("LensModel", text(&exif, ExifTag::LensModel)),
                ("Software", text(&exif, ExifTag::Software)),
                ("DateTimeOriginal", text(&exif, ExifTag::DateTimeOriginal)),
                ("CreateDate", text(&exif, ExifTag::CreateDate)),
                ("ModifyDate", text(&exif, ExifTag::ModifyDate)),
                ("Copyright", text(&exif, ExifTag::Copyright)),
                (
                    "ISO",
                    exif.get(ExifTag::ISOSpeedRatings)
                        .and_then(EntryValue::as_u32)
                        .map(|v| v.to_string()),
                ),
                (
                    "ExposureTime",
                    exif.get(ExifTag::ExposureTime)
                        .and_then(EntryValue::as_urational)
                        .and_then(|r| r.to_f64())
                        .map(|v| format!("{v:.6}")),
                ),
                (
                    "FNumber",
                    exif.get(ExifTag::FNumber)
                        .and_then(EntryValue::as_urational)
                        .and_then(|r| r.to_f64())
                        .map(|v| format!("f/{v:.1}")),
                ),
                (
                    "FocalLength",
                    exif.get(ExifTag::FocalLength)
                        .and_then(EntryValue::as_urational)
                        .and_then(|r| r.to_f64())
                        .map(|v| format!("{v:.1} mm")),
                ),
            ] {
                if let Some(value) = value {
                    map.insert(key.to_string(), Value::String(value));
                }
            }
            if let Some(lat) = out.gps_lat {
                map.insert("GPSLatitude".into(), json!(lat));
            }
            if let Some(lon) = out.gps_lon {
                map.insert("GPSLongitude".into(), json!(lon));
            }
            if let Some(w) = out.width {
                map.insert("PixelWidth".into(), json!(w));
            }
            if let Some(h) = out.height {
                map.insert("PixelHeight".into(), json!(h));
            }
            out.exif = Value::Object(map);
            if out.exif.as_object().map(|m| m.is_empty()).unwrap_or(true) && !out.has_embedded_track
            {
                out.notes
                    .push("No EXIF fields were present in this file.".into());
            }
            out
        }
        Metadata::Track(track) => {
            let mut out = ParsedMetadata::default();
            out.camera = track
                .get(TrackInfoTag::Make)
                .and_then(EntryValue::as_str)
                .map(str::to_string);
            if let (Some(make), Some(model)) = (
                track.get(TrackInfoTag::Make).and_then(EntryValue::as_str),
                track.get(TrackInfoTag::Model).and_then(EntryValue::as_str),
            ) {
                out.camera = Some(format!("{make} {model}"));
            }
            out.width = track
                .get(TrackInfoTag::Width)
                .and_then(EntryValue::as_u32)
                .filter(|v| *v > 0);
            out.height = track
                .get(TrackInfoTag::Height)
                .and_then(EntryValue::as_u32)
                .filter(|v| *v > 0);
            out.duration_ms = track
                .get(TrackInfoTag::DurationMs)
                .and_then(EntryValue::as_u64)
                .map(|v| v as i64);
            if let Some(dt) = track
                .get(TrackInfoTag::CreateDate)
                .and_then(EntryValue::as_datetime)
            {
                set_datetime(&mut out, dt);
            }
            if let Some(gps) = track.gps_info() {
                out.gps_lat = gps.latitude_decimal();
                out.gps_lon = gps.longitude_decimal();
            }
            let mut map = Map::new();
            for (key, value) in [
                (
                    "Make",
                    track.get(TrackInfoTag::Make).and_then(EntryValue::as_str),
                ),
                (
                    "Model",
                    track.get(TrackInfoTag::Model).and_then(EntryValue::as_str),
                ),
                (
                    "Software",
                    track
                        .get(TrackInfoTag::Software)
                        .and_then(EntryValue::as_str),
                ),
            ] {
                if let Some(v) = value {
                    map.insert(key.into(), Value::String(v.to_string()));
                }
            }
            if let Some(duration) = out.duration_ms {
                map.insert("DurationMs".into(), json!(duration));
            }
            if let Some(lat) = out.gps_lat {
                map.insert("GPSLatitude".into(), json!(lat));
            }
            if let Some(lon) = out.gps_lon {
                map.insert("GPSLongitude".into(), json!(lon));
            }
            out.exif = Value::Object(map);
            if out.exif.as_object().map(|m| m.is_empty()).unwrap_or(true) {
                out.notes
                    .push("No QuickTime track metadata was present in this video.".into());
            }
            out
        }
    }
}

fn text(exif: &nom_exif::Exif, tag: ExifTag) -> Option<String> {
    exif.get(tag)
        .and_then(EntryValue::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn set_datetime(out: &mut ParsedMetadata, dt: nom_exif::ExifDateTime) {
    match dt.aware() {
        Some(aware) => {
            out.taken_at = Some(aware.timestamp());
            out.taken_tz = Some(aware.offset().local_minus_utc());
        }
        None => {
            out.taken_at = Some(dt.into_naive().and_utc().timestamp());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn missing_metadata_is_reported_not_fatal() {
        let dir = std::env::temp_dir().join(format!("pb-meta-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("not-an-image.jpg");
        std::fs::write(&path, b"definitely not a jpeg").unwrap();
        let parsed = read_file(&path);
        assert!(!parsed.notes.is_empty());
        assert!(parsed.taken_at.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn png_metadata_reads_dimensions() {
        let dir = std::env::temp_dir().join(format!("pb-meta-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plain.png");
        let image: ImageBuffer<Rgba<u8>, _> =
            ImageBuffer::from_pixel(64, 32, Rgba([10, 20, 30, 255]));
        image.save(&path).unwrap();
        let parsed = read_file(&path);
        assert_eq!(parsed.width, Some(64));
        assert_eq!(parsed.height, Some(32));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn metadata_applies_to_media_item() {
        let mut item = MediaItem {
            id: "m".into(),
            device_id: "d".into(),
            object_id: "o".into(),
            parent_id: None,
            path: None,
            name: "x.jpg".into(),
            ext: Some("jpg".into()),
            mime: None,
            media_type: crate::models::MediaType::Photo,
            size: None,
            width: None,
            height: None,
            duration_ms: None,
            taken_at: None,
            taken_tz: None,
            created_at: None,
            modified_at: None,
            hash: None,
            camera: None,
            lens: None,
            gps_lat: None,
            gps_lon: None,
            exif_json: None,
            companion_of: None,
            indexed_at: 0,
            has_thumbnail: false,
            is_duplicate: false,
        };
        let parsed = ParsedMetadata {
            width: Some(10),
            height: Some(20),
            camera: Some("Test".into()),
            ..Default::default()
        };
        parsed.apply_to(&mut item);
        assert_eq!(item.width, Some(10));
        assert_eq!(item.camera.as_deref(), Some("Test"));
    }
}
