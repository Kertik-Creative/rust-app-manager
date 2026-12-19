use std::ffi::OsStr;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

use crate::core::drivers::{
    build_install_driver_script, build_installed_drivers_script, build_search_drivers_script,
    parse_driver_updates_json, parse_installed_drivers_json, DriverUpdate,
};
use crate::platform::process::CREATE_NO_WINDOW;
use crate::platform::to_wide_null;
use crate::platform::worker::{EventSink, WorkerEvent};

fn run_powershell(script: &str) -> Result<String, String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to start PowerShell: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("PowerShell exited with code {:?}", out.status.code())
        } else {
            stderr
        });
    }
    Ok(stdout)
}

pub fn spawn_driver_scan(sink: EventSink, online: bool) {
    thread::spawn(move || {
        let updates_res = run_powershell(&build_search_drivers_script(online))
            .and_then(|out| parse_driver_updates_json(&out));
        let installed_res = run_powershell(&build_installed_drivers_script())
            .and_then(|out| parse_installed_drivers_json(&out))
            .unwrap_or_default();
        sink.send(WorkerEvent::DriversScanned {
            updates: updates_res,
            installed: installed_res,
            was_online: online,
        });
    });
}

pub fn spawn_driver_install(sink: EventSink, driver: DriverUpdate) {
    thread::spawn(move || {
        sink.send(WorkerEvent::JobLog {
            line: format!("=== Installing driver: {} ===", driver.title),
        });
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let temp_dir = std::env::temp_dir().join("rust-app-manager-drivers");
        let _ = fs::create_dir_all(&temp_dir);
        let ps1_path = temp_dir.join(format!("install_{stamp}.ps1"));
        let res_path: PathBuf = temp_dir.join(format!("result_{stamp}.txt"));

        let script = build_install_driver_script(&driver.update_id, &res_path.to_string_lossy());
        if let Err(e) = fs::write(&ps1_path, script) {
            sink.send(WorkerEvent::DriverInstallFinished {
                update_id: driver.update_id,
                title: driver.title,
                result: Err(format!("Failed to write driver script: {e}")),
                reboot_required: false,
            });
            return;
        }

        let params = format!(
            "-NoProfile -ExecutionPolicy Bypass -File \"{}\"",
            ps1_path.to_string_lossy()
        );
        let params_w = to_wide_null(OsStr::new(&params));
        let file_w = to_wide_null(OsStr::new("powershell.exe"));

        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };

        let launched = unsafe { ShellExecuteExW(&mut sei) };
        if launched.is_err() {
            let _ = fs::remove_file(&ps1_path);
            let _ = fs::remove_file(&res_path);
            sink.send(WorkerEvent::DriverInstallFinished {
                update_id: driver.update_id,
                title: driver.title,
                result: Err("UAC elevation was cancelled or denied.".into()),
                reboot_required: false,
            });
            return;
        }

        if !sei.hProcess.is_invalid() {
            unsafe {
                WaitForSingleObject(sei.hProcess, INFINITE);
                let _ = CloseHandle(sei.hProcess);
            }
        }

        let raw_result = fs::read_to_string(&res_path).unwrap_or_default();
        let _ = fs::remove_file(&ps1_path);
        let _ = fs::remove_file(&res_path);
        let trimmed = raw_result.trim().trim_start_matches('\u{feff}');

        if trimmed.starts_with("OK:") {
            let reboot = trimmed.contains("REBOOT=1");
            sink.send(WorkerEvent::JobLog {
                line: format!(
                    "Driver installed successfully.{}",
                    if reboot { " A reboot is recommended." } else { "" }
                ),
            });
            sink.send(WorkerEvent::DriverInstallFinished {
                update_id: driver.update_id,
                title: driver.title,
                result: Ok(()),
                reboot_required: reboot,
            });
        } else {
            let err = if trimmed.is_empty() {
                "Driver install finished without reporting status.".to_string()
            } else {
                trimmed.to_string()
            };
            sink.send(WorkerEvent::JobLog { line: err.clone() });
            sink.send(WorkerEvent::DriverInstallFinished {
                update_id: driver.update_id,
                title: driver.title,
                result: Err(err),
                reboot_required: false,
            });
        }
    });
}
