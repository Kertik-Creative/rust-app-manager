use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::platform::to_wide_null;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Returns `true` if `winget.exe` can be launched and reports a version.
pub fn probe_winget() -> Option<String> {
    let out = Command::new("winget.exe")
        .arg("--version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!ver.is_empty()).then_some(ver)
}

/// Runs a hidden command and captures UTF-8 stdout + exit code.
pub fn run_captured(program: &str, args: &[String]) -> Result<(i32, String), String> {
    let out = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to start {program}: {e}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    if text.trim().is_empty() && !out.stderr.is_empty() {
        text = String::from_utf8_lossy(&out.stderr).to_string();
    }
    Ok((out.status.code().unwrap_or(-1), text))
}

/// Runs a hidden command while streaming stdout/stderr lines back via `on_line`.
pub fn run_streaming<F>(program: &str, args: &[String], mut on_line: F) -> Result<i32, String>
where
    F: FnMut(String),
{
    let mut child = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to launch {program}: {e}"))?;

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if !trimmed.is_empty() && !matches!(trimmed, "-" | "\\" | "|" | "/") {
                on_line(trimmed.to_string());
            }
        }
    }
    if let Some(stderr) = child.stderr.take() {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                on_line(trimmed.to_string());
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for {program}: {e}"))?;
    Ok(status.code().unwrap_or(-1))
}

/// Runs a local installer or uninstaller executable and waits for exit.
pub fn run_installer_wait(exe_path: &Path, args: &[String]) -> Result<i32, String> {
    let status = Command::new(exe_path)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Failed to launch {}: {e}", exe_path.display()))?;
    Ok(status.code().unwrap_or(-1))
}

/// Spawns a self-update installer detached with `--silent --launch --wait-pid <pid>`.
pub fn spawn_self_update_installer(exe_path: &Path, current_pid: u32) -> Result<(), String> {
    Command::new(exe_path)
        .arg("--silent")
        .arg("--launch")
        .arg("--wait-pid")
        .arg(current_pid.to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to launch self-update installer: {e}"))?;
    Ok(())
}

/// Returns `true` if a running process matches `exe_name` (case-insensitive).
pub fn is_process_running(exe_name: &str) -> bool {
    let target = exe_name.trim().to_ascii_lowercase();
    if target.is_empty() {
        return false;
    }
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    if snapshot.is_invalid() {
        return false;
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = false;
    if unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok() {
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            if name == target {
                found = true;
                break;
            }
            if unsafe { Process32NextW(snapshot, &mut entry) }.is_err() {
                break;
            }
        }
    }
    unsafe {
        let _ = CloseHandle(snapshot);
    }
    found
}

/// Opens an executable, folder, or HTTPS URL via Windows shell.
pub fn shell_open(target: &str) {
    let target_w = to_wide_null(OsStr::new(target));
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
