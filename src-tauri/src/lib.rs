//! PhotoBridge library root. The Tauri binary calls [`run`].
//!
//! Everything stays local: the app opens a SQLite index, enumerates devices
//! through Windows WPD / libimobiledevice, and serves thumbnails through a small
//! custom protocol. No network client, telemetry or cloud service is involved.

pub mod commands;
pub mod db;
pub mod devices;
pub mod errors;
pub mod logging;
pub mod metadata;
pub mod models;
pub mod paths;
pub mod scanner;
pub mod state;
pub mod thumbnails;
pub mod transfer;
pub mod util;

use crate::paths::AppPaths;
use crate::state::AppState;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::http::{Response, StatusCode};
use tauri::{Emitter, Manager};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("pb", |app, request, responder| {
            let app = app.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                let response = match serve_uri(&app, request.uri()).await {
                    Ok(response) => response,
                    Err((status, message)) => Response::builder()
                        .status(status)
                        .header("Content-Type", "text/plain; charset=utf-8")
                        .header("Cache-Control", "no-store")
                        .header("Access-Control-Allow-Origin", "*")
                        .body(message.into_bytes())
                        .unwrap_or_else(|_| Response::new(Vec::new())),
                };
                responder.respond(response);
            });
        })
        .setup(|app| {
            let base = app.path().app_local_data_dir()?;
            let mut paths = AppPaths::new(base, None);
            paths.ensure()?;
            crate::logging::init(&paths.logs_dir);
            crate::logging::info("PhotoBridge starting");
            let db = Arc::new(crate::db::Db::open(&paths.db_path)?);
            let settings = db.load_settings()?;
            if let Some(staging) = settings
                .staging_dir
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                paths = AppPaths::new(paths.data_dir.clone(), Some(PathBuf::from(staging)));
                paths.ensure()?;
            }
            let state = AppState::new(db, Arc::new(paths))?;

            let app_for_progress = app.handle().clone();
            state.transfer.set_notify(Arc::new(move |progress| {
                let _ = app_for_progress.emit("transfer-progress", progress);
            }));
            app.manage(state.clone());
            spawn_device_polling(app.handle().clone(), state.clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::list_devices,
            commands::refresh_devices,
            commands::refresh_device,
            commands::register_folder,
            commands::forget_folder,
            commands::device_entries,
            commands::device_storages,
            commands::create_device_folder,
            commands::delete_media,
            commands::scan_device,
            commands::cancel_scan,
            commands::scan_status,
            commands::query_media,
            commands::media_facets,
            commands::media_detail,
            commands::media_notes,
            commands::prepare_preview,
            commands::clear_previews,
            commands::plan_transfer,
            commands::start_transfer,
            commands::list_transfers,
            commands::list_transfer_groups,
            commands::get_transfer_group,
            commands::pause_transfer,
            commands::cancel_transfer,
            commands::resume_transfer,
            commands::resume_all_transfers,
            commands::transfer_summary,
            commands::clear_history,
            commands::prune_history,
            commands::duplicate_report,
            commands::compare_devices,
            commands::get_settings,
            commands::save_settings,
            commands::storage_stats,
            commands::clear_thumbnail_cache,
            commands::clear_staging,
            commands::reveal_path,
        ])
        .run(tauri::generate_context!())
        .expect("PhotoBridge failed to start");
}

/// Background discovery loop: phones appear/disappear without user action.
fn spawn_device_polling(app: tauri::AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut last: Option<String> = None;
        // Give the window a moment to load before the first probe.
        tokio::time::sleep(Duration::from_millis(800)).await;
        loop {
            let settings = state.settings();
            let wait = settings.device_poll_seconds.clamp(2, 60) as u64;
            let devices = state.registry.refresh().await;
            let serialized = serde_json::to_string(&devices).unwrap_or_default();
            if last.as_deref() != Some(serialized.as_str()) {
                last = Some(serialized);
                let _ = app.emit("devices-changed", devices);
            }
            state.prune_previews(48 * 3600);
            state.maybe_trim_thumbnails();
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
    });
}

/// `pb://thumb/<media-id>?size=512`
/// Windows maps the custom scheme to `http://pb.localhost/...`.
async fn serve_uri(
    app: &tauri::AppHandle,
    uri: &tauri::http::Uri,
) -> Result<Response<Vec<u8>>, (StatusCode, String)> {
    let state = app.try_state::<Arc<AppState>>().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "App state not ready".into(),
        )
    })?;
    let path = uri.path().trim_start_matches('/');
    let query = uri.query().unwrap_or_default();
    let mut parts = path.splitn(2, '/');
    let kind = parts.next().unwrap_or_default();
    let rest = parts.next().unwrap_or_default();
    match kind {
        "thumb" => {
            let media_id = percent_decode(rest);
            let size = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("size="))
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(thumbnails::DEFAULT_SIZE)
                .clamp(64, 1024);
            let item = state
                .db
                .get_media(&media_id)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.message))?
                .ok_or_else(|| (StatusCode::NOT_FOUND, "Unknown media item".into()))?;
            let slot = state
                .registry
                .get(&item.device_id)
                .map_err(|e| (StatusCode::NOT_FOUND, e.message))?;
            let generated = state
                .thumbs
                .ensure(
                    slot.backend.clone(),
                    &item.id,
                    &item.object_id,
                    &item.name,
                    size,
                )
                .await;
            match generated {
                Ok(file) => {
                    let bytes = tokio::fs::read(&file).await.map_err(|e| {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("Cannot read thumbnail: {e}"),
                        )
                    })?;
                    Response::builder()
                        .status(StatusCode::OK)
                        .header("Content-Type", "image/jpeg")
                        .header("Cache-Control", "max-age=86400")
                        .header("Access-Control-Allow-Origin", "*")
                        .body(bytes)
                        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
                }
                Err(err) => Err((StatusCode::NOT_FOUND, err.message)),
            }
        }
        "health" => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "text/plain")
            .body(b"ok".to_vec())
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
        _ => Err((StatusCode::NOT_FOUND, "Unknown PhotoBridge route".into())),
    }
}

/// Minimal percent-decoding for ids in the custom protocol path.
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
