// Typed wrappers around the Rust commands. The UI never talks to WPD, AFC or
// the database directly.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  CacheStats,
  CompareReport,
  DeviceEntry,
  DeviceInfo,
  DuplicateReport,
  LibraryFacets,
  MediaDetail,
  MediaFilter,
  MediaPage,
  Settings,
  StartedTransfer,
  StorageInfo,
  TransferGroup,
  TransferListing,
  TransferPlan,
  TransferRecord,
  TransferRequest,
  ScanProgress,
} from "./types";

const call = <T>(cmd: string, args?: Record<string, unknown>) =>
  invoke<T>(cmd, args);

export const api = {
  appInfo: () => call<AppInfo>("app_info"),

  listDevices: () => call<DeviceInfo[]>("list_devices"),
  refreshDevices: () => call<DeviceInfo[]>("refresh_devices"),
  refreshDevice: (deviceId: string) =>
    call<DeviceInfo>("refresh_device", { device_id: deviceId }),
  registerFolder: (path: string) =>
    call<DeviceInfo>("register_folder", { path }),
  forgetFolder: (deviceId: string) =>
    call<void>("forget_folder", { device_id: deviceId }),

  deviceEntries: (deviceId: string, parentId: string) =>
    call<DeviceEntry[]>("device_entries", {
      device_id: deviceId,
      parent_id: parentId,
    }),
  deviceStorages: (deviceId: string) =>
    call<StorageInfo[]>("device_storages", { device_id: deviceId }),
  createDeviceFolder: (deviceId: string, parentId: string, name: string) =>
    call<string>("create_device_folder", {
      device_id: deviceId,
      parent_id: parentId,
      name,
    }),
  deleteMedia: (deviceId: string, mediaIds: string[], confirmed: boolean) =>
    call<number>("delete_media", {
      device_id: deviceId,
      media_ids: mediaIds,
      confirmed,
    }),

  scanDevice: (deviceId: string) =>
    call<ScanProgress>("scan_device", { device_id: deviceId }),
  cancelScan: (deviceId: string) =>
    call<boolean>("cancel_scan", { device_id: deviceId }),
  scanStatus: (deviceId: string) =>
    call<boolean>("scan_status", { device_id: deviceId }),

  queryMedia: (filter: MediaFilter) => call<MediaPage>("query_media", { filter }),
  mediaFacets: (deviceId?: string | null) =>
    call<LibraryFacets>("media_facets", { device_id: deviceId ?? null }),
  mediaDetail: (mediaId: string) =>
    call<MediaDetail>("media_detail", { media_id: mediaId }),
  mediaNotes: (mediaId: string) =>
    call<string[]>("media_notes", { media_id: mediaId }),
  preparePreview: (deviceId: string, objectId: string, name: string) =>
    call<string>("prepare_preview", {
      device_id: deviceId,
      object_id: objectId,
      name,
    }),
  clearPreviews: () => call<number>("clear_previews"),

  planTransfer: (request: TransferRequest) =>
    call<TransferPlan>("plan_transfer", { request }),
  startTransfer: (request: TransferRequest) =>
    call<StartedTransfer>("start_transfer", { request }),
  listTransfers: (
    limit = 200,
    offset = 0,
    status?: string | null,
    search?: string | null,
  ) =>
    call<TransferListing>("list_transfers", {
      limit,
      offset,
      status: status ?? null,
      search: search ?? null,
    }),
  listTransferGroups: (limit = 50, offset = 0) =>
    call<TransferGroup[]>("list_transfer_groups", { limit, offset }),
  getTransferGroup: (groupId: string) =>
    call<TransferGroup | null>("get_transfer_group", { group_id: groupId }),
  pauseTransfer: (transferId: string) =>
    call<void>("pause_transfer", { transfer_id: transferId }),
  cancelTransfer: (transferId: string) =>
    call<void>("cancel_transfer", { transfer_id: transferId }),
  resumeTransfer: (transferId: string) =>
    call<TransferRecord>("resume_transfer", { transfer_id: transferId }),
  resumeAllTransfers: () => call<number>("resume_all_transfers"),
  transferSummary: () => call<TransferListing["summary"]>("transfer_summary"),
  clearHistory: (keepActive: boolean) =>
    call<number>("clear_history", { keep_active: keepActive }),
  pruneHistory: (days: number) =>
    call<number>("prune_history", { older_than_days: days }),

  duplicateReport: (deviceId?: string | null) =>
    call<DuplicateReport>("duplicate_report", { device_id: deviceId ?? null }),
  compareDevices: (a: string, b: string) =>
    call<CompareReport>("compare_devices", { device_a: a, device_b: b }),

  getSettings: () => call<Settings>("get_settings"),
  saveSettings: (settings: Settings) =>
    call<Settings>("save_settings", { settings }),
  storageStats: () => call<CacheStats>("storage_stats"),
  clearThumbnailCache: () => call<number>("clear_thumbnail_cache"),
  clearStaging: () => call<number>("clear_staging"),
  revealPath: (path: string) => call<void>("reveal_path", { path }),
};

/** Device thumbnail URL served by the custom `pb` protocol. */
export function thumbUrl(mediaId: string, size = 512): string {
  return `http://pb.localhost/thumb/${encodeURIComponent(mediaId)}?size=${size}`;
}

/** Local preview file served by Tauri's asset protocol (supports video ranges). */
export function assetUrl(path: string): string {
  return convertFileSrc(path);
}

export function errorMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object") {
    const shape = err as { message?: string; detail?: string | null };
    if (shape.message) {
      return shape.detail ? `${shape.message} (${shape.detail})` : shape.message;
    }
  }
  return String(err);
}
