# Tests

PhotoBridge separates three kinds of testing so that claims stay honest.

## 1. Automated tests (run in CI)

```powershell
cd src-tauri
cargo test          # Rust unit + in-process integration tests
cd ..
npm test            # frontend unit tests (Vitest)
npm run build       # TypeScript type-check + production bundle
```

| Suite | Covers |
| --- | --- |
| `db` | Media CRUD, filters, facets, 12,000-row pagination, transfers, settings |
| `scanner` | Recursive scan, Live Photo + AAE pairing, cancellation |
| `metadata` | EXIF/metadata application, missing metadata, dimensions |
| `thumbnails` | Cached JPEG generation, unsupported input, size-bounded eviction |
| `devices::folder` | Traversal rejection, byte-for-byte round trip |
| `devices::registry` | Deduplication, refresh, reconnect, read-only destination |
| `transfer` | Copy + BLAKE3, skip/keep-both, multi-MB, disconnect, pause/resume, cancel, read-only destination, companion deduplication |
| frontend | Single-click vs double-click in the grid, photo-count ordering, whole-library bulk selection |

Automated tests never touch a phone. They use temporary folders, in-memory
SQLite and fake backends. Passing them does **not** prove that a real USB
transfer works.

## 2. Simulated device tests

These are Rust tests that inject a fake `MediaBackend`:

- `transfer::tests::disconnected_source_is_surfaced_not_verified`
  — a pulled cable becomes `NeedsAttention`, not a false success.
- `transfer::tests::pause_then_resume_completes_the_item`
- `transfer::tests::cancel_stops_the_item_and_never_writes_destination`
- `transfer::tests::read_only_phone_is_rejected_as_destination`
  — the iPhone rule.

They run as part of `cargo test`.

## 3. Physical-device tests (manual)

These require real hardware and are documented in
[`physical-checklist.md`](physical-checklist.md). Record the result (device
model, Windows version, pass/fail, log excerpt) in the pull request or issue.

Current status: **not performed** in the development environment used for this
release. `AppInfo.hardware_verified` is `false` until someone completes the
checklist and updates `DEVELOPMENT_STATUS.md`.

## Adding a test

- Rust: add a `#[test]` or `#[tokio::test]` in the relevant module's test
  submodule. Prefer temporary directories (`tempfile` or the existing harness)
  and clean them up.
- Frontend: add `*.test.ts(x)` under `src/`. The config is `vitest.config.ts`.
- Never write a test that depends on a physical device or the network.
- If you fix a bug in the planner or transfer engine, add a regression test
  that would have failed before the fix.
