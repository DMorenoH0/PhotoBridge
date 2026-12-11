## Summary

<!-- What problem does this change solve? -->

## Changes

<!-- Bullet list of the main changes. -->

## Testing

Mark what you actually ran. Do not claim physical-device testing you did not
perform.

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] `npm test`
- [ ] `npm run build`
- [ ] Physical Android device (model: )
- [ ] Physical iPhone (model: , libimobiledevice: )
- [ ] Local folder only

## Scope and safety

- [ ] No new cloud/telemetry/account/paid dependency.
- [ ] No silent overwrite or automatic deletion of originals.
- [ ] iPhone remains read-only; no AFC write/delete/create added.
- [ ] New UI strings include both English and Spanish.
- [ ] New `unsafe` code is minimal, validated and documented; libimobiledevice/AFC FFI stays in `devices/ios/ffi.rs`.

## Notes for reviewers

<!-- Anything risky, experimental or still pending. -->
