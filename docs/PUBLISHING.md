# Publishing

The repository is ready locally, with organized commits and a `v0.1.0` tag.
Publishing is the only step that requires GitHub credentials; no token is
stored in this project.

## 1. Authenticate

```powershell
gh auth login
```

Choose **GitHub.com → HTTPS → Login with a web browser** and complete the
browser flow. The account must own the `DMorenoH0` namespace used by the
repository URL, or you must update the URLs in `README.md`, `package.json`,
`src-tauri/Cargo.toml` and `DEVELOPMENT_STATUS.md` first.

Verify:

```powershell
gh auth status
```

## 2. Create the public repository and push `main`

```powershell
cd C:\Users\david\Downloads\Photobridge
gh repo create DMorenoH0/PhotoBridge --public --source=. --push
```

This creates `https://github.com/DMorenoH0/PhotoBridge`, adds `origin` and
pushes the current `main` branch with all commits.

## 3. Push the tag to build the release

```powershell
git push origin v0.1.0
```

The tag triggers `.github/workflows/release.yml`, which:

1. builds the frontend and the release binary,
2. produces the NSIS installer,
3. writes `<installer>.sha256`,
4. creates the GitHub release `v0.1.0` and attaches both files.

Watch it with:

```powershell
gh run watch
```

If the workflow fails, read the log (`gh run view --log-failed`), fix the
problem on `main`, then move the tag once the fix is merged:

```powershell
git tag -d v0.1.0
git push origin :refs/tags/v0.1.0
git tag -a v0.1.0 -m "PhotoBridge 0.1.0"
git push origin v0.1.0
```

Do not rewrite published history for normal fixes; move a tag only when the
release could not have been downloaded in a usable state.

## 4. Verify the release

```powershell
gh release view v0.1.0
gh release download v0.1.0
Get-FileHash -Algorithm SHA256 .\PhotoBridge_0.1.0_x64-setup.exe
Get-Content .\PhotoBridge_0.1.0_x64-setup.exe.sha256
```

The two hashes must match. The installer is per-user, unsigned unless a code
signing certificate is configured, and therefore relies on the published
checksum.

## Local installer

The installer built during development is:

```
src-tauri\target\release\bundle\nsis\PhotoBridge_0.1.0_x64-setup.exe
```

with a `.sha256` file next to it. It is **not** published until the steps above
are completed. Rebuild it with `npm run tauri build` after changing frontend or
Rust sources so the artifact matches the tagged commit.

## If GitHub Actions is unavailable

You can publish the locally built installer manually:

```powershell
gh release create v0.1.0 `
  "src-tauri/target/release/bundle/nsis/PhotoBridge_0.1.0_x64-setup.exe" `
  "src-tauri/target/release/bundle/nsis/PhotoBridge_0.1.0_x64-setup.exe.sha256" `
  --title "PhotoBridge 0.1.0" --notes-file CHANGELOG.md
```

State in the release notes that the Android and iPhone paths have not been
verified on physical hardware, as recorded in `DEVELOPMENT_STATUS.md`.
