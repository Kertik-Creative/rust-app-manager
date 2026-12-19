use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{unbounded, Receiver, Sender};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, ScreenToClient, PAINTSTRUCT};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW, GetWindowLongPtrW, IsZoomed,
    KillTimer, LoadCursorW, LoadIconW, MessageBoxW, PostQuitMessage, RegisterClassExW,
    SetTimer, SetWindowLongPtrW, ShowWindow, TrackPopupMenu, TranslateMessage, GWLP_USERDATA,
    HICON, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, IDYES, IDC_ARROW, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO,
    MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG, NCCALCSIZE_PARAMS, SW_HIDE, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_NCPAINT, WM_PAINT,
    WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW,
    WS_VISIBLE,
};

use crate::core::catalog::{
    load_bundled_catalog, load_catalog_cache, parse_github_repo_spec, AppSource, Catalog,
    CatalogApp, DEFAULT_CATALOG_URL,
};
use crate::core::config::{AppConfig, AppPaths};
use crate::core::drivers::{DriverUpdate, InstalledDriver};
use crate::core::state::{AppItem, AppStatus, JobKind, JobQueue, NavView, QueuedJob};
use crate::core::winget::WingetPackage;
use crate::platform::drivers_win::{spawn_driver_install, spawn_driver_scan};
use crate::platform::ipc::{MAIN_WINDOW_CLASS, WM_APP_ACTIVATE};
use crate::platform::process::shell_open;
use crate::platform::tray::{
    TrayIcon, CMD_TRAY_OPEN, CMD_TRAY_QUIT, CMD_TRAY_REFRESH, WM_TRAY_CALLBACK,
};
use crate::platform::worker::{
    spawn_job, spawn_refresh, spawn_winget_search, EventSink, JobOutcome, WorkerEvent,
    WM_WORKER_EVENT,
};
use crate::ui::layout::{
    card_action_rects, card_rect, compute_layout, AppLayout, HitTarget, Rect, CARD_GAP, CARD_H,
    CONTENT_PAD_X,
};
use crate::ui::renderer::{RenderState, Renderer};
use crate::ui::theme::ThemeTokens;

const TIMER_ANIM: usize = 1;
const CMD_OPEN: usize = 10;
const CMD_UPDATE: usize = 11;
const CMD_REINSTALL: usize = 12;
const CMD_UNINSTALL: usize = 13;
const CMD_OPEN_FOLDER: usize = 14;
const CMD_HOMEPAGE: usize = 15;
const CMD_REMOVE_CUSTOM: usize = 16;
const CMD_GRADE_INFO: usize = 17;

struct AppWindowState {
    hwnd: HWND,
    hicon: HICON,
    dpi: f32,
    width: f32,
    height: f32,
    renderer: Renderer,
    theme: ThemeTokens,
    paths: AppPaths,
    config: AppConfig,
    catalog: Catalog,
    items: Vec<AppItem>,
    active_view: NavView,
    search_query: String,
    search_focused: bool,
    scroll_y: f32,
    hover: HitTarget,
    is_refreshing: bool,
    banner_message: Option<String>,
    queue: JobQueue,
    active_cancel: Option<Arc<AtomicBool>>,
    active_progress: Option<(String, Option<f32>)>,
    logs: Vec<String>,
    log_expanded: bool,
    anim_phase: f32,
    winget_version: Option<String>,
    winget_search_results: Vec<WingetPackage>,
    winget_searching: bool,
    winget_search_error: Option<String>,
    driver_updates: Vec<DriverUpdate>,
    installed_drivers: Vec<InstalledDriver>,
    drivers_scanning: bool,
    drivers_installing_id: Option<String>,
    drivers_error: Option<String>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
    tray: TrayIcon,
    force_quit: bool,
}

impl AppWindowState {
    fn sink(&self) -> EventSink {
        EventSink::new(self.tx.clone(), self.hwnd)
    }

    fn visible_indices(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                let in_view = match self.active_view {
                    NavView::AllApps => true,
                    NavView::Installed => item.status.is_installed(),
                    NavView::Updates => item.status.has_update(),
                    NavView::Discover => !item.status.is_installed(),
                    NavView::Drivers | NavView::Settings => false,
                };
                in_view && item.matches_filter(&self.search_query)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn updates_count(&self) -> usize {
        self.items.iter().filter(|i| i.status.has_update()).count()
    }

    fn show_drawer(&self) -> bool {
        !self.queue.is_idle() || self.log_expanded || !self.logs.is_empty()
    }

    fn layout(&self) -> AppLayout {
        compute_layout(
            self.width,
            self.height,
            self.active_view,
            self.updates_count() > 0,
            self.show_drawer(),
            self.log_expanded,
        )
    }

    fn banner_height(&self) -> f32 {
        if self.banner_message.is_some() { 40.0 } else { 0.0 }
    }

    fn max_scroll(&self, lay: &AppLayout) -> f32 {
        if self.active_view == NavView::Drivers {
            let content_h = 84.0
                + (self.driver_updates.len() as f32) * 84.0
                + (self.installed_drivers.len() as f32) * 52.0;
            return (content_h - lay.content_rect.h).max(0.0);
        }
        let vis_count = self.visible_indices().len();
        let mut content_h = 16.0
            + self.banner_height()
            + (vis_count as f32) * (CARD_H + CARD_GAP);
        if self.active_view == NavView::Discover {
            content_h += 54.0 + (self.winget_search_results.len() as f32) * 58.0;
        }
        (content_h - lay.content_rect.h).max(0.0)
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn apply_dwm_attrs(&self) {
        unsafe {
            let dark: i32 = if self.theme.is_dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
                std::mem::size_of_val(&corner) as u32,
            );
        }
    }

    fn start_refresh(&mut self, force: bool) {
        if self.is_refreshing {
            return;
        }
        self.is_refreshing = true;
        self.banner_message = None;
        spawn_refresh(
            self.sink(),
            self.paths.clone(),
            self.config.catalog_url.clone(),
            self.catalog.clone(),
            self.config.custom_apps.clone(),
            force,
        );
        self.start_driver_scan(false);
        self.invalidate();
    }

    fn start_driver_scan(&mut self, online: bool) {
        if self.drivers_scanning {
            return;
        }
        self.drivers_scanning = true;
        self.drivers_error = None;
        spawn_driver_scan(self.sink(), online);
        self.invalidate();
    }

    fn push_log(&mut self, line: String) {
        self.logs.push(line);
        if self.logs.len() > 400 {
            let drain = self.logs.len() - 400;
            self.logs.drain(..drain);
        }
    }

    fn enqueue_job(&mut self, app_id: String, kind: JobKind, from_batch: bool) {
        let Some(item) = self.items.iter_mut().find(|i| i.catalog.id == app_id) else {
            return;
        };
        let job = QueuedJob {
            app_id: item.catalog.id.clone(),
            app_name: item.catalog.name.clone(),
            kind,
            from_batch,
            is_self_update: item.is_self_app() && kind == JobKind::Update,
        };
        if self.queue.enqueue(job) {
            item.status = AppStatus::Queued { action: kind };
            self.pump_queue();
            self.invalidate();
        }
    }

    fn pump_queue(&mut self) {
        if self.queue.active.is_some() {
            return;
        }
        if self.queue.should_pause_self_update() {
            self.log_expanded = true;
            self.banner_message = Some(
                "Self-update paused because an earlier update failed. Review the log before updating Rust App Manager.".into(),
            );
            return;
        }
        let Some(next) = self.queue.pop_next() else {
            if !self.queue.skipped_running.is_empty() {
                let skipped = std::mem::take(&mut self.queue.skipped_running);
                self.banner_message = Some(format!(
                    "Skipped running app(s) without --wait-pid: {}. Close them and update again.",
                    skipped.join(", ")
                ));
            }
            self.queue.reset_batch_stats_if_idle();
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
            }
            return;
        };

        let Some(item) = self.items.iter().find(|i| i.catalog.id == next.app_id).cloned() else {
            self.queue.finish_active(true);
            self.pump_queue();
            return;
        };

        if let Some(live) = self.items.iter_mut().find(|i| i.catalog.id == next.app_id) {
            live.status = AppStatus::Running {
                action: next.kind,
                label: "Starting...".into(),
                progress: None,
            };
        }
        self.active_progress = Some(("Starting...".into(), None));
        let cancel = Arc::new(AtomicBool::new(false));
        self.active_cancel = Some(cancel.clone());
        unsafe {
            let _ = SetTimer(Some(self.hwnd), TIMER_ANIM, 40, None);
        }
        spawn_job(self.sink(), self.paths.clone(), next, item, cancel);
    }

    fn process_worker_events(&mut self) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                WorkerEvent::CatalogLoaded {
                    catalog,
                    from_remote: _,
                    warning,
                } => {
                    self.catalog = catalog;
                    if let Some(w) = warning {
                        self.push_log(format!("[catalog] {w}"));
                        self.banner_message = Some(w);
                    }
                }
                WorkerEvent::WingetProbed { version } => {
                    self.winget_version = version;
                }
                WorkerEvent::AppsRefreshed { items, errors } => {
                    self.is_refreshing = false;
                    // Preserve active/queued statuses across refreshes.
                    let mut busy_states = std::collections::HashMap::new();
                    for old in &self.items {
                        if old.status.is_busy() {
                            busy_states.insert(old.catalog.id.clone(), old.status.clone());
                        }
                    }
                    let mut new_items = items;
                    for item in &mut new_items {
                        if let Some(st) = busy_states.remove(&item.catalog.id) {
                            item.status = st;
                        }
                    }
                    self.items = new_items;
                    for err in errors {
                        self.push_log(format!("[refresh] {err}"));
                    }
                    if self.winget_version.is_none() {
                        self.banner_message = Some(
                            "winget was not found on this PC. GitHub apps work normally; winget features are unavailable.".into(),
                        );
                    }
                }
                WorkerEvent::SearchResults { query, results } => {
                    if query.eq_ignore_ascii_case(self.search_query.trim()) {
                        self.winget_searching = false;
                        match results {
                            Ok(rows) => {
                                self.winget_search_results = rows;
                                self.winget_search_error = None;
                            }
                            Err(e) => {
                                self.winget_search_results.clear();
                                self.winget_search_error = Some(e);
                            }
                        }
                    }
                }
                WorkerEvent::JobLog { line } => {
                    self.push_log(line);
                }
                WorkerEvent::JobProgress {
                    app_id,
                    kind,
                    label,
                    progress,
                } => {
                    self.active_progress = Some((label.clone(), progress));
                    if let Some(item) = self.items.iter_mut().find(|i| i.catalog.id == app_id) {
                        item.status = AppStatus::Running {
                            action: kind,
                            label,
                            progress,
                        };
                    }
                }
                WorkerEvent::JobFinished { job, outcome } => {
                    self.active_cancel = None;
                    self.active_progress = None;
                    let failed = matches!(outcome, JobOutcome::Failed(_));
                    self.queue.finish_active(failed);
                    match outcome {
                        JobOutcome::Success => {
                            self.push_log(format!("[done] {} finished.", job.app_name));
                        }
                        JobOutcome::SkippedRunning { exe_name } => {
                            if job.from_batch {
                                self.queue.skipped_running.push(job.app_name.clone());
                            } else {
                                show_msg_box(
                                    self.hwnd,
                                    "Close App to Update",
                                    &format!(
                                        "{} ({exe_name}) is currently running and does not support automatic restart updates.\n\nPlease close it and click Update again.",
                                        job.app_name
                                    ),
                                    MB_OK | MB_ICONWARNING,
                                );
                            }
                        }
                        JobOutcome::Failed(msg) => {
                            self.push_log(format!("[error] {}: {msg}", job.app_name));
                            self.log_expanded = true;
                            if let Some(item) = self.items.iter_mut().find(|i| i.catalog.id == job.app_id) {
                                item.status = AppStatus::Failed { message: msg };
                            }
                        }
                        JobOutcome::Cancelled => {
                            self.push_log(format!("[cancelled] {}", job.app_name));
                        }
                    }
                    self.pump_queue();
                    if self.queue.is_idle() {
                        self.start_refresh(false);
                    }
                }
                WorkerEvent::DriversScanned {
                    updates,
                    installed,
                    was_online,
                } => {
                    self.drivers_scanning = false;
                    self.installed_drivers = installed;
                    match updates {
                        Ok(list) => {
                            self.driver_updates = list;
                            self.drivers_error = None;
                            if was_online {
                                self.push_log(format!(
                                    "[drivers] Online scan complete: {} update(s) found.",
                                    self.driver_updates.len()
                                ));
                            }
                        }
                        Err(e) => {
                            self.drivers_error = Some(e.clone());
                            self.push_log(format!("[drivers] Scan failed: {e}"));
                        }
                    }
                }
                WorkerEvent::DriverInstallFinished {
                    update_id,
                    title,
                    result,
                    reboot_required,
                } => {
                    if self.drivers_installing_id.as_deref() == Some(update_id.as_str()) {
                        self.drivers_installing_id = None;
                    }
                    match result {
                        Ok(()) => {
                            self.driver_updates.retain(|d| d.update_id != update_id);
                            if reboot_required {
                                show_msg_box(
                                    self.hwnd,
                                    "Driver Installed",
                                    &format!("{title}\n\nInstalled successfully. Windows recommends restarting your PC to complete the update."),
                                    MB_OK | MB_ICONINFORMATION,
                                );
                            }
                            self.start_driver_scan(false);
                        }
                        Err(e) => {
                            self.log_expanded = true;
                            show_msg_box(
                                self.hwnd,
                                "Driver Install Failed",
                                &format!("{title}\n\n{e}"),
                                MB_OK | MB_ICONWARNING,
                            );
                        }
                    }
                }
                WorkerEvent::SelfUpdateLaunched => {
                    self.force_quit = true;
                    unsafe {
                        let _ = DestroyWindow(self.hwnd);
                    }
                }
            }
        }
        self.invalidate();
    }

    fn hit_test(&self, px: f32, py: f32) -> HitTarget {
        let lay = self.layout();
        if lay.btn_close.contains(px, py) {
            return HitTarget::CaptionClose;
        }
        if lay.btn_max.contains(px, py) {
            return HitTarget::CaptionMax;
        }
        if lay.btn_min.contains(px, py) {
            return HitTarget::CaptionMin;
        }
        for &(view, rect) in &lay.nav_items {
            if rect.contains(px, py) {
                return HitTarget::Nav(view);
            }
        }
        if let Some(r) = lay.drawer_log_toggle {
            if r.contains(px, py) {
                return HitTarget::DrawerLogToggle;
            }
        }
        if let Some(r) = lay.drawer_cancel {
            if r.contains(px, py) && (self.queue.active.is_some() || self.queue.pending_len() > 0) {
                return HitTarget::DrawerCancel;
            }
        }
        if self.active_view != NavView::Settings {
            if lay.btn_refresh.contains(px, py) {
                return HitTarget::Refresh;
            }
            if let Some(r) = lay.btn_update_all {
                if r.contains(px, py) {
                    return HitTarget::UpdateAll;
                }
            }
            if let Some(r) = lay.btn_add_repo {
                if r.contains(px, py) {
                    return if self.active_view == NavView::Drivers {
                        HitTarget::DriversCheckOnline
                    } else {
                        HitTarget::AddRepo
                    };
                }
            }
            if lay.search_box.contains(px, py) {
                return HitTarget::SearchBox;
            }
        }

        if lay.content_rect.contains(px, py) {
            if self.active_view == NavView::Settings {
                let x = lay.content_rect.x + CONTENT_PAD_X;
                let w = (lay.content_rect.w - CONTENT_PAD_X * 2.0 - 8.0).max(320.0);
                let r1_right = x + w;
                let mut y = lay.content_rect.y + 12.0;
                if Rect::new(r1_right - 186.0, y + 48.0, 82.0, 30.0).contains(px, py) {
                    return HitTarget::SettingsCatalogEdit;
                }
                if Rect::new(r1_right - 96.0, y + 48.0, 80.0, 30.0).contains(px, py) {
                    return HitTarget::SettingsCatalogReset;
                }
                y += 104.0;
                if Rect::new(r1_right - 110.0, y + 12.0, 94.0, 30.0).contains(px, py) {
                    return HitTarget::SettingsToggleAutoCheck;
                }
                y += 64.0;
                if Rect::new(r1_right - 110.0, y + 12.0, 94.0, 30.0).contains(px, py) {
                    return HitTarget::SettingsToggleTray;
                }
                y += 64.0;
                if Rect::new(r1_right - 110.0, y + 12.0, 94.0, 30.0).contains(px, py) {
                    return HitTarget::SettingsCycleTheme;
                }
                y += 64.0;
                if Rect::new(r1_right - 134.0, y + 22.0, 118.0, 30.0).contains(px, py) {
                    return HitTarget::SettingsOpenDataFolder;
                }
            } else if self.active_view == NavView::Drivers {
                let x = lay.content_rect.x + CONTENT_PAD_X;
                let w = (lay.content_rect.w - CONTENT_PAD_X * 2.0 - 8.0).max(240.0);
                let mut y = lay.content_rect.y + 8.0 - self.scroll_y + 30.0;
                for i in 0..self.driver_updates.len() {
                    let card = Rect::new(x, y, w, 74.0);
                    let btn = Rect::new(card.right() - 106.0, card.y + 21.0, 90.0, 32.0);
                    if btn.contains(px, py) {
                        return HitTarget::DriverInstall(i);
                    }
                    y += 84.0;
                }
            } else {
                let y_off = self.banner_height();
                let vis = self.visible_indices();
                for i in 0..vis.len() {
                    let card = card_rect(lay.content_rect, i, self.scroll_y - y_off);
                    let (primary, overflow) = card_action_rects(card);
                    if overflow.contains(px, py) {
                        return HitTarget::CardOverflow(i);
                    }
                    if primary.contains(px, py) {
                        return HitTarget::CardPrimary(i);
                    }
                }
                if self.active_view == NavView::Discover {
                    let x = lay.content_rect.x + CONTENT_PAD_X;
                    let w = (lay.content_rect.w - CONTENT_PAD_X * 2.0 - 8.0).max(200.0);
                    let start_y = lay.content_rect.y
                        + 18.0
                        + y_off
                        + (vis.len() as f32) * (CARD_H + CARD_GAP)
                        - self.scroll_y;
                    for idx in 0..self.winget_search_results.len() {
                        let row = Rect::new(x, start_y + 30.0 + (idx as f32) * 58.0, w, 50.0);
                        let btn = Rect::new(row.right() - 96.0, row.y + 10.0, 82.0, 30.0);
                        if btn.contains(px, py) {
                            return HitTarget::WingetSearchRowInstall(idx);
                        }
                    }
                }
            }
        }
        HitTarget::None
    }

    fn handle_click(&mut self, target: HitTarget) {
        self.search_focused = target == HitTarget::SearchBox;
        match target {
            HitTarget::CaptionMin => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            HitTarget::CaptionMax => unsafe {
                let zoomed = IsZoomed(self.hwnd).as_bool();
                let _ = ShowWindow(self.hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
            },
            HitTarget::CaptionClose => {
                if self.config.minimize_to_tray && !self.force_quit {
                    self.tray.ensure_added(self.hicon);
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                } else {
                    unsafe {
                        let _ = DestroyWindow(self.hwnd);
                    }
                }
            }
            HitTarget::Nav(view) => {
                self.active_view = view;
                self.scroll_y = 0.0;
            }
            HitTarget::Refresh => self.start_refresh(true),
            HitTarget::UpdateAll => {
                let ids: Vec<String> = self
                    .items
                    .iter()
                    .filter(|i| i.status.has_update())
                    .map(|i| i.catalog.id.clone())
                    .collect();
                for id in ids {
                    self.enqueue_job(id, JobKind::Update, true);
                }
            }
            HitTarget::DriversCheckOnline => {
                self.start_driver_scan(true);
            }
            HitTarget::DriverInstall(idx) => {
                if self.drivers_installing_id.is_some() {
                    return;
                }
                if let Some(drv) = self.driver_updates.get(idx).cloned() {
                    if show_msg_box(
                        self.hwnd,
                        "Install Driver Update",
                        &format!(
                            "Install Windows Update driver:\n\n{}\n\nWindows will ask for Administrator (UAC) permission.",
                            drv.title
                        ),
                        MB_YESNO | MB_ICONINFORMATION,
                    ) == IDYES.0
                    {
                        self.drivers_installing_id = Some(drv.update_id.clone());
                        spawn_driver_install(self.sink(), drv);
                    }
                }
            }
            HitTarget::AddRepo => {
                if let Some(input) = prompt_text_dialog(
                    self.hwnd,
                    "Add GitHub Release Repo",
                    "Enter owner/repo (e.g. Kertik-Creative/my-rust-app):",
                    "",
                ) {
                    if let Some((owner, repo)) = parse_github_repo_spec(&input) {
                        let app = CatalogApp::from_user_github(&owner, &repo, None);
                        self.config.custom_apps.push(app);
                        let _ = self.config.save(&self.paths.config_file);
                        self.start_refresh(true);
                    } else {
                        show_msg_box(
                            self.hwnd,
                            "Invalid Repository",
                            "Please enter a valid GitHub repository like owner/repo.",
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                }
            }
            HitTarget::CardPrimary(vis_idx) => {
                let Some(&item_idx) = self.visible_indices().get(vis_idx) else {
                    return;
                };
                let (id, status, launch) = {
                    let it = &self.items[item_idx];
                    (it.catalog.id.clone(), it.status.clone(), it.launch_path.clone())
                };
                match status {
                    AppStatus::UpdateAvailable { .. } => self.enqueue_job(id, JobKind::Update, false),
                    AppStatus::Installed { .. } => {
                        if let Some(p) = launch {
                            shell_open(&p.to_string_lossy());
                        } else {
                            show_msg_box(
                                self.hwnd,
                                "Cannot Launch",
                                "Could not locate an executable or Start Menu shortcut for this app.",
                                MB_OK | MB_ICONINFORMATION,
                            );
                        }
                    }
                    AppStatus::Queued { .. } | AppStatus::Running { .. } => {}
                    _ => self.enqueue_job(id, JobKind::Install, false),
                }
            }
            HitTarget::CardOverflow(vis_idx) => {
                let Some(&item_idx) = self.visible_indices().get(vis_idx) else {
                    return;
                };
                self.show_card_overflow_menu(item_idx);
            }
            HitTarget::WingetSearchRowInstall(idx) => {
                let Some(pkg) = self.winget_search_results.get(idx).cloned() else {
                    return;
                };
                let app = CatalogApp::from_winget(&pkg.id, &pkg.name);
                let id = app.id.clone();
                if !self.items.iter().any(|i| match &i.catalog.source {
                    AppSource::Winget(w) => w.package_id.eq_ignore_ascii_case(&pkg.id),
                    _ => false,
                }) {
                    self.config.custom_apps.push(app.clone());
                    let _ = self.config.save(&self.paths.config_file);
                    self.items.push(AppItem::new(app, true));
                }
                self.active_view = NavView::AllApps;
                self.search_query.clear();
                self.enqueue_job(id, JobKind::Install, false);
            }
            HitTarget::DrawerLogToggle => {
                self.log_expanded = !self.log_expanded;
            }
            HitTarget::DrawerCancel => {
                if let Some(c) = &self.active_cancel {
                    c.store(true, Ordering::Relaxed);
                }
                let removed = self.queue.cancel_pending();
                for r in removed {
                    if let Some(it) = self.items.iter_mut().find(|i| i.catalog.id == r.app_id) {
                        it.status = AppStatus::Unknown;
                    }
                }
                self.push_log("[cancel] Cancelled pending job(s).".into());
            }
            HitTarget::SettingsCatalogEdit => {
                if let Some(url) = prompt_text_dialog(
                    self.hwnd,
                    "GitHub Catalog URL",
                    "Enter HTTP/HTTPS URL to catalog.json:",
                    &self.config.catalog_url,
                ) {
                    let trimmed = url.trim().to_string();
                    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
                        self.config.catalog_url = trimmed;
                        let _ = self.config.save(&self.paths.config_file);
                        self.start_refresh(true);
                    } else if !trimmed.is_empty() {
                        show_msg_box(
                            self.hwnd,
                            "Invalid URL",
                            "Catalog URL must start with http:// or https://",
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                }
            }
            HitTarget::SettingsCatalogReset => {
                self.config.catalog_url = DEFAULT_CATALOG_URL.to_string();
                let _ = self.config.save(&self.paths.config_file);
                self.start_refresh(true);
            }
            HitTarget::SettingsToggleAutoCheck => {
                self.config.check_updates_on_launch = !self.config.check_updates_on_launch;
                let _ = self.config.save(&self.paths.config_file);
            }
            HitTarget::SettingsToggleTray => {
                self.config.minimize_to_tray = !self.config.minimize_to_tray;
                if self.config.minimize_to_tray {
                    self.tray.ensure_added(self.hicon);
                } else {
                    self.tray.remove();
                }
                let _ = self.config.save(&self.paths.config_file);
            }
            HitTarget::SettingsCycleTheme => {
                self.config.theme = self.config.theme.next();
                self.theme = ThemeTokens::resolve(self.config.theme);
                self.apply_dwm_attrs();
                let _ = self.config.save(&self.paths.config_file);
            }
            HitTarget::SettingsOpenDataFolder => {
                let _ = std::fs::create_dir_all(&self.paths.data_dir);
                shell_open(&self.paths.data_dir.to_string_lossy());
            }
            HitTarget::SearchBox | HitTarget::None => {}
        }
        self.invalidate();
    }

    fn show_card_overflow_menu(&mut self, item_idx: usize) {
        let Some(item) = self.items.get(item_idx).cloned() else {
            return;
        };
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return;
        };
        unsafe {
            if item.launch_path.is_some() {
                let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN, w!("Open"));
                let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_FOLDER, w!("Open Install Folder"));
            }
            if item.status.has_update() {
                let _ = AppendMenuW(menu, MF_STRING, CMD_UPDATE, w!("Update"));
            }
            let _ = AppendMenuW(menu, MF_STRING, CMD_REINSTALL, w!("Reinstall / Update"));
            if !item.catalog.homepage.is_empty() {
                let _ = AppendMenuW(menu, MF_STRING, CMD_HOMEPAGE, w!("Open Homepage / Releases"));
            }
            let _ = AppendMenuW(menu, MF_STRING, CMD_GRADE_INFO, w!("Grade Breakdown..."));
            if item.status.is_installed() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(menu, MF_STRING, CMD_UNINSTALL, w!("Uninstall"));
            }
            if item.is_custom {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(menu, MF_STRING, CMD_REMOVE_CUSTOM, w!("Remove from List"));
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            match cmd.0 as usize {
                CMD_OPEN => {
                    if let Some(p) = item.launch_path {
                        shell_open(&p.to_string_lossy());
                    }
                }
                CMD_OPEN_FOLDER => {
                    if let Some(p) = item.launch_path {
                        if let Some(parent) = p.parent() {
                            shell_open(&parent.to_string_lossy());
                        }
                    }
                }
                CMD_UPDATE => self.enqueue_job(item.catalog.id, JobKind::Update, false),
                CMD_REINSTALL => self.enqueue_job(item.catalog.id, JobKind::Install, false),
                CMD_HOMEPAGE => shell_open(&item.catalog.homepage),
                CMD_GRADE_INFO => {
                    let grade = crate::core::grading::compute_app_grade(&item);
                    let body = format!(
                        "{}: {} ({}/100)\n\n{}",
                        item.catalog.name,
                        grade.letter,
                        grade.score,
                        grade.reasons.join("\n")
                    );
                    show_msg_box(
                        self.hwnd,
                        "App Grade Breakdown",
                        &body,
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
                CMD_UNINSTALL => {
                    if show_msg_box(
                        self.hwnd,
                        "Confirm Uninstall",
                        &format!("Uninstall {}?", item.catalog.name),
                        MB_YESNO | MB_ICONWARNING,
                    ) == IDYES.0
                    {
                        self.enqueue_job(item.catalog.id, JobKind::Uninstall, false);
                    }
                }
                CMD_REMOVE_CUSTOM => {
                    self.config
                        .custom_apps
                        .retain(|a| !a.id.eq_ignore_ascii_case(&item.catalog.id));
                    self.items.retain(|i| i.catalog.id != item.catalog.id);
                    let _ = self.config.save(&self.paths.config_file);
                    self.invalidate();
                }
                _ => {}
            }
        }
    }

    fn trigger_winget_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.winget_searching = true;
        self.winget_search_error = None;
        spawn_winget_search(self.sink(), q);
        self.invalidate();
    }

    fn paint(&mut self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let width_px = (rc.right - rc.left).max(1) as u32;
        let height_px = (rc.bottom - rc.top).max(1) as u32;
        let scale = self.dpi / 96.0;
        self.width = width_px as f32 / scale;
        self.height = height_px as f32 / scale;

        let lay = self.layout();
        let max_scroll = self.max_scroll(&lay);
        if self.scroll_y > max_scroll {
            self.scroll_y = max_scroll;
        }
        let vis_idx = self.visible_indices();
        let vis_refs: Vec<&AppItem> = vis_idx.iter().map(|&i| &self.items[i]).collect();
        let is_maximized = unsafe { IsZoomed(self.hwnd).as_bool() };
        let data_dir_str = self.paths.data_dir.to_string_lossy().to_string();

        let state = RenderState {
            layout: &lay,
            theme: &self.theme,
            active_view: self.active_view,
            visible_items: &vis_refs,
            search_query: &self.search_query,
            search_focused: self.search_focused,
            scroll_y: self.scroll_y,
            max_scroll,
            hover: self.hover,
            is_maximized,
            is_refreshing: self.is_refreshing,
            updates_count: self.updates_count(),
            banner_message: self.banner_message.as_deref(),
            queue: &self.queue,
            logs: &self.logs,
            log_expanded: self.log_expanded,
            active_progress: self.active_progress.clone(),
            anim_phase: self.anim_phase,
            winget_version: self.winget_version.as_deref(),
            winget_search_results: &self.winget_search_results,
            winget_searching: self.winget_searching,
            winget_search_error: self.winget_search_error.as_deref(),
            config: &self.config,
            data_dir_str: &data_dir_str,
            icons_dir: &self.paths.icons_dir,
            driver_updates: &self.driver_updates,
            installed_drivers: &self.installed_drivers,
            drivers_scanning: self.drivers_scanning,
            drivers_installing_id: self.drivers_installing_id.as_deref(),
            drivers_error: self.drivers_error.as_deref(),
        };
        self.renderer
            .render(self.hwnd, width_px, height_px, self.dpi, &state);
    }
}

pub fn run_app() -> Result<(), String> {
    let hinstance = unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW: {e}"))?;
    let hicon = unsafe {
        LoadIconW(Some(hinstance.into()), PCWSTR(1 as *const u16))
            .unwrap_or_else(|_| LoadIconW(None, windows::Win32::UI::WindowsAndMessaging::IDI_APPLICATION).unwrap_or_default())
    };
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(main_wnd_proc),
        hInstance: hinstance.into(),
        hIcon: hicon,
        hIconSm: hicon,
        hCursor: cursor,
        lpszClassName: MAIN_WINDOW_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let paths = AppPaths::resolve();
    let config = AppConfig::load(&paths.config_file);
    let catalog = load_catalog_cache(&paths.catalog_cache_file).unwrap_or_else(load_bundled_catalog);
    let theme = ThemeTokens::resolve(config.theme);
    let renderer = Renderer::new()?;
    let (tx, rx) = unbounded();

    let initial_items: Vec<AppItem> = crate::core::catalog::merge_apps(&catalog.apps, &config.custom_apps)
        .into_iter()
        .map(|app| {
            let is_custom = config.custom_apps.iter().any(|c| c.id.eq_ignore_ascii_case(&app.id));
            AppItem::new(app, is_custom)
        })
        .collect();

    let boxed = Box::new(AppWindowState {
        hwnd: HWND::default(),
        hicon,
        dpi: 96.0,
        width: 980.0,
        height: 680.0,
        renderer,
        theme,
        paths,
        config,
        catalog,
        items: initial_items,
        active_view: NavView::AllApps,
        search_query: String::new(),
        search_focused: false,
        scroll_y: 0.0,
        hover: HitTarget::None,
        is_refreshing: false,
        banner_message: None,
        queue: JobQueue::default(),
        active_cancel: None,
        active_progress: None,
        logs: Vec::new(),
        log_expanded: false,
        anim_phase: 0.0,
        winget_version: None,
        winget_search_results: Vec::new(),
        winget_searching: false,
        winget_search_error: None,
        driver_updates: Vec::new(),
        installed_drivers: Vec::new(),
        drivers_scanning: false,
        drivers_installing_id: None,
        drivers_error: None,
        tx,
        rx,
        tray: TrayIcon::new(HWND::default()),
        force_quit: false,
    });
    let state_ptr = Box::into_raw(boxed);

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            MAIN_WINDOW_CLASS,
            w!("Rust App Manager"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            160,
            120,
            980,
            680,
            None,
            None,
            Some(hinstance.into()),
            Some(state_ptr.cast()),
        )
    }
    .map_err(|e| {
        unsafe {
            let _ = Box::from_raw(state_ptr);
        }
        format!("CreateWindowExW failed: {e}")
    })?;

    unsafe {
        let state = &mut *state_ptr;
        state.hwnd = hwnd;
        state.tray = TrayIcon::new(hwnd);
        state.dpi = GetDpiForWindow(hwnd).max(96) as f32;
        state.apply_dwm_attrs();
        if state.config.minimize_to_tray {
            state.tray.ensure_added(hicon);
        }
        if state.config.check_updates_on_launch {
            state.start_refresh(false);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppWindowState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_CREATE => LRESULT(0),
        WM_ERASEBKGND => LRESULT(1),
        // Suppress default Win32 NC caption painting (matching rust-notepad/rust-snip).
        WM_NCPAINT => LRESULT(0),
        WM_NCACTIVATE => LRESULT(1),
        0x00AE | 0x00AF => LRESULT(0),
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                if IsZoomed(hwnd).as_bool() {
                    params.rgrc[0].top += 8;
                    params.rgrc[0].left += 8;
                    params.rgrc[0].right -= 8;
                    params.rgrc[0].bottom -= 8;
                }
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            let scale = state.dpi / 96.0;
            info.ptMinTrackSize.x = (760.0 * scale) as i32;
            info.ptMinTrackSize.y = (500.0 * scale) as i32;
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let screen_x = (lparam.0 & 0xFFFF) as i16 as i32;
            let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let scale = state.dpi / 96.0;
            let border = 6;
            if !IsZoomed(hwnd).as_bool() {
                let left = pt.x < border;
                let right = pt.x >= rc.right - border;
                let top = pt.y < border;
                let bottom = pt.y >= rc.bottom - border;
                if top && left {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if top && right {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if bottom && left {
                    return LRESULT(HTBOTTOMLEFT as isize);
                }
                if bottom && right {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                if left {
                    return LRESULT(HTLEFT as isize);
                }
                if right {
                    return LRESULT(HTRIGHT as isize);
                }
                if top {
                    return LRESULT(HTTOP as isize);
                }
                if bottom {
                    return LRESULT(HTBOTTOM as isize);
                }
            }
            let lx = pt.x as f32 / scale;
            let ly = pt.y as f32 / scale;
            let lay = state.layout();
            if lay.caption_rect.contains(lx, ly)
                && !lay.btn_min.contains(lx, ly)
                && !lay.btn_max.contains(lx, ly)
                && !lay.btn_close.contains(lx, ly)
            {
                return LRESULT(HTCAPTION as isize);
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_SIZE => {
            state.invalidate();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            state.dpi = (wparam.0 & 0xFFFF) as f32;
            state.renderer.drop_target();
            let suggested = &*(lparam.0 as *const RECT);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
            );
            state.invalidate();
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            state.theme = ThemeTokens::resolve(state.config.theme);
            state.apply_dwm_attrs();
            state.invalidate();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            state.paint();
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let scale = state.dpi / 96.0;
            let lx = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
            let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
            let hit = state.hit_test(lx, ly);
            if hit != state.hover {
                state.hover = hit;
                state.invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            let scale = state.dpi / 96.0;
            let lx = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
            let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
            let hit = state.hit_test(lx, ly);
            state.handle_click(hit);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => LRESULT(0),
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let lay = state.layout();
            let max_s = state.max_scroll(&lay);
            state.scroll_y = (state.scroll_y - delta * 0.45).clamp(0.0, max_s);
            state.invalidate();
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) & -32768) != 0;
            match vk {
                0x74 /* VK_F5 */ => {
                    state.start_refresh(true);
                }
                0x46 /* F */ if ctrl => {
                    state.search_focused = true;
                    state.invalidate();
                }
                0x56 /* V */ if ctrl && state.search_focused => {
                    if let Some(clip) = read_clipboard_text(hwnd) {
                        state.search_query.push_str(clip.trim());
                        state.invalidate();
                    }
                }
                0x1B /* VK_ESCAPE */ => {
                    state.search_focused = false;
                    state.search_query.clear();
                    state.invalidate();
                }
                0x0D /* VK_RETURN */ if state.search_focused && state.active_view == NavView::Discover => {
                    state.trigger_winget_search();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if state.search_focused && state.active_view != NavView::Settings {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if ch == '\x08' {
                        state.search_query.pop();
                        state.scroll_y = 0.0;
                        state.invalidate();
                    } else if !ch.is_control() {
                        state.search_query.push(ch);
                        state.scroll_y = 0.0;
                        state.invalidate();
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            state.anim_phase += 0.14;
            state.invalidate();
            LRESULT(0)
        }
        WM_WORKER_EVENT => {
            state.process_worker_events();
            LRESULT(0)
        }
        WM_APP_ACTIVATE => {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK => {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP => {
                    if let Some(cmd) = state.tray.show_menu() {
                        match cmd {
                            CMD_TRAY_OPEN => {
                                let _ = ShowWindow(hwnd, SW_SHOW);
                                let _ = ShowWindow(hwnd, SW_RESTORE);
                            }
                            CMD_TRAY_REFRESH => state.start_refresh(true),
                            CMD_TRAY_QUIT => {
                                state.force_quit = true;
                                let _ = DestroyWindow(hwnd);
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if state.config.minimize_to_tray && !state.force_quit {
                state.tray.ensure_added(state.hicon);
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            } else {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), TIMER_ANIM);
            state.tray.remove();
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn show_msg_box(hwnd: HWND, title: &str, text: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> i32 {
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let b: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe { MessageBoxW(Some(hwnd), PCWSTR(b.as_ptr()), PCWSTR(t.as_ptr()), flags).0 }
}

fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return None;
        }
        let result = (|| {
            let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let mem = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(mem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(mem);
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

/// Lightweight native Win32 modal input dialog for entering a GitHub repo or catalog URL.
fn prompt_text_dialog(parent: HWND, title: &str, label: &str, initial: &str) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetFocus};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowTextLengthW, GetWindowTextW,
        WS_BORDER, WS_CAPTION, WS_CHILD, WS_POPUP, WS_SYSMENU, WS_TABSTOP,
    };

    struct PromptState {
        edit: HWND,
        result: Option<String>,
        done: bool,
    }

    unsafe extern "system" fn prompt_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PromptState;
        match msg {
            windows::Win32::UI::WindowsAndMessaging::WM_COMMAND if !ptr.is_null() => {
                let id = (wparam.0 & 0xFFFF) as u32;
                let st = &mut *ptr;
                if id == 1 {
                    let len = GetWindowTextLengthW(st.edit).max(0) as usize;
                    let mut buf = vec![0u16; len + 1];
                    let copied = GetWindowTextW(st.edit, &mut buf) as usize;
                    st.result = Some(String::from_utf16_lossy(&buf[..copied]).trim().to_string());
                    st.done = true;
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                } else if id == 2 {
                    st.done = true;
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
            }
            WM_CLOSE if !ptr.is_null() => {
                (*ptr).done = true;
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        let cls = w!("RustAppManagerPrompt");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(prompt_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(
                (windows::Win32::Graphics::Gdi::COLOR_WINDOW.0 as isize + 1) as *mut core::ffi::c_void,
            ),
            lpszClassName: cls,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let title_w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let label_w: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
        let init_w: Vec<u16> = initial.encode_utf16().chain(Some(0)).collect();

        let dlg = CreateWindowExW(
            Default::default(),
            cls,
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            320,
            260,
            460,
            165,
            Some(parent),
            None,
            Some(hinstance.into()),
            None,
        )
        .ok()?;

        let _static = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            PCWSTR(label_w.as_ptr()),
            WS_CHILD | WS_VISIBLE,
            16,
            14,
            412,
            22,
            Some(dlg),
            None,
            Some(hinstance.into()),
            None,
        );
        let edit = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            PCWSTR(init_w.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(0x0080 /* ES_AUTOHSCROLL */),
            16,
            40,
            412,
            26,
            Some(dlg),
            None,
            Some(hinstance.into()),
            None,
        )
        .ok()?;
        let _ok = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!("OK"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(0x0001 /* BS_DEFPUSHBUTTON */),
            260,
            80,
            80,
            28,
            Some(dlg),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(1 as *mut core::ffi::c_void)),
            Some(hinstance.into()),
            None,
        );
        let _cancel = CreateWindowExW(
            Default::default(),
            w!("BUTTON"),
            w!("Cancel"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP,
            348,
            80,
            80,
            28,
            Some(dlg),
            Some(windows::Win32::UI::WindowsAndMessaging::HMENU(2 as *mut core::ffi::c_void)),
            Some(hinstance.into()),
            None,
        );

        let mut st = PromptState {
            edit,
            result: None,
            done: false,
        };
        SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut st as *mut PromptState) as isize);
        let was_enabled = IsWindowEnabled(parent).as_bool();
        if was_enabled {
            let _ = EnableWindow(parent, false);
        }
        let _ = SetFocus(Some(edit));

        let mut msg = MSG::default();
        while !st.done && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x0D {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(dlg),
                    windows::Win32::UI::WindowsAndMessaging::WM_COMMAND,
                    WPARAM(1),
                    LPARAM(0),
                );
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x1B {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(dlg),
                    windows::Win32::UI::WindowsAndMessaging::WM_COMMAND,
                    WPARAM(2),
                    LPARAM(0),
                );
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if was_enabled {
            let _ = EnableWindow(parent, true);
        }
        st.result.filter(|s| !s.is_empty())
    }
}
