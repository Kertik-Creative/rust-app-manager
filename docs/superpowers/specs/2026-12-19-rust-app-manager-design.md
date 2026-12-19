# Rust App Manager — Design Document

**Date:** 2026-12-19  
**Package / Repo:** `rust-app-manager` (`Kertik-Creative/rust-app-manager`)  
**Display Name:** Rust App Manager  
**Platform:** Windows 10/11 (x64)

---

## 1. Intent & Why

The user builds and maintains native Windows Rust rebuilds (`rust-explorer`, `rust-notepad`, `rust-snip`, and future apps) under `Kertik-Creative` on GitHub, and wants a single Creative Cloud–style desktop hub to install, update, launch, and uninstall both those apps and general Windows apps via `winget`.

Today, each Rust rebuild installs independently into `%LOCALAPPDATA%\Programs\<App Name>` with its own `*-setup.exe` installer and `HKCU` Uninstall entry, and only `rust-explorer` has an in-app updater. Checking releases, installing missing tools, and keeping everything up to date is manual.

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **One-stop Creative Cloud–style hub:** browse, install, update, open, and uninstall apps from one native Windows window.
- **Hosted `catalog.json` from GitHub:** fetch app definitions from a configurable GitHub raw URL, cache locally for fast startup, and fall back to a bundled `catalog.json` when offline.
- **Dual sources:**
  1. **GitHub Releases** — matches `*-setup.exe` release assets (with per-app overrides), tracks installed version via Windows Uninstall registry keys (plus exe fallback), verifies versions with SemVer, and runs silent install/upgrade/uninstall flags.
  2. **`winget` packages** — detects installed versions and available updates for cataloged `winget` apps, installs/upgrades/uninstalls via `winget.exe`, and supports live `winget search` in the **Discover** view so users can add/install arbitrary Windows apps beyond `catalog.json`.
- **Sequential job queue with live log drawer:** run installs, updates, and uninstalls one at a time in the background without freezing the UI, streaming status/progress and command output into a collapsible log drawer.
- **Suite-native look & installer:** match the existing `Kertik-Creative` Rust apps (Windows 11 Fluent Light/Dark + DWM accent, borderless custom caption bar, pure Direct2D/DirectWrite, single-file `rust-app-manager-setup.exe` installer).
- **Self-updating:** `rust-app-manager` can update itself through its own catalog entry using `--wait-pid <pid>` and `--silent --launch`.
- **User customization:** persist settings and user-added apps (custom `winget` IDs or GitHub repos) in `%LOCALAPPDATA%\RustAppManager\config.json`.

### Non-Goals
- Building apps from local source repos (`cargo build`) — this is an end-user installer/updater, not a dev build dashboard.
- Cross-platform support (macOS/Linux) in v1 — Windows only.
- Replacing Microsoft Store, Scoop, or Chocolatey.
- Hosting its own backend service or requiring GitHub OAuth / personal access tokens (public repos only in v1; unauthenticated GitHub API requests are cached locally to stay well under rate limits).
- Modifying central Windows system settings or auto-installing prerequisites silently without user action.

### Anti-Goals
- **No WebView2 / Electron bloat:** bundling a browser engine or heavy cross-platform GUI stack contradicts the lightweight native Rust philosophy of the sibling apps.
- **No silent force-killing:** never terminate a running app during update/uninstall without notifying the user or asking first (try graceful close if the user confirms).
- **No fabricated progress or swallowed errors:** if GitHub rate-limits, a download fails, or `winget` exits non-zero, surface the actual error and output log.

## 3. Constraints

- **Stack:** Rust (edition 2021), `windows = "0.62"`, `windows-core = "0.62"`, `windows-numerics = "0.3"`, `serde`, `serde_json`, `crossbeam-channel`, `tempfile` (dev). Matches `rust-explorer`, `rust-notepad`, and `rust-snip`.
- **Rendering:** Direct2D + DirectWrite + DWM (dark title/accent/rounded corners), borderless custom caption bar suppressing default Win32 NC painting (matching the fix already applied in `rust-notepad` and `rust-snip`).
- **Networking:** WinHTTP (HTTPS only, system proxy support), matching `rust-explorer/src/core/updater.rs`.
- **Sibling installer conventions:**
  - `rust-explorer`: `%LOCALAPPDATA%\Programs\Rust Explorer\rust-explorer.exe`, `HKCU\...\Uninstall\RustExplorer`, `App Paths\rust-explorer.exe`, flags `--silent`, `--uninstall`, `--launch`, `--no-desktop`, `--wait-pid <pid>`, asset `rust-explorer-setup.exe`.
  - `rust-notepad`: `%LOCALAPPDATA%\Programs\Rust Notepad\rust-notepad.exe`, `HKCU\...\Uninstall\RustNotepad`, `App Paths\rust-notepad.exe`, flags `--silent`, `--uninstall`, `--launch`, `--no-desktop`, asset `rust-notepad-setup.exe` (does not yet implement `--wait-pid`).
  - `rust-snip`: `%LOCALAPPDATA%\Programs\Rust Snip\rust-snip.exe`, `HKCU\...\Uninstall\RustSnip`, `App Paths\rust-snip.exe`, flags `--silent`, `--uninstall`, `--launch`, `--no-desktop`, asset `rust-snip-setup.exe` (does not yet implement `--wait-pid`).
- **External dependency:** `winget.exe` (verified present on Windows 11 App Installer; if absent on another Windows machine, `winget` features degrade gracefully with a clear status message while GitHub Releases continue working).

## 4. Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| --- | --- | --- | --- |
| **1. Pure native Rust + `windows` 0.62 + Direct2D** | Same stack, WinHTTP client, Fluent Light/Dark + accent theme, and `*-setup.exe` installer pattern as `rust-explorer`, `rust-notepad`, and `rust-snip`. | Tiny binary (~1–2 MB), instant startup, low idle RAM, pixel-consistent with sibling apps. More custom Direct2D painting code, so UI favors crisp cards/rows over flashy web animations. | **Chosen by user** |
| **2. Rust + `egui` / `iced`** | Cross-platform GUI crate for faster form/table authoring. | Larger binary, heavier dependency tree, does not match native Win11 Fluent/DWM integration of the existing suite. | Rejected |
| **3. Tauri (WebView2 + Rust)** | HTML/CSS storefront UI with Rust backend. | Easy glossy UI, but requires WebView2, higher idle memory, inconsistent with pure-native Rust rebuilds. | Rejected |

## 5. Design Details

### 5.1 Repository & Build Layout
New standalone crate at `c:\Users\kerti\.gemini\antigravity\scratch\rust-app-manager`:
- `Cargo.toml` with `[lib]`, `[[bin]] rust-app-manager`, and `[[bin]] rust-app-manager-setup` (`required-features = ["installer"]`).
- `build.rs` embedding `resources/app.manifest`, `resources/app.rc`, and `resources/app.ico` on MSVC targets (same pattern as sibling apps).
- `catalog.json` at repo root (canonical hosted catalog + bundled via `include_str!`).
- Module structure:
  - `src/core/` (pure/testable logic, no UI):
    - `catalog.rs` — catalog schema, validation, merge with user-added apps, cache load/save.
    - `config.rs` — user settings & pinned/custom apps under `%LOCALAPPDATA%\RustAppManager\config.json`.
    - `semver.rs` — SemVer parsing & comparison (reused pattern from `rust-explorer`).
    - `github.rs` — GitHub Releases JSON parsing, asset selection, rate-limit metadata (`X-RateLimit-Remaining`/`Reset`), caching.
    - `winget.rs` — `winget.exe` availability check, argument builders, stdout table/line parsing for `list`, `upgrade`, `search`, exit-code handling.
    - `registry.rs` — Windows Uninstall registry scanner (`HKCU` + `HKLM` 64-bit/WOW6432Node) and `App Paths` lookup.
    - `state.rs` — unified `AppEntry` / `AppStatus` model (`NotInstalled`, `Installed`, `UpdateAvailable`, `Queued`, `Installing`, `Updating`, `Uninstalling`, `Error`) and sequential job queue.
  - `src/platform/`:
    - `http.rs` — WinHTTP HTTPS GET and streaming file download (with progress callback, cancel flag, size limit).
    - `process.rs` — hidden-window process execution (`CREATE_NO_WINDOW`) with piped stdout/stderr streaming for `winget` and installer runners, detached app launching via `ShellExecuteW`/`Command`.
    - `ipc.rs` — single-instance named mutex + window activation message so relaunching focuses the open window.
    - `tray.rs` — optional minimize-to-tray notification icon (`Shell_NotifyIconW`) with menu (`Open`, `Check for Updates`, `Quit`).
    - `sha256.rs` — optional CNG (`BCrypt`) SHA-256 verification when digest/checksum metadata is provided (marked as our call; keeps zero extra crate deps).
  - `src/ui/`:
    - `theme.rs` — Win11 Fluent Light/Dark + DWM accent tokens, matching sibling apps, with manual `System` / `Light` / `Dark` override.
    - `layout.rs` — hit-test rectangles and layout calculations for sidebar, header, cards, overflow menu, and log drawer (pure/unit-testable).
    - `renderer.rs` — Direct2D/DirectWrite rendering for crisp cards, monogram icon badges, category/source pills, progress bars, scrollbar, search box, popup menu, and collapsible log drawer.
    - `window.rs` — Win32 message loop, custom caption/sizing, DPI scaling, keyboard shortcuts (`Ctrl+F` search, `F5` refresh, `Esc` close popups), `PostMessageW` bridge from worker threads.
  - `src/bin/rust_app_manager_setup.rs` — self-contained installer supporting `--uninstall`, `--silent`, `--no-desktop`, `--launch`, `--wait-pid <pid>`.

### 5.2 `catalog.json` Schema
Versioned JSON (`schema_version: 1`) fetched from `https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json` by default (configurable in Settings):

```json
{
  "schema_version": 1,
  "name": "Kertik-Creative App Catalog",
  "apps": [
    {
      "id": "rust-explorer",
      "name": "Rust Explorer",
      "tagline": "Fast native Windows file explorer",
      "description": "Direct2D tabbed file explorer with fast search, previews, and LAN sharing.",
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
        "supports_wait_pid": true
      }
    },
    {
      "id": "git",
      "name": "Git for Windows",
      "tagline": "Distributed version control",
      "description": "Git CLI and tools managed via winget.",
      "category": "Developer",
      "featured": false,
      "badge": "G",
      "accent": "#F05032",
      "homepage": "https://gitforwindows.org",
      "source": {
        "type": "winget",
        "package_id": "Git.Git"
      }
    }
  ]
}
```

- **Bundled starter catalog (our call):** includes `rust-explorer`, `rust-notepad`, `rust-snip`, and `rust-app-manager` itself (so self-updates work once published), plus a curated starter set of common `winget` developer/utility apps (`Git.Git`, `Microsoft.VisualStudioCode`, `Microsoft.PowerToys`, `7zip.7zip`, `VideoLAN.VLC`). Easy to edit in `catalog.json`.
- **Optional fields:** `asset_pattern` (suffix/prefix match if `asset_name` is omitted), `sha256` (optional override; GitHub release asset `digest` field is also checked if present), `launch_exe` / `app_paths_exe`, `silent_install_args` / `silent_uninstall_args`.

### 5.3 Discovery, Status, and Update Checks
1. **Startup:**
   - Load `config.json` and cached `catalog_cache.json` (or bundled `catalog.json` if no cache exists) so the window renders immediately with zero network wait.
   - Scan Windows Uninstall registry (`HKCU` + `HKLM`) to populate installed state for all GitHub apps immediately.
   - Trigger background refresh:
     - Fetch remote `catalog.json` (HTTPS GET via WinHTTP, conditional/fresh overwrite on success).
     - Query GitHub Releases `/repos/{owner}/{repo}/releases/latest` for each `github_release` app, honoring a local response cache (default TTL 15 minutes; bypassed on manual **Refresh** / `F5`) so repeated opens don't burn GitHub's 60 req/hr unauthenticated quota.
     - Run `winget list --source winget --accept-source-agreements` and `winget upgrade --source winget --accept-source-agreements` to resolve installed versions and available updates for `winget` catalog apps (and user-added `winget` apps).
2. **Matching & Fallback:**
   - For `github_release` apps: check `HKCU\...\Uninstall\<uninstall_key>`, then `HKLM`, then fallback check `%LOCALAPPDATA%\Programs\<install_dir_name>\<exe_name>` (so apps installed manually still show as installed even if a registry key differs). Because the sibling binaries do not embed `VS_VERSIONINFO` resources in `resources/app.rc`, exe-only fallback detection reports **Installed (unknown version)** with **Open** as the primary action and **Reinstall / Update** in the overflow menu (never falsely flagging `UpdateAvailable` from a guessed version).
   - For `winget` apps: restrict queries/operations to `--source winget` (excluding `msstore` Store IDs and duplicate rows). Match strictly by package ID (case-insensitive) using locale-independent positional column slicing anchored on `winget`'s `----` header separator line plus exit-code checks rather than English header names or phrases. If `winget` is missing, display a non-blocking banner in the Discover/winget sections and keep all GitHub apps fully functional.
3. **Version Comparison:**
   - GitHub apps use strict SemVer (`v0.3.0` vs `0.3.0`, pre-releases treated as older than matching stable release).
   - `winget` apps trust `winget upgrade`'s reported `Available` version directly (avoiding mismatches with non-SemVer vendor versioning).

### 5.4 Installing, Updating, Launching, and Uninstalling
- **Single-lane job queue:** mutating actions (`Install`, `Update`, `Uninstall`, `Update All`) enqueue onto one sequential background worker so concurrent installers and `winget` processes never contend on locks. Users can queue multiple apps while one is running.
  - **Self-update scheduling:** when `rust-app-manager` itself is in the queue (e.g., via **Update All**), it is always deferred to run **last**. If any earlier job failed, self-update pauses and keeps the log drawer open so the user can review errors before restarting.
- **GitHub Release Install/Update flow:**
  1. Download setup asset via WinHTTP HTTPS into `%TEMP%\rust-app-manager-downloads\<app-id>-<tag>-<asset>`. Enforce a max download size (256 MB) and stream byte progress to the UI.
  2. If the GitHub API asset exposes a `sha256:` digest (or `catalog.json` specifies `sha256`), verify the downloaded file hash before executing.
  3. If updating the app itself (`rust-app-manager`): spawn installer with `--silent --launch --wait-pid <current_pid>` and exit cleanly.
  4. For other apps: execute installer with configured `silent_install_args` (default `["--silent"]`), wait for exit code, capture error if non-zero, remove temp installer file, re-scan registry/state.
  5. Note on `rust-notepad` / `rust-snip`: since their current installers do not yet implement `--wait-pid`, detect if the target exe is running before launching an update. For a single-app update, warn the user and ask them to close the app (offering **Retry** — never force-killing). During batch **Update All**, skip running apps without `--wait-pid` and summarize the skipped apps when the batch finishes.
- **GitHub Release Uninstall flow:**
  - Confirm with user dialog, run `uninstall.exe` (or registry `QuietUninstallString`/`UninstallString`) with `silent_uninstall_args`, wait for exit, re-scan registry.
- **`winget` Install/Update/Uninstall flow:**
  - Run `winget.exe install|upgrade|uninstall --id <id> --exact --source winget --accept-source-agreements --accept-package-agreements` (with `--silent` when appropriate, noting some third-party installers may still trigger UAC elevation).
  - Stream stdout/stderr line-by-line into the collapsible job log drawer.
  - Re-query `winget list` / `winget upgrade` for that package ID after completion.
- **Launch (`Open`):**
  - Prefer `App Paths\<exe>`, then registry `InstallLocation` + `exe_name`, then `%LOCALAPPDATA%\Programs\<install_dir_name>\<exe_name>`, then Start Menu `.lnk` matching display name for `winget` apps (where `App Paths` / `InstallLocation` may be absent).

### 5.5 UI Views & Interactions
All rendered via Direct2D/DirectWrite in a single resizable window (default `980 × 680`, min `760 × 500`):
- **Custom caption bar:** app icon + title, drag region, minimize/maximize/close buttons, DWM rounded corners & dark/light frame matching system theme.
- **Left sidebar (`200 DIP`):**
  - `All Apps` (catalog + user-added apps)
  - `Installed` (only detected installed apps)
  - `Updates` (with accent pill count badge)
  - `Discover` (uninstalled catalog apps + live `winget search` box + `+ Add GitHub Repo` action)
  - Bottom item: `Settings`
- **Top toolbar:** view title, inline search/filter box (`Ctrl+F`), `Update All` primary button (shown/enabled when updates exist), `Refresh` icon button (`F5`).
- **App list (scrollable cards):**
  - Colored rounded monogram badge (`E`, `N`, `S`, etc.)
  - Name, subtle source pill (`GitHub` / `winget`), category pill
  - Status/version line (`Not installed`, `v0.3.0 installed`, `v0.3.0 → v0.4.0`)
  - Primary action button (`Install`, `Update`, `Open`, or `Queued` / spinner label)
  - Secondary `⋯` overflow menu (`Uninstall`, `Open Install Folder`, `Open Homepage / Releases`, `Check Update`, `Remove` for user-added apps)
- **Collapsible bottom job drawer:** appears when a job is running/queued or expanded manually; shows active task name, queued count, determinate bar for downloads / indeterminate bar for installer & `winget` phases, **Cancel** button (cancels pending download or removes queued jobs), and toggleable **Log ▴** pane showing streamed output lines.
- **Settings view:**
  - Catalog URL input with **Save & Refresh** and **Reset to Default**
  - Check for updates on launch toggle
  - Minimize to system tray on close toggle
  - Theme selector (`System` / `Light` / `Dark`)
  - Winget status readout (`Found` / `Not found`, version string)
  - Config/cache folder shortcut button

### 5.6 Testing Strategy
- Unit tests (`cargo test`) covering all pure logic in `src/core/`:
  - SemVer parsing & comparison
  - `catalog.json` schema deserialization, validation, merge with user-added apps, and malformed-input handling
  - GitHub Releases JSON parsing, draft/prerelease filtering, asset matching, and digest extraction
  - `winget list` / `winget upgrade` / `winget search` text-table parsing (including wrapped/Unicode lines, column headers, "No installed package found", and edge cases)
  - Job queue ordering, deduplication, and state transitions
  - Layout hit-testing math
- Manual Windows verification:
  - `cargo build --release` and `cargo build --release --features installer`
  - Launch app, verify detection of installed `rust-explorer` / `rust-notepad` / `rust-snip` (if installed) and `winget` packages
  - Test catalog fallback offline and live fetch once hosted
  - Test `Discover` live `winget search`, collapsible log drawer, theme switching, and custom caption resize/drag

## 6. Calls Made by Designer (Please Check)

1. **Bundled starter `winget` apps:** seeded `catalog.json` with `Git.Git`, `Microsoft.VisualStudioCode`, `Microsoft.PowerToys`, `7zip.7zip`, and `VideoLAN.VLC` alongside your 4 `Kertik-Creative` Rust apps — easy to swap or trim.
2. **Default catalog URL:** `https://raw.githubusercontent.com/Kertik-Creative/rust-app-manager/main/catalog.json` (configurable in Settings).
3. **GitHub API cache TTL:** 15 minutes on automatic refreshes (bypassed by manual Refresh / `F5`) to protect against the 60 req/hr unauthenticated limit.
4. **Optional SHA-256 verification:** using Windows CNG (`BCrypt`) so we verify GitHub release digests / catalog checksums without pulling in extra crypto crates.
5. **Running-app guard:** since `rust-notepad` and `rust-snip` don't yet support `--wait-pid`, single-app updates while running warn the user to close the app (with Retry), while batch **Update All** skips them and reports a summary — never force-killing.
6. **Self-update ordering:** `rust-app-manager` self-update always runs last in the queue, and pauses if any earlier queued job failed so errors remain visible.
7. **`winget` scope & locale-independent parsing:** restricted to `--source winget` (no `msstore` entries/duplicates), parsed via positional column slicing on the `----` separator line so non-English Windows display languages work reliably.
8. **Exe-only fallback state:** sibling binaries lack `VS_VERSIONINFO`, so fallback-detected installs show `"Installed (unknown version)"` with **Open** primary and **Reinstall / Update** in the overflow menu.
9. **System tray:** optional toggle, defaulted **off** so clicking `×` exits normally unless the user enables tray mode in Settings.
10. **User-added GitHub repos (`+ Add GitHub Repo`):** scoped in v1 to `owner/repo` releases shipping a Windows setup `.exe` installer (defaulting to `*-setup.exe` with optional overrides for asset name, uninstall key, exe name, and silent args) — no portable `.zip` extraction in v1.

## 7. Left to the Builder

- Exact DIP dimensions, spacing, corner radii, scrollbar styling, and icon bitmap artwork (`resources/app.ico`).
- Exact Win32 custom message IDs, debounce duration for search input, and HTTP timeout values.
- Exact wording of confirmation dialogs and error status strings.
- Whether `winget search` displays inline below uninstalled catalog cards or as a separate filter pill inside **Discover**.
- Whether `winget` Start Menu shortcut resolution uses shell folder `.lnk` enumeration or `IShellLinkW` target matching.
