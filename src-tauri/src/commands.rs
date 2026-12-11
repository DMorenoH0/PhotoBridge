//! Tauri commands: the only API the React frontend calls.
//!
//! Every device operation goes through [`Registry`]; no command imports WPD or
//! libimobiledevice directly. Commands return `AppError`, which serializes to
//! `{ code, message, detail }` so the UI can show localized explanations.

use crate::devices::{CancelToken, ProgressFn};
use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::state::AppState;
use crate::util;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

type Shared<'a> = State<'a, Arc<AppState>>;

#[tauri::command(rename_all = "snake_case")]
pub fn app_info(state: Shared<'_>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: format!(
            "Windows {} ({})",
            std::env::consts::ARCH,
            std::env::consts::OS
        ),
        database_path: state.paths.db_path.display().to_string(),
        staging_path: state.paths.staging_dir.display().to_string(),
        thumbnails_path: state.paths.thumbnails_dir.display().to_string(),
        logs_path: state.paths.logs_dir.display().to_string(),
        ios: state.registry.ios_status(),
        wpd_available: state.registry.wpd_available(),
        wpd_message: state.registry.wpd_message(),
        hardware_verified: state.hardware_verified,
    }
}

// --------------------------------------------------------------------- devices

#[tauri::command(rename_all = "snake_case")]
pub fn list_devices(state: Shared<'_>) -> Vec<DeviceInfo> {
    state.registry.list()
}

#[tauri::command(rename_all = "snake_case")]
pub async fn refresh_devices(app: AppHandle, state: Shared<'_>) -> AppResult<Vec<DeviceInfo>> {
    let devices = state.registry.refresh().await;
    let _ = app.emit("devices-changed", devices.clone());
    Ok(devices)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn refresh_device(
    app: AppHandle,
    state: Shared<'_>,
    device_id: String,
) -> AppResult<DeviceInfo> {
    let info = state.registry.refresh_device(&device_id).await?;
    let _ = app.emit("devices-changed", state.registry.list());
    Ok(info)
}

#[tauri::command(rename_all = "snake_case")]
pub fn register_folder(app: AppHandle, state: Shared<'_>, path: String) -> AppResult<DeviceInfo> {
    let info = state.registry.register_folder(Path::new(&path))?;
    let _ = app.emit("devices-changed", state.registry.list());
    Ok(info)
}

#[tauri::command(rename_all = "snake_case")]
pub fn forget_folder(app: AppHandle, state: Shared<'_>, device_id: String) -> AppResult<()> {
    state.registry.forget_folder(&device_id)?;
    let _ = app.emit("devices-changed", state.registry.list());
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn device_entries(
    state: Shared<'_>,
    device_id: String,
    parent_id: String,
) -> AppResult<Vec<DeviceEntry>> {
    let slot = state.slot(&device_id)?;
    slot.backend.list(&parent_id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn device_storages(state: Shared<'_>, device_id: String) -> AppResult<Vec<StorageInfo>> {
    let slot = state.slot(&device_id)?;
    slot.backend.storages().await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_device_folder(
    state: Shared<'_>,
    device_id: String,
    parent_id: String,
    name: String,
) -> AppResult<String> {
    let slot = state.registry.require_destination(&device_id)?;
    slot.backend.create_folder(&parent_id, &name).await
}

/// Delete originals on the device. Requires an explicit `confirmed: true`.
#[tauri::command(rename_all = "snake_case")]
pub async fn delete_media(
    app: AppHandle,
    state: Shared<'_>,
    device_id: String,
    media_ids: Vec<String>,
    confirmed: bool,
) -> AppResult<u64> {
    if !confirmed {
        return Err(AppError::invalid(
            "Deleting originals requires explicit confirmation",
        ));
    }
    let slot = state.registry.get(&device_id)?;
    let info = slot.snapshot();
    if !info.capabilities.delete {
        return Err(AppError::unsupported(format!(
            "{} does not allow deleting files from PhotoBridge. Deletion is never simulated.",
            info.name
        )));
    }
    let mut object_ids = Vec::new();
    for id in &media_ids {
        if let Some(item) = state.db.get_media(id)? {
            if item.device_id == device_id {
                object_ids.push(item.object_id);
            }
        }
    }
    if object_ids.is_empty() {
        return Err(AppError::invalid("No matching items were found"));
    }
    slot.backend.delete(&object_ids).await?;
    let removed = state.db.delete_media(&media_ids)?;
    let _ = app.emit("media-changed", device_id);
    Ok(removed)
}

// ----------------------------------------------------------------------- scans

#[tauri::command(rename_all = "snake_case")]
pub async fn scan_device(
    app: AppHandle,
    state: Shared<'_>,
    device_id: String,
) -> AppResult<ScanProgress> {
    if state.is_scanning(&device_id) {
        return Err(AppError::invalid("This device is already being scanned"));
    }
    let slot = state.registry.require_source(&device_id)?;
    let token = state.begin_scan(&device_id)?;
    let shared = state.inner().clone();
    let app_handle = app.clone();
    let device_for_task = device_id.clone();
    tokio::spawn(async move {
        let notifier = {
            let app = app_handle.clone();
            Arc::new(move |progress: ScanProgress| {
                let _ = app.emit("scan-progress", progress);
            }) as crate::scanner::ScanNotify
        };
        let result = shared
            .scanner
            .scan(slot.backend.clone(), token, notifier)
            .await;
        shared.finish_scan(&device_for_task);
        if let Err(err) = result {
            let _ = app_handle.emit(
                "scan-progress",
                ScanProgress {
                    device_id: device_for_task,
                    phase: "error".into(),
                    scanned: 0,
                    media_found: 0,
                    current_path: None,
                    done: true,
                    canceled: false,
                    error: Some(err.message),
                },
            );
        }
    });
    Ok(ScanProgress {
        device_id,
        phase: "starting".into(),
        scanned: 0,
        media_found: 0,
        current_path: None,
        done: false,
        canceled: false,
        error: None,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn cancel_scan(state: Shared<'_>, device_id: String) -> bool {
    state.cancel_scan(&device_id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn scan_status(state: Shared<'_>, device_id: String) -> bool {
    state.is_scanning(&device_id)
}

// ---------------------------------------------------------------------- media

#[tauri::command(rename_all = "snake_case")]
pub fn query_media(state: Shared<'_>, filter: MediaFilter) -> AppResult<MediaPage> {
    state.db.query_media(&filter)
}

#[tauri::command(rename_all = "snake_case")]
pub fn media_facets(state: Shared<'_>, device_id: Option<String>) -> AppResult<LibraryFacets> {
    state.db.media_facets(device_id.as_deref().unwrap_or(""))
}

#[tauri::command(rename_all = "snake_case")]
pub fn media_detail(state: Shared<'_>, media_id: String) -> AppResult<MediaDetail> {
    let item = state
        .db
        .get_media(&media_id)?
        .ok_or_else(|| AppError::invalid("This media item is not indexed"))?;
    let exif = item
        .exif_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or(serde_json::Value::Null);
    let companion = match item.companion_of.as_deref() {
        Some(id) => state.db.get_media(id)?.map(Box::new),
        None => None,
    };
    let companions = state.db.companions_of(&media_id)?;
    let duplicates = match item.hash.as_deref() {
        Some(hash) => state.db.find_by_hash(hash, Some(item.device_id.as_str()))?,
        None => Vec::new(),
    };
    let notes = state.db.media_notes(&media_id)?;
    Ok(MediaDetail {
        item,
        exif,
        companion,
        companions,
        duplicates,
        notes,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn media_notes(state: Shared<'_>, media_id: String) -> AppResult<Vec<String>> {
    state.db.media_notes(&media_id)
}

/// Download the original to a private preview cache. The frontend displays it
/// through the Tauri asset protocol, which supports video range requests.
/// The original bytes are never modified.
#[tauri::command(rename_all = "snake_case")]
pub async fn prepare_preview(
    state: Shared<'_>,
    device_id: String,
    object_id: String,
    name: String,
) -> AppResult<String> {
    let target = state.preview_path(&device_id, &object_id, &name);
    if target.is_file()
        && std::fs::metadata(&target)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    {
        return Ok(target.display().to_string());
    }
    let slot = state.registry.get(&device_id)?;
    let temp = state.previews_dir.join(format!(".{}.part", util::new_id()));
    std::fs::create_dir_all(&state.previews_dir)?;
    let progress: ProgressFn = Arc::new(|_| ());
    let outcome = slot
        .backend
        .download(&object_id, &temp, progress, CancelToken::new())
        .await;
    if let Err(err) = outcome {
        let _ = std::fs::remove_file(&temp);
        return Err(err);
    }
    match std::fs::rename(&temp, &target) {
        Ok(()) => Ok(target.display().to_string()),
        Err(err) => {
            let _ = std::fs::remove_file(&temp);
            // Another concurrent request may have produced the file already.
            if target.is_file() {
                Ok(target.display().to_string())
            } else {
                Err(AppError::io(format!(
                    "Cannot store preview {}: {err}",
                    target.display()
                )))
            }
        }
    }
}

#[tauri::command(rename_all = "snake_case")]
pub fn clear_previews(state: Shared<'_>) -> AppResult<u64> {
    Ok(state.clear_previews()?)
}

// ------------------------------------------------------------------- transfers

#[tauri::command(rename_all = "snake_case")]
pub async fn plan_transfer(state: Shared<'_>, request: TransferRequest) -> AppResult<TransferPlan> {
    state.transfer.plan(&request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn start_transfer(
    app: AppHandle,
    state: Shared<'_>,
    request: TransferRequest,
) -> AppResult<StartedTransfer> {
    let (group, records) = state.transfer.start(request).await?;
    let _ = app.emit("transfer-started", group.clone());
    Ok(StartedTransfer { group, records })
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_transfers(
    state: Shared<'_>,
    limit: Option<u32>,
    offset: Option<u32>,
    status: Option<String>,
    search: Option<String>,
) -> AppResult<TransferListing> {
    let records = state.db.list_transfers(
        limit.unwrap_or(200),
        offset.unwrap_or(0),
        status.as_deref(),
        search.as_deref(),
    )?;
    let summary = state.db.transfer_summary()?;
    Ok(TransferListing { records, summary })
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_transfer_groups(
    state: Shared<'_>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> AppResult<Vec<TransferGroup>> {
    state
        .db
        .list_groups(limit.unwrap_or(50), offset.unwrap_or(0))
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_transfer_group(state: Shared<'_>, group_id: String) -> AppResult<Option<TransferGroup>> {
    state.db.get_group(&group_id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn pause_transfer(state: Shared<'_>, transfer_id: String) -> AppResult<()> {
    state.transfer.pause(&transfer_id)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cancel_transfer(state: Shared<'_>, transfer_id: String) -> AppResult<()> {
    state.transfer.cancel(&transfer_id)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn resume_transfer(
    app: AppHandle,
    state: Shared<'_>,
    transfer_id: String,
) -> AppResult<TransferRecord> {
    let record = state.transfer.resume(&transfer_id).await?;
    let _ = app.emit("transfer-resumed", record.id.clone());
    Ok(record)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn resume_all_transfers(state: Shared<'_>) -> AppResult<usize> {
    state.transfer.resume_all_paused().await
}

#[tauri::command(rename_all = "snake_case")]
pub fn transfer_summary(state: Shared<'_>) -> AppResult<TransferSummary> {
    state.db.transfer_summary()
}

#[tauri::command(rename_all = "snake_case")]
pub fn clear_history(state: Shared<'_>, keep_active: bool) -> AppResult<u64> {
    state.db.clear_history(keep_active)
}

#[tauri::command(rename_all = "snake_case")]
pub fn prune_history(state: Shared<'_>, older_than_days: u32) -> AppResult<u64> {
    state.db.prune_history(older_than_days)
}

// ------------------------------------------------------- duplicates / compare

#[tauri::command(rename_all = "snake_case")]
pub fn duplicate_report(
    state: Shared<'_>,
    device_id: Option<String>,
) -> AppResult<DuplicateReport> {
    let groups = state.db.duplicates(device_id.as_deref())?;
    let duplicate_items = groups.iter().map(|g| g.count.saturating_sub(1)).sum();
    let wasted_bytes = groups
        .iter()
        .map(|g| g.size.saturating_mul(g.count.saturating_sub(1)))
        .sum();
    Ok(DuplicateReport {
        groups,
        duplicate_items,
        wasted_bytes,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn compare_devices(
    state: Shared<'_>,
    device_a: String,
    device_b: String,
) -> AppResult<CompareReport> {
    state.db.compare_devices(&device_a, &device_b)
}

// -------------------------------------------------------------------- settings

#[tauri::command(rename_all = "snake_case")]
pub fn get_settings(state: Shared<'_>) -> Settings {
    state.settings()
}

#[tauri::command(rename_all = "snake_case")]
pub fn save_settings(state: Shared<'_>, settings: Settings) -> AppResult<Settings> {
    state.set_settings(settings.clone())?;
    Ok(settings)
}

#[tauri::command(rename_all = "snake_case")]
pub fn storage_stats(state: Shared<'_>) -> AppResult<CacheStats> {
    let settings = state.settings();
    let (thumb_bytes, thumb_files) = dir_stats(&state.paths.thumbnails_dir);
    let (staging_bytes, staging_files) = dir_stats(&state.paths.staging_dir);
    Ok(CacheStats {
        thumbnails_bytes: thumb_bytes,
        thumbnails_files: thumb_files,
        staging_bytes,
        staging_files,
        limit_bytes: (settings.thumbnail_cache_mb as u64) * 1024 * 1024,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn clear_thumbnail_cache(state: Shared<'_>) -> AppResult<u64> {
    let mut removed = 0u64;
    if let Ok(entries) = std::fs::read_dir(&state.paths.thumbnails_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                removed += dir_stats(&entry.path()).1;
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    std::fs::create_dir_all(&state.paths.thumbnails_dir)?;
    Ok(removed)
}

#[tauri::command(rename_all = "snake_case")]
pub fn clear_staging(state: Shared<'_>) -> AppResult<u64> {
    let mut removed = 0u64;
    if let Ok(entries) = std::fs::read_dir(&state.paths.staging_dir) {
        for entry in entries.flatten() {
            if entry.path().is_file() && std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

// ---------------------------------------------------------------------- shell

#[tauri::command(rename_all = "snake_case")]
pub fn reveal_path(path: String) -> AppResult<()> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err(AppError::invalid(
            "This file or folder no longer exists on disk",
        ));
    }
    let arg = target.clone();
    let mut command = std::process::Command::new("explorer.exe");
    if target.is_file() {
        command.arg(format!("/select,{}", arg.display()));
    } else {
        command.arg(arg);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| AppError::io(format!("Cannot open File Explorer: {e}")))
}

// -------------------------------------------------------------------- helpers

fn dir_stats(dir: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (nested_bytes, nested_files) = dir_stats(&path);
            bytes += nested_bytes;
            files += nested_files;
        } else if let Ok(meta) = entry.metadata() {
            bytes += meta.len();
            files += 1;
        }
    }
    (bytes, files)
}

#[derive(serde::Serialize)]
pub struct StartedTransfer {
    pub group: TransferGroup,
    pub records: Vec<TransferRecord>,
}

#[derive(serde::Serialize)]
pub struct TransferListing {
    pub records: Vec<TransferRecord>,
    pub summary: TransferSummary,
}

/// Expose the DB path for diagnostics without leaking anything else.
#[allow(dead_code)]
pub fn database_path(state: &AppState) -> String {
    state.db.path_hint()
}
