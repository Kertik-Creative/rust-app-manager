# `rust-app-manager`

[![Release](https://img.shields.io/github/v/release/Kertik-Creative/rust-app-manager?color=58a6ff&label=Release)](https://github.com/Kertik-Creative/rust-app-manager/releases/latest)
[![Windows](https://img.shields.io/badge/Windows_10%2F11-Direct2D_%2B_Win32-0078D4)](https://github.com/Kertik-Creative/rust-app-manager/releases/latest)
[![macOS](https://img.shields.io/badge/macOS_14%2B-Swift_%2B_AppKit-111827)](https://github.com/Kertik-Creative/rust-app-manager/releases/latest)
[![Catalog](https://img.shields.io/badge/Catalog-catalog.json_(v1)-3fb950)](https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-stable-orange.svg)](https://www.rust-lang.org/)

**Zero-webview Creative Cloud–style desktop app hub and updater for GitHub Releases, `winget`, and Homebrew.**

A tiny, native desktop app manager built to install, update, launch, and uninstall the `Kertik-Creative` native utility suite ([`rust-explorer`](https://github.com/Kertik-Creative/rust-explorer), [`rust-notepad`](https://github.com/Kertik-Creative/rust-notepad), [`rust-snip`](https://github.com/Kertik-Creative/rust-snip)) alongside everyday system apps—driven by one shared, hosted [`catalog.json`](catalog.json) with zero Electron, WebView2, or Node.js bloat:

1. **Windows 10/11 (`rust-app-manager.exe` — ~986 KB)** — pure Rust on `windows` 0.62, hardware-accelerated Direct2D/DirectWrite, Win11 Fluent Light/Dark + DWM accent tokens, WinHTTP HTTPS client, Windows CNG (`BCrypt`) SHA-256 verification, `HKCU`/`HKLM` Uninstall registry scanner, and locale-independent `winget` integration.
2. **macOS 14+ (`Mac App Manager.app` — ~778 KB binary)** — native Swift 5.10+ / AppKit with translucent `NSVisualEffectView` sidebar, `URLSession` streaming downloads, `CryptoKit` SHA-256 verification, `/Applications` + `~/Applications` bundle detection, and Homebrew (`brew`) formula & cask management.

**[Download Latest Release &rarr;](https://github.com/Kertik-Creative/rust-app-manager/releases/latest)** &middot; **[Live `catalog.json`](https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json)** &middot; **[Design Spec](docs/superpowers/specs/2026-12-19-rust-app-manager-design.md)**

---

## Install

### 1-Line Install (Windows PowerShell)

```powershell
irm https://github.com/Kertik-Creative/rust-app-manager/releases/latest/download/rust-app-manager-setup.exe -OutFile "$env:TEMP\rust-app-manager-setup.exe"; & "$env:TEMP\rust-app-manager-setup.exe" --silent --launch
```

### 1-Line Install (macOS 14+)

```bash
curl -fsSL https://github.com/Kertik-Creative/rust-app-manager/releases/latest/download/mac-app-manager-setup -o /tmp/mac-app-manager-setup && chmod +x /tmp/mac-app-manager-setup && /tmp/mac-app-manager-setup --install --silent --launch
```

### Prebuilt Release Assets

| Asset | Platform | Size | Description |
| --- | --- | --- | --- |
| `rust-app-manager-setup.exe` | Windows 10/11 (`x64`) | ~1.23 MB | Self-contained per-user installer (`%LOCALAPPDATA%\Programs\Rust App Manager`), Start Menu/Desktop shortcuts, `App Paths`, and uninstaller |
| `rust-app-manager.exe` | Windows 10/11 (`x64`) | ~986 KB | Standalone portable executable (zero external runtime DLLs) |
| `Mac.App.Manager.Installer.pkg` | macOS 14+ (`x86_64`) | ~1.1 MB | Native macOS Installer package (`/Applications` or `~/Applications`, includes Retina `AppIcon.icns`) |
| `mac-app-manager-setup` | macOS 14+ (`x86_64`) | ~1.6 MB | Self-extracting standalone Swift installer & uninstaller CLI/GUI binary |

---

## Window Overview & Measured Footprint

Measured on Windows 11 (`980×680` Direct2D window, **~37.8 MB** working set, `< 50 ms` cold render from local cache) and macOS (`MacBook Pro`, **~778 KB** Mach-O binary):

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ [⊞] Rust App Manager                    [Filter apps (Ctrl+F)...] [Update All] [Refresh] [─ □ ×]
├───────────────┬──────────────────────────────────────────────────────────────┤
│ ┃ All Apps    │  All Apps                                                    │
│   Installed   │  ┌────────────────────────────────────────────────────────┐  │
│   Updates (2) │  │ [E]  Rust Explorer  [GitHub] [Utilities]      [Open] ⋯ │  │
│   Discover    │  │      Fast native file explorer                         │  │
│               │  │      Installed · v0.3.0                                │  │
│               │  ├────────────────────────────────────────────────────────┤  │
│               │  │ [N]  Rust Notepad   [GitHub] [Productivity]   [Open] ⋯ │  │
│               │  │      Minimalist native text editor                     │  │
│               │  │      Installed · v0.1.0                                │  │
│               │  ├────────────────────────────────────────────────────────┤  │
│               │  │ [G]  Git            [winget] [Developer]    [Update] ⋯ │  │
│               │  │      Distributed version control                       │  │
│   Settings    │  │      Update available · 2.56.0.4 → 2.56.1.2            │  │
│               │  └────────────────────────────────────────────────────────┘  │
├───────────────┴──────────────────────────────────────────────────────────────┤
│ Updating Git (+1 queued) · Downloading 18.4 / 64.2 MB   ████████░░ [Cancel] [Log ▴]
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Instant startup, async refresh:** renders immediately from cached/bundled `catalog.json` and local registry/bundle state, then refreshes remote `catalog.json`, GitHub Releases (15-minute local TTL to respect GitHub's 60 req/hr unauthenticated limit), and `winget` / `brew` in the background.
- **Discover view:** browse uninstalled catalog entries, run live `winget search` (Windows) or `brew search` (macOS) right from the search bar, or add any custom `owner/repo` release via **`+ GitHub Repo`**.
- **Collapsible output log drawer:** streams real `winget` / `brew` / installer stdout & stderr lines and byte-level download progress.

---

## Installer CLI Reference

### Windows (`rust-app-manager-setup.exe`)

| Flag | Description |
| --- | --- |
| *(no flags)* | Interactive Win32 install prompt targeting `%LOCALAPPDATA%\Programs\Rust App Manager` |
| `--silent` / `/S` | Headless per-user install or uninstall with no dialogs |
| `--no-desktop` | Skip creating the Desktop `.lnk` shortcut |
| `--launch` | Launch `rust-app-manager.exe` immediately after installation completes |
| `--wait-pid <PID>` | Wait up to 15s for `<PID>` to exit before overwriting `rust-app-manager.exe` (used for in-app self-update) |
| `--uninstall` | Remove executable, shortcuts, `HKCU\...\Uninstall\RustAppManager`, and `App Paths` entry |

### macOS (`mac-app-manager-setup`)

| Flag | Description |
| --- | --- |
| *(no flags)* | Interactive Cocoa prompt installing `Mac App Manager.app` to `~/Applications` |
| `--install` | Run in install mode |
| `--uninstall` | Move `Mac App Manager.app` to Trash from `~/Applications` / `/Applications` |
| `--silent` | Headless CLI output with no `NSAlert` modals |
| `--launch` | Open `Mac App Manager.app` via `NSWorkspace` after install |
| `--target-dir <DIR>` | Override install/uninstall target directory (defaults to `~/Applications`) |
| `--wait-pid <PID>` | Wait up to 15s for `<PID>` to exit before replacing the `.app` bundle |

---

## Shared `catalog.json` Schema (`schema_version: 1`)

A single hosted [`catalog.json`](catalog.json) (configurable in **Settings → GitHub Catalog URL**) powers both Windows and macOS. Entries without a macOS asset or `brew_*` mapping are automatically hidden on macOS:

```json
{
  "schema_version": 1,
  "name": "Kertik-Creative App Catalog",
  "apps": [
    {
      "id": "rust-explorer",
      "name": "Rust Explorer",
      "tagline": "Fast native file explorer",
      "category": "Utilities",
      "featured": true,
      "badge": "E",
      "accent": "#0078D4",
      "homepage": "https://github.com/Kertik-Creative/rust-explorer",
      "source": {
        "type": "github_release",
        "owner": "Kertik-Creative",
        "repo": "rust-explorer",
        "asset_name": "rust-explorer-setup.exe",
        "uninstall_key": "RustExplorer",
        "exe_name": "rust-explorer.exe",
        "install_dir_name": "Rust Explorer",
        "silent_install_args": ["--silent"],
        "silent_uninstall_args": ["--uninstall", "--silent"],
        "supports_wait_pid": true,
        "macos_asset_name": "mac-explorer-setup",
        "macos_app_name": "Mac Explorer.app",
        "macos_display_name": "Mac Explorer",
        "macos_bundle_id": "com.macostools.MacExplorer"
      }
    },
    {
      "id": "vscode",
      "name": "Visual Studio Code",
      "tagline": "Extensible code editor",
      "category": "Developer",
      "badge": "VS",
      "accent": "#007ACC",
      "homepage": "https://code.visualstudio.com",
      "source": {
        "type": "winget",
        "package_id": "Microsoft.VisualStudioCode",
        "brew_cask": "visual-studio-code",
        "macos_app_name": "Visual Studio Code.app"
      }
    }
  ]
}
```

---

## Architecture & Safety Guarantees

- **Cross-platform GitHub Release asset filtering:** queries `/repos/{owner}/{repo}/releases?per_page=15` and picks the newest non-draft, non-prerelease tag containing a matching platform asset—so a newer macOS-only `.pkg` release never shadows the latest Windows `*-setup.exe` release (and vice versa).
- **Zero-crate cryptographic SHA-256 verification:** automatically verifies GitHub asset `sha256:` digests (or `catalog.json` `sha256` pins) before executing any downloaded installer using Windows CNG (`BCrypt`) on Windows and Apple `CryptoKit` on macOS.
- **Locale-independent `winget` parsing:** restricts queries to `--source winget` (avoiding `msstore` duplicates) and slices columns positionally from the `----` header separator line rather than matching English header words—working reliably across non-English Windows display languages.
- **Single-lane sequential job queue & self-update deferral:** serializes all installs, updates, and uninstalls so `winget`, `brew`, and setup binaries never contend on locks. `rust-app-manager` self-updates are always pushed to the tail of **Update All** and automatically pause (expanding the log drawer) if any earlier job in the batch failed.
- **Non-destructive running-app guard:** checks `CreateToolhelp32Snapshot` (Windows) / `NSRunningApplication` (macOS) before updating apps that do not implement `--wait-pid`—prompting on single updates and skipping with a summary on **Update All**, never force-killing user work.
- **Honest fallback detection:** binaries detected on disk without an Uninstall registry version report `Installed (unknown version)` rather than guessing or fabricating an update badge.

## Keyboard Shortcuts

| Windows | macOS | Action |
| --- | --- | --- |
| `Ctrl+F` | `⌘F` | Focus filter / search bar |
| `Enter` *(in Discover)* | `Return` *(in Discover)* | Run live `winget search` / `brew search` |
| `F5` | `⌘R` | Force refresh remote `catalog.json`, GitHub Releases (bypass TTL), and `winget` / `brew` |
| `Esc` | `Esc` | Clear search query and unfocus |
| — | `⌘Q` | Quit application |

## Building from Source

### Windows 10/11 (`x86_64-pc-windows-msvc`)

Requires Rust stable and Visual Studio C++ Build Tools (`rc.exe` for icon/manifest embedding):

```powershell
# Run all 25 unit tests (SemVer, catalog, GitHub asset filter, winget parser, CNG SHA-256, queue, layout)
cargo test

# Build release application binary
cargo build --release

# Build self-contained Windows installer (embeds target/release/rust-app-manager.exe)
cargo build --release --features installer --bin rust-app-manager-setup
```

### macOS 14+ (Xcode Command Line Tools / Swift 5.10+)

```bash
cd macos

# Run all 16 core self-tests
swift run MacAppManagerSelfTest

# Package & ad-hoc sign "Mac App Manager.app"
chmod +x package_app.sh installer/build_installer.sh
./package_app.sh

# Build "Mac App Manager Installer.pkg" and standalone "mac-app-manager-setup"
./installer/build_installer.sh
```

## License

[MIT](LICENSE)
