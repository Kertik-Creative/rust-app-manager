use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, REG_EXPAND_SZ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

use crate::core::catalog::{CatalogApp, GithubSource, WingetSource};
use crate::core::registry::{parse_display_icon_exe, InstalledRecord};
use crate::platform::{to_wide_null, StaComGuard};

const UNINSTALL_PATHS: &[(bool, &str)] = &[
    (
        true,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        false,
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
    (
        false,
        r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ),
];

fn read_reg_string(hkey: HKEY, value_name: &str) -> Option<String> {
    let name_w = to_wide_null(OsStr::new(value_name));
    let mut reg_type = REG_SZ;
    let mut bytes_len = 0u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut bytes_len),
        )
    };
    if res.is_err() || bytes_len == 0 || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) {
        return None;
    }
    let mut buf = vec![0u16; (bytes_len as usize / 2) + 1];
    let mut actual_bytes = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut actual_bytes),
        )
    }
    .is_ok();
    if !ok {
        return None;
    }
    let len = (actual_bytes as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    let trimmed = s.trim_end_matches('\0').trim().to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Scans `HKCU` and `HKLM` (64-bit & WOW6432Node) Uninstall keys.
pub fn scan_uninstall_registry() -> Vec<InstalledRecord> {
    let mut records = Vec::new();
    for &(is_hkcu, subkey_path) in UNINSTALL_PATHS {
        let root = if is_hkcu {
            HKEY_CURRENT_USER
        } else {
            HKEY_LOCAL_MACHINE
        };
        let path_w = to_wide_null(OsStr::new(subkey_path));
        let mut parent = HKEY::default();
        if unsafe { RegOpenKeyExW(root, PCWSTR(path_w.as_ptr()), Some(0), KEY_READ, &mut parent) }
            .is_err()
        {
            continue;
        }
        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    parent,
                    index,
                    Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            index += 1;
            if status.is_err() {
                break;
            }
            let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let key_name_w = to_wide_null(OsStr::new(&key_name));
            let mut child = HKEY::default();
            if unsafe {
                RegOpenKeyExW(
                    parent,
                    PCWSTR(key_name_w.as_ptr()),
                    Some(0),
                    KEY_READ,
                    &mut child,
                )
            }
            .is_err()
            {
                continue;
            }

            let display_name = read_reg_string(child, "DisplayName");
            if let Some(display_name) = display_name {
                records.push(InstalledRecord {
                    key_name,
                    display_name,
                    display_version: read_reg_string(child, "DisplayVersion"),
                    install_location: read_reg_string(child, "InstallLocation").map(PathBuf::from),
                    display_icon: read_reg_string(child, "DisplayIcon"),
                    uninstall_string: read_reg_string(child, "UninstallString"),
                    quiet_uninstall_string: read_reg_string(child, "QuietUninstallString"),
                    is_hkcu,
                });
            }
            unsafe {
                let _ = RegCloseKey(child);
            }
        }
        unsafe {
            let _ = RegCloseKey(parent);
        }
    }
    records
}

/// Looks up an executable via Windows `App Paths\<exe_name>`.
pub fn lookup_app_path(exe_name: &str) -> Option<PathBuf> {
    let subkey = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe_name}");
    let subkey_w = to_wide_null(OsStr::new(&subkey));
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut hkey = HKEY::default();
        if unsafe { RegOpenKeyExW(root, PCWSTR(subkey_w.as_ptr()), Some(0), KEY_READ, &mut hkey) }
            .is_ok()
        {
            let val = read_reg_string(hkey, "");
            unsafe {
                let _ = RegCloseKey(hkey);
            }
            if let Some(path_str) = val {
                let p = PathBuf::from(path_str.trim_matches('"'));
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Resolves installed record and fallback executable path for a GitHub release app.
pub fn match_github_app(
    app: &CatalogApp,
    gh: &GithubSource,
    records: &[InstalledRecord],
) -> (Option<InstalledRecord>, Option<PathBuf>, bool) {
    // 1. Exact uninstall key match (prefer HKCU).
    if let Some(key) = gh.uninstall_key.as_deref() {
        if let Some(rec) = records
            .iter()
            .filter(|r| r.key_name.eq_ignore_ascii_case(key))
            .max_by_key(|r| r.is_hkcu)
        {
            let launch = resolve_github_launch(gh, Some(rec), app);
            return (Some(rec.clone()), launch, false);
        }
    }

    // 2. Display name match fallback.
    if let Some(rec) = records
        .iter()
        .filter(|r| r.display_name.eq_ignore_ascii_case(&app.name))
        .max_by_key(|r| r.is_hkcu)
    {
        let launch = resolve_github_launch(gh, Some(rec), app);
        return (Some(rec.clone()), launch, false);
    }

    // 3. Exe-on-disk fallback (no registry entry -> unknown version!).
    if let Some(exe_path) = resolve_github_launch(gh, None, app) {
        if exe_path.exists() {
            return (None, Some(exe_path), true);
        }
    }

    (None, None, false)
}

fn resolve_github_launch(
    gh: &GithubSource,
    record: Option<&InstalledRecord>,
    app: &CatalogApp,
) -> Option<PathBuf> {
    if let Some(exe) = gh.app_paths_exe.as_deref().or(gh.exe_name.as_deref()) {
        if let Some(p) = lookup_app_path(exe) {
            return Some(p);
        }
    }
    if let Some(rec) = record {
        if let (Some(loc), Some(exe)) = (&rec.install_location, gh.exe_name.as_deref()) {
            let p = loc.join(exe);
            if p.exists() {
                return Some(p);
            }
        }
        if let Some(icon) = rec.display_icon.as_deref() {
            if let Some(p) = parse_display_icon_exe(icon) {
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    if let (Some(local), Some(exe)) = (std::env::var_os("LOCALAPPDATA"), gh.exe_name.as_deref()) {
        let dir_name = gh.install_dir_name.as_deref().unwrap_or(&app.name);
        let p = PathBuf::from(local).join("Programs").join(dir_name).join(exe);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Resolves a launch executable/shortcut for a `winget` app using `App Paths`,
/// Uninstall registry keys, and Start Menu `.lnk` shortcuts.
pub fn resolve_winget_launch(
    app: &CatalogApp,
    wg: &WingetSource,
    records: &[InstalledRecord],
) -> Option<PathBuf> {
    if let Some(exe) = wg.launch_exe.as_deref() {
        if let Some(p) = lookup_app_path(exe) {
            return Some(p);
        }
    }
    let needle = wg
        .display_match
        .as_deref()
        .unwrap_or(&app.name)
        .to_ascii_lowercase();
    for rec in records {
        if rec.display_name.to_ascii_lowercase().contains(&needle) {
            if let Some(icon) = rec.display_icon.as_deref() {
                if let Some(p) = parse_display_icon_exe(icon) {
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
            if let (Some(loc), Some(exe)) = (&rec.install_location, wg.launch_exe.as_deref()) {
                let p = loc.join(exe);
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    find_start_menu_shortcut(&app.name)
}

fn find_start_menu_shortcut(app_name: &str) -> Option<PathBuf> {
    let needle = app_name.to_ascii_lowercase();
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(progdata) = std::env::var_os("PROGRAMDATA") {
        roots.push(
            PathBuf::from(progdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }

    let _com = StaComGuard::new();
    for root in roots {
        if let Some(found) = walk_for_lnk(&root, &needle, 0) {
            return Some(resolve_lnk_target(&found).unwrap_or(found));
        }
    }
    None
}

fn walk_for_lnk(dir: &Path, needle: &str, depth: usize) -> Option<PathBuf> {
    if depth > 3 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = walk_for_lnk(&path, needle, depth + 1) {
                return Some(found);
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if stem.contains(needle) && !stem.contains("uninstall") {
                return Some(path);
            }
        }
    }
    None
}

fn resolve_lnk_target(lnk_path: &Path) -> Option<PathBuf> {
    let shell_link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()? };
    let persist: IPersistFile = shell_link.cast().ok()?;
    let path_w = to_wide_null(lnk_path.as_os_str());
    unsafe { persist.Load(PCWSTR(path_w.as_ptr()), STGM_READ).ok()? };
    let mut target = [0u16; 260];
    unsafe {
        shell_link
            .GetPath(&mut target, std::ptr::null_mut(), 0)
            .ok()?;
    }
    let len = target.iter().position(|&c| c == 0).unwrap_or(target.len());
    let path = PathBuf::from(String::from_utf16_lossy(&target[..len]));
    path.exists().then_some(path)
}
