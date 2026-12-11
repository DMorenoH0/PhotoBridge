# PhotoBridge

**PhotoBridge** is a free, open-source Windows 10/11 desktop app that copies
photos and videos between USB-connected Android/iPhone devices and local
folders. Everything happens on your PC: no cloud, no account, no telemetry,
no ads and no paid APIs.

> **Project status: experimental.** The application is functional against local
> folders, which are covered by automated tests. The Android/MTP (WPD) and
> iPhone/AFC code paths are implemented and compile, but they have **not yet
> been verified against physical phones** in the development environment used
> for this release (no phone was attached). Read
> [`DEVELOPMENT_STATUS.md`](DEVELOPMENT_STATUS.md) before trusting it with your
> only copy of anything.

## Descargar PhotoBridge para Windows

[**Descargar la última versión desde GitHub Releases**](https://github.com/DMorenoH0/PhotoBridge/releases/latest)

Versión actual: **0.1.0** (`v0.1.0`).

| Archivo | Para qué sirve |
| --- | --- |
| `PhotoBridge_0.1.0_x64-setup.exe` | Instalador NSIS recomendado. Instala PhotoBridge en tu perfil de usuario y crea el acceso en el menú Inicio. |
| `PhotoBridge.exe` | Ejecutable portable para quien prefiera no instalar. Requiere WebView2 y no crea accesos directos. |
| `*.sha256` | Hash SHA-256 de cada ejecutable para comprobar la descarga. |

### Requisitos del sistema

- **Windows 10 22H2 o Windows 11**, 64 bits (x64).
- **WebView2 Runtime**. Viene preinstalado en Windows 11 y en Windows 10
  actualizado; si falta, instálalo gratis desde Microsoft.
- Espacio libre suficiente para los archivos temporales de las transferencias.
- **Android:** cualquier teléfono que exponga MTP (modo "Transferir archivos").
- **iPhone (opcional):** Apple Mobile Device Service y libimobiledevice; ver
  [dependencias de iOS](#dependencias-de-ios-opcional).

No necesitas Rust, Node.js, Visual Studio ni compilar nada para instalar la
versión publicada.

### Instalar

1. Abre la [última Release](https://github.com/DMorenoH0/PhotoBridge/releases/latest).
2. Descarga `PhotoBridge_0.1.0_x64-setup.exe` y su archivo `.sha256`.
3. Comprueba el hash (instrucciones más abajo).
4. Ejecuta el instalador. Es por usuario y no pide permisos de administrador.
5. Abre **PhotoBridge** desde el menú Inicio.

> **Aviso de SmartScreen:** el ejecutable **no está firmado con un certificado
> de code signing**. Windows puede mostrar "Windows protegió tu PC" por falta de
> reputación. No es un virus ni una firma falsa: verifica el SHA-256 publicado y
> usa "Más información → Ejecutar de todos modos" solo si el hash coincide.

### Desinstalar

Abre **Configuración → Aplicaciones → Aplicaciones instaladas**, busca
**PhotoBridge** y elige **Desinstalar**. También puedes usar el acceso
"Uninstall PhotoBridge" del menú Inicio.

La desinstalación elimina el programa. El índice, las miniaturas y los registros
locales se guardan en `%LOCALAPPDATA%\org.photobridge.desktop` y **no** se
borran automáticamente; puedes eliminar esa carpeta a mano si quieres borrar
también el historial. Tus fotos y vídeos nunca se guardan ahí.

### Dependencias de iOS (opcional)

Para leer un iPhone hacen falta dos componentes gratuitos y externos:

1. **Apple Mobile Device Service**, instalado por la app gratuita **Apple
   Devices** o iTunes de Microsoft Store.
2. **libimobiledevice** (64 bits), por ejemplo el paquete de MSYS2
   `mingw-w64-x86_64-libimobiledevice`, con `C:\msys64\mingw64\bin` en `PATH`
   o las DLL junto a `PhotoBridge.exe`.

Sin ellos, PhotoBridge arranca igualmente y muestra un mensaje claro. El iPhone
es siempre **solo lectura**: no se puede escribir en la fototeca desde
herramientas gratuitas y documentadas. Ver
[`docs/COMPATIBILITY.md`](docs/COMPATIBILITY.md).

### Estado de compatibilidad y verificación física

- Transferencias entre carpetas locales: probadas automáticamente.
- Android/MTP y iPhone/AFC: implementados y compilados, pero **todavía no
  verificados con teléfonos físicos** en el entorno de desarrollo.
- `hardware_verified` sigue siendo `false` hasta completar
  [`tests/physical-checklist.md`](tests/physical-checklist.md).

No hay capturas de pantalla publicadas porque este repositorio no incluye
imágenes ficticias. Cuando existan capturas reales de la aplicación se añadirán
aquí.

### Verificar la descarga

```powershell
Get-FileHash -Algorithm SHA256 .\PhotoBridge_0.1.0_x64-setup.exe
Get-Content .\PhotoBridge_0.1.0_x64-setup.exe.sha256
```

Los dos valores deben coincidir. Los hashes también están adjuntos en la
Release.

## Why PhotoBridge

Phones are the place where photos are taken; PCs are where they are backed up,
edited and archived. PhotoBridge is a small, auditable bridge between the two
that copies **original files byte-for-byte** and keeps their metadata.

- **Rust transfer engine** (no Electron, no browser-based file access).
- **No re-compression, no conversion.** Bytes are copied unchanged.
- **Never deletes originals automatically.**
- **No silent overwrites.** Conflicts are shown and need a decision.
- **BLAKE3 integrity hashes** while copying, with optional read-back
  verification when the destination can be read.
- **Resumable transfers** with pause, cancel, retry and crash recovery.
- **Local index** in SQLite, with a virtualized gallery that stays responsive
  with tens of thousands of items.

## Features

| Area | What is implemented |
| --- | --- |
| Devices | Unified registry for Android (WPD/MTP), iPhone (AFC via libimobiledevice) and local folders. Live reconnect detection and explicit capability reporting. |
| Android | Device/storage enumeration, folder browsing, downloads, uploads, folder creation and deletion through Windows Portable Devices. |
| iPhone | Read-only `/DCIM` browsing and original downloads with metadata. iPhone is **never** a writable destination. |
| Gallery | Virtualized thumbnails, device/type/year/search filters, fullscreen viewer, EXIF/GPS, video playback, preview cache. |
| Compare | Two independent panels, more photos on the left (videos tie-break), real manufacturer/model headers and photo/video counts, chronological order, independent scrolling, whole-library bulk selection, left→right and right→left transfers with preflight summary. |
| Transfers | Concurrency, progress/speed/ETA, retries, pause/resume/cancel, history, crash recovery, duplicate detection, conflict policies, BLAKE3 verification. |
| UI | Fluent-inspired layout, light/dark/system themes, English and Spanish, six sections. |
| Privacy | No network calls for media, no analytics, no accounts. |

### What PhotoBridge deliberately does not do

- **It cannot import photos into an iPhone Photos library.** Free, documented
  tools expose the camera roll as read-only. Use AirDrop, the Files app or
  Apple's Devices app for that. PhotoBridge enforces this by never advertising
  a writable iPhone capability.
- It does not jailbreak, root or use AFC2.
- It does not modify, convert, resize or re-encode originals.
- It does not delete files from a device without an explicit user action, and
  it never deletes the source of a transfer automatically.
- It does not use the cloud, telemetry or paid services.

## Requirements

- **Windows 10 22H2 or Windows 11**, 64-bit.
- **WebView2** runtime (preinstalled on Windows 11 and current Windows 10).
- **Android:** any phone that exposes MTP/Windows Portable Devices. Unlock the
  screen and choose "File transfer" / "Transfer files" when prompted.
- **iPhone (optional):**
  1. Apple Mobile Device Service must run. Install the free **Apple Devices**
     app or iTunes from Microsoft Store.
  2. The free, open-source **libimobiledevice** runtime must be available.
     The recommended install on Windows is the MSYS2 package
     `mingw-w64-x86_64-libimobiledevice`, with `C:\msys64\mingw64\bin` on
     `PATH` (or the DLLs next to `PhotoBridge.exe`).
  3. Trust the computer on the iPhone.
  See [`docs/COMPATIBILITY.md`](docs/COMPATIBILITY.md) for details.

## Install

Download the latest `PhotoBridge_<version>_x64-setup.exe` from the
[Releases page](https://github.com/DMorenoH0/PhotoBridge/releases/latest) and
run it. The installer is per-user and does not require administrator rights.
A SHA-256 file is published next to every executable. A portable
`PhotoBridge.exe` is also attached; it requires WebView2 but needs no
installation.

The executables are not code-signed. Windows SmartScreen may warn about an
unknown publisher because the project has no code-signing certificate; verify
the published SHA-256 before running. This is documented honestly rather than
hidden.

> If no release exists yet, the app can be built locally with the steps below;
> see [`DEVELOPMENT_STATUS.md`](DEVELOPMENT_STATUS.md).

## Build from source

Prerequisites:

- Rust stable **1.85+** with the MSVC toolchain.
- **Visual Studio 2022 Build Tools** with the "Desktop development with C++"
  workload (Windows SDK + C++ build tools).
- Node.js **20+** and npm.
- WebView2 runtime.

```powershell
git clone https://github.com/DMorenoH0/PhotoBridge.git
cd PhotoBridge
npm ci
npm run tauri build
```

The NSIS installer is written to:

```
src-tauri\target\release\bundle\nsis\PhotoBridge_<version>_x64-setup.exe
```

For development:

```powershell
npm install
npm run tauri dev
```

## Tests

```powershell
# Frontend unit tests
npm test

# Frontend type-check and production build
npm run build

# Rust formatting, lints and tests
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

What is covered automatically:

| Test | Kind |
| --- | --- |
| Folder-to-folder transfer, byte comparison, BLAKE3 verification | Rust, real files |
| Multi-megabyte chunked transfer | Rust, real files |
| Duplicate/conflict policies (skip, keep both) | Rust, real files |
| Pause → resume, cancel, interrupted recovery | Rust, simulated backend |
| Simulated USB disconnect | Rust, simulated backend |
| iPhone/read-only backend rejected as destination | Rust, simulated backend |
| Large library pagination (12,000 rows) | Rust, SQLite |
| Scanner, Live Photo/AAE pairing, metadata, thumbnails | Rust |
| Single-click vs double-click grid behaviour | Vitest + Testing Library |
| More-photos-on-the-left ordering | Vitest |
| Whole-library bulk selection (per device and both) | Vitest |

**Important:** automated tests use local folders and simulated backends. They
do **not** prove that a physical Android or iPhone transfer works. Physical
verification steps are listed in
[`tests/physical-checklist.md`](tests/physical-checklist.md).

## Project structure

```
.github/            CI, release workflow, issue and PR templates
assets/             application icons and source artwork
docs/               architecture, development, compatibility, metadata, troubleshooting
public/             static frontend assets
scripts/            icon and constant generation helpers
src/                React + TypeScript UI
src-tauri/          Rust engine, Tauri configuration and Windows resources
tests/              test strategy and physical-device checklist
```

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)
- [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md)
- [`docs/COMPATIBILITY.md`](docs/COMPATIBILITY.md)
- [`docs/METADATA.md`](docs/METADATA.md)
- [`docs/TROUBLESHOOTING.md`](docs/TROUBLESHOOTING.md)
- [`docs/PUBLISHING.md`](docs/PUBLISHING.md)
- [`DEVELOPMENT_STATUS.md`](DEVELOPMENT_STATUS.md)

## Privacy

PhotoBridge does not contact any server. The only network traffic is the local
WebView2/dev-server connection. Media is read from the device or disk and
written to the destination you choose. Logs stay in the app's local data
folder.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md) and the issue/PR templates. Bug
reports are welcome; please include your Windows version, device model and the
log file referenced in `docs/TROUBLESHOOTING.md`.

## Security

See [`SECURITY.md`](SECURITY.md).

## License

MIT. PhotoBridge bundles no proprietary code. Third-party dependencies keep
their own licenses; see [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).
