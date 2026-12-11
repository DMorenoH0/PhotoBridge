# Contributing

Thanks for taking the time to improve PhotoBridge. This project is free and
community-run, with a deliberately small scope: local, honest photo/video
bridging on Windows.

## Ground rules

- Be respectful. Harassment or discrimination is not welcome.
- Keep the app **free and offline**: no cloud services, accounts, telemetry,
  ads, paid APIs or Electron.
- Never add code that silently deletes originals, overwrites files or claims a
  transfer is verified without checking bytes.
- iPhone support must stay read-only. Do not add AFC write/delete/create.
- New `unsafe` code belongs in the platform module that needs it and must be
  minimal and checked. libimobiledevice/AFC FFI stays in
  `src-tauri/src/devices/ios/ffi.rs`.
- New user-visible strings need English **and** Spanish entries.

## Development workflow

1. Fork the repository and create a branch.
2. Make a focused change with tests.
3. Run the required checks (below).
4. Open a pull request using the template.

### Required checks

```powershell
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cd ..
npm test
npm run build
```

If `cargo fmt --check` fails, run `cargo fmt`. Clippy warnings are treated as
errors in CI.

## What to include in a pull request

- A short description of the problem and the fix.
- The commands you ran and their result.
- Whether the change touches a physical-device path (Android/iPhone). If so,
  state clearly what was and was not tested on real hardware.
- Screenshots only if they are real captures of the app. Do not add mocked-up
  screenshots.

## Areas that need help

- **Physical testing**: Android WPD browse/read/write and iPhone AFC reads on
  real devices. Follow `tests/physical-checklist.md` and report results.
- **Codec coverage**: HEIC/HEIF/RAW/video thumbnail quality on Windows.
- **Translations**: Spanish review and additional languages.
- **Accessibility**: keyboard navigation, screen-reader labels, focus order.
- **Performance**: very large libraries and slow MTP devices.

## Commit style

Use clear, descriptive messages in the imperative mood, for example:

```
Add iPhone read-only AFC backend
Fix duplicate detection when only one side has a hash
docs: document libimobiledevice installation
```

Group unrelated changes into separate commits. Do not rewrite published
history.

## Reporting bugs and security issues

- Regular bugs: use the GitHub issue form and include the log excerpt.
- Security problems: **do not** open a public issue; follow `SECURITY.md`.

## License

By contributing you agree that your contributions are licensed under the MIT
License, the same license as the project.
