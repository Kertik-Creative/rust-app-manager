# Rust App Manager

A native Windows Creative Cloud–style app hub for installing, updating, launching, and uninstalling `Kertik-Creative` Rust rebuilds and `winget` packages.

Built with pure Rust, `windows` 0.62, Direct2D/DirectWrite, WinHTTP, and Windows CNG (`BCrypt`) SHA-256 verification — zero WebView2 or Electron overhead.

## Features
- **Hosted `catalog.json`:** Fetches your app catalog from a configurable GitHub HTTPS URL (`Settings` → `GitHub Catalog URL`), caches it locally under `%LOCALAPPDATA%\RustAppManager\catalog_cache.json`, and falls back to the bundled `catalog.json` when offline.
- **GitHub Releases manager:** Checks `/repos/{owner}/{repo}/releases?per_page=15` and picks the newest non-draft, non-prerelease release containing a matching Windows setup `.exe` asset (safely skipping macOS-only releases). Supports SHA-256 digest verification, 15-minute response caching, and `HKCU`/`HKLM` Uninstall registry detection.
- **`winget` integration:** Detects installed versions and available updates scoped strictly to `--source winget`, using locale-independent positional column parsing anchored on the `----` separator line. Includes live `winget search` in **Discover** and a `+ GitHub Repo` button for custom repos.
- **Sequential job queue & log drawer:** Runs installs, updates, and uninstalls one at a time in the background with live progress bars and a collapsible output log. Self-updates are always deferred to the end of the queue and pause if an earlier batch job fails.
- **Windows-native installer:** Ships a single-file `rust-app-manager-setup.exe` supporting `--silent`, `--uninstall`, `--no-desktop`, `--launch`, and `--wait-pid <pid>`.

## Build
```powershell
# Run unit tests
cargo test

# Build the app
cargo build --release

# Build the self-contained installer (requires release app binary built first)
cargo build --release --features installer --bin rust-app-manager-setup
```

Outputs:
- `target/release/rust-app-manager.exe`
- `target/release/rust-app-manager-setup.exe`

## Build (macOS 14+)
```bash
cd macos

# Run core self-tests
swift run MacAppManagerSelfTest

# Build and ad-hoc sign "Mac App Manager.app"
chmod +x package_app.sh installer/build_installer.sh
./package_app.sh

# Build "Mac App Manager Installer.pkg" and standalone "mac-app-manager-setup"
./installer/build_installer.sh
```

The macOS version shares the same hosted `catalog.json` as Windows, uses native Swift/AppKit (`NSVisualEffectView` sidebar, `URLSession`, `CryptoKit` SHA-256), detects `~/Applications` and `/Applications` `.app` bundles, filters GitHub Releases for macOS assets (`mac-*-setup` / `.pkg`), and manages Homebrew formulae and casks (the macOS counterpart to `winget`).

## Hosting `catalog.json`
By default, Rust App Manager fetches:
```
https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json
```
Push `catalog.json` from this repository to `main` (or point **Settings → GitHub Catalog URL** at any HTTPS raw JSON URL).

## Keyboard Shortcuts
- `Ctrl+F` — Focus search / filter bar
- `Enter` (in **Discover**) — Run live `winget search`
- `F5` — Force refresh catalog, GitHub Releases (bypassing cache), and `winget`
- `Esc` — Clear search and unfocus
