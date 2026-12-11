# Development

## Prerequisites

| Tool | Version | Notes |
| --- | --- | --- |
| Windows | 10 22H2 / 11 | 64-bit |
| Rust | 1.85+ stable, MSVC toolchain | `rustup default stable-x86_64-pc-windows-msvc` |
| Visual Studio Build Tools | 2022 | "Desktop development with C++" (MSVC, Windows SDK) |
| Node.js | 20+ | npm 10+ |
| WebView2 | Evergreen runtime | Preinstalled on current Windows |
| libimobiledevice | Optional | Only needed to test iPhone support |
| Apple Devices / iTunes | Optional | Provides Apple Mobile Device Service for iPhone |

Verify the toolchain:

```powershell
rustc --version
cargo --version
node --version
npm --version
```

## First setup

```powershell
git clone https://github.com/DMorenoH0/PhotoBridge.git
cd PhotoBridge
npm install
```

`npm install` also downloads the Tauri CLI. Rust dependencies are fetched on
the first `cargo` command.

## Run in development

```powershell
npm run tauri dev
```

This starts Vite on `http://localhost:1420` and launches the Tauri window.
Rust changes trigger a rebuild; frontend changes hot-reload.

## Build

```powershell
npm run build        # type-check + frontend bundle
npm run tauri build  # release binary + NSIS installer
```

Artifacts:

```
src-tauri\target\release\photobridge.exe
src-tauri\target\release\bundle\nsis\PhotoBridge_<version>_x64-setup.exe
```

The installer is per-user (`installMode: currentUser`), includes English and
Spanish, and does not require administrator rights.

## Tests and required checks

Run these before every commit / pull request:

```powershell
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cd ..
npm test
npm run build
```

- `cargo fmt` formats Rust sources. Run `cargo fmt` (without `--check`) to fix.
- `cargo clippy` must be warning-free; `-D warnings` turns them into errors.
- `cargo test` runs the Rust unit tests plus the in-process integration tests in
  `src/`.
- `npm test` runs the Vitest frontend tests.
- `npm run build` runs `tsc --noEmit` and the Vite production build.

On PowerShell, `cargo` writes progress to stderr, which can appear as a
`NativeCommandError`. Check `$LASTEXITCODE`: a `cargo check` that finished
successfully returns `0`.

### Test layout

| Location | What it tests |
| --- | --- |
| `src-tauri/src/db.rs` (`mod tests`) | CRUD, filters, facets, pagination, 12k-row library, transfers, settings |
| `src-tauri/src/scanner.rs` | Recursive scan, Live Photo/AAE pairing, cancellation |
| `src-tauri/src/metadata.rs` | EXIF/metadata parsing and application |
| `src-tauri/src/thumbnails.rs` | Cached JPEG generation, unsupported input |
| `src-tauri/src/devices/folder` | Traversal protection, round-trip byte copies |
| `src-tauri/src/devices/registry.rs` | Deduplication, refresh, reconnect, read-only destinations |
| `src-tauri/src/transfer.rs` | Copy + BLAKE3, conflicts, pause/resume, cancel, disconnect, multi-MB, read-only destination |
| `src/**/*.test.ts(x)` | Grid click vs double-click, comparison ordering |

Tests use temporary directories and in-memory SQLite. They do not require a
phone, a display or network access. This means they also **do not** prove
physical USB behavior; use `tests/physical-checklist.md` for that.

## Code conventions

- Rust: `cargo fmt` and Clippy defaults. Prefer typed `AppError` over strings.
  Keep all `unsafe` in `devices/ios/ffi.rs`. Never auto-delete source files.
- TypeScript: strict mode, no `any` in new code, function components with
  hooks, CSS classes from `styles.css`.
- UI strings: add both `en` and `es` entries to `src/i18n.ts`.
- Device backends: implement `MediaBackend`; report capabilities honestly.
- Transfers: never mark an item verified without comparing hashes; never
  overwrite without an explicit policy and `replace_confirmed`.

## Icons and generated files

- `scripts/generate-icon.ps1` regenerates `src-tauri/icons/*` and
  `public/app-icon.svg` from the source artwork in `assets/`.
- `src-tauri/src/devices/wpd/consts.rs` is generated from the Windows SDK
  `PortableDevice.h` by `scripts/generate-wpd-consts.mjs`. Regenerate it instead
  of editing GUIDs by hand.

## Database migrations

The schema version is stored in `PRAGMA user_version` and checked on open. To
change the schema, bump `SCHEMA_VERSION` in `src-tauri/src/db.rs`, add the
migration statements in the `open_*` path and add a test. Existing user
databases in the app data folder are upgraded in place.

## Logs and data during development

By default the app writes to:

```
%LOCALAPPDATA%\org.photobridge.desktop\
  photobridge.db
  logs\
  thumbnails\
  staging\
  previews\
```

Set a custom staging directory in Settings if the system drive is short on
space. The `app_info` command returns the exact paths for the running build.

## Release checklist

1. Update `version` in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`; add a `CHANGELOG.md` entry.
2. Run all checks above.
3. `npm run tauri build`.
4. Compute the installer hash:
   `Get-FileHash -Algorithm SHA256 <installer>`.
5. Create and push a tag `v<version>`; the release workflow builds the installer
   and publishes it with its `.sha256`.
