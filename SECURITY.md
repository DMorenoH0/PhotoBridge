# Security Policy

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | Yes (pre-release) |

## Reporting a vulnerability

Please **do not** open a public issue for security problems. Instead:

1. Use GitHub's private "Report a vulnerability" flow on the repository's
   Security tab, or
2. Contact the maintainer through the GitHub profile linked from the
   repository.

Include:

- A description of the issue and its impact.
- Steps to reproduce, or a minimal proof of concept.
- Affected version and Windows version.
- Whether a physical device is required.

You will receive an acknowledgement as soon as possible. Please allow time for
a fix before public disclosure.

## Design guarantees relevant to security

- The app makes **no outbound network requests**. There is no telemetry,
  analytics, account system or cloud upload.
- All libimobiledevice/AFC native FFI (dynamic loading, raw pointers, handle
  lifetime) is confined to `src-tauri/src/devices/ios/ffi.rs`; every
  pointer is validated and handles are freed once.
- iPhone write, delete and folder-creation symbols are never resolved, so the
  read-only guarantee is enforced at the binding level.
- Transfer destinations must advertise write capability; `require_destination`
  rejects read-only backends.
- Local folder writes reject `..` traversal and use create-new semantics to
  avoid silent overwrites.
- The custom `pb://` thumbnail protocol validates media ids and serves only
  files inside the app's cache directory.
- Originals are opened read-only. There is no automatic deletion of source
  files anywhere in the codebase.
- SQLite is opened with bundled SQLite and parameterized statements; user
  strings are never interpolated into SQL.
- Dynamic library loading uses an explicit search order and restores the DLL
  directory after loading, reducing DLL-hijacking exposure. The optional
  `PHOTOBRIDGE_LIBIMOBILEDEVICE` override is intended for trusted local
  administration only.

## Known limitations

- Connected phones are treated as untrusted input. A malicious MTP/AFC device
  could return unexpected metadata, names or sizes. File names are sanitized,
  paths are validated and copies are verified, but no formal threat model has
  been published yet.
- The NSIS installer and the standalone executable are unsigned unless a
  code-signing certificate is configured by the maintainer. Windows SmartScreen
  may therefore warn about an unknown publisher or missing reputation. This is
  expected and documented; do not disable SmartScreen or Windows Defender.
  Verify the published SHA-256 checksum before running the file.
- Third-party DLLs (libimobiledevice and its dependencies) are not bundled and
  are the user's responsibility; install them from a trusted source.
