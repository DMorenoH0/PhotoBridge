# Changelog

All notable changes to PhotoBridge are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-11

### Added

- Windows 11 style desktop UI (React + TypeScript) with English and Spanish
  translations, light/dark/system themes and six sections: Home, Devices,
  Gallery, Transfers, History and Settings.
- Unified device registry that combines Android/MTP (Windows Portable Devices),
  iPhone/AFC (dynamically loaded libimobiledevice) and local folders behind a
  single backend interface with explicit read/write capabilities.
- Android backend: device and storage enumeration, folder browsing, downloads,
  uploads, folder creation and deletion through WPD COM on a dedicated STA
  worker thread per device.
- iPhone backend: read-only access to `/DCIM` through AFC, device identity and
  storage information, ordered block reads and BLAKE3 hashing. Write, delete and
  folder creation are deliberately unsupported.
- Transfer engine: per-item planning, duplicate and conflict detection
  (skip / keep both / replace with explicit consent), staging copies, BLAKE3
  source and destination hashes, optional read-back verification, retries for
  transient transport errors, pause, cancel, resume and crash recovery.
  Live Photo/AAE companions are planned once per object even when a bulk
  selection also contains the companion explicitly.
- Gallery: virtualized thumbnail grid, filters by device/type/year/search,
  fullscreen viewer with metadata, GPS map link, video playback and preview
  caching.
- Two-device comparison gallery: more photos on the left (videos tie-break), independent
  virtualized panels, chronological order, whole-library bulk selection
  (all/photos/videos/per device/both), single-click preview, double-click
  selection and left-to-right / right-to-left transfer with a preflight plan.
- Metadata extraction via `nom-exif` with Windows Imaging Component / Shell
  thumbnail fallbacks for HEIC, RAW and video.
- Size-bounded thumbnail cache that evicts the oldest entries first, enforced
  at startup, on settings changes and periodically during long sessions.
- SQLite index (schema v2) with media, devices, transfers, transfer groups,
  settings and media notes.
- Automated tests: Rust unit tests for database, scanner, metadata, thumbnails,
  folder backend, registry, transfer engine and hashing; frontend tests for the
  grid click behaviour and comparison ordering.
- Continuous integration and a Windows release workflow that publishes the
  NSIS installer together with its SHA-256 checksum.
- Documentation for architecture, development, compatibility, metadata,
  troubleshooting and the manual physical-device checklist.

### Known limitations

- The Android WPD path and the iPhone AFC path are implemented but have **not**
  been verified against physical hardware in this repository's development
  environment (no phone was attached). See `DEVELOPMENT_STATUS.md`.
- Importing photos into the iPhone Photos library is not possible with free,
  documented tools. PhotoBridge therefore treats an iPhone as a read-only
  source. This is a documented design decision, not a bug.
- HEIC/HEIF and some RAW previews depend on codecs installed in Windows.
