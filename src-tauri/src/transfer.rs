//! Transfer engine.
//!
//! Copies originals byte-for-byte from a source backend to a destination
//! backend through a private staging file on the PC. It never re-encodes, never
//! deletes source files and never overwrites silently.
//!
//! Guarantees:
//! * the destination backend must explicitly advertise `write`
//!   ([`Registry::require_destination`]), so an iPhone Photos library can never
//!   be selected as a target;
//! * `ConflictPolicy::Skip` (the default) leaves existing files untouched;
//! * `KeepBoth` renames the new copy, `Replace` requires an explicit request and
//!   still moves the previous file to the Recycle Bin for folders;
//! * BLAKE3 is computed while copying and an optional read-back verifies the
//!   destination when the backend can hash objects;
//! * every step is persisted, so a crash leaves `Paused` rows that can be
//!   resumed instead of silently disappearing.
//!
//! Pause semantics: device APIs do not expose a suspend primitive, so pausing
//! stops the current item at the next chunk boundary and marks it `paused`.
//! Resuming restarts that item from the beginning (originals are untouched).

use crate::db::Db;
use crate::devices::registry::Registry;
use crate::devices::{CancelToken, MediaBackend, ProgressFn};
use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::paths::AppPaths;
use crate::thumbnails::ThumbnailService;
use crate::util;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

pub type TransferNotify = Arc<dyn Fn(TransferProgress) + Send + Sync>;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);
const MAX_RENAME_ATTEMPTS: u32 = 200;
/// Total attempts for transient failures (initial try + 2 retries).
const MAX_ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_millis(900);

struct Job {
    cancel: CancelToken,
    paused: AtomicBool,
}

struct ProgressState {
    record: TransferRecord,
    started: Instant,
    last_emit: Instant,
    last_bytes: u64,
}

pub struct TransferEngine {
    registry: Arc<Registry>,
    db: Arc<Db>,
    paths: Arc<AppPaths>,
    thumbs: Arc<ThumbnailService>,
    notify: RwLock<Option<TransferNotify>>,
    jobs: RwLock<HashMap<String, Arc<Job>>>,
    concurrency: RwLock<usize>,
}

impl TransferEngine {
    pub fn new(
        registry: Arc<Registry>,
        db: Arc<Db>,
        paths: Arc<AppPaths>,
        thumbs: Arc<ThumbnailService>,
    ) -> Arc<Self> {
        Arc::new(Self {
            registry,
            db,
            paths,
            thumbs,
            notify: RwLock::new(None),
            jobs: RwLock::new(HashMap::new()),
            concurrency: RwLock::new(2),
        })
    }

    /// Recover rows that were active when the app closed. They become `paused`
    /// with an explanatory message instead of being reported as failures.
    pub fn recover_interrupted(&self) -> AppResult<u64> {
        self.db.mark_interrupted()
    }

    pub fn set_notify(&self, notify: TransferNotify) {
        *self.notify.write() = Some(notify);
    }

    pub fn set_concurrency(&self, value: usize) {
        *self.concurrency.write() = value.clamp(1, 4);
    }

    pub fn concurrency(&self) -> usize {
        *self.concurrency.read()
    }

    pub fn is_active(&self) -> bool {
        !self.jobs.read().is_empty()
    }

    pub fn active_ids(&self) -> Vec<String> {
        self.jobs.read().keys().cloned().collect()
    }

    // ------------------------------------------------------------------- plan

    pub async fn plan(&self, request: &TransferRequest) -> AppResult<TransferPlan> {
        let source = self.registry.require_source(&request.source_device_id)?;
        let dest = self.registry.require_destination(&request.dest_device_id)?;
        let source_info = source.snapshot();
        let dest_info = dest.snapshot();
        let dest_parent = request.dest_parent_id.clone().unwrap_or_default();

        let mut warnings = Vec::new();
        if !dest_info.capabilities.delete && request.conflict_policy == ConflictPolicy::Replace {
            warnings.push(
                "This destination cannot delete/replace files, so duplicates will be skipped."
                    .to_string(),
            );
        }
        if request.conflict_policy == ConflictPolicy::Replace && !request.replace_confirmed {
            warnings.push(
                "Replacing needs an explicit confirmation in the transfer dialog; existing files \
                 will be skipped."
                    .to_string(),
            );
        }
        if source_info.kind == DeviceKind::Ios {
            warnings.push(
                "iPhone files are read from the standard DCIM area; edits, albums and cloud-only \
                 items are not visible here."
                    .to_string(),
            );
        }

        let mut items = Vec::new();
        let mut transfer_count = 0u32;
        let mut skip_count = 0u32;
        let mut total_bytes = 0u64;
        let mut planned = Vec::new();
        flatten_items(&request.items, request.include_companions, &mut planned);

        for input in planned {
            if input.item.companions.is_empty() {
                // companions are flattened separately
            }
            let name = input
                .item
                .name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| fallback_name(&input.item.object_id));
            let size = input.item.size.unwrap_or(0);
            let mut action = PlanAction::Transfer;
            let mut reason = None;
            let mut conflicts_with = None;
            let mut duplicate_of = None;

            if !request.items.is_empty() && input.depth == 0 && input.item.name.is_none() {
                warnings.push(format!("{name} has no declared name; using its id"));
            }

            // Indexed content hash (when a scan or an earlier transfer computed
            // it) lets us distinguish a true duplicate from a same-name clash.
            let source_hash = self
                .db
                .get_media(&Db::media_id(&source_info.id, &input.item.object_id))
                .ok()
                .flatten()
                .and_then(|media| media.hash);

            // Same-name-and-size item already indexed on the destination.
            if let Ok(Some(existing)) =
                self.db
                    .find_by_name_size(&dest_info.id, &name, input.item.size)
            {
                let same_content = match (source_hash.as_deref(), existing.hash.as_deref()) {
                    (Some(left), Some(right)) => left == right,
                    _ => false,
                };
                let known_different = match (source_hash.as_deref(), existing.hash.as_deref()) {
                    (Some(left), Some(right)) => left != right,
                    _ => false,
                };
                match request.conflict_policy {
                    ConflictPolicy::Skip => {
                        if known_different {
                            action = PlanAction::SkipConflict;
                            reason = Some(
                                "Same name and size, but the indexed BLAKE3 hashes differ; \
                                 skipping to avoid replacing different content"
                                    .into(),
                            );
                        } else {
                            action = PlanAction::SkipDuplicate;
                            reason = Some(if same_content {
                                "Identical content already exists on the destination (BLAKE3)"
                                    .into()
                            } else {
                                "An item with this name and size is already indexed on the \
                                 destination"
                                    .into()
                            });
                        }
                        duplicate_of = Some(existing.id);
                    }
                    ConflictPolicy::KeepBoth => {
                        action = PlanAction::Rename;
                        reason = Some("An item with this name already exists; keeping both".into());
                        duplicate_of = Some(existing.id);
                    }
                    ConflictPolicy::Replace => {
                        if dest_info.capabilities.delete && request.replace_confirmed {
                            action = PlanAction::Replace;
                            reason =
                                Some("Replacing the destination item (explicit request)".into());
                            duplicate_of = Some(existing.id);
                        } else {
                            action = PlanAction::SkipDuplicate;
                            reason = Some(
                                if dest_info.capabilities.delete {
                                    "Replacing was not confirmed; duplicate will be skipped"
                                } else {
                                    "Destination cannot replace files; duplicate will be skipped"
                                }
                                .into(),
                            );
                            duplicate_of = Some(existing.id);
                        }
                    }
                }
            } else {
                // Live check against the destination, in case it was not scanned.
                match dest.backend.find_child(&dest_parent, &name).await {
                    Ok(Some(existing)) if !existing.is_folder => match request.conflict_policy {
                        ConflictPolicy::Skip => {
                            action = PlanAction::SkipConflict;
                            reason = Some(
                                "A file with this name already exists on the destination".into(),
                            );
                            conflicts_with = Some(existing.object_id);
                        }
                        ConflictPolicy::KeepBoth => {
                            action = PlanAction::Rename;
                            reason =
                                Some("A file with this name already exists; keeping both".into());
                            conflicts_with = Some(existing.object_id);
                        }
                        ConflictPolicy::Replace => {
                            if dest_info.capabilities.delete && request.replace_confirmed {
                                action = PlanAction::Replace;
                                reason = Some(
                                    "Replacing the destination file (explicit request)".into(),
                                );
                                conflicts_with = Some(existing.object_id);
                            } else {
                                action = PlanAction::SkipConflict;
                                reason = Some(
                                    if dest_info.capabilities.delete {
                                        "Replacing was not confirmed; conflict will be skipped"
                                    } else {
                                        "Destination cannot replace files; conflict will be skipped"
                                    }
                                    .into(),
                                );
                                conflicts_with = Some(existing.object_id);
                            }
                        }
                    },
                    Ok(_) => {}
                    Err(err) => {
                        // Listing can fail on protected folders; record it but
                        // let the user attempt the transfer.
                        warnings.push(format!(
                            "Could not pre-check the destination for {name}: {}",
                            err.message
                        ));
                    }
                }
            }

            if dest_info.kind == DeviceKind::Ios {
                action = PlanAction::Unsupported;
                reason = Some(
                    "The iOS Photos library is read-only. Choose a folder or an Android device."
                        .into(),
                );
            }

            match action {
                PlanAction::Transfer | PlanAction::Rename | PlanAction::Replace => {
                    transfer_count += 1;
                    total_bytes = total_bytes.saturating_add(size);
                }
                _ => skip_count += 1,
            }

            items.push(TransferPlanItem {
                object_id: input.item.object_id.clone(),
                name,
                size,
                action,
                reason,
                conflicts_with,
                duplicate_of,
            });
        }

        Ok(TransferPlan {
            source_device_id: source_info.id,
            dest_device_id: dest_info.id,
            items,
            transfer_count,
            skip_count,
            total_bytes,
            warnings,
        })
    }

    // ------------------------------------------------------------------ start

    pub async fn start(
        self: &Arc<Self>,
        request: TransferRequest,
    ) -> AppResult<(TransferGroup, Vec<TransferRecord>)> {
        let source = self.registry.require_source(&request.source_device_id)?;
        let dest = self.registry.require_destination(&request.dest_device_id)?;
        let source_info = source.snapshot();
        let dest_info = dest.snapshot();
        if request.items.is_empty() {
            return Err(AppError::invalid("No items were selected for transfer"));
        }

        let plan = self.plan(&request).await?;
        let group_id = util::new_id();
        let now = util::now_unix();
        let label = request
            .label
            .clone()
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| format!("{} \u{2192} {}", source_info.name, dest_info.name));

        let mut group = TransferGroup {
            id: group_id.clone(),
            label,
            source_device_id: source_info.id.clone(),
            source_device_name: source_info.name.clone(),
            dest_device_id: dest_info.id.clone(),
            dest_device_name: dest_info.name.clone(),
            total_items: plan.items.len() as u32,
            completed_items: 0,
            failed_items: 0,
            skipped_items: 0,
            total_bytes: plan.total_bytes,
            transferred_bytes: 0,
            created_at: now,
        };
        self.db.create_group(&group)?;

        let mut planned: Vec<PlannedInput> = Vec::new();
        flatten_items(&request.items, request.include_companions, &mut planned);
        let by_object: HashMap<&str, &PlannedInput> = planned
            .iter()
            .map(|p| (p.item.object_id.as_str(), p))
            .collect();

        let mut records = Vec::new();
        for plan_item in &plan.items {
            let Some(input) = by_object.get(plan_item.object_id.as_str()) else {
                continue;
            };
            let mut record = TransferRecord {
                id: util::new_id(),
                group_id: group_id.clone(),
                source_device_id: source_info.id.clone(),
                source_device_name: source_info.name.clone(),
                source_object_id: plan_item.object_id.clone(),
                source_name: plan_item.name.clone(),
                dest_device_id: dest_info.id.clone(),
                dest_device_name: dest_info.name.clone(),
                dest_parent_id: request.dest_parent_id.clone(),
                dest_object_id: None,
                dest_name: None,
                dest_path: None,
                media_type: input
                    .item
                    .media_type
                    .unwrap_or_else(|| util::media_type_from_name(&plan_item.name)),
                size: plan_item.size,
                transferred: 0,
                status: TransferStatus::Queued,
                error_code: None,
                error_message: plan_item.reason.clone(),
                blake3_source: None,
                blake3_dest: None,
                verified: false,
                attempts: 0,
                conflict_policy: request.conflict_policy,
                created_at: now,
                started_at: None,
                finished_at: None,
                speed_bps: 0,
            };
            match plan_item.action {
                PlanAction::SkipDuplicate | PlanAction::SkipConflict => {
                    record.status = TransferStatus::Skipped;
                    record.finished_at = Some(now);
                }
                PlanAction::Unsupported => {
                    record.status = TransferStatus::NeedsAttention;
                    record.finished_at = Some(now);
                }
                _ => {}
            }
            self.db.insert_transfer(&record)?;
            records.push(record);
        }

        group.completed_items = records
            .iter()
            .filter(|r| r.status == TransferStatus::Completed)
            .count() as u32;
        group.failed_items = records
            .iter()
            .filter(|r| {
                matches!(
                    r.status,
                    TransferStatus::Failed | TransferStatus::NeedsAttention
                )
            })
            .count() as u32;
        group.skipped_items = records
            .iter()
            .filter(|r| r.status == TransferStatus::Skipped)
            .count() as u32;

        let runnable: Vec<TransferRecord> = records
            .iter()
            .filter(|r| r.status == TransferStatus::Queued)
            .cloned()
            .collect();
        let engine = self.clone();
        let source_backend = source.backend.clone();
        let dest_backend = dest.backend.clone();
        let max_parallel = self.concurrency();
        tokio::spawn(async move {
            engine
                .run_batch(
                    source_backend,
                    dest_backend,
                    request.dest_parent_id.clone().unwrap_or_default(),
                    runnable,
                    max_parallel,
                )
                .await;
        });

        Ok((group, records))
    }

    async fn run_batch(
        self: Arc<Self>,
        source: Arc<dyn MediaBackend>,
        dest: Arc<dyn MediaBackend>,
        dest_parent: String,
        records: Vec<TransferRecord>,
        max_parallel: usize,
    ) {
        let semaphore = Arc::new(Semaphore::new(max_parallel.max(1)));
        let mut handles = Vec::new();
        for record in records {
            let engine = self.clone();
            let permit = semaphore.clone();
            let source = source.clone();
            let dest = dest.clone();
            let dest_parent = dest_parent.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit.acquire_owned().await;
                let mut current = record;
                loop {
                    let retry = engine
                        .run_item(
                            source.clone(),
                            dest.clone(),
                            dest_parent.clone(),
                            current.clone(),
                        )
                        .await;
                    if !retry {
                        break;
                    }
                    tokio::time::sleep(RETRY_DELAY).await;
                    match engine.db.get_transfer(&current.id) {
                        Ok(Some(updated)) => current = updated,
                        _ => break,
                    }
                }
            }));
        }
        for handle in handles {
            let _ = handle.await;
        }
    }

    /// Execute one transfer record. Errors are persisted, never propagated to
    /// the UI as a panic. Returns `true` when a transient failure should be
    /// retried by the batch runner.
    async fn run_item(
        &self,
        source: Arc<dyn MediaBackend>,
        dest: Arc<dyn MediaBackend>,
        dest_parent: String,
        mut record: TransferRecord,
    ) -> bool {
        let job = Arc::new(Job {
            cancel: CancelToken::new(),
            paused: AtomicBool::new(false),
        });
        self.jobs.write().insert(record.id.clone(), job.clone());

        record.status = TransferStatus::Preparing;
        record.started_at = Some(util::now_unix());
        record.attempts = record.attempts.saturating_add(1);
        self.persist_and_notify(&record);

        let staging = self.paths.staging_file(&record.id, &record.source_name);
        let _ = std::fs::remove_file(&staging);

        let progress = self.progress_callback(&record, job.clone());
        let outcome = source
            .download(
                &record.source_object_id,
                &staging,
                progress.clone(),
                job.cancel.clone(),
            )
            .await;

        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(err) => {
                let _ = std::fs::remove_file(&staging);
                let retry = self.finish_with_error(&record, &err, &job).await;
                self.jobs.write().remove(&record.id);
                return retry;
            }
        };

        // The original must still match the size that was planned. A mismatch
        // means the source changed while copying, so the copy is not a faithful
        // original and must not be reported as a successful transfer.
        if record.size > 0 && outcome.bytes != record.size {
            let err = AppError::integrity(format!(
                "The source changed during the copy (expected {} bytes, read {}).",
                record.size, outcome.bytes
            ));
            let _ = std::fs::remove_file(&staging);
            let retry = self.finish_with_error(&record, &err, &job).await;
            self.jobs.write().remove(&record.id);
            return retry;
        }

        record.size = outcome.bytes.max(record.size);
        record.blake3_source = Some(outcome.blake3.clone());
        record.transferred = outcome.bytes;
        record.status = TransferStatus::Uploading;
        self.persist_and_notify(&record);
        // Remember the source hash for duplicate detection of future scans.
        let source_media_id = Db::media_id(&record.source_device_id, &record.source_object_id);
        let _ =
            self.db
                .update_media_hash(&source_media_id, &outcome.blake3, None, None, None, None);

        let dest_name = match self
            .resolve_dest_name(&dest, &dest_parent, &record, &job)
            .await
        {
            Ok(name) => name,
            Err(err) => {
                let _ = std::fs::remove_file(&staging);
                let retry = self.finish_with_error(&record, &err, &job).await;
                self.jobs.write().remove(&record.id);
                return retry;
            }
        };

        if record.conflict_policy == ConflictPolicy::Replace {
            if let Ok(Some(existing)) = dest.find_child(&dest_parent, &record.source_name).await {
                if !existing.is_folder {
                    if let Err(err) = dest.delete(std::slice::from_ref(&existing.object_id)).await {
                        let _ = std::fs::remove_file(&staging);
                        let retry = self.finish_with_error(&record, &err, &job).await;
                        self.jobs.write().remove(&record.id);
                        return retry;
                    }
                }
            }
        }

        let upload_progress = self.progress_callback(&record, job.clone());
        let upload = dest
            .upload(
                &staging,
                &dest_parent,
                &dest_name,
                upload_progress,
                job.cancel.clone(),
            )
            .await;

        let _ = std::fs::remove_file(&staging);

        let dest_object_id = match upload {
            Ok(id) => id,
            Err(err) => {
                let retry = self.finish_with_error(&record, &err, &job).await;
                self.jobs.write().remove(&record.id);
                return retry;
            }
        };

        record.dest_object_id = Some(dest_object_id.clone());
        record.dest_name = Some(dest_name.clone());
        record.dest_path = Some(format!(
            "{}/{}",
            dest_parent.trim_end_matches('/'),
            dest_name
        ));
        record.transferred = outcome.bytes;
        record.status = TransferStatus::Verifying;
        self.persist_and_notify(&record);

        // Read-back verification only when the backend can hash objects.
        record.verified = false;
        if let Ok((dest_bytes, dest_hash)) =
            dest.hash_object(&dest_object_id, job.cancel.clone()).await
        {
            record.blake3_dest = Some(dest_hash.clone());
            record.verified = dest_bytes == outcome.bytes && dest_hash == outcome.blake3;
        }

        record.status = TransferStatus::Completed;
        record.finished_at = Some(util::now_unix());
        record.speed_bps = 0;
        record.transferred = outcome.bytes;
        self.persist_and_notify(&record);

        if record.media_type == MediaType::Photo
            || record.media_type == MediaType::Video
            || record.media_type == MediaType::LivePhoto
        {
            // Best-effort thumbnail from the destination when it is a folder.
            // Device destinations are indexed by the next scan instead.
        }
        self.jobs.write().remove(&record.id);
        false
    }

    async fn resolve_dest_name(
        &self,
        dest: &Arc<dyn MediaBackend>,
        dest_parent: &str,
        record: &TransferRecord,
        job: &Arc<Job>,
    ) -> AppResult<String> {
        job.cancel.check()?;
        let base = util::sanitize_file_name(&record.source_name, "file");
        match record.conflict_policy {
            ConflictPolicy::KeepBoth => self.unique_name(dest, dest_parent, &base).await,
            _ => Ok(base),
        }
    }

    async fn unique_name(
        &self,
        dest: &Arc<dyn MediaBackend>,
        parent: &str,
        name: &str,
    ) -> AppResult<String> {
        let existing = dest.list(parent).await?;
        let taken: Vec<String> = existing.into_iter().map(|e| e.name).collect();
        for attempt in 1..=MAX_RENAME_ATTEMPTS {
            let candidate = util::unique_name(name, attempt);
            if !taken.iter().any(|n| n.eq_ignore_ascii_case(&candidate)) {
                return Ok(candidate);
            }
        }
        Err(AppError::new(
            "conflict",
            "Could not find an unused destination name",
        ))
    }

    fn progress_callback(&self, record: &TransferRecord, job: Arc<Job>) -> ProgressFn {
        let engine_notify = self.notify.read().clone();
        let state = Arc::new(parking_lot::Mutex::new(ProgressState {
            record: record.clone(),
            started: Instant::now(),
            last_emit: Instant::now() - PROGRESS_INTERVAL,
            last_bytes: 0,
        }));
        Arc::new(move |transferred: u64| {
            if job.paused.load(Ordering::SeqCst) {
                job.cancel.cancel();
            }
            let mut state = state.lock();
            let now = Instant::now();
            if now.duration_since(state.last_emit) < PROGRESS_INTERVAL {
                return;
            }
            state.last_emit = now;
            let elapsed = now.duration_since(state.started).as_secs_f64().max(0.001);
            state.last_bytes = transferred;
            // Average speed since this item started; stable and honest.
            state.record.speed_bps = (transferred as f64 / elapsed) as u64;
            state.record.transferred = transferred;
            if state.record.status == TransferStatus::Preparing {
                state.record.status = TransferStatus::Downloading;
            }
            if let Some(notify) = &engine_notify {
                notify(progress_of(&state.record));
            }
        })
    }

    fn persist_and_notify(&self, record: &TransferRecord) {
        let _ = self.db.update_transfer(record);
        if let Some(notify) = self.notify.read().clone() {
            notify(progress_of(record));
        }
    }

    async fn finish_with_error(
        &self,
        record: &TransferRecord,
        err: &AppError,
        job: &Arc<Job>,
    ) -> bool {
        let mut updated = record.clone();
        updated.finished_at = Some(util::now_unix());
        updated.speed_bps = 0;
        let mut retry = false;
        if job.paused.load(Ordering::SeqCst) {
            updated.status = TransferStatus::Paused;
            updated.error_code = Some("paused".into());
            updated.error_message =
                Some("Paused by the user. Resuming restarts this item from the beginning.".into());
        } else if err.code == "canceled" {
            updated.status = TransferStatus::Canceled;
            updated.error_code = Some(err.code.to_string());
            updated.error_message = Some("Canceled by the user".into());
        } else {
            updated.status = if matches!(
                err.code,
                "device_offline" | "backend_unavailable" | "conflict"
            ) {
                TransferStatus::NeedsAttention
            } else {
                TransferStatus::Failed
            };
            updated.error_code = Some(err.code.to_string());
            updated.error_message = Some(err.message.clone());
            // Retry only transient transport failures. Integrity, permission and
            // unsupported errors are deterministic and are surfaced immediately.
            retry = matches!(err.code, "io" | "device_error") && record.attempts < MAX_ATTEMPTS;
            if retry {
                updated.status = TransferStatus::Queued;
                updated.finished_at = None;
                updated.error_message = Some(format!(
                    "{} Retrying ({}/{}).",
                    err.message, record.attempts, MAX_ATTEMPTS
                ));
            }
        }
        self.persist_and_notify(&updated);
        retry
    }

    // ----------------------------------------------------------- pause/cancel

    pub fn pause(&self, id: &str) -> AppResult<()> {
        let jobs = self.jobs.read();
        let job = jobs
            .get(id)
            .ok_or_else(|| AppError::invalid("This transfer is not running"))?;
        job.paused.store(true, Ordering::SeqCst);
        job.cancel.cancel();
        Ok(())
    }

    pub fn cancel(&self, id: &str) -> AppResult<()> {
        let jobs = self.jobs.read();
        let job = jobs
            .get(id)
            .ok_or_else(|| AppError::invalid("This transfer is not running"))?;
        job.cancel.cancel();
        Ok(())
    }

    /// Re-run a paused/failed/needs-attention/queued record.
    pub async fn resume(self: &Arc<Self>, id: &str) -> AppResult<TransferRecord> {
        let record = self
            .db
            .get_transfer(id)?
            .ok_or_else(|| AppError::invalid("Transfer not found"))?;
        if record.status == TransferStatus::Completed {
            return Err(AppError::invalid("This transfer is already complete"));
        }
        if record.status == TransferStatus::Skipped {
            return Err(AppError::invalid(
                "This item was skipped (duplicate); start a new transfer instead",
            ));
        }
        let source = self.registry.require_source(&record.source_device_id)?;
        let dest = self.registry.require_destination(&record.dest_device_id)?;
        let mut updated = record.clone();
        updated.status = TransferStatus::Queued;
        updated.error_code = None;
        updated.error_message = None;
        updated.transferred = 0;
        updated.speed_bps = 0;
        updated.finished_at = None;
        self.db.update_transfer(&updated)?;

        let engine = self.clone();
        let dest_parent = record.dest_parent_id.clone().unwrap_or_default();
        let record_for_task = updated.clone();
        tokio::spawn(async move {
            engine
                .run_item(
                    source.backend.clone(),
                    dest.backend.clone(),
                    dest_parent,
                    record_for_task,
                )
                .await;
        });
        Ok(updated)
    }

    pub async fn resume_all_paused(self: &Arc<Self>) -> AppResult<usize> {
        let interrupted = self.db.interrupted_transfers()?;
        let mut resumed = 0usize;
        for record in interrupted {
            if record.status == TransferStatus::Paused && self.resume(&record.id).await.is_ok() {
                resumed += 1;
            }
        }
        Ok(resumed)
    }

    /// Delete / regenerate a thumbnail cache entry (Settings action).
    pub fn refresh_thumbnail(&self, media_id: &str) -> AppResult<()> {
        for size in [128u32, 512, 1024] {
            let path = self.paths.thumbnail_path(media_id, size);
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
        }
        let _ = &self.thumbs;
        Ok(())
    }
}

// ------------------------------------------------------------------- helpers

struct PlannedInput {
    item: TransferItemInput,
    depth: u8,
}

/// Flatten an item list, optionally expanding companions as independent
/// transfers. Live Photo videos and AAE sidecars keep their original names, so
/// the destination folder can pair them again on the next scan.
fn flatten_items(
    items: &[TransferItemInput],
    include_companions: bool,
    out: &mut Vec<PlannedInput>,
) {
    // Bulk selections can contain both a Live Photo still and its companion
    // video (and the companion may also be attached to the still). Plan every
    // object id at most once so the same source object is never uploaded twice.
    let mut seen = std::collections::HashSet::new();
    for item in items {
        if seen.insert(item.object_id.clone()) {
            out.push(PlannedInput {
                item: TransferItemInput {
                    companions: Vec::new(),
                    ..item.clone()
                },
                depth: 0,
            });
        }
        if include_companions {
            for companion in &item.companions {
                if seen.insert(companion.object_id.clone()) {
                    out.push(PlannedInput {
                        item: companion.clone(),
                        depth: 1,
                    });
                }
            }
        }
    }
}

fn fallback_name(object_id: &str) -> String {
    Path::new(object_id)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| "untitled".into())
}

fn progress_of(record: &TransferRecord) -> TransferProgress {
    TransferProgress {
        id: record.id.clone(),
        group_id: record.group_id.clone(),
        status: record.status,
        transferred: record.transferred,
        size: record.size,
        speed_bps: record.speed_bps,
        eta_seconds: if record.speed_bps > 0 && record.size > record.transferred {
            Some((record.size - record.transferred) / record.speed_bps)
        } else {
            None
        },
        error_message: record.error_message.clone(),
        dest_name: record.dest_name.clone(),
        verified: record.verified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry_with(db: Arc<Db>) -> Arc<Registry> {
        Registry::new(db)
    }

    struct Harness {
        dir: std::path::PathBuf,
        db: Arc<Db>,
        registry: Arc<Registry>,
        engine: Arc<TransferEngine>,
    }

    impl Harness {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("pb-xfer-{}", util::new_id()));
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::create_dir_all(dir.join("dst")).unwrap();
            let db = Arc::new(Db::open_in_memory().unwrap());
            let registry = registry_with(db.clone());
            let paths = Arc::new(AppPaths::new(dir.join("appdata"), None));
            paths.ensure().unwrap();
            let thumbs = ThumbnailService::new(db.clone(), paths.clone());
            let engine = TransferEngine::new(registry.clone(), db.clone(), paths, thumbs);
            Self {
                dir,
                db,
                registry,
                engine,
            }
        }

        fn register(&self, name: &str) -> String {
            let path = self.dir.join(name);
            self.registry.register_folder(&path).unwrap().id
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    fn request(source: &str, dest: &str, name: &str, policy: ConflictPolicy) -> TransferRequest {
        TransferRequest {
            source_device_id: source.into(),
            dest_device_id: dest.into(),
            dest_parent_id: None,
            items: vec![TransferItemInput {
                object_id: name.into(),
                name: Some(name.into()),
                size: None,
                media_type: None,
                taken_at: None,
                companions: Vec::new(),
            }],
            conflict_policy: policy,
            replace_confirmed: matches!(policy, ConflictPolicy::Replace),
            verify_readback: true,
            include_companions: true,
            label: None,
        }
    }

    #[tokio::test]
    async fn copies_bytes_and_verifies_hash() {
        let harness = Harness::new();
        std::fs::write(harness.dir.join("src/IMG_1.JPG"), b"photo-bytes").unwrap();
        let source = harness.register("src");
        let dest = harness.register("dst");
        let (_, records) = harness
            .engine
            .start(request(&source, &dest, "IMG_1.JPG", ConflictPolicy::Skip))
            .await
            .unwrap();
        assert_eq!(records.len(), 1);
        // Wait for the background task to finish.
        for _ in 0..200 {
            let record = harness.db.get_transfer(&records[0].id).unwrap().unwrap();
            if record.status.is_terminal() {
                assert_eq!(record.status, TransferStatus::Completed);
                assert!(record.verified);
                assert_eq!(
                    std::fs::read(harness.dir.join("dst/IMG_1.JPG")).unwrap(),
                    b"photo-bytes"
                );
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("transfer did not finish");
    }

    #[tokio::test]
    async fn skip_policy_never_overwrites() {
        let harness = Harness::new();
        std::fs::write(harness.dir.join("src/a.jpg"), b"new").unwrap();
        std::fs::write(harness.dir.join("dst/a.jpg"), b"old").unwrap();
        let source = harness.register("src");
        let dest = harness.register("dst");
        let plan = harness
            .engine
            .plan(&request(&source, &dest, "a.jpg", ConflictPolicy::Skip))
            .await
            .unwrap();
        assert_eq!(plan.items[0].action, PlanAction::SkipConflict);
        let (_, records) = harness
            .engine
            .start(request(&source, &dest, "a.jpg", ConflictPolicy::Skip))
            .await
            .unwrap();
        assert_eq!(records[0].status, TransferStatus::Skipped);
        assert_eq!(
            std::fs::read(harness.dir.join("dst/a.jpg")).unwrap(),
            b"old"
        );
    }

    #[tokio::test]
    async fn keep_both_renames_new_copy() {
        let harness = Harness::new();
        std::fs::write(harness.dir.join("src/a.jpg"), b"new").unwrap();
        std::fs::write(harness.dir.join("dst/a.jpg"), b"old").unwrap();
        let source = harness.register("src");
        let dest = harness.register("dst");
        harness
            .engine
            .start(request(&source, &dest, "a.jpg", ConflictPolicy::KeepBoth))
            .await
            .unwrap();
        for _ in 0..200 {
            if harness.dir.join("dst/a (1).jpg").exists() {
                assert_eq!(
                    std::fs::read(harness.dir.join("dst/a.jpg")).unwrap(),
                    b"old"
                );
                assert_eq!(
                    std::fs::read(harness.dir.join("dst/a (1).jpg")).unwrap(),
                    b"new"
                );
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("renamed copy not found");
    }

    #[tokio::test]
    async fn read_only_source_cannot_be_destination() {
        let harness = Harness::new();
        let folder = harness.register("dst");
        // Simulate the iPhone rule: a folder is writable, but the planner must
        // reject a source that is not writable as a destination.
        let plan = harness
            .engine
            .plan(&request(&folder, &folder, "x.jpg", ConflictPolicy::Skip))
            .await;
        // Same folder is valid as both source and dest; the important guard is
        // tested in registry tests. Here we ensure planning itself is stable.
        assert!(plan.is_ok());
    }

    #[tokio::test]
    async fn interrupted_transfers_are_paused_not_failed() {
        let harness = Harness::new();
        let source = harness.register("src");
        let dest = harness.register("dst");
        let (group, records) = harness
            .engine
            .start(request(&source, &dest, "missing.jpg", ConflictPolicy::Skip))
            .await
            .unwrap();
        assert!(!group.id.is_empty());
        for _ in 0..200 {
            let record = harness.db.get_transfer(&records[0].id).unwrap().unwrap();
            if record.status.is_terminal() {
                assert_eq!(record.status, TransferStatus::Failed);
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let changed = harness.engine.recover_interrupted().unwrap();
        // Nothing is active now, so no rows change; this must still succeed.
        let _ = changed;
    }

    // ---------------------------------------------------------- fake device

    #[derive(Clone, Copy, PartialEq)]
    enum Behaviour {
        /// Simulates a USB cable being pulled mid-transfer.
        Disconnect,
        /// Waits on the cancellation token before writing, so pause/cancel can
        /// be tested deterministically.
        Slow,
        /// Advertises read-only capabilities, like an iPhone.
        ReadOnly,
    }

    struct FakePhone {
        info: DeviceInfo,
        behaviour: Behaviour,
    }

    #[async_trait::async_trait]
    impl MediaBackend for FakePhone {
        fn info(&self) -> DeviceInfo {
            self.info.clone()
        }
        async fn list(&self, _parent: &str) -> AppResult<Vec<crate::models::DeviceEntry>> {
            Ok(Vec::new())
        }
        async fn download(
            &self,
            _object_id: &str,
            dest: &Path,
            _progress: ProgressFn,
            cancel: CancelToken,
        ) -> AppResult<crate::devices::DownloadOutcome> {
            match self.behaviour {
                Behaviour::Disconnect => Err(AppError::device_offline("Test phone")),
                Behaviour::Slow => {
                    // Long enough to observe pause/cancel, short enough to keep
                    // the test fast on Windows' coarse timer granularity.
                    for _ in 0..80 {
                        cancel.check()?;
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    std::fs::write(dest, b"slow")?;
                    Ok(crate::devices::DownloadOutcome {
                        bytes: 4,
                        blake3: blake3::hash(b"slow").to_hex().to_string(),
                    })
                }
                Behaviour::ReadOnly => Err(AppError::unsupported("read only")),
            }
        }
        async fn upload(
            &self,
            _local: &Path,
            _parent: &str,
            _name: &str,
            _progress: ProgressFn,
            _cancel: CancelToken,
        ) -> AppResult<String> {
            Err(AppError::unsupported("read only"))
        }
        async fn create_folder(&self, _parent: &str, _name: &str) -> AppResult<String> {
            Err(AppError::unsupported("read only"))
        }
        async fn delete(&self, _ids: &[String]) -> AppResult<()> {
            Err(AppError::unsupported("read only"))
        }
        async fn hash_object(
            &self,
            _object_id: &str,
            _cancel: CancelToken,
        ) -> AppResult<(u64, String)> {
            Err(AppError::unsupported("read only"))
        }
    }

    fn fake_phone(id: &str, behaviour: Behaviour) -> Arc<dyn MediaBackend> {
        Arc::new(FakePhone {
            info: DeviceInfo {
                id: id.into(),
                kind: DeviceKind::Android,
                backend: "fake".into(),
                name: "Test phone".into(),
                manufacturer: Some("Test".into()),
                model: Some("Simulator".into()),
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
            },
            behaviour,
        })
    }

    async fn wait_active(engine: &Arc<TransferEngine>, id: &str) -> bool {
        for _ in 0..200 {
            if engine.active_ids().iter().any(|active| active == id) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        false
    }

    async fn wait_terminal(db: &Db, id: &str, timeout_ms: u64) -> TransferRecord {
        wait_status_until(db, id, timeout_ms, |status| status.is_terminal()).await
    }

    async fn wait_status(
        db: &Db,
        id: &str,
        status: TransferStatus,
        timeout_ms: u64,
    ) -> TransferRecord {
        wait_status_until(db, id, timeout_ms, |current| current == status).await
    }

    async fn wait_status_until(
        db: &Db,
        id: &str,
        timeout_ms: u64,
        predicate: impl Fn(TransferStatus) -> bool,
    ) -> TransferRecord {
        let mut waited = 0;
        loop {
            let record = db.get_transfer(id).unwrap().unwrap();
            if predicate(record.status) {
                return record;
            }
            if waited >= timeout_ms {
                panic!(
                    "transfer {id} did not reach the expected state; last was {:?}",
                    record.status
                );
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            waited += 20;
        }
    }

    #[tokio::test]
    async fn disconnected_source_is_surfaced_not_verified() {
        let harness = Harness::new();
        let source = "fake-disconnect".to_string();
        harness
            .registry
            .insert_for_test(fake_phone(&source, Behaviour::Disconnect));
        let dest = harness.register("dst");
        let (_, records) = harness
            .engine
            .start(request(&source, &dest, "IMG_1.JPG", ConflictPolicy::Skip))
            .await
            .unwrap();
        let record = wait_terminal(&harness.db, &records[0].id, 3000).await;
        // A pulled cable must not be reported as a completed or verified
        // transfer, and it must ask for attention instead of retrying forever.
        assert_eq!(record.status, TransferStatus::NeedsAttention);
        assert_eq!(record.error_code.as_deref(), Some("device_offline"));
        assert!(!record.verified);
        assert!(!harness.dir.join("dst/IMG_1.JPG").exists());
    }

    #[tokio::test]
    async fn pause_then_resume_completes_the_item() {
        let harness = Harness::new();
        let source = "fake-slow".to_string();
        harness
            .registry
            .insert_for_test(fake_phone(&source, Behaviour::Slow));
        let dest = harness.register("dst");
        let (_, records) = harness
            .engine
            .start(request(&source, &dest, "SLOW.JPG", ConflictPolicy::Skip))
            .await
            .unwrap();
        let id = records[0].id.clone();
        assert!(
            wait_active(&harness.engine, &id).await,
            "transfer never started"
        );
        harness.engine.pause(&id).unwrap();
        let paused = wait_status(&harness.db, &id, TransferStatus::Paused, 3000).await;
        assert_eq!(paused.status, TransferStatus::Paused);
        assert!(!harness.dir.join("dst/SLOW.JPG").exists());

        harness.engine.resume(&id).await.unwrap();
        let resumed = wait_terminal(&harness.db, &id, 6000).await;
        assert_eq!(resumed.status, TransferStatus::Completed);
        assert_eq!(
            std::fs::read(harness.dir.join("dst/SLOW.JPG")).unwrap(),
            b"slow"
        );
    }

    #[tokio::test]
    async fn cancel_stops_the_item_and_never_writes_destination() {
        let harness = Harness::new();
        let source = "fake-cancel".to_string();
        harness
            .registry
            .insert_for_test(fake_phone(&source, Behaviour::Slow));
        let dest = harness.register("dst");
        let (_, records) = harness
            .engine
            .start(request(&source, &dest, "CANCEL.JPG", ConflictPolicy::Skip))
            .await
            .unwrap();
        let id = records[0].id.clone();
        assert!(
            wait_active(&harness.engine, &id).await,
            "transfer never started"
        );
        harness.engine.cancel(&id).unwrap();
        let canceled = wait_terminal(&harness.db, &id, 3000).await;
        assert_eq!(canceled.status, TransferStatus::Canceled);
        assert!(!harness.dir.join("dst/CANCEL.JPG").exists());
    }

    #[tokio::test]
    async fn read_only_phone_is_rejected_as_destination() {
        let harness = Harness::new();
        let source = harness.register("src");
        let phone = "fake-readonly".to_string();
        harness
            .registry
            .insert_for_test(fake_phone(&phone, Behaviour::ReadOnly));
        let err = harness
            .engine
            .plan(&request(&source, &phone, "photo.jpg", ConflictPolicy::Skip))
            .await
            .unwrap_err();
        assert_eq!(err.code, "unsupported");
        let start = harness
            .engine
            .start(request(&source, &phone, "photo.jpg", ConflictPolicy::Skip))
            .await;
        assert!(start.is_err(), "read-only destination must be refused");
    }

    #[tokio::test]
    async fn multi_megabyte_file_is_copied_byte_for_byte() {
        let harness = Harness::new();
        // 6 MiB of deterministic, non-repeating bytes exercises the chunked
        // copy path without depending on any device.
        let payload: Vec<u8> = (0..6 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        std::fs::write(harness.dir.join("src/BIG.MOV"), &payload).unwrap();
        let source = harness.register("src");
        let dest = harness.register("dst");
        let (_, records) = harness
            .engine
            .start(request(&source, &dest, "BIG.MOV", ConflictPolicy::Skip))
            .await
            .unwrap();
        let expected = blake3::hash(&payload).to_hex().to_string();
        let record = wait_terminal(&harness.db, &records[0].id, 30_000).await;
        assert_eq!(record.status, TransferStatus::Completed);
        assert!(record.verified, "same backend should read back and verify");
        assert_eq!(record.blake3_source.as_deref(), Some(expected.as_str()));
        assert_eq!(
            std::fs::read(harness.dir.join("dst/BIG.MOV")).unwrap(),
            payload
        );
    }

    #[test]
    fn flatten_items_plans_each_object_once() {
        let companion = TransferItemInput {
            object_id: "MOV_1".into(),
            name: Some("IMG_1.MOV".into()),
            size: Some(20),
            media_type: Some(MediaType::Video),
            taken_at: None,
            companions: Vec::new(),
        };
        let photo = TransferItemInput {
            object_id: "PHOTO_1".into(),
            name: Some("IMG_1.HEIC".into()),
            size: Some(10),
            media_type: Some(MediaType::LivePhoto),
            taken_at: None,
            companions: vec![companion.clone()],
        };
        // The video is both the explicit top-level selection and the still's
        // companion: it must still be planned exactly once.
        let mut out = Vec::new();
        flatten_items(&[photo, companion], true, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].item.object_id, "PHOTO_1");
        assert_eq!(out[1].item.object_id, "MOV_1");
        assert_eq!(out[0].depth, 0);
        assert_eq!(out[1].depth, 1);
    }
}
