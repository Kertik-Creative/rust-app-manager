#![windows_subsystem = "windows"]

use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, SHChangeNotify,
    SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDOK, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK,
    MB_OKCANCEL, MB_YESNO,
};

use rust_app_manager::platform::StaComGuard;

const APP_NAME: &str = "Rust App Manager";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const PUBLISHER: &str = "Kertik-Creative";
const REPO_URL: &str = "https://github.com/Kertik-Creative/rust-app-manager";
const UNINSTALL_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustAppManager";
const APP_PATHS_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\App Paths\rust-app-manager.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PAYLOAD_EXE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/target/release/rust-app-manager.exe"
));

#[derive(Debug, Clone, PartialEq, Eq)]
struct SetupOptions {
    uninstall: bool,
    silent: bool,
    no_desktop: bool,
    launch: bool,
    wait_pid: Option<u32>,
}

impl SetupOptions {
    fn from_args<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut opts = Self {
            uninstall: false,
            silent: false,
            no_desktop: false,
            launch: false,
            wait_pid: None,
        };
        let mut it = args.into_iter().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_ref().to_ascii_lowercase().as_str() {
                "--uninstall" | "/uninstall" => opts.uninstall = true,
                "--silent" | "/s" | "-s" => opts.silent = true,
                "--no-desktop" => opts.no_desktop = true,
                "--launch" => opts.launch = true,
                "--wait-pid" => {
                    if let Some(pid_arg) = it.next() {
                        opts.wait_pid = pid_arg.as_ref().trim().parse::<u32>().ok();
                    }
                }
                _ => {}
            }
        }
        opts
    }
}

fn wait_for_process_exit(pid: u32, timeout_ms: u32) {
    if let Ok(handle) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        if !handle.is_invalid() {
            unsafe {
                let _ = WaitForSingleObject(handle, timeout_ms);
                let _ = CloseHandle(handle);
            }
        }
    }
}

#[derive(Debug, Clone)]
struct InstallPaths {
    install_dir: PathBuf,
    exe_path: PathBuf,
    uninstaller_path: PathBuf,
    start_menu_lnk: PathBuf,
    desktop_lnk: PathBuf,
}

impl InstallPaths {
    fn resolve() -> Result<Self, String> {
        let local_app_data = known_folder_path(&FOLDERID_LocalAppData)?;
        let start_menu_programs = known_folder_path(&FOLDERID_Programs)?;
        let desktop = known_folder_path(&FOLDERID_Desktop)?;
        let install_dir = local_app_data.join("Programs").join(APP_NAME);
        Ok(Self {
            exe_path: install_dir.join("rust-app-manager.exe"),
            uninstaller_path: install_dir.join("uninstall.exe"),
            start_menu_lnk: start_menu_programs.join(format!("{APP_NAME}.lnk")),
            desktop_lnk: desktop.join(format!("{APP_NAME}.lnk")),
            install_dir,
        })
    }
}

fn to_wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn known_folder_path(folder_id: &windows::core::GUID) -> Result<PathBuf, String> {
    let raw: PWSTR = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) }
        .map_err(|e| format!("SHGetKnownFolderPath failed: {e}"))?;
    let mut len = 0usize;
    unsafe {
        while *raw.0.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw.0, len);
        let path = PathBuf::from(std::ffi::OsString::from_wide(slice));
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(path)
    }
}

fn msg(title: &str, text: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> i32 {
    let t = to_wide_null(OsStr::new(title));
    let b = to_wide_null(OsStr::new(text));
    unsafe { MessageBoxW(None, PCWSTR(b.as_ptr()), PCWSTR(t.as_ptr()), flags).0 }
}

fn set_reg_sz(hkey: HKEY, name: &str, val: &str) -> Result<(), String> {
    let name_w = to_wide_null(OsStr::new(name));
    let val_w = to_wide_null(OsStr::new(val));
    let bytes = unsafe { std::slice::from_raw_parts(val_w.as_ptr().cast::<u8>(), val_w.len() * 2) };
    unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), REG_SZ, Some(bytes)) }
        .ok()
        .map_err(|e| format!("RegSetValueExW({name}) failed: {e}"))
}

fn set_reg_dword(hkey: HKEY, name: &str, val: u32) -> Result<(), String> {
    let name_w = to_wide_null(OsStr::new(name));
    let bytes = val.to_le_bytes();
    unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), REG_DWORD, Some(&bytes)) }
        .ok()
        .map_err(|e| format!("RegSetValueExW({name}) failed: {e}"))
}

fn create_shortcut(lnk_path: &Path, target: &Path, desc: &str) -> Result<(), String> {
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| format!("CoCreateInstance(ShellLink) failed: {e}"))?;
    let target_w = to_wide_null(target.as_os_str());
    let work_w = to_wide_null(target.parent().unwrap_or(target).as_os_str());
    let desc_w = to_wide_null(OsStr::new(desc));
    unsafe {
        link.SetPath(PCWSTR(target_w.as_ptr()))
            .map_err(|e| format!("SetPath failed: {e}"))?;
        link.SetWorkingDirectory(PCWSTR(work_w.as_ptr()))
            .map_err(|e| format!("SetWorkingDirectory failed: {e}"))?;
        link.SetDescription(PCWSTR(desc_w.as_ptr()))
            .map_err(|e| format!("SetDescription failed: {e}"))?;
        let pf: IPersistFile = link.cast().map_err(|e| format!("IPersistFile cast: {e}"))?;
        let lnk_w = to_wide_null(lnk_path.as_os_str());
        pf.Save(PCWSTR(lnk_w.as_ptr()), true)
            .map_err(|e| format!("IPersistFile::Save failed: {e}"))?;
    }
    Ok(())
}

fn install(paths: &InstallPaths, opts: &SetupOptions) -> Result<(), String> {
    std::fs::create_dir_all(&paths.install_dir)
        .map_err(|e| format!("Failed to create install dir: {e}"))?;
    std::fs::write(&paths.exe_path, PAYLOAD_EXE)
        .map_err(|e| format!("Failed to write executable (is Rust App Manager running?): {e}"))?;

    if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != paths.uninstaller_path {
            let _ = std::fs::copy(&self_exe, &paths.uninstaller_path);
        }
    }

    let _ = create_shortcut(&paths.start_menu_lnk, &paths.exe_path, APP_NAME);
    if !opts.no_desktop {
        let _ = create_shortcut(&paths.desktop_lnk, &paths.exe_path, APP_NAME);
    }

    let mut uninst_key = HKEY::default();
    let subkey_w = to_wide_null(OsStr::new(UNINSTALL_SUBKEY));
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut uninst_key,
            None,
        )
    }
    .ok()
    .map_err(|e| format!("RegCreateKeyExW(Uninstall) failed: {e}"))?;
    set_reg_sz(uninst_key, "DisplayName", APP_NAME)?;
    set_reg_sz(uninst_key, "DisplayVersion", APP_VERSION)?;
    set_reg_sz(uninst_key, "Publisher", PUBLISHER)?;
    set_reg_sz(uninst_key, "URLInfoAbout", REPO_URL)?;
    set_reg_sz(
        uninst_key,
        "InstallLocation",
        &paths.install_dir.to_string_lossy(),
    )?;
    set_reg_sz(
        uninst_key,
        "DisplayIcon",
        &format!("{},0", paths.exe_path.to_string_lossy()),
    )?;
    set_reg_sz(
        uninst_key,
        "UninstallString",
        &format!("\"{}\" --uninstall", paths.uninstaller_path.to_string_lossy()),
    )?;
    set_reg_sz(
        uninst_key,
        "QuietUninstallString",
        &format!(
            "\"{}\" --uninstall --silent",
            paths.uninstaller_path.to_string_lossy()
        ),
    )?;
    set_reg_dword(uninst_key, "NoModify", 1)?;
    set_reg_dword(uninst_key, "NoRepair", 1)?;
    set_reg_dword(uninst_key, "EstimatedSize", (PAYLOAD_EXE.len() / 1024) as u32)?;
    unsafe {
        let _ = RegCloseKey(uninst_key);
    }

    let mut app_paths_key = HKEY::default();
    let ap_w = to_wide_null(OsStr::new(APP_PATHS_SUBKEY));
    if unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(ap_w.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut app_paths_key,
            None,
        )
    }
    .is_ok()
    {
        let _ = set_reg_sz(app_paths_key, "", &paths.exe_path.to_string_lossy());
        let _ = set_reg_sz(app_paths_key, "Path", &paths.install_dir.to_string_lossy());
        unsafe {
            let _ = RegCloseKey(app_paths_key);
        }
    }

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

fn uninstall(paths: &InstallPaths) -> Result<(), String> {
    let _ = std::fs::remove_file(&paths.start_menu_lnk);
    let _ = std::fs::remove_file(&paths.desktop_lnk);
    let _ = std::fs::remove_file(&paths.exe_path);

    for subkey in [UNINSTALL_SUBKEY, APP_PATHS_SUBKEY] {
        let w = to_wide_null(OsStr::new(subkey));
        let res = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())) };
        if res.is_err() && res != ERROR_FILE_NOT_FOUND {
            return Err(format!("Failed to delete registry key {subkey}: {res:?}"));
        }
    }

    // Schedule removal of install dir (including running uninstall.exe) after exit.
    let dir_str = paths.install_dir.to_string_lossy();
    let cmd = format!("timeout /t 2 /nobreak >nul & rmdir /s /q \"{dir_str}\"");
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

fn main() {
    let opts = SetupOptions::from_args(std::env::args());
    let _com = StaComGuard::new();

    let paths = match InstallPaths::resolve() {
        Ok(p) => p,
        Err(e) => {
            if !opts.silent {
                msg(APP_NAME, &e, MB_OK | MB_ICONERROR);
            }
            std::process::exit(1);
        }
    };

    if let Some(pid) = opts.wait_pid {
        wait_for_process_exit(pid, 15_000);
    }

    if opts.uninstall {
        if !opts.silent
            && msg(
                &format!("Uninstall {APP_NAME}"),
                &format!("Remove {APP_NAME} from this computer?"),
                MB_YESNO | MB_ICONWARNING,
            ) != IDYES.0
        {
            return;
        }
        if let Err(e) = uninstall(&paths) {
            if !opts.silent {
                msg(APP_NAME, &e, MB_OK | MB_ICONERROR);
            }
            std::process::exit(1);
        }
        if !opts.silent {
            msg(APP_NAME, &format!("{APP_NAME} was uninstalled."), MB_OK | MB_ICONINFORMATION);
        }
        return;
    }

    if !opts.silent
        && msg(
            &format!("Install {APP_NAME}"),
            &format!(
                "Install {APP_NAME} v{APP_VERSION} to:\n{}\n\nContinue?",
                paths.install_dir.display()
            ),
            MB_OKCANCEL | MB_ICONINFORMATION,
        ) != IDOK.0
    {
        return;
    }

    if let Err(e) = install(&paths, &opts) {
        if !opts.silent {
            msg(APP_NAME, &e, MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }

    if opts.launch {
        let _ = Command::new(&paths.exe_path).spawn();
    } else if !opts.silent {
        if msg(
            APP_NAME,
            &format!("{APP_NAME} v{APP_VERSION} is installed.\n\nLaunch it now?"),
            MB_YESNO | MB_ICONINFORMATION,
        ) == IDYES.0
        {
            let _ = Command::new(&paths.exe_path).spawn();
        }
    }
}
