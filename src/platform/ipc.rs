use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE, WM_APP,
};

pub const MAIN_WINDOW_CLASS: windows::core::PCWSTR = w!("RustAppManagerMainWindow");
pub const WM_APP_ACTIVATE: u32 = WM_APP + 10;

pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Attempts to claim the single-instance mutex.
/// Returns `None` if another instance is already running (and activates its window).
pub fn acquire_or_focus_existing() -> Option<SingleInstanceGuard> {
    let handle = unsafe { CreateMutexW(None, false, w!("Local\\RustAppManagerSingleInstance")) }
        .ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            if let Ok(hwnd) = FindWindowW(MAIN_WINDOW_CLASS, None) {
                if !hwnd.0.is_null() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = PostMessageW(Some(hwnd), WM_APP_ACTIVATE, Default::default(), Default::default());
                }
            }
            let _ = CloseHandle(handle);
        }
        return None;
    }
    Some(SingleInstanceGuard(handle))
}
