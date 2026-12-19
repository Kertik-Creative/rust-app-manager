use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, SetForegroundWindow,
    TrackPopupMenu, HICON, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 20;
pub const TRAY_ID: u32 = 1;
pub const CMD_TRAY_OPEN: usize = 1001;
pub const CMD_TRAY_REFRESH: usize = 1002;
pub const CMD_TRAY_QUIT: usize = 1003;

pub struct TrayIcon {
    hwnd: HWND,
    active: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            active: false,
        }
    }

    pub fn ensure_added(&mut self, hicon: HICON) {
        if self.active {
            return;
        }
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: if hicon.is_invalid() {
                unsafe { LoadIconW(None, windows::Win32::UI::WindowsAndMessaging::IDI_APPLICATION) }
                    .unwrap_or_default()
            } else {
                hicon
            },
            ..Default::default()
        };
        let tip: Vec<u16> = "Rust App Manager".encode_utf16().collect();
        let copy_len = tip.len().min(data.szTip.len() - 1);
        data.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        unsafe {
            self.active = Shell_NotifyIconW(NIM_ADD, &data).as_bool();
        }
    }

    pub fn remove(&mut self) {
        if !self.active {
            return;
        }
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ID,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
        self.active = false;
    }

    pub fn show_menu(&self) -> Option<usize> {
        let menu = unsafe { CreatePopupMenu().ok()? };
        unsafe {
            let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_OPEN, w!("Open Rust App Manager"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_REFRESH, w!("Check for Updates"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_QUIT, w!("Quit"));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            if cmd.0 > 0 {
                Some(cmd.0 as usize)
            } else {
                None
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}
