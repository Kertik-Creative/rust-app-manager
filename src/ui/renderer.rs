use std::collections::HashMap;
use std::path::Path;

use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_PREMULTIPLIED;
use windows_numerics::{Matrix3x2, Vector2};

use crate::core::catalog::AppSource;
use crate::core::config::AppConfig;
use crate::core::drivers::{DriverUpdate, InstalledDriver};
use crate::core::grading::compute_app_grade;
use crate::core::state::{AppItem, AppStatus, JobQueue, NavView};
use crate::core::winget::WingetPackage;
use crate::platform::icons::{decode_png_icon, extract_file_icon, ExtractedIcon};
use crate::ui::layout::{card_action_rects, card_rect, AppLayout, HitTarget, Rect, CONTENT_PAD_X};
use crate::ui::theme::{argb_to_color_f, ThemeTokens};

pub struct RenderState<'a> {
    pub layout: &'a AppLayout,
    pub theme: &'a ThemeTokens,
    pub active_view: NavView,
    pub visible_items: &'a [&'a AppItem],
    pub search_query: &'a str,
    pub search_focused: bool,
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub hover: HitTarget,
    pub is_maximized: bool,
    pub is_refreshing: bool,
    pub updates_count: usize,
    pub banner_message: Option<&'a str>,
    pub queue: &'a JobQueue,
    pub logs: &'a [String],
    pub log_expanded: bool,
    pub active_progress: Option<(String, Option<f32>)>,
    pub anim_phase: f32,
    pub winget_version: Option<&'a str>,
    pub winget_search_results: &'a [WingetPackage],
    pub winget_searching: bool,
    pub winget_search_error: Option<&'a str>,
    pub config: &'a AppConfig,
    pub data_dir_str: &'a str,
    pub icons_dir: &'a Path,
    pub driver_updates: &'a [DriverUpdate],
    pub installed_drivers: &'a [InstalledDriver],
    pub drivers_scanning: bool,
    pub drivers_installing_id: Option<&'a str>,
    pub drivers_error: Option<&'a str>,
}

pub struct Renderer {
    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    target: Option<ID2D1HwndRenderTarget>,
    icon_cache: HashMap<String, Option<ID2D1Bitmap>>,
    fmt_caption: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_nav: IDWriteTextFormat,
    fmt_card_title: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_mono: IDWriteTextFormat,
}

impl Renderer {
    pub fn new() -> Result<Self, String> {
        let d2d_factory: ID2D1Factory = unsafe {
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?
        };
        let dwrite_factory: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?
        };

        let make_fmt = |font, weight, size, h_align, v_align| -> Result<IDWriteTextFormat, String> {
            let f = unsafe {
                dwrite_factory.CreateTextFormat(
                    font,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-US"),
                )
            }
            .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
            unsafe {
                let _ = f.SetTextAlignment(h_align);
                let _ = f.SetParagraphAlignment(v_align);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }
            Ok(f)
        };

        let segoe = w!("Segoe UI");
        let fmt_caption = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            12.5,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let fmt_title = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_BOLD,
            20.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let fmt_nav = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_MEDIUM,
            13.5,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let fmt_card_title = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            14.5,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        )?;
        let fmt_body = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_NORMAL,
            12.5,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let fmt_small = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_MEDIUM,
            11.0,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let fmt_badge = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_BOLD,
            17.0,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let fmt_btn = make_fmt(
            segoe,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            12.5,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;
        let fmt_mono = make_fmt(
            w!("Consolas"),
            DWRITE_FONT_WEIGHT_NORMAL,
            11.5,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        )?;

        Ok(Self {
            d2d_factory,
            dwrite_factory,
            target: None,
            icon_cache: HashMap::new(),
            fmt_caption,
            fmt_title,
            fmt_nav,
            fmt_card_title,
            fmt_body,
            fmt_small,
            fmt_badge,
            fmt_btn,
            fmt_mono,
        })
    }

    pub fn ensure_target(&mut self, hwnd: HWND, width_px: u32, height_px: u32, dpi: f32) -> Result<&ID2D1HwndRenderTarget, String> {
        if let Some(ref target) = self.target {
            unsafe {
                let _ = target.Resize(&D2D_SIZE_U {
                    width: width_px.max(1),
                    height: height_px.max(1),
                });
                target.SetDpi(dpi, dpi);
            }
            return Ok(self.target.as_ref().unwrap());
        }
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: width_px.max(1),
                height: height_px.max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let target = unsafe {
            self.d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("CreateHwndRenderTarget failed: {e}"))?
        };
        self.target = Some(target);
        Ok(self.target.as_ref().unwrap())
    }

    pub fn drop_target(&mut self) {
        self.icon_cache.clear();
        self.target = None;
    }

    fn get_or_load_icon(
        &mut self,
        rt: &ID2D1HwndRenderTarget,
        app_id: &str,
        icons_dir: &Path,
        launch_path: Option<&Path>,
    ) -> Option<ID2D1Bitmap> {
        let cached_png = icons_dir.join(format!("{app_id}.png"));
        let key = if cached_png.exists() {
            format!("png:{}", cached_png.to_string_lossy().to_ascii_lowercase())
        } else if let Some(p) = launch_path {
            format!("exe:{}", p.to_string_lossy().to_ascii_lowercase())
        } else {
            return None;
        };
        if let Some(cached) = self.icon_cache.get(&key) {
            return cached.clone();
        }
        let extracted: Option<ExtractedIcon> = if cached_png.exists() {
            decode_png_icon(&cached_png)
        } else {
            launch_path.and_then(|p| extract_file_icon(p, 64))
        };
        let bitmap = extracted.and_then(|icon| {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            unsafe {
                rt.CreateBitmap(
                    D2D_SIZE_U {
                        width: icon.width,
                        height: icon.height,
                    },
                    Some(icon.bgra.as_ptr().cast()),
                    icon.width * 4,
                    &props,
                )
                .ok()
            }
        });
        self.icon_cache.insert(key, bitmap.clone());
        bitmap
    }

    pub fn render(&mut self, hwnd: HWND, width_px: u32, height_px: u32, dpi: f32, state: &RenderState<'_>) {
        let Ok(rt) = self.ensure_target(hwnd, width_px, height_px, dpi) else {
            return;
        };
        let rt = rt.clone();
        let t = state.theme;
        let lay = state.layout;

        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&t.bg_window));

            let brush = rt.CreateSolidColorBrush(&t.text_primary, None).ok();
            let Some(brush) = brush else {
                let _ = rt.EndDraw(None, None);
                return;
            };

            // Sidebar & Caption chrome.
            self.fill_rect(&rt, &brush, lay.sidebar_rect, t.bg_sidebar);
            self.fill_rect(&rt, &brush, lay.caption_rect, t.bg_sidebar);

            // Hairlines.
            self.fill_rect(
                &rt,
                &brush,
                Rect::new(lay.sidebar_rect.right(), lay.caption_rect.bottom(), 1.0, lay.sidebar_rect.h),
                t.border_hairline,
            );
            self.fill_rect(
                &rt,
                &brush,
                Rect::new(0.0, lay.caption_rect.bottom() - 1.0, lay.width, 1.0),
                t.border_hairline,
            );

            // App brand icon (2x2 mini tiles) + Title in caption bar.
            self.fill_round_rect(&rt, &brush, Rect::new(14.0, 10.0, 20.0, 20.0), 5.0, t.accent);
            self.fill_round_rect(&rt, &brush, Rect::new(18.0, 14.0, 5.0, 5.0), 1.2, t.text_on_accent);
            self.fill_round_rect(&rt, &brush, Rect::new(25.0, 14.0, 5.0, 5.0), 1.2, argb_to_color_f(0xFF7D_D3FC));
            self.fill_round_rect(&rt, &brush, Rect::new(18.0, 21.0, 5.0, 5.0), 1.2, t.text_on_accent);
            self.fill_round_rect(&rt, &brush, Rect::new(25.0, 21.0, 5.0, 5.0), 1.2, t.text_on_accent);
            self.draw_text(
                &rt,
                &brush,
                "Rust App Manager",
                &self.fmt_caption,
                Rect::new(42.0, 0.0, 220.0, lay.caption_rect.h),
                t.text_primary,
            );

            // Caption buttons.
            self.draw_caption_buttons(&rt, &brush, lay, t, state.hover, state.is_maximized);

            // Sidebar nav items.
            for &(view, rect) in &lay.nav_items {
                let is_active = view == state.active_view;
                let is_hover = state.hover == HitTarget::Nav(view);
                if is_active {
                    self.fill_round_rect(&rt, &brush, rect, 6.0, t.nav_active);
                    self.fill_round_rect(
                        &rt,
                        &brush,
                        Rect::new(rect.x + 2.0, rect.y + 9.0, 3.0, rect.h - 18.0),
                        1.5,
                        t.accent,
                    );
                } else if is_hover {
                    self.fill_round_rect(&rt, &brush, rect, 6.0, t.nav_hover);
                }

                let label = match view {
                    NavView::AllApps => "All Apps",
                    NavView::Installed => "Installed",
                    NavView::Updates => "Updates",
                    NavView::Discover => "Discover",
                    NavView::Drivers => "Drivers",
                    NavView::Settings => "Settings",
                };
                self.draw_text(
                    &rt,
                    &brush,
                    label,
                    &self.fmt_nav,
                    Rect::new(rect.x + 14.0, rect.y, rect.w - 44.0, rect.h),
                    if is_active { t.text_primary } else { t.text_secondary },
                );

                if view == NavView::Updates && state.updates_count > 0 {
                    let pill = Rect::new(rect.right() - 34.0, rect.y + 8.5, 24.0, 19.0);
                    self.fill_round_rect(&rt, &brush, pill, 9.5, t.accent);
                    self.draw_text(
                        &rt,
                        &brush,
                        &state.updates_count.to_string(),
                        &self.fmt_small,
                        pill,
                        t.text_on_accent,
                    );
                } else if view == NavView::Drivers && !state.driver_updates.is_empty() {
                    let pill = Rect::new(rect.right() - 34.0, rect.y + 8.5, 24.0, 19.0);
                    self.fill_round_rect(&rt, &brush, pill, 9.5, t.accent);
                    self.draw_text(
                        &rt,
                        &brush,
                        &state.driver_updates.len().to_string(),
                        &self.fmt_small,
                        pill,
                        t.text_on_accent,
                    );
                }
            }

            // Header bar.
            let view_title = match state.active_view {
                NavView::AllApps => "All Apps",
                NavView::Installed => "Installed",
                NavView::Updates => "Updates",
                NavView::Discover => "Discover",
                NavView::Drivers => "Drivers",
                NavView::Settings => "Settings",
            };
            self.draw_text(
                &rt,
                &brush,
                view_title,
                &self.fmt_title,
                Rect::new(lay.header_rect.x + CONTENT_PAD_X, lay.header_rect.y, 180.0, lay.header_rect.h),
                t.text_primary,
            );

            if state.active_view != NavView::Settings {
                // Search box.
                self.fill_round_rect(&rt, &brush, lay.search_box, 6.0, t.bg_input);
                self.stroke_round_rect(
                    &rt,
                    &brush,
                    lay.search_box,
                    6.0,
                    if state.search_focused { t.accent } else { t.border_card },
                    if state.search_focused { 1.5 } else { 1.0 },
                );
                let placeholder = if state.active_view == NavView::Discover {
                    "Search winget (Enter)..."
                } else {
                    "Filter apps (Ctrl+F)..."
                };
                let (s_text, s_color) = if state.search_query.is_empty() {
                    (placeholder, t.text_muted)
                } else {
                    (state.search_query, t.text_primary)
                };
                self.draw_text(
                    &rt,
                    &brush,
                    s_text,
                    &self.fmt_body,
                    Rect::new(lay.search_box.x + 10.0, lay.search_box.y, lay.search_box.w - 20.0, lay.search_box.h),
                    s_color,
                );

                if let Some(add_rect) = lay.btn_add_repo {
                    if state.active_view == NavView::Drivers {
                        let bg = if state.hover == HitTarget::DriversCheckOnline {
                            t.accent_hover
                        } else {
                            t.accent
                        };
                        let lbl = if state.drivers_scanning { "Scanning..." } else { "Check Online" };
                        self.draw_button(&rt, &brush, add_rect, lbl, bg, t.text_on_accent, None);
                    } else {
                        let bg = if state.hover == HitTarget::AddRepo {
                            t.button_secondary_hover
                        } else {
                            t.button_secondary
                        };
                        self.draw_button(&rt, &brush, add_rect, "+ GitHub Repo", bg, t.text_primary, Some(t.border_card));
                    }
                }

                if let Some(upd_rect) = lay.btn_update_all {
                    let bg = if state.hover == HitTarget::UpdateAll {
                        t.accent_hover
                    } else {
                        t.accent
                    };
                    self.draw_button(&rt, &brush, upd_rect, "Update All", bg, t.text_on_accent, None);
                }

                let ref_bg = if state.hover == HitTarget::Refresh {
                    t.button_secondary_hover
                } else {
                    t.button_secondary
                };
                let ref_label = if state.is_refreshing { "Checking..." } else { "Refresh" };
                self.draw_button(&rt, &brush, lay.btn_refresh, ref_label, ref_bg, t.text_primary, Some(t.border_card));
            }

            // Content area (clipped).
            let c_rect = lay.content_rect;
            rt.PushAxisAlignedClip(&to_d2d_rect(c_rect), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            if state.active_view == NavView::Settings {
                self.draw_settings(&rt, &brush, c_rect, t, state);
            } else if state.active_view == NavView::Drivers {
                self.draw_drivers_view(&rt, &brush, c_rect, t, state);
            } else {
                let mut y_offset = 0.0f32;
                if let Some(msg) = state.banner_message {
                    let banner = Rect::new(
                        c_rect.x + CONTENT_PAD_X,
                        c_rect.y + 4.0 - state.scroll_y,
                        c_rect.w - CONTENT_PAD_X * 2.0 - 8.0,
                        32.0,
                    );
                    self.fill_round_rect(&rt, &brush, banner, 6.0, t.accent_soft);
                    self.draw_text(
                        &rt,
                        &brush,
                        msg,
                        &self.fmt_body,
                        Rect::new(banner.x + 12.0, banner.y, banner.w - 24.0, banner.h),
                        t.text_primary,
                    );
                    y_offset = 40.0;
                }

                if state.visible_items.is_empty()
                    && (state.active_view != NavView::Discover || state.winget_search_results.is_empty())
                {
                    let empty_msg = match state.active_view {
                        NavView::Updates => "All managed apps are up to date.",
                        NavView::Installed => "No managed apps detected yet.",
                        NavView::Discover => {
                            if state.winget_searching {
                                "Searching winget..."
                            } else {
                                "All catalog apps are installed. Type a query above and press Enter to search winget."
                            }
                        }
                        _ => "No apps match the current filter.",
                    };
                    self.draw_text(
                        &rt,
                        &brush,
                        empty_msg,
                        &self.fmt_body,
                        Rect::new(c_rect.x + CONTENT_PAD_X, c_rect.y + 48.0 + y_offset, c_rect.w - 44.0, 32.0),
                        t.text_secondary,
                    );
                }

                for (i, item) in state.visible_items.iter().enumerate() {
                    let mut card = card_rect(c_rect, i, state.scroll_y - y_offset);
                    if card.bottom() < c_rect.y || card.y > c_rect.bottom() {
                        continue;
                    }
                    card.y = card.y.round();
                    let icon_bmp = self.get_or_load_icon(
                        &rt,
                        &item.catalog.id,
                        state.icons_dir,
                        item.launch_path.as_deref(),
                    );
                    self.draw_app_card(
                        &rt,
                        &brush,
                        card,
                        i,
                        item,
                        icon_bmp.as_ref(),
                        t,
                        state.hover,
                        state.anim_phase,
                    );
                }

                if state.active_view == NavView::Discover {
                    let section_y = c_rect.y
                        + 18.0
                        + y_offset
                        + (state.visible_items.len() as f32) * (crate::ui::layout::CARD_H + crate::ui::layout::CARD_GAP)
                        - state.scroll_y;
                    self.draw_winget_discover_section(&rt, &brush, c_rect, section_y, t, state);
                }

                // Scrollbar indicator.
                if state.max_scroll > 1.0 && c_rect.h > 40.0 {
                    let track_h = c_rect.h - 16.0;
                    let thumb_h = ((c_rect.h / (c_rect.h + state.max_scroll)) * track_h).clamp(28.0, track_h);
                    let frac = (state.scroll_y / state.max_scroll).clamp(0.0, 1.0);
                    let thumb_y = c_rect.y + 8.0 + frac * (track_h - thumb_h);
                    self.fill_round_rect(
                        &rt,
                        &brush,
                        Rect::new(c_rect.right() - 7.0, thumb_y, 4.0, thumb_h),
                        2.0,
                        t.scrollbar_thumb,
                    );
                }
            }

            rt.PopAxisAlignedClip();

            // Bottom job status & log drawer.
            if let Some(d_rect) = lay.drawer_rect {
                self.draw_job_drawer(&rt, &brush, lay, d_rect, t, state);
            }

            let hr = rt.EndDraw(None, None);
            if hr.is_err() {
                self.icon_cache.clear();
                self.target = None;
            }
        }
    }

    fn draw_caption_buttons(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        lay: &AppLayout,
        t: &ThemeTokens,
        hover: HitTarget,
        is_maximized: bool,
    ) {
        if hover == HitTarget::CaptionMin {
            self.fill_rect(rt, brush, lay.btn_min, t.nav_hover);
        }
        if hover == HitTarget::CaptionMax {
            self.fill_rect(rt, brush, lay.btn_max, t.nav_hover);
        }
        if hover == HitTarget::CaptionClose {
            self.fill_rect(rt, brush, lay.btn_close, t.close_hover);
        }

        // Minimize glyph.
        let mx = lay.btn_min.x + lay.btn_min.w / 2.0;
        let my = lay.btn_min.y + lay.btn_min.h / 2.0;
        self.fill_rect(rt, brush, Rect::new(mx - 5.0, my, 10.0, 1.0), t.text_primary);

        // Maximize / restore glyph.
        let xx = lay.btn_max.x + lay.btn_max.w / 2.0;
        let xy = lay.btn_max.y + lay.btn_max.h / 2.0;
        if is_maximized {
            self.stroke_rect(rt, brush, Rect::new(xx - 3.0, xy - 5.0, 8.0, 8.0), t.text_primary, 1.0);
            self.fill_rect(rt, brush, Rect::new(xx - 5.0, xy - 3.0, 8.0, 8.0), t.bg_sidebar);
            self.stroke_rect(rt, brush, Rect::new(xx - 5.0, xy - 3.0, 8.0, 8.0), t.text_primary, 1.0);
        } else {
            self.stroke_rect(rt, brush, Rect::new(xx - 5.0, xy - 5.0, 10.0, 10.0), t.text_primary, 1.0);
        }

        // Close X glyph.
        let cx = lay.btn_close.x + lay.btn_close.w / 2.0;
        let cy = lay.btn_close.y + lay.btn_close.h / 2.0;
        let x_col = if hover == HitTarget::CaptionClose {
            t.text_on_accent
        } else {
            t.text_primary
        };
        unsafe {
            brush.SetColor(&x_col);
            rt.DrawLine(
                Vector2 { X: cx - 5.0, Y: cy - 5.0 },
                Vector2 { X: cx + 5.0, Y: cy + 5.0 },
                brush,
                1.2,
                None,
            );
            rt.DrawLine(
                Vector2 { X: cx + 5.0, Y: cy - 5.0 },
                Vector2 { X: cx - 5.0, Y: cy + 5.0 },
                brush,
                1.2,
                None,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_app_card(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        card: Rect,
        index: usize,
        item: &AppItem,
        icon_bmp: Option<&ID2D1Bitmap>,
        t: &ThemeTokens,
        hover: HitTarget,
        anim_phase: f32,
    ) {
        let is_hover = hover == HitTarget::CardPrimary(index) || hover == HitTarget::CardOverflow(index);
        self.fill_round_rect(
            rt,
            brush,
            card,
            8.0,
            if is_hover { t.bg_card_hover } else { t.bg_card },
        );
        self.stroke_round_rect(rt, brush, card, 8.0, t.border_card, 1.0);

        // App icon (real extracted exe/lnk icon when installed, else crisp brand/monogram badge).
        let badge_rect = Rect::new(card.x + 16.0, card.y + 17.0, 48.0, 48.0);
        if let Some(bmp) = icon_bmp {
            unsafe {
                rt.DrawBitmap(
                    bmp,
                    Some(&to_d2d_rect(badge_rect)),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        } else if item.catalog.id.eq_ignore_ascii_case("rust-app-manager") {
            self.fill_round_rect(rt, brush, badge_rect, 11.0, t.accent);
            self.fill_round_rect(rt, brush, Rect::new(badge_rect.x + 11.0, badge_rect.y + 11.0, 11.0, 11.0), 2.5, t.text_on_accent);
            self.fill_round_rect(rt, brush, Rect::new(badge_rect.x + 26.0, badge_rect.y + 11.0, 11.0, 11.0), 2.5, argb_to_color_f(0xFF7D_D3FC));
            self.fill_round_rect(rt, brush, Rect::new(badge_rect.x + 11.0, badge_rect.y + 26.0, 11.0, 11.0), 2.5, t.text_on_accent);
            self.fill_round_rect(rt, brush, Rect::new(badge_rect.x + 26.0, badge_rect.y + 26.0, 11.0, 11.0), 2.5, t.text_on_accent);
        } else {
            let badge_color = argb_to_color_f(item.catalog.accent_argb(t.accent_argb));
            self.fill_round_rect(rt, brush, badge_rect, 11.0, badge_color);
            self.draw_text(
                rt,
                brush,
                &item.catalog.effective_badge(),
                &self.fmt_badge,
                badge_rect,
                t.text_on_accent,
            );
        }

        let (primary_rect, overflow_rect) = card_action_rects(card);
        let text_x = badge_rect.right() + 16.0;
        let text_w = (primary_rect.x - text_x - 16.0).max(120.0);

        // Title line + source/category pills positioned via exact DirectWrite width metrics.
        let title_w = self
            .measure_text_width(&item.catalog.name, &self.fmt_card_title)
            .min(text_w);
        let title_rect = Rect::new(text_x, card.y + 14.0, title_w + 4.0, 22.0);
        self.draw_text(rt, brush, &item.catalog.name, &self.fmt_card_title, title_rect, t.text_primary);

        let source_label = match item.catalog.source {
            AppSource::GithubRelease(_) => "GitHub",
            AppSource::Winget(_) => "winget",
        };
        let src_w = (self.measure_text_width(source_label, &self.fmt_small) + 14.0).max(46.0);
        let src_pill = Rect::new(text_x + title_w + 10.0, card.y + 15.0, src_w, 18.0);
        if src_pill.right() < primary_rect.x - 10.0 {
            self.fill_round_rect(rt, brush, src_pill, 4.0, t.bg_pill);
            self.draw_text(rt, brush, source_label, &self.fmt_small, src_pill, t.text_secondary);

            let cat_w = (self.measure_text_width(&item.catalog.category, &self.fmt_small) + 14.0).max(52.0);
            let cat_pill = Rect::new(src_pill.right() + 6.0, card.y + 15.0, cat_w, 18.0);
            if cat_pill.right() < primary_rect.x - 10.0 {
                self.fill_round_rect(rt, brush, cat_pill, 4.0, t.bg_pill);
                self.draw_text(rt, brush, &item.catalog.category, &self.fmt_small, cat_pill, t.text_muted);

                let grade = compute_app_grade(item);
                let grade_pill = Rect::new(cat_pill.right() + 6.0, card.y + 15.0, 28.0, 18.0);
                if grade_pill.right() < primary_rect.x - 10.0 {
                    let gc = argb_to_color_f(grade.color_argb);
                    self.fill_round_rect(rt, brush, grade_pill, 4.0, gc);
                    self.draw_text(rt, brush, grade.letter, &self.fmt_small, grade_pill, t.text_on_accent);
                }
            }
        }

        // Tagline / description.
        let desc = if !item.catalog.tagline.is_empty() {
            item.catalog.tagline.as_str()
        } else {
            item.catalog.description.as_str()
        };
        self.draw_text(
            rt,
            brush,
            desc,
            &self.fmt_body,
            Rect::new(text_x, card.y + 36.0, text_w, 20.0),
            t.text_secondary,
        );

        // Status / version line.
        let (status_text, status_color) = match &item.status {
            AppStatus::Unknown => ("Checking status...".to_string(), t.text_muted),
            AppStatus::NotInstalled => {
                if let Some(rel) = &item.latest_release {
                    (format!("Not installed  ·  Latest {}", rel.tag_name), t.text_muted)
                } else {
                    ("Not installed".to_string(), t.text_muted)
                }
            }
            AppStatus::Installed {
                version: Some(v), ..
            } => (format!("Installed  ·  {v}"), t.success),
            AppStatus::Installed {
                version: None,
                fallback_exe_only: true,
            } => ("Installed (unknown version)".to_string(), t.warning),
            AppStatus::Installed { version: None, .. } => ("Installed".to_string(), t.success),
            AppStatus::UpdateAvailable {
                installed,
                available,
            } => (format!("Update available  ·  {installed} → {available}"), t.accent),
            AppStatus::Queued { action } => (format!("Queued ({})", action.verb_gerund()), t.warning),
            AppStatus::Running { label, .. } => (label.clone(), t.accent),
            AppStatus::Failed { message } => (format!("Error: {message}"), t.danger),
        };
        self.draw_text(
            rt,
            brush,
            &status_text,
            &self.fmt_body,
            Rect::new(text_x, card.y + 56.0, text_w, 18.0),
            status_color,
        );

        // Progress bar inside card when running.
        if let AppStatus::Running { progress, .. } = &item.status {
            let bar = Rect::new(primary_rect.x, primary_rect.y + 12.0, primary_rect.w, 8.0);
            self.fill_round_rect(rt, brush, bar, 4.0, t.bg_pill);
            match progress {
                Some(frac) => {
                    let w = (bar.w * frac.clamp(0.05, 1.0)).max(6.0);
                    self.fill_round_rect(rt, brush, Rect::new(bar.x, bar.y, w, bar.h), 4.0, t.accent);
                }
                None => {
                    let seg_w = bar.w * 0.35;
                    let offset = (anim_phase.sin() * 0.5 + 0.5) * (bar.w - seg_w);
                    self.fill_round_rect(rt, brush, Rect::new(bar.x + offset, bar.y, seg_w, bar.h), 4.0, t.accent);
                }
            }
        } else {
            let (btn_label, btn_bg, btn_fg, border) = match &item.status {
                AppStatus::UpdateAvailable { .. } => (
                    "Update",
                    if hover == HitTarget::CardPrimary(index) { t.accent_hover } else { t.accent },
                    t.text_on_accent,
                    None,
                ),
                AppStatus::Installed { .. } => (
                    "Open",
                    if hover == HitTarget::CardPrimary(index) { t.button_secondary_hover } else { t.button_secondary },
                    t.text_primary,
                    Some(t.border_card),
                ),
                AppStatus::Queued { .. } => ("Queued", t.bg_pill, t.text_muted, Some(t.border_card)),
                _ => (
                    "Install",
                    if hover == HitTarget::CardPrimary(index) { t.accent_hover } else { t.accent },
                    t.text_on_accent,
                    None,
                ),
            };
            self.draw_button(rt, brush, primary_rect, btn_label, btn_bg, btn_fg, border);
        }

        // Overflow menu button.
        let ov_bg = if hover == HitTarget::CardOverflow(index) {
            t.button_secondary_hover
        } else {
            argb_to_color_f(0x0000_0000)
        };
        self.draw_button(rt, brush, overflow_rect, "⋯", ov_bg, t.text_secondary, None);
    }

    fn draw_winget_discover_section(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        c_rect: Rect,
        start_y: f32,
        t: &ThemeTokens,
        state: &RenderState<'_>,
    ) {
        let x = c_rect.x + CONTENT_PAD_X;
        let w = (c_rect.w - CONTENT_PAD_X * 2.0 - 8.0).max(200.0);

        let header = if state.winget_searching {
            "winget search results (searching...)"
        } else if let Some(err) = state.winget_search_error {
            err
        } else if !state.winget_search_results.is_empty() {
            "winget search results (click Install to add & install)"
        } else {
            "Tip: Type a package name above and press Enter to search winget, or click + GitHub Repo."
        };
        self.draw_text(rt, brush, header, &self.fmt_caption, Rect::new(x, start_y, w, 24.0), t.text_secondary);

        for (idx, pkg) in state.winget_search_results.iter().enumerate() {
            let row = Rect::new(x, start_y + 30.0 + (idx as f32) * 58.0, w, 50.0);
            if row.bottom() < c_rect.y || row.y > c_rect.bottom() {
                continue;
            }
            self.fill_round_rect(rt, brush, row, 7.0, t.bg_card);
            self.stroke_round_rect(rt, brush, row, 7.0, t.border_card, 1.0);

            let btn = Rect::new(row.right() - 96.0, row.y + 10.0, 82.0, 30.0);
            self.draw_text(
                rt,
                brush,
                &pkg.name,
                &self.fmt_card_title,
                Rect::new(row.x + 14.0, row.y + 6.0, (btn.x - row.x - 24.0).max(80.0), 20.0),
                t.text_primary,
            );
            self.draw_text(
                rt,
                brush,
                &format!("{}  ·  v{}", pkg.id, pkg.version),
                &self.fmt_body,
                Rect::new(row.x + 14.0, row.y + 26.0, (btn.x - row.x - 24.0).max(80.0), 18.0),
                t.text_muted,
            );
            let bg = if state.hover == HitTarget::WingetSearchRowInstall(idx) {
                t.accent_hover
            } else {
                t.accent
            };
            self.draw_button(rt, brush, btn, "Install", bg, t.text_on_accent, None);
        }
    }

    fn draw_drivers_view(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        c_rect: Rect,
        t: &ThemeTokens,
        state: &RenderState<'_>,
    ) {
        let x = c_rect.x + CONTENT_PAD_X;
        let w = (c_rect.w - CONTENT_PAD_X * 2.0 - 8.0).max(240.0);
        let mut y = c_rect.y + 8.0 - state.scroll_y;

        let header = if state.drivers_scanning {
            "Scanning Windows Update for driver updates..."
        } else if let Some(err) = state.drivers_error {
            err
        } else if state.driver_updates.is_empty() {
            "Available Driver Updates (up to date — click Check Online to query Microsoft Update)"
        } else {
            "Available Driver Updates (Windows Update — requires admin UAC to install)"
        };
        if y + 24.0 >= c_rect.y && y <= c_rect.bottom() {
            self.draw_text(rt, brush, header, &self.fmt_caption, Rect::new(x, y, w, 24.0), t.text_secondary);
        }
        y += 30.0;

        for (i, drv) in state.driver_updates.iter().enumerate() {
            let card = Rect::new(x, y, w, 74.0);
            if card.bottom() >= c_rect.y && card.y <= c_rect.bottom() {
                self.fill_round_rect(rt, brush, card, 8.0, t.bg_card);
                self.stroke_round_rect(rt, brush, card, 8.0, t.border_card, 1.0);

                let badge_rect = Rect::new(card.x + 14.0, card.y + 13.0, 48.0, 48.0);
                self.fill_round_rect(rt, brush, badge_rect, 11.0, argb_to_color_f(drv.badge_accent_argb()));
                self.draw_text(rt, brush, drv.short_badge(), &self.fmt_btn, badge_rect, t.text_on_accent);

                let btn = Rect::new(card.right() - 106.0, card.y + 21.0, 90.0, 32.0);
                let text_x = badge_rect.right() + 14.0;
                let text_w = (btn.x - text_x - 14.0).max(120.0);

                self.draw_text(rt, brush, &drv.title, &self.fmt_card_title, Rect::new(text_x, card.y + 14.0, text_w, 22.0), t.text_primary);
                let meta = format!(
                    "{}  ·  {}{}",
                    if drv.provider.is_empty() { "Windows Update" } else { drv.provider.as_str() },
                    drv.driver_class,
                    if drv.ver_date.is_empty() { String::new() } else { format!("  ·  {}", drv.ver_date) }
                );
                self.draw_text(rt, brush, &meta, &self.fmt_body, Rect::new(text_x, card.y + 38.0, text_w, 20.0), t.text_secondary);

                let is_installing = state.drivers_installing_id == Some(drv.update_id.as_str());
                let (lbl, bg, fg) = if is_installing {
                    ("Installing...", t.bg_pill, t.text_muted)
                } else {
                    (
                        "Install",
                        if state.hover == HitTarget::DriverInstall(i) { t.accent_hover } else { t.accent },
                        t.text_on_accent,
                    )
                };
                self.draw_button(rt, brush, btn, lbl, bg, fg, None);
            }
            y += 84.0;
        }

        y += 14.0;
        if y + 24.0 >= c_rect.y && y <= c_rect.bottom() {
            self.draw_text(
                rt,
                brush,
                &format!("Installed Hardware Drivers ({})", state.installed_drivers.len()),
                &self.fmt_caption,
                Rect::new(x, y, w, 24.0),
                t.text_secondary,
            );
        }
        y += 30.0;

        for drv in state.installed_drivers {
            let row = Rect::new(x, y, w, 46.0);
            if row.bottom() >= c_rect.y && row.y <= c_rect.bottom() {
                self.fill_round_rect(rt, brush, row, 7.0, t.bg_card);
                self.stroke_round_rect(rt, brush, row, 7.0, t.border_card, 1.0);
                let ver_text = if drv.driver_date.is_empty() {
                    drv.driver_version.clone()
                } else {
                    format!("{}  ·  {}", drv.driver_version, drv.driver_date)
                };
                let name_w = (w - 230.0).max(120.0);
                self.draw_text(rt, brush, &drv.device_name, &self.fmt_card_title, Rect::new(row.x + 14.0, row.y + 6.0, name_w, 18.0), t.text_primary);
                self.draw_text(
                    rt,
                    brush,
                    &format!("{}  ·  {}", drv.device_class, drv.manufacturer),
                    &self.fmt_body,
                    Rect::new(row.x + 14.0, row.y + 24.0, name_w, 16.0),
                    t.text_muted,
                );
                self.draw_text(rt, brush, &ver_text, &self.fmt_body, Rect::new(row.right() - 205.0, row.y, 191.0, 46.0), t.text_secondary);
            }
            y += 52.0;
        }
    }

    fn draw_settings(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        c_rect: Rect,
        t: &ThemeTokens,
        state: &RenderState<'_>,
    ) {
        let x = c_rect.x + CONTENT_PAD_X;
        let w = (c_rect.w - CONTENT_PAD_X * 2.0 - 8.0).max(320.0);
        let mut y = c_rect.y + 12.0;

        // Catalog URL card.
        let r1 = Rect::new(x, y, w, 92.0);
        self.fill_round_rect(rt, brush, r1, 8.0, t.bg_card);
        self.stroke_round_rect(rt, brush, r1, 8.0, t.border_card, 1.0);
        self.draw_text(rt, brush, "GitHub Catalog URL (catalog.json)", &self.fmt_card_title, Rect::new(x + 16.0, y + 12.0, w - 32.0, 22.0), t.text_primary);
        self.draw_text(rt, brush, &state.config.catalog_url, &self.fmt_body, Rect::new(x + 16.0, y + 36.0, w - 230.0, 20.0), t.text_secondary);
        let edit_btn = Rect::new(r1.right() - 186.0, y + 48.0, 82.0, 30.0);
        let reset_btn = Rect::new(r1.right() - 96.0, y + 48.0, 80.0, 30.0);
        self.draw_button(
            rt,
            brush,
            edit_btn,
            "Change",
            if state.hover == HitTarget::SettingsCatalogEdit { t.accent_hover } else { t.accent },
            t.text_on_accent,
            None,
        );
        self.draw_button(
            rt,
            brush,
            reset_btn,
            "Reset",
            if state.hover == HitTarget::SettingsCatalogReset { t.button_secondary_hover } else { t.button_secondary },
            t.text_primary,
            Some(t.border_card),
        );
        y += 104.0;

        // Preferences card.
        let rows = [
            (
                "Check for updates on launch",
                if state.config.check_updates_on_launch { "On" } else { "Off" },
                HitTarget::SettingsToggleAutoCheck,
            ),
            (
                "Minimize to system tray on close",
                if state.config.minimize_to_tray { "On" } else { "Off" },
                HitTarget::SettingsToggleTray,
            ),
            (
                "Theme",
                state.config.theme.label(),
                HitTarget::SettingsCycleTheme,
            ),
        ];
        for (label, value, target) in rows {
            let r = Rect::new(x, y, w, 54.0);
            self.fill_round_rect(rt, brush, r, 8.0, t.bg_card);
            self.stroke_round_rect(rt, brush, r, 8.0, t.border_card, 1.0);
            self.draw_text(rt, brush, label, &self.fmt_nav, Rect::new(x + 16.0, y, w - 150.0, 54.0), t.text_primary);
            let btn = Rect::new(r.right() - 110.0, y + 12.0, 94.0, 30.0);
            let is_on = value == "On";
            let bg = if is_on {
                t.accent
            } else if state.hover == target {
                t.button_secondary_hover
            } else {
                t.button_secondary
            };
            let fg = if is_on { t.text_on_accent } else { t.text_primary };
            self.draw_button(rt, brush, btn, value, bg, fg, if is_on { None } else { Some(t.border_card) });
            y += 64.0;
        }

        // System info / winget card.
        let info_r = Rect::new(x, y, w, 74.0);
        self.fill_round_rect(rt, brush, info_r, 8.0, t.bg_card);
        self.stroke_round_rect(rt, brush, info_r, 8.0, t.border_card, 1.0);
        let wg_status = match state.winget_version {
            Some(v) => format!("winget detected: {v}  (scoped to --source winget)"),
            None => "winget not found on PATH (GitHub apps still work normally)".to_string(),
        };
        self.draw_text(rt, brush, &wg_status, &self.fmt_card_title, Rect::new(x + 16.0, y + 14.0, w - 180.0, 22.0), t.text_primary);
        self.draw_text(rt, brush, state.data_dir_str, &self.fmt_body, Rect::new(x + 16.0, y + 40.0, w - 180.0, 20.0), t.text_muted);
        let open_btn = Rect::new(info_r.right() - 134.0, y + 22.0, 118.0, 30.0);
        self.draw_button(
            rt,
            brush,
            open_btn,
            "Open Data Folder",
            if state.hover == HitTarget::SettingsOpenDataFolder { t.button_secondary_hover } else { t.button_secondary },
            t.text_primary,
            Some(t.border_card),
        );
    }

    fn draw_job_drawer(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        lay: &AppLayout,
        d_rect: Rect,
        t: &ThemeTokens,
        state: &RenderState<'_>,
    ) {
        self.fill_rect(rt, brush, d_rect, t.bg_drawer);
        self.fill_rect(rt, brush, Rect::new(d_rect.x, d_rect.y, d_rect.w, 1.0), t.border_hairline);

        let status_label = if let Some(active) = &state.queue.active {
            let extra = if state.queue.pending_len() > 0 {
                format!(" (+{} queued)", state.queue.pending_len())
            } else {
                String::new()
            };
            let phase = state
                .active_progress
                .as_ref()
                .map(|(l, _)| l.as_str())
                .unwrap_or("Working...");
            format!("{} {}{}  ·  {phase}", active.kind.verb_gerund(), active.app_name, extra)
        } else if state.queue.pending_len() > 0 {
            format!("{} job(s) paused / queued", state.queue.pending_len())
        } else {
            "Recent activity".to_string()
        };

        self.draw_text(
            rt,
            brush,
            &status_label,
            &self.fmt_caption,
            Rect::new(16.0, d_rect.y + 8.0, (d_rect.w - 380.0).max(160.0), 30.0),
            t.text_primary,
        );

        // Progress bar in drawer.
        let bar = Rect::new((d_rect.w - 350.0).max(200.0), d_rect.y + 19.0, 150.0, 8.0);
        if state.queue.active.is_some() && bar.right() < d_rect.w - 190.0 {
            self.fill_round_rect(rt, brush, bar, 4.0, t.bg_pill);
            match state.active_progress.as_ref().and_then(|(_, p)| *p) {
                Some(frac) => {
                    let w = (bar.w * frac.clamp(0.04, 1.0)).max(6.0);
                    self.fill_round_rect(rt, brush, Rect::new(bar.x, bar.y, w, bar.h), 4.0, t.accent);
                }
                None => {
                    let seg = bar.w * 0.35;
                    let off = (state.anim_phase.sin() * 0.5 + 0.5) * (bar.w - seg);
                    self.fill_round_rect(rt, brush, Rect::new(bar.x + off, bar.y, seg, bar.h), 4.0, t.accent);
                }
            }
        }

        if let Some(cancel_rect) = lay.drawer_cancel {
            if state.queue.active.is_some() || state.queue.pending_len() > 0 {
                let bg = if state.hover == HitTarget::DrawerCancel {
                    t.button_secondary_hover
                } else {
                    t.button_secondary
                };
                self.draw_button(rt, brush, cancel_rect, "Cancel", bg, t.text_primary, Some(t.border_card));
            }
        }
        if let Some(log_btn) = lay.drawer_log_toggle {
            let label = if state.log_expanded { "Log ▾" } else { "Log ▴" };
            let bg = if state.hover == HitTarget::DrawerLogToggle {
                t.button_secondary_hover
            } else {
                t.button_secondary
            };
            self.draw_button(rt, brush, log_btn, label, bg, t.text_primary, Some(t.border_card));
        }

        if let Some(log_rect) = lay.log_rect {
            self.fill_round_rect(rt, brush, log_rect, 6.0, t.bg_log);
            self.stroke_round_rect(rt, brush, log_rect, 6.0, t.border_hairline, 1.0);
            let line_h = 16.0;
            let max_lines = ((log_rect.h - 12.0) / line_h).max(1.0) as usize;
            let start = state.logs.len().saturating_sub(max_lines);
            for (idx, line) in state.logs[start..].iter().enumerate() {
                let y = log_rect.y + 6.0 + (idx as f32) * line_h;
                self.draw_text(
                    rt,
                    brush,
                    line,
                    &self.fmt_mono,
                    Rect::new(log_rect.x + 10.0, y, log_rect.w - 20.0, line_h),
                    t.text_secondary,
                );
            }
        }
    }

    fn draw_button(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        rect: Rect,
        label: &str,
        bg: D2D1_COLOR_F,
        fg: D2D1_COLOR_F,
        border: Option<D2D1_COLOR_F>,
    ) {
        self.fill_round_rect(rt, brush, rect, 6.0, bg);
        if let Some(b) = border {
            self.stroke_round_rect(rt, brush, rect, 6.0, b, 1.0);
        }
        self.draw_text(rt, brush, label, &self.fmt_btn, rect, fg);
    }

    fn fill_rect(&self, rt: &ID2D1HwndRenderTarget, brush: &ID2D1SolidColorBrush, r: Rect, color: D2D1_COLOR_F) {
        unsafe {
            brush.SetColor(&color);
            rt.FillRectangle(&to_d2d_rect(r), brush);
        }
    }

    fn stroke_rect(&self, rt: &ID2D1HwndRenderTarget, brush: &ID2D1SolidColorBrush, r: Rect, color: D2D1_COLOR_F, stroke: f32) {
        unsafe {
            brush.SetColor(&color);
            rt.DrawRectangle(&to_d2d_rect(r), brush, stroke, None);
        }
    }

    fn fill_round_rect(&self, rt: &ID2D1HwndRenderTarget, brush: &ID2D1SolidColorBrush, r: Rect, radius: f32, color: D2D1_COLOR_F) {
        let rr = D2D1_ROUNDED_RECT {
            rect: to_d2d_rect(r),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            brush.SetColor(&color);
            rt.FillRoundedRectangle(&rr, brush);
        }
    }

    fn stroke_round_rect(&self, rt: &ID2D1HwndRenderTarget, brush: &ID2D1SolidColorBrush, r: Rect, radius: f32, color: D2D1_COLOR_F, stroke: f32) {
        let rr = D2D1_ROUNDED_RECT {
            rect: to_d2d_rect(r),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            brush.SetColor(&color);
            rt.DrawRoundedRectangle(&rr, brush, stroke, None);
        }
    }

    fn measure_text_width(&self, text: &str, fmt: &IDWriteTextFormat) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite_factory.CreateTextLayout(&wide, fmt, 1000.0, 40.0) else {
                return text.len() as f32 * 7.5;
            };
            let mut metrics = Default::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                metrics.widthIncludingTrailingWhitespace.ceil()
            } else {
                text.len() as f32 * 7.5
            }
        }
    }

    fn draw_text(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        text: &str,
        fmt: &IDWriteTextFormat,
        r: Rect,
        color: D2D1_COLOR_F,
    ) {
        if text.is_empty() || r.w <= 1.0 || r.h <= 1.0 {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            brush.SetColor(&color);
            rt.DrawText(
                &wide,
                fmt,
                &to_d2d_rect(r),
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

fn to_d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}
