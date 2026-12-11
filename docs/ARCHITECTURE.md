# Architecture

PhotoBridge is a Tauri 2 desktop application. The UI is a React + TypeScript
single-page app running in Microsoft Edge WebView2; all file, device and
database work happens in Rust. There is no Node.js or Electron process at
runtime.

```
┌─────────────────────────────────────────────────────────────┐
│ WebView2 (React + TypeScript)                               │
│  Home · Devices · Gallery · Compare · Transfers · History   │
│  Settings · Viewer · TransferDialog                         │
└───────────────▲──────────────────────────┬──────────────────┘
                │ Tauri commands (invoke)  │ events (device/gallery/transfer)
                │                          ▼
┌───────────────┴─────────────────────────────────────────────┐
│ Rust core                                                    │
│  state.rs ── commands.rs ── lib.rs (builder, pb:// protocol) │
│  registry.rs ──┬── wpd/  (Windows Portable Devices, STA)     │
│                ├── ios/  (libimobiledevice + AFC, read-only) │
│                └── folder/ (local disk)                      │
│  scanner.rs · metadata.rs · thumbnails.rs · transfer.rs      │
│  db.rs (SQLite, schema v2) · paths.rs · errors.rs            │
└──────────────────────────────────────────────────────────────┘
```

## Process and threading model

- The Tauri main thread owns the window and plugin setup.
- A background polling task refreshes the device registry every
  `device_poll_seconds` (default 4 s) and emits `devices-changed`.
- Each Android/MTP device gets **one serialized STA worker thread**. WPD COM
  interfaces are apartment-bound and are not safe to call from arbitrary
  threads; all calls are posted to that worker and answered through a channel.
- Each iPhone gets **one worker thread** because libimobiledevice handles are
  not thread-safe.
- Local folder operations use Tokio's blocking pool for filesystem work.
- Thumbnail generation is bounded by a semaphore and per-file async mutexes so
  concurrent requests cannot flood the device or decode the same file twice.
- Transfers run as Tokio tasks with a configurable concurrency semaphore
  (default 2, setting up to a small bound).

## Device registry

`devices/registry.rs` is the single source of truth for "what can I read and
write right now". It stores a `BackendSlot { backend, info }` per device and
exposes:

- `list()` / `get(id)` for the UI and other modules.
- `refresh()` to re-enumerate WPD and libimobiledevice and drop devices that
  disappeared while keeping slot ids stable when they come back.
- `can_be_source(id)` / `can_be_destination(id)` based on advertised
  `Capabilities`, with `require_source` / `require_destination` returning typed
  errors.
- `register_folder(path)` / `forget_folder(id)` for real local folders that
  survive registry refreshes.

Backends implement the `MediaBackend` trait (`devices/mod.rs`):

```rust
async fn list(&self, parent: &str) -> AppResult<Vec<DeviceEntry>>;
async fn download(&self, object_id: &str, dest: &Path, ...) -> AppResult<DownloadOutcome>;
async fn upload(&self, local: &Path, parent: &str, name: &str, ...) -> AppResult<String>;
async fn create_folder(&self, parent: &str, name: &str) -> AppResult<String>;
async fn delete(&self, object_ids: &[String]) -> AppResult<()>;
async fn hash_object(&self, object_id: &str, ...) -> AppResult<(u64, String)>;
```

Optional hooks include `refresh_info`, `storages`, `device_thumbnail`,
`find_child`, `resolve` and `writes_photo_library`. Adding a new platform means
implementing this trait and registering it; the UI never talks to a backend
directly.

### Capabilities and safety

`Capabilities` is always derived from what the backend can actually do:

- Android/MTP: read, write, delete and create folders are advertised for MTP
  devices, which is the protocol's normal contract. Windows/WPD does not expose
  a reliable per-device write capability, so a device that silently refuses
  writes is reported as an error at operation time instead of hiding the
  destination up front. The transfer engine never reports such an item as
  completed.
- iPhone/AFC: `read = true`; `write = false`, `delete = false`,
  `create_folders = false`, `write_photo_library = false`. The AFC write,
  delete and folder-creation symbols are **never resolved** in the dynamic
  loader, so the capability cannot drift from the implementation.
- Local folder: read/write/delete/create when the directory is writable.

The transfer engine calls `require_destination` before planning, so a
read-only backend is rejected even if a caller sends it explicitly.

## Android / WPD

`devices/wpd/mod.rs` uses the `windows` crate's
`Win32_Devices_PortableDevices` bindings. GUIDs, property keys and constants
are generated from the Windows SDK header into `consts.rs` (do not edit by
hand). The root device object id is `"DEVICE"`; storages are enumerated from
it. Errors are translated from HRESULTs into actionable messages (device
disconnected, locked, driver missing, access denied).

Known limitation: WPD enumeration and COM calls could only be exercised in the
development environment with zero devices attached. The code compiles and the
manager/serialization path runs, but real-device behavior is unverified; see
`DEVELOPMENT_STATUS.md`.

## iPhone / AFC

`devices/ios/ffi.rs` is the only module containing `unsafe` FFI and dynamic
loading. It:

1. Locates `libimobiledevice-1.0.dll` (or `-1.0-6.dll`, `libimobiledevice.dll`,
   `imobiledevice.dll`). Search order: `PHOTOBRIDGE_LIBIMOBILEDEVICE` override,
   executable directory and `libimobiledevice/` subdirectory, Program Files
   install locations, MSYS2 `mingw64\bin`, then the normal Windows search.
2. Loads `libplist-*.dll` and temporarily adds its directory with
   `SetDllDirectoryW` so sibling DLLs resolve, then restores the previous value.
3. Resolves only the symbols it needs (`idevice_*`, `afc_*` read functions,
   `lockdownd_*`, `plist_*`). Missing symbols are reported as a comprehensible
   "runtime unavailable" error rather than crashing.
4. Validates every returned pointer and error code before use, frees handles
   exactly once on drop and never resolves write/delete/create symbols.

`devices/ios/mod.rs` wraps the FFI in a safe worker with typed
`AppError` codes (`unauthorized`, `device_offline`, `backend_unavailable`,
`device_error`). Only `/DCIM` is scanned; the Photos database is not touched
and AFC2/root access is not attempted.

## Local folder backend

`devices/folder/mod.rs` implements the same trait. Uploads use `create_new`
semantics and reject `..` traversal, so a bug in the UI cannot overwrite a
file silently. Deletion goes through the Windows Recycle Bin (`trash` crate)
when available. This backend is also the reference used by the automated
end-to-end tests.

## Scanner and index

`scanner.rs` walks the selected roots recursively with cancellation:

- Folder root `""`.
- iPhone `/DCIM`.
- Android storages, or `DCIM`/`Pictures`/`Camera` as fallback, or the root with
  a warning.

It pairs Live Photo stills with their MOV companions and AAE sidecar files,
records a per-device scan token and removes stale rows at the end. Device
timestamps are stored first; EXIF/metadata is filled in lazily when a thumbnail
or preview is generated or a transfer is planned.

`db.rs` owns a bundled SQLite database (schema v2) with tables for `media`,
`devices`, `transfers`, `transfer_groups`, `settings` and `media_notes`.
Indexes cover device/type/dates/search. Queries return pages (`limit`/`offset`)
so the gallery never loads 50k rows at once.

## Metadata and thumbnails

- `metadata.rs` uses `nom-exif` for EXIF/Track metadata (including GPS and
  video QuickTime tags), with `image` used only to read dimensions when EXIF is
  missing. Files are never modified. Extraction failures are recorded as notes,
  not fatal errors.
- `thumbnails.rs` prefers a device-provided thumbnail (WPD/MTP), then a local
  decode. Decoding uses the Windows Shell/WIC provider first (HEIC, RAW and
  video when the matching codec is installed) and the pure-Rust `image` crate
  as a fallback. Results are cached as small JPEGs keyed by media id + size.

## Transfer engine

`transfer.rs` is UI-agnostic. A `TransferRequest` carries the source and
destination device, destination parent, items (with optional companions), the
conflict policy and a `replace_confirmed` flag.

Planning (`plan`) checks capabilities, duplicate/conflict state and produces a
`TransferPlan` with per-item actions (`Copy`, `Rename`, `Replace`,
`SkipDuplicate`, `SkipConflict`, `Unsupported`), counts, total bytes and
warnings. Starting (`start`) persists a group and one row per item, then runs:

1. Download the source original to a private staging file while hashing with
   BLAKE3.
2. Verify the staged size against the planned size; a change aborts the item.
3. Resolve the destination name according to the policy. `Replace` requires
   `replace_confirmed` and deletes the previous item (Recycle Bin for folders).
4. Upload the staged file to the destination.
5. Optionally read back and compare BLAKE3 when the backend can hash.
6. Persist the outcome.

Pause stops the current item at the next chunk boundary and marks it `Paused`;
resume restarts the item from the beginning. Cancel marks it `Canceled`.
Transient `io`/`device_error` failures are retried a bounded number of times;
`device_offline`, integrity and permission errors are surfaced immediately as
`NeedsAttention`/`Failed`. On startup, `recover_interrupted()` marks rows that
were active when the app closed as `Paused` (never silently resumed) so the user
can decide.

## UI

The frontend is a plain React 19 + TypeScript app built by Vite. There is no
component library; `styles.css` implements a compact Fluent-inspired design with
CSS variables for light/dark. `i18n.ts` contains the English and Spanish
strings. `api.ts` is the only module that calls Tauri commands.

The gallery uses a windowed grid (`components/MediaGrid.tsx`): it measures its
container with `ResizeObserver`, mounts only the visible rows and pages through
the database on demand. Thumbnails are fetched from the custom `pb://` protocol
(`http://pb.localhost/thumb/...`), which serves cached JPEGs with strict path
validation. Previews and video playback use the Tauri asset protocol on cached
copies, never on the device.

The comparison gallery (`components/CompareView.tsx`) renders two `MediaGrid`
instances. It keeps a selection keyed by device id, orders the panels so the
device with more photos is on the left (`lib/compare.ts`), and opens a `TransferDialog`
pre-filled with the opposite device as destination. Each direction is a normal
single-source transfer, so all capability checks and preflight summaries apply.

## Error model

All fallible boundaries return `AppError { code, message, detail }`. The
frontend renders `message` and keeps `detail` for debugging. Stable codes
include `device_offline`, `device_not_found`, `unauthorized`,
`backend_unavailable`, `unsupported`, `invalid_input`, `integrity`, `io`,
`database`, `canceled` and `internal`. Device and transfer errors never unwind
into a Rust panic that could kill the app.

## Security boundaries

- All libimobiledevice/AFC FFI (dynamic loading, raw pointers, handle
  lifetime) lives in `devices/ios/ffi.rs`. Windows platform calls use the
  `windows` crate and keep their `unsafe` blocks localized in
  `devices/wpd/mod.rs`, `thumbnails.rs` and `devices/folder.rs`; each checks
  HRESULTs and owns/frees its handles.
- iPhone write/delete/create functions are not loaded.
- Transfer destinations must advertise write capability.
- Folder writes reject traversal and use create-new semantics.
- Originals are only ever read; automatic source deletion does not exist.
- The custom protocol validates media ids and serves only files inside the app
  cache.
- The app makes no outbound network requests.
