# Publishing and releases

The public repository is <https://github.com/DMorenoH0/PhotoBridge>. Releases
are built on GitHub Actions from a tag and must contain the NSIS installer, the
standalone executable and a SHA-256 checksum for each.

## How a release is produced

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`.
2. Add a matching section to `CHANGELOG.md` (heading `## [<version>]`).
3. Run the full checks locally (see `docs/DEVELOPMENT.md`).
4. Commit and push `main`.
5. Create and push an annotated tag:

```powershell
git tag -a v0.1.0 -m "PhotoBridge 0.1.0"
git push origin v0.1.0
```

The tag triggers `.github/workflows/release.yml`, which:

1. installs Node and Rust,
2. runs frontend tests/build and Rust format, Clippy and tests,
3. builds the release binary and the NSIS installer,
4. stages `PhotoBridge_<version>_x64-setup.exe` and `PhotoBridge.exe`,
5. writes `<file>.sha256` for both,
6. extracts the matching `CHANGELOG.md` section,
7. creates or updates the GitHub Release with the assets and notes.

No binaries are committed to the repository. They live only in Releases.

## Verify a published release without logging in

```powershell
gh release view v0.1.0 --repo DMorenoH0/PhotoBridge
gh release download v0.1.0 --repo DMorenoH0/PhotoBridge
Get-FileHash -Algorithm SHA256 .\PhotoBridge_0.1.0_x64-setup.exe
Get-Content .\PhotoBridge_0.1.0_x64-setup.exe.sha256
```

The hashes must match. The executables are **unsigned** (no code-signing
certificate), so SmartScreen may warn about an unknown publisher. Never remove
or hide that warning; verify the checksum instead.

## If the workflow fails

Read the failed step:

```powershell
gh run view --repo DMorenoH0/PhotoBridge --log-failed
```

Fix the problem on `main`, then either re-run the workflow from the Actions tab
or move the tag after the fix (only while no usable release was published):

```powershell
git tag -d v0.1.0
git push origin :refs/tags/v0.1.0
git tag -a v0.1.0 -m "PhotoBridge 0.1.0"
git push origin v0.1.0
```

## Manual fallback

If Actions is unavailable, publish the locally built assets:

```powershell
npm run tauri build
$stage = New-Item -ItemType Directory -Force release-assets
Copy-Item "src-tauri/target/release/bundle/nsis/PhotoBridge_0.1.0_x64-setup.exe" $stage
Copy-Item "src-tauri/target/release/PhotoBridge.exe" $stage
Get-ChildItem $stage -File | ForEach-Object {
  $hash = (Get-FileHash -Algorithm SHA256 $_.FullName).Hash.ToLower()
  "$hash *$($_.Name)" | Out-File -Encoding ascii "$($_.FullName).sha256"
}
gh release create v0.1.0 "$stage\*" `
  --repo DMorenoH0/PhotoBridge `
  --title "PhotoBridge v0.1.0" `
  --notes-file CHANGELOG.md
```

State in the release notes that Android and iPhone support has not been
verified on physical hardware yet, as recorded in `DEVELOPMENT_STATUS.md`.

## Authentication

The maintainer needs a GitHub session with `repo` and `workflow` scopes:

```powershell
gh auth login
gh auth status
```

Never commit tokens, `.env` files or credentials. The release workflow uses the
short-lived `GITHUB_TOKEN` provided by Actions.
