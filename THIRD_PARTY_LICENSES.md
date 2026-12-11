# Third-party licenses

PhotoBridge itself is MIT licensed. It depends on the following open-source
projects. This list covers the main direct dependencies; the complete,
version-pinned tree is in `src-tauri/Cargo.lock` and `package-lock.json`.

## Rust

| Crate | License |
| --- | --- |
| tauri, tauri-build, tauri-plugin-dialog | MIT OR Apache-2.0 |
| tokio | MIT |
| serde, serde_json | MIT OR Apache-2.0 |
| rusqlite (bundled SQLite) | MIT; SQLite is public domain |
| blake3 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception |
| nom-exif | MIT |
| image | MIT OR Apache-2.0 |
| windows | MIT OR Apache-2.0 |
| libloading | ISC |
| trash | MIT |
| thiserror | MIT OR Apache-2.0 |
| chrono | MIT OR Apache-2.0 |
| uuid | Apache-2.0 OR MIT |
| parking_lot | MIT OR Apache-2.0 |
| mime_guess | MIT |
| async-trait | MIT OR Apache-2.0 |

## JavaScript / TypeScript

| Package | License |
| --- | --- |
| react, react-dom | MIT |
| @tauri-apps/api, @tauri-apps/cli, @tauri-apps/plugin-dialog | MIT OR Apache-2.0 |
| vite, @vitejs/plugin-react | MIT |
| typescript | Apache-2.0 |
| vitest | MIT |
| jsdom | MIT |
| @testing-library/react, @testing-library/dom | MIT |

## Runtime components not bundled

- **libimobiledevice** and related libraries (`libplist`, `libusbmuxd`,
  OpenSSL) are **not** distributed with PhotoBridge. When installed by the
  user, they keep their own licenses (libimobiledevice is LGPL-2.1; libplist is
  LGPL-2.1; OpenSSL is Apache-2.0). PhotoBridge loads them dynamically at
  runtime and does not link them statically.
- **WebView2** is a Microsoft runtime component governed by Microsoft's terms.
- **Apple Mobile Device Service** is installed by Apple's software and is not
  distributed here.

If you redistribute PhotoBridge together with libimobiledevice DLLs, you must
comply with the LGPL (including providing the corresponding source and license
text) and with any other upstream terms.
