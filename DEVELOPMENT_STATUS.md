# Development status

Last updated: 2026-12-11
Version: 0.1.0 (unreleased)

This file is the honest, current state of the project. It separates what is
implemented and tested from what is experimental or still pending. If a claim
here conflicts with the README, this file wins.

## Legend

- **Done** — implemented and covered by automated tests.
- **Experimental** — implemented and compiles, but not verified on physical
  hardware or has known limits.
- **Pending** — not implemented yet.

## Feature status

| Area | Status | Evidence / notes |
| --- | --- | --- |
| Tauri 2 + React 19 scaffold | Done | Dev and production builds succeed. |
| Rust core, typed errors, logging, paths | Done | Unit tests for paths and utilities. |
| SQLite index (schema v2) | Done | CRUD/facets/filters/transfer lifecycle tests; 12,000-row pagination test. |
| Local folder backend | Done | Traversal rejection, byte-for-byte round trip, create-new semantics. |
| Android / WPD backend | Experimental | Full backend (enumeration, storages, browse, download, upload, folders, delete) compiles. WPD manager enumeration ran with **0 devices attached**. No real USB transfer performed. |
| iPhone / AFC backend | Experimental | Dynamic libimobiledevice loading, identity, `/DCIM` browse, block reads, BLAKE3, read-only enforcement. Runtime not installed and no iPhone attached during development. |
| iPhone as destination | Done (by design) | Write/delete/create symbols are never resolved; the registry and planner reject read-only destinations; covered by simulated test. |
| Unified registry | Done | Deduplication, refresh, reconnect, folder persistence, capability checks. |
| Scanner | Done | Recursive, cancellable, Live Photo + AAE pairing, stale-row cleanup. |
| Metadata | Done | `nom-exif` extraction, GPS, dates, dimensions fallback, notes on failure. |
| Thumbnails | Done | Device thumbnail → WIC/Shell → Rust decoder; bounded concurrency; size-bounded cache with oldest-first eviction; e2e cache tests. |
| Transfer engine | Done (folders) / Experimental (devices) | Plan, conflicts, staging, BLAKE3, read-back, retries, pause/resume/cancel, crash recovery. Folder path fully tested; WPD/AFC path not hardware-tested. |
| Duplicate + conflict policies | Done | Skip, keep both, replace with explicit confirmation; hash-aware duplicate detection. |
| Gallery + viewer | Done | Virtualized grid, filters, previews, video playback, metadata, GPS link. |
| Two-device comparison gallery | Done | More photos left, independent panels, bulk selection (all/photos/videos/both), click vs double-click, per-direction transfer preflight. Frontend tests for ordering, click behaviour and device-keyed selection. |
| Transfers / History / Settings UI | Done | Progress, speed, ETA, pause/resume/cancel, history, cache and staging controls. |
| English + Spanish | Done | All new strings in both languages. Spanish should get a native review before 1.0. |
| CI workflow | Done | `.github/workflows/ci.yml` (format, clippy, Rust tests, frontend tests/build) passes on GitHub for `main`. |
| Release workflow | Done | `.github/workflows/release.yml` ran successfully for `v0.1.0`: tests, release build, NSIS installer, portable executable, SHA-256 files and GitHub Release with notes. |
| Installer | Done (local + published) | NSIS per-user installer built locally and rebuilt by GitHub Actions; the published asset was downloaded and tested again (silent install, launch with reduced `PATH`, fresh database, uninstall). A clean-VM test is still pending. |
| Physical Android verification | **Pending** | Requires a real phone. Checklist in `tests/physical-checklist.md`. |
| Physical iPhone verification | **Pending** | Requires Apple Mobile Device Service, libimobiledevice and a phone. |
| Public GitHub publication | Done | Public repository and release at <https://github.com/DMorenoH0/PhotoBridge/releases/tag/v0.1.0>. |
| Code signing | Pending | Installer is unsigned unless a certificate is configured. Verify SHA-256. |

## Checks run in this environment

| Command | Result |
| --- | --- |
| `cargo fmt --check` | Pass |
| `cargo check --all-targets` | Pass |
| `cargo clippy --all-targets -- -D warnings` | Pass, 0 warnings |
| `cargo test` | 40 Rust tests pass |
| `npm test` | 11 frontend tests pass (3 files) |
| `npm run build` | Pass (`tsc --noEmit` + Vite) |
| `npm run tauri build` | Pass: NSIS installer produced (2,535,454 bytes locally) |
| Smoke test | Release `PhotoBridge.exe` launched, stayed running, created the SQLite database and log with no startup errors (window not visually inspected) |

Environment used: Windows 11, Rust 1.100.1 (MSVC), Visual Studio 2022 Build
Tools, WebView2 158, Node 24, npm 11, no phone attached, no libimobiledevice
installed.

## Audit notes

- **Unsafe code**: all libimobiledevice/AFC FFI and dynamic loading is isolated
  in `devices/ios/ffi.rs`. WPD COM, Shell/WIC thumbnails and disk-space queries
  use localized `unsafe` blocks around `windows` crate calls; HRESULTs are
  checked, returned pointers validated and handles freed once.
- **Native resources**: AFC sessions free the AFC client and device handle in
  `Drop`; WPD/COM interfaces are released by the `windows` crate. Each device
  has one serialized worker thread, so COM apartment rules are respected.
- **Concurrency**: the transfer engine uses a bounded semaphore, per-job
  cancellation tokens and a `jobs` map guarded by `parking_lot`. Scan tokens
  are per device. Thumbnail generation deduplicates in-flight work and limits
  concurrency.
- **SQLite**: every statement is parameterized, schema version is checked on
  open and all errors become `AppError { code: "database" }`.
- **Temporary files**: staging names combine a per-item id with a sanitized
  file name, are removed after each item (success or failure) and never
  overwrite an original. Local writes use create-new semantics.
- **Frontend**: no fake data; all counters come from SQLite queries. No
  network calls beyond the local WebView/dev server.
- No duplicated device abstractions: the UI consumes `commands.rs` and the
  registry; backends are the only code that talks to WPD/AFC/disk.

## Published release v0.1.0

<https://github.com/DMorenoH0/PhotoBridge/releases/tag/v0.1.0> (public, not a
draft or prerelease) was built by GitHub Actions at commit
`3c63e7cc161e1acc8729fcef3c9e7146205bf271` and contains:

| Asset | Bytes | SHA-256 |
| --- | --- | --- |
| `PhotoBridge_0.1.0_x64-setup.exe` | 2,528,046 | `a3e3b002473632918291a3187ab5c0efe18eb616efe0030513c36d92ac24cd32` |
| `PhotoBridge.exe` | 6,505,472 | `40863b5958d8afbd2fe6745b9798070a0c405861bdd54fd68de3980a024114a1` |
| `PhotoBridge_0.1.0_x64-setup.exe.sha256` | 99 | checksum of the installer |
| `PhotoBridge.exe.sha256` | 83 | checksum of the portable executable |

The assets were downloaded again without a GitHub session; both computed
SHA-256 values matched the attached `.sha256` files, and the downloaded
installer was installed, launched and uninstalled successfully (details below).

## Local build artifacts

The release build produces:

```
src-tauri\target\release\PhotoBridge.exe
src-tauri\target\release\bundle\nsis\PhotoBridge_0.1.0_x64-setup.exe
```

Local SHA-256 values (built on 2026-12-11, before the tagged CI build):

```
8e232b377e0da93e34e0f56adbab034f48f82f0e94a42a7f27cfe2f07d1c86d1  PhotoBridge.exe
8ff67a4eed180fedde7f8d27d091fc99f6363b49c44d537ae0fee16f6b7bf458  PhotoBridge_0.1.0_x64-setup.exe
```

The release workflow rebuilds these files on GitHub; always use the checksums
attached to the GitHub Release for the official download.

The executable carries version metadata (`ProductName=PhotoBridge`,
`FileVersion=0.1.0`, `CompanyName=PhotoBridge contributors`). The executables
are **unsigned**; Windows SmartScreen may warn about unknown reputation.

## Installer verification

Performed on 2026-12-11 on the development machine (Windows 11, x64). This is
**not** a clean virtual machine, so it does not prove installation on every
Windows configuration. The checks were repeated with the installer downloaded
from the public GitHub Release, not only with the local build:

| Check | Result |
| --- | --- |
| Tested artifacts | Locally built installer and the public `v0.1.0` Release asset |
| Silent per-user install (`/S`) | Exit code 0; installed to `%LOCALAPPDATA%\PhotoBridge` |
| Installed file name | `PhotoBridge.exe` (version 0.1.0) |
| Uninstall registry entry | `PhotoBridge`, publisher `PhotoBridge contributors`, version 0.1.0 |
| Start menu shortcut | Created as `PhotoBridge.lnk` |
| Launch from installed location | Starts and stays running |
| Fresh database and folders | `photobridge.db`, `logs`, `thumbnails`, `staging`, `previews` recreated |
| No development tools required | Launched with `PATH` reduced to `System32`; no Rust/Node present |
| Installer contains local paths | No `C:\Users\david`, `node_modules` or `target\release` strings |
| Uninstall (`/S`) | Program directory, registry entry and Start menu shortcut removed |
| App data after uninstall | `%LOCALAPPDATA%\org.photobridge.desktop` is intentionally kept |
| Portable `PhotoBridge.exe` | Runs from a temporary folder with the same reduced `PATH` |

The standalone executable contains compiler panic-location strings from
dependency crates (for example `C:\Users\david\.cargo\...`). These are metadata
strings, not files the app opens or paths it depends on; the portable run from a
temporary directory confirms location independence. The installer itself does
not contain the builder's user path.

A truly clean Windows VM test is still pending and should be recorded here when
performed.

## Simulated vs physical

| Claim | Verified in this environment? |
| --- | --- |
| Folder → folder copy is byte-exact and BLAKE3-verified | Yes, automated |
| Multi-MB copy, pause/resume, cancel | Yes, automated (simulated backend for pause/cancel) |
| USB disconnect surfaces as “needs attention”, never success | Yes, simulated backend |
| iPhone cannot be a destination | Yes, simulated + code-level (symbols not loaded) |
| Android device browse/upload works on a real phone | **No** |
| iPhone device browse/download works on a real phone | **No** |
| Real USB reconnect after unplug | **No** (registry behavior is tested with fakes) |

`AppInfo.hardware_verified` is hard-coded to `false` and must only be changed
after the physical checklist is completed and documented.

## Publishing

The project is public at <https://github.com/DMorenoH0/PhotoBridge>. Release
assets are produced by `.github/workflows/release.yml` when a `v*` tag is
pushed; the workflow runs the test suite, builds the NSIS installer and the
standalone `PhotoBridge.exe`, computes SHA-256 checksums and creates or updates
the GitHub Release with release notes.

`v0.1.0` points at the commit that produced the release. The attached files
are:

- `PhotoBridge_0.1.0_x64-setup.exe`
- `PhotoBridge.exe`
- `PhotoBridge_0.1.0_x64-setup.exe.sha256`
- `PhotoBridge.exe.sha256`

See [`docs/PUBLISHING.md`](docs/PUBLISHING.md) for verification, re-running and
recovery steps. No binaries are committed to the repository.

## Known gaps and next steps

1. Complete the physical Android and iPhone checklist on real hardware and
   record results here.
2. Native review of the Spanish translation.
3. Validate large AFC reads and WPD write/delete on several vendors.
4. Add code signing for the installer if a certificate becomes available.
5. Test the installer in a clean Windows 11 virtual machine.
6. Add real application screenshots to the README when they are available.
