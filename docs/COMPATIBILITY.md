# Compatibility

## Operating system

- Windows 10 22H2 or Windows 11, 64-bit.
- Microsoft Edge WebView2 Evergreen runtime. It is preinstalled on Windows 11
  and current Windows 10; the installer does not bundle it.
- No macOS or Linux build is provided at this time.

## Android

PhotoBridge uses Windows Portable Devices (WPD/MTP), the same mechanism as
Windows Explorer.

- Any phone that exposes MTP should appear. USB Mass Storage-only devices are
  not supported.
- Unlock the screen and choose **File transfer / Transfer files** (not
  "Charging only") when the phone asks.
- Accept the "Allow access to device data" prompt if the vendor shows one.
- The device must not be locked while browsing or transferring. Some vendors
  (for example aggressive battery savers) revoke MTP access when the screen
  turns off.
- Windows must have a working WPD driver. If Explorer shows the phone but
  PhotoBridge reports no devices, open Device Manager and look for a warning
  under "Portable Devices".

Windows/WPD does not expose a dependable per-device write capability, so MTP
devices are advertised as readable and writable. If a particular phone refuses
a write, PhotoBridge surfaces the device error during planning or transfer and
leaves the item unverified; it never reports a refused write as success.

## iPhone

iPhone support requires **both** of the following:

1. **Apple Mobile Device Service**, installed by the free Apple Devices app
   (Microsoft Store) or iTunes for Windows. Without it, the phone is not
   reachable at all.
2. **libimobiledevice**, a free/open-source library. PhotoBridge loads it
   dynamically at runtime and reports a clear message if it is missing.

### Installing libimobiledevice on Windows

Recommended (MSYS2):

```powershell
# In an MSYS2 MinGW64 shell
pacman -S mingw-w64-x86_64-libimobiledevice
```

Then either add `C:\msys64\mingw64\bin` to `PATH`, or copy the required DLLs
next to `PhotoBridge.exe`:

```
libimobiledevice-1.0.dll
libplist-*.dll
libcrypto-*.dll / libssl-*.dll   (if required by your build)
libusbmuxd-*.dll
```

PhotoBridge searches, in order:

1. `PHOTOBRIDGE_LIBIMOBILEDEVICE` (full path to the DLL), if set.
2. The application directory and its `libimobiledevice\` subdirectory.
3. Common Program Files install locations.
4. MSYS2 `mingw64\bin` / `mingw32\bin`.
5. The normal Windows DLL search path.

A 32-bit DLL cannot be loaded by the 64-bit app; PhotoBridge reports an
architecture/loading error instead of crashing. The DLL's directory is
temporarily added with `SetDllDirectoryW` so sibling DLLs resolve.

### What iPhone support can and cannot do

| Operation | Supported |
| --- | --- |
| Detect a trusted iPhone | Yes, via libimobiledevice |
| Read device name/model/storage | Yes |
| Browse `/DCIM` folders | Yes, read-only |
| Download originals (HEIC/JPG/MOV/…) | Yes, byte-for-byte |
| Read metadata from downloaded originals | Yes |
| Import/copy files into the iPhone Photos library | **No** |
| Delete photos from the iPhone | **No** |
| Create folders on the iPhone | **No** |

Free, documented tools expose the camera roll read-only. Writing into the
Photos library requires private/undocumented services, jailbreak/AFC2 or
Apple's own software. PhotoBridge deliberately keeps the iPhone as a
source-only device. To add photos to an iPhone, use AirDrop, the Files app or
the Apple Devices app.

The Photos **database** (albums, favourites, edited versions) is not read;
PhotoBridge only walks the standard media partition `/DCIM`. This is the
documented, non-jailbreak path.

## Comparison and testing status

This repository distinguishes three levels of evidence:

| Level | Meaning |
| --- | --- |
| **Automated** | Covered by tests that run with `cargo test` / `npm test` on every push. |
| **Simulated** | Exercised with fake backends (disconnect, read-only destination, pause/cancel). |
| **Physical** | Requires a real phone. Not run in this development environment. |

Current status:

| Path | Automated | Simulated | Physical |
| --- | --- | --- | --- |
| Local folder ↔ folder | Yes | — | — |
| Android ↔ folder / Android | Backend compiles | Disconnect via fake backend | **Not verified** |
| iPhone → folder | Backend compiles | Read-only enforcement | **Not verified** (no libimobiledevice, no phone) |
| iPhone as destination | Rejected | Yes | **Not applicable** |

WPD manager enumeration was executed with zero devices attached; it returned
successfully. No real USB transfer has been performed in this environment.
`AppInfo.hardware_verified` is therefore `false`.

## Known limitations

- HEIC/HEIF and some RAW previews require the matching Windows codec. Without
  it, PhotoBridge still copies the original but may show a placeholder.
- Live Photo and AAE pairing depends on the file naming convention
  (`IMG_1234.HEIC` + `IMG_1234.MOV` + `IMG_1234.AAE`). Non-standard names are
  indexed as independent files.
- Very large devices may take time to index. Scans are cancellable and can be
  resumed by rescanning.
- The app is single-window and single-user. Running two instances at once is
  not supported.
