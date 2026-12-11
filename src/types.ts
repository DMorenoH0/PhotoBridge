// Shared types mirroring the Rust models (serde snake_case).

export type DeviceKind = "android" | "ios" | "folder" | "other";
export type DeviceStatus =
  | "ready"
  | "unauthorized"
  | "backend_unavailable"
  | "disconnected"
  | "error";

export type MediaType = "photo" | "video" | "live_photo" | "raw" | "audio" | "other";

export interface Capabilities {
  read: boolean;
  write: boolean;
  delete: boolean;
  create_folders: boolean;
  device_thumbnails: boolean;
  write_photo_library: boolean;
}

export interface StorageInfo {
  id: string;
  description: string;
  capacity_bytes: number | null;
  free_bytes: number | null;
  storage_type: number | null;
}

export interface DeviceInfo {
  id: string;
  kind: DeviceKind;
  backend: string;
  name: string;
  manufacturer: string | null;
  model: string | null;
  serial: string | null;
  status: DeviceStatus;
  status_message: string | null;
  connection: string;
  capabilities: Capabilities;
  storage: StorageInfo[];
  last_seen: number;
}

export interface DeviceEntry {
  object_id: string;
  parent_id: string;
  name: string;
  is_folder: boolean;
  size: number | null;
  media_type: MediaType;
  mime: string | null;
  modified_at: number | null;
  created_at: number | null;
  companion_key: string | null;
}

export interface MediaItem {
  id: string;
  device_id: string;
  object_id: string;
  parent_id: string | null;
  path: string | null;
  name: string;
  ext: string | null;
  mime: string | null;
  media_type: MediaType;
  size: number | null;
  width: number | null;
  height: number | null;
  duration_ms: number | null;
  taken_at: number | null;
  taken_tz: number | null;
  created_at: number | null;
  modified_at: number | null;
  hash: string | null;
  camera: string | null;
  lens: string | null;
  gps_lat: number | null;
  gps_lon: number | null;
  exif_json: string | null;
  companion_of: string | null;
  indexed_at: number;
  has_thumbnail: boolean;
  is_duplicate: boolean;
}

export interface MediaPage {
  items: MediaItem[];
  total: number;
  offset: number;
  limit: number;
}

export interface MediaFilter {
  device_ids: string[];
  media_type: string | null;
  year: number | null;
  month: number | null;
  search: string | null;
  album_path: string | null;
  sort: string;
  limit: number;
  offset: number;
  only_duplicates: boolean;
}

export interface YearFacet {
  year: number;
  count: number;
  bytes: number;
}

export interface LibraryFacets {
  device_id: string;
  total: number;
  photos: number;
  videos: number;
  raw: number;
  live_photos: number;
  other: number;
  total_bytes: number;
  without_hash: number;
  duplicates: number;
  years: YearFacet[];
  last_indexed_at: number | null;
}

export type TransferStatus =
  | "queued"
  | "preparing"
  | "downloading"
  | "uploading"
  | "verifying"
  | "completed"
  | "failed"
  | "paused"
  | "canceled"
  | "skipped"
  | "needs_attention";

export type ConflictPolicy = "skip" | "keep_both" | "replace";
export type PlanAction =
  | "transfer"
  | "skip_duplicate"
  | "skip_conflict"
  | "rename"
  | "replace"
  | "unsupported";

export interface TransferItemInput {
  object_id: string;
  name: string | null;
  size: number | null;
  media_type: MediaType | null;
  taken_at: number | null;
  companions: TransferItemInput[];
}

export interface TransferRequest {
  source_device_id: string;
  dest_device_id: string;
  dest_parent_id: string | null;
  items: TransferItemInput[];
  conflict_policy: ConflictPolicy;
  replace_confirmed: boolean;
  verify_readback: boolean;
  include_companions: boolean;
  label: string | null;
}

export interface TransferRecord {
  id: string;
  group_id: string;
  source_device_id: string;
  source_device_name: string;
  source_object_id: string;
  source_name: string;
  dest_device_id: string;
  dest_device_name: string;
  dest_parent_id: string | null;
  dest_object_id: string | null;
  dest_name: string | null;
  dest_path: string | null;
  media_type: MediaType;
  size: number;
  transferred: number;
  status: TransferStatus;
  error_code: string | null;
  error_message: string | null;
  blake3_source: string | null;
  blake3_dest: string | null;
  verified: boolean;
  attempts: number;
  conflict_policy: ConflictPolicy;
  created_at: number;
  started_at: number | null;
  finished_at: number | null;
  speed_bps: number;
}

export interface TransferGroup {
  id: string;
  label: string;
  source_device_id: string;
  source_device_name: string;
  dest_device_id: string;
  dest_device_name: string;
  total_items: number;
  completed_items: number;
  failed_items: number;
  skipped_items: number;
  total_bytes: number;
  transferred_bytes: number;
  created_at: number;
}

export interface TransferPlanItem {
  object_id: string;
  name: string;
  size: number;
  action: PlanAction;
  reason: string | null;
  conflicts_with: string | null;
  duplicate_of: string | null;
}

export interface TransferPlan {
  source_device_id: string;
  dest_device_id: string;
  items: TransferPlanItem[];
  transfer_count: number;
  skip_count: number;
  total_bytes: number;
  warnings: string[];
}

export interface TransferProgress {
  id: string;
  group_id: string;
  status: TransferStatus;
  transferred: number;
  size: number;
  speed_bps: number;
  eta_seconds: number | null;
  error_message: string | null;
  dest_name: string | null;
  verified: boolean;
}

export interface TransferSummary {
  active: number;
  queued: number;
  completed: number;
  failed: number;
  total_bytes: number;
  transferred_bytes: number;
  speed_bps: number;
}

export interface ScanProgress {
  device_id: string;
  phase: string;
  scanned: number;
  media_found: number;
  current_path: string | null;
  done: boolean;
  canceled: boolean;
  error: string | null;
}

export interface IosRuntimeStatus {
  available: boolean;
  core_library: string | null;
  afc_library: string | null;
  device_count: number;
  installed_devices: string[];
  message: string;
  install_hint: string;
}

export interface AppInfo {
  version: string;
  platform: string;
  database_path: string;
  staging_path: string;
  thumbnails_path: string;
  logs_path: string;
  ios: IosRuntimeStatus;
  wpd_available: boolean;
  wpd_message: string;
  hardware_verified: boolean;
}

export interface Settings {
  theme: "system" | "light" | "dark";
  language: "en" | "es";
  max_parallel_transfers: number;
  verify_readback: boolean;
  conflict_policy: ConflictPolicy;
  include_companions: boolean;
  thumbnail_cache_mb: number;
  staging_dir: string | null;
  device_poll_seconds: number;
  retain_history_days: number;
  open_folder_after_transfer: boolean;
  reduce_motion: boolean;
  last_source_device_id: string | null;
  last_dest_device_id: string | null;
}

export interface MediaDetail {
  item: MediaItem;
  exif: Record<string, unknown> | null;
  companion: MediaItem | null;
  companions: MediaItem[];
  duplicates: MediaItem[];
  notes: string[];
}

export interface CacheStats {
  thumbnails_bytes: number;
  thumbnails_files: number;
  staging_bytes: number;
  staging_files: number;
  limit_bytes: number;
}

export interface DuplicateGroup {
  hash: string;
  size: number;
  count: number;
  device_count: number;
  items: MediaItem[];
}

export interface DuplicateReport {
  groups: DuplicateGroup[];
  duplicate_items: number;
  wasted_bytes: number;
}

export interface CompareYearRow {
  year: number;
  count_a: number;
  count_b: number;
}

export interface CompareReport {
  device_a: string;
  device_b: string;
  name_a: string;
  name_b: string;
  count_a: number;
  count_b: number;
  bytes_a: number;
  bytes_b: number;
  shared_hashes: number;
  only_a: number;
  only_b: number;
  years: CompareYearRow[];
  note: string;
}

export interface TransferListing {
  records: TransferRecord[];
  summary: TransferSummary;
}

export interface StartedTransfer {
  group: TransferGroup;
  records: TransferRecord[];
}

export interface AppErrorShape {
  code: string;
  message: string;
  detail: string | null;
}

export type Section = "home" | "devices" | "gallery" | "transfers" | "history" | "settings";
