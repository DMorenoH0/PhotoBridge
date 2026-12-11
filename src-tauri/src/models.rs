//! Domain types shared by the backends, the database and the Tauri layer.

use serde::{Deserialize, Serialize};

pub const ANDROID: &str = "android";
pub const IOS: &str = "ios";
pub const FOLDER: &str = "folder";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Android,
    Ios,
    Folder,
    Other,
}

impl DeviceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceKind::Android => ANDROID,
            DeviceKind::Ios => IOS,
            DeviceKind::Folder => FOLDER,
            DeviceKind::Other => "other",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Self {
        match value {
            ANDROID => DeviceKind::Android,
            IOS => DeviceKind::Ios,
            FOLDER => DeviceKind::Folder,
            _ => DeviceKind::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    /// The device is reachable and can be used.
    Ready,
    /// The device is connected but locked / waiting for the user to trust the computer.
    Unauthorized,
    /// A backend/runtime is missing (for example libimobiledevice for iOS).
    BackendUnavailable,
    /// The device disappeared while it was in use.
    Disconnected,
    /// An error occurred while probing the device.
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaType {
    Photo,
    Video,
    Raw,
    LivePhoto,
    Audio,
    Other,
}

impl MediaType {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaType::Photo => "photo",
            MediaType::Video => "video",
            MediaType::Raw => "raw",
            MediaType::LivePhoto => "live_photo",
            MediaType::Audio => "audio",
            MediaType::Other => "other",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Self {
        match value {
            "photo" => MediaType::Photo,
            "video" => MediaType::Video,
            "raw" => MediaType::Raw,
            "live_photo" => MediaType::LivePhoto,
            "audio" => MediaType::Audio,
            _ => MediaType::Other,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Capabilities {
    pub read: bool,
    pub write: bool,
    pub delete: bool,
    pub create_folders: bool,
    /// The backend can fetch pre-rendered thumbnails from the device itself.
    pub device_thumbnails: bool,
    /// Writing into the device photo library is supported by the documented protocol.
    pub write_photo_library: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StorageInfo {
    pub id: String,
    pub description: String,
    pub capacity_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub storage_type: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub kind: DeviceKind,
    pub backend: String,
    pub name: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub status: DeviceStatus,
    pub status_message: Option<String>,
    pub connection: String,
    pub capabilities: Capabilities,
    pub storage: Vec<StorageInfo>,
    pub last_seen: i64,
}

impl DeviceInfo {
    pub fn can_read(&self) -> bool {
        self.status == DeviceStatus::Ready && self.capabilities.read
    }

    pub fn can_write(&self) -> bool {
        self.status == DeviceStatus::Ready && self.capabilities.write
    }
}

/// One live directory entry reported by a device backend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceEntry {
    pub object_id: String,
    pub parent_id: String,
    pub name: String,
    pub is_folder: bool,
    pub size: Option<u64>,
    pub media_type: MediaType,
    pub mime: Option<String>,
    pub modified_at: Option<i64>,
    pub created_at: Option<i64>,
    /// Alias used to group Live Photo / Motion Photo components on the device.
    pub companion_key: Option<String>,
}

/// One indexed media item, as stored in SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: String,
    pub device_id: String,
    pub object_id: String,
    pub parent_id: Option<String>,
    pub path: Option<String>,
    pub name: String,
    pub ext: Option<String>,
    pub mime: Option<String>,
    pub media_type: MediaType,
    pub size: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<i64>,
    pub taken_at: Option<i64>,
    pub taken_tz: Option<i32>,
    pub created_at: Option<i64>,
    pub modified_at: Option<i64>,
    pub hash: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
    pub exif_json: Option<String>,
    pub companion_of: Option<String>,
    pub indexed_at: i64,
    pub has_thumbnail: bool,
    pub is_duplicate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaFilter {
    #[serde(default)]
    pub device_ids: Vec<String>,
    pub media_type: Option<String>,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub search: Option<String>,
    pub album_path: Option<String>,
    #[serde(default = "default_sort")]
    pub sort: String,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    #[serde(default)]
    pub only_duplicates: bool,
}

fn default_sort() -> String {
    "taken_desc".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaPage {
    pub items: Vec<MediaItem>,
    pub total: u64,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YearFacet {
    pub year: i32,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryFacets {
    pub device_id: String,
    pub total: u64,
    pub photos: u64,
    pub videos: u64,
    pub raw: u64,
    pub live_photos: u64,
    pub other: u64,
    pub total_bytes: u64,
    pub without_hash: u64,
    pub duplicates: u64,
    pub years: Vec<YearFacet>,
    pub last_indexed_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    Queued,
    Preparing,
    Downloading,
    Uploading,
    Verifying,
    Completed,
    Failed,
    Paused,
    Canceled,
    Skipped,
    NeedsAttention,
}

impl TransferStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TransferStatus::Queued => "queued",
            TransferStatus::Preparing => "preparing",
            TransferStatus::Downloading => "downloading",
            TransferStatus::Uploading => "uploading",
            TransferStatus::Verifying => "verifying",
            TransferStatus::Completed => "completed",
            TransferStatus::Failed => "failed",
            TransferStatus::Paused => "paused",
            TransferStatus::Canceled => "canceled",
            TransferStatus::Skipped => "skipped",
            TransferStatus::NeedsAttention => "needs_attention",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Self {
        match value {
            "preparing" => TransferStatus::Preparing,
            "downloading" => TransferStatus::Downloading,
            "uploading" => TransferStatus::Uploading,
            "verifying" => TransferStatus::Verifying,
            "completed" => TransferStatus::Completed,
            "failed" => TransferStatus::Failed,
            "paused" => TransferStatus::Paused,
            "canceled" => TransferStatus::Canceled,
            "skipped" => TransferStatus::Skipped,
            "needs_attention" => TransferStatus::NeedsAttention,
            _ => TransferStatus::Queued,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            TransferStatus::Completed
                | TransferStatus::Failed
                | TransferStatus::Canceled
                | TransferStatus::Skipped
                | TransferStatus::NeedsAttention
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// Do not transfer when a file with the same name and size already exists.
    Skip,
    /// Keep both files, renaming the new copy ("photo (1).jpg").
    KeepBoth,
    /// Replace the destination file. Only allowed after an explicit user request.
    Replace,
}

impl ConflictPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            ConflictPolicy::Skip => "skip",
            ConflictPolicy::KeepBoth => "keep_both",
            ConflictPolicy::Replace => "replace",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Self {
        match value {
            "keep_both" => ConflictPolicy::KeepBoth,
            "replace" => ConflictPolicy::Replace,
            _ => ConflictPolicy::Skip,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferItemInput {
    /// Backend object id (MTP object id, AFC path or relative folder path).
    pub object_id: String,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub media_type: Option<MediaType>,
    /// Device-side timestamp used for ordering / naming evidence.
    pub taken_at: Option<i64>,
    /// Optional companion object (Live Photo video, AAE sidecar...).
    #[serde(default)]
    pub companions: Vec<TransferItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferRequest {
    pub source_device_id: String,
    pub dest_device_id: String,
    pub dest_parent_id: Option<String>,
    pub items: Vec<TransferItemInput>,
    pub conflict_policy: ConflictPolicy,
    /// Replacing an existing destination item requires an explicit confirmation
    /// from the user. A request with `replace` but without this flag is refused
    /// by the engine instead of silently overwriting.
    #[serde(default)]
    pub replace_confirmed: bool,
    #[serde(default)]
    pub verify_readback: bool,
    #[serde(default)]
    pub include_companions: bool,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferRecord {
    pub id: String,
    pub group_id: String,
    pub source_device_id: String,
    pub source_device_name: String,
    pub source_object_id: String,
    pub source_name: String,
    pub dest_device_id: String,
    pub dest_device_name: String,
    pub dest_parent_id: Option<String>,
    pub dest_object_id: Option<String>,
    pub dest_name: Option<String>,
    pub dest_path: Option<String>,
    pub media_type: MediaType,
    pub size: u64,
    pub transferred: u64,
    pub status: TransferStatus,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub blake3_source: Option<String>,
    pub blake3_dest: Option<String>,
    pub verified: bool,
    pub attempts: u32,
    pub conflict_policy: ConflictPolicy,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub speed_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferGroup {
    pub id: String,
    pub label: String,
    pub source_device_id: String,
    pub source_device_name: String,
    pub dest_device_id: String,
    pub dest_device_name: String,
    pub total_items: u32,
    pub completed_items: u32,
    pub failed_items: u32,
    pub skipped_items: u32,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferPlanItem {
    pub object_id: String,
    pub name: String,
    pub size: u64,
    pub action: PlanAction,
    pub reason: Option<String>,
    pub conflicts_with: Option<String>,
    pub duplicate_of: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanAction {
    Transfer,
    SkipDuplicate,
    SkipConflict,
    Rename,
    Replace,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferPlan {
    pub source_device_id: String,
    pub dest_device_id: String,
    pub items: Vec<TransferPlanItem>,
    pub transfer_count: u32,
    pub skip_count: u32,
    pub total_bytes: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferProgress {
    pub id: String,
    pub group_id: String,
    pub status: TransferStatus,
    pub transferred: u64,
    pub size: u64,
    pub speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub error_message: Option<String>,
    pub dest_name: Option<String>,
    pub verified: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TransferSummary {
    pub active: u32,
    pub queued: u32,
    pub completed: u32,
    pub failed: u32,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub speed_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub device_id: String,
    pub phase: String,
    pub scanned: u64,
    pub media_found: u64,
    pub current_path: Option<String>,
    pub done: bool,
    pub canceled: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IosRuntimeStatus {
    pub available: bool,
    pub core_library: Option<String>,
    pub afc_library: Option<String>,
    pub device_count: usize,
    pub installed_devices: Vec<String>,
    pub message: String,
    pub install_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppInfo {
    pub version: String,
    pub platform: String,
    pub database_path: String,
    pub staging_path: String,
    pub thumbnails_path: String,
    pub logs_path: String,
    pub ios: IosRuntimeStatus,
    pub wpd_available: bool,
    pub wpd_message: String,
    pub hardware_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub hash: String,
    pub size: u64,
    pub count: u64,
    pub device_count: u64,
    pub items: Vec<MediaItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateReport {
    pub groups: Vec<DuplicateGroup>,
    pub duplicate_items: u64,
    pub wasted_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompareYearRow {
    pub year: i32,
    pub count_a: u64,
    pub count_b: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompareReport {
    pub device_a: String,
    pub device_b: String,
    pub name_a: String,
    pub name_b: String,
    pub count_a: u64,
    pub count_b: u64,
    pub bytes_a: u64,
    pub bytes_b: u64,
    pub shared_hashes: u64,
    pub only_a: u64,
    pub only_b: u64,
    pub years: Vec<CompareYearRow>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub theme: String,
    pub language: String,
    pub max_parallel_transfers: u8,
    pub verify_readback: bool,
    pub conflict_policy: ConflictPolicy,
    pub include_companions: bool,
    pub thumbnail_cache_mb: u32,
    pub staging_dir: Option<String>,
    pub device_poll_seconds: u8,
    pub retain_history_days: u32,
    pub open_folder_after_transfer: bool,
    pub reduce_motion: bool,
    pub last_source_device_id: Option<String>,
    pub last_dest_device_id: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "en".into(),
            max_parallel_transfers: 2,
            verify_readback: true,
            conflict_policy: ConflictPolicy::KeepBoth,
            include_companions: true,
            thumbnail_cache_mb: 1024,
            staging_dir: None,
            device_poll_seconds: 4,
            retain_history_days: 90,
            open_folder_after_transfer: false,
            reduce_motion: false,
            last_source_device_id: None,
            last_dest_device_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheStats {
    pub thumbnails_bytes: u64,
    pub thumbnails_files: u64,
    pub staging_bytes: u64,
    pub staging_files: u64,
    pub limit_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaDetail {
    pub item: MediaItem,
    pub exif: serde_json::Value,
    pub companion: Option<Box<MediaItem>>,
    pub companions: Vec<MediaItem>,
    pub duplicates: Vec<MediaItem>,
    pub notes: Vec<String>,
}
