use crate::core::state::NavView;

pub const CAPTION_H: f32 = 40.0;
pub const CAPTION_BTN_W: f32 = 46.0;
pub const SIDEBAR_W: f32 = 204.0;
pub const HEADER_H: f32 = 62.0;
pub const CONTENT_PAD_X: f32 = 22.0;
pub const CARD_H: f32 = 82.0;
pub const CARD_GAP: f32 = 10.0;
pub const DRAWER_COLLAPSED_H: f32 = 46.0;
pub const DRAWER_LOG_H: f32 = 160.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppLayout {
    pub width: f32,
    pub height: f32,
    pub caption_rect: Rect,
    pub btn_min: Rect,
    pub btn_max: Rect,
    pub btn_close: Rect,
    pub sidebar_rect: Rect,
    pub nav_items: Vec<(NavView, Rect)>,
    pub header_rect: Rect,
    pub search_box: Rect,
    pub btn_update_all: Option<Rect>,
    pub btn_refresh: Rect,
    pub btn_add_repo: Option<Rect>,
    pub content_rect: Rect,
    pub drawer_rect: Option<Rect>,
    pub drawer_log_toggle: Option<Rect>,
    pub drawer_cancel: Option<Rect>,
    pub log_rect: Option<Rect>,
}

pub fn compute_layout(
    width: f32,
    height: f32,
    active_view: NavView,
    has_updates: bool,
    show_drawer: bool,
    log_expanded: bool,
) -> AppLayout {
    let btn_close = Rect::new(width - CAPTION_BTN_W, 0.0, CAPTION_BTN_W, CAPTION_H);
    let btn_max = Rect::new(width - CAPTION_BTN_W * 2.0, 0.0, CAPTION_BTN_W, CAPTION_H);
    let btn_min = Rect::new(width - CAPTION_BTN_W * 3.0, 0.0, CAPTION_BTN_W, CAPTION_H);
    let caption_rect = Rect::new(0.0, 0.0, width, CAPTION_H);

    let drawer_h = if show_drawer {
        DRAWER_COLLAPSED_H + if log_expanded { DRAWER_LOG_H } else { 0.0 }
    } else {
        0.0
    };
    let body_bottom = (height - drawer_h).max(CAPTION_H + HEADER_H);
    let sidebar_rect = Rect::new(0.0, CAPTION_H, SIDEBAR_W, body_bottom - CAPTION_H);

    let nav_y0 = CAPTION_H + 14.0;
    let nav_h = 36.0;
    let nav_gap = 4.0;
    let nav_items = vec![
        (NavView::AllApps, Rect::new(10.0, nav_y0, SIDEBAR_W - 20.0, nav_h)),
        (
            NavView::Installed,
            Rect::new(10.0, nav_y0 + (nav_h + nav_gap), SIDEBAR_W - 20.0, nav_h),
        ),
        (
            NavView::Updates,
            Rect::new(
                10.0,
                nav_y0 + (nav_h + nav_gap) * 2.0,
                SIDEBAR_W - 20.0,
                nav_h,
            ),
        ),
        (
            NavView::Discover,
            Rect::new(
                10.0,
                nav_y0 + (nav_h + nav_gap) * 3.0,
                SIDEBAR_W - 20.0,
                nav_h,
            ),
        ),
        (
            NavView::Drivers,
            Rect::new(
                10.0,
                nav_y0 + (nav_h + nav_gap) * 4.0,
                SIDEBAR_W - 20.0,
                nav_h,
            ),
        ),
        (
            NavView::Settings,
            Rect::new(10.0, body_bottom - nav_h - 14.0, SIDEBAR_W - 20.0, nav_h),
        ),
    ];

    let content_x = SIDEBAR_W;
    let content_w = (width - SIDEBAR_W).max(200.0);
    let header_rect = Rect::new(content_x, CAPTION_H, content_w, HEADER_H);

    let mut right_cursor = width - CONTENT_PAD_X;
    let btn_refresh = Rect::new(right_cursor - 84.0, CAPTION_H + 15.0, 84.0, 32.0);
    right_cursor = btn_refresh.x - 8.0;

    let btn_update_all = if has_updates && active_view != NavView::Settings && active_view != NavView::Drivers {
        let r = Rect::new(right_cursor - 104.0, CAPTION_H + 15.0, 104.0, 32.0);
        right_cursor = r.x - 8.0;
        Some(r)
    } else {
        None
    };

    let btn_add_repo = if active_view == NavView::Discover {
        let r = Rect::new(right_cursor - 118.0, CAPTION_H + 15.0, 118.0, 32.0);
        right_cursor = r.x - 8.0;
        Some(r)
    } else if active_view == NavView::Drivers {
        let r = Rect::new(right_cursor - 118.0, CAPTION_H + 15.0, 118.0, 32.0);
        right_cursor = r.x - 8.0;
        Some(r)
    } else {
        None
    };

    let search_w = (right_cursor - (content_x + 190.0)).clamp(120.0, 260.0);
    let search_box = Rect::new(right_cursor - search_w, CAPTION_H + 15.0, search_w, 32.0);

    let content_rect = Rect::new(
        content_x,
        CAPTION_H + HEADER_H,
        content_w,
        (body_bottom - (CAPTION_H + HEADER_H)).max(0.0),
    );

    let (drawer_rect, drawer_log_toggle, drawer_cancel, log_rect) = if show_drawer {
        let d_rect = Rect::new(0.0, body_bottom, width, drawer_h);
        let log_btn = Rect::new(width - 96.0, body_bottom + 9.0, 80.0, 28.0);
        let cancel_btn = Rect::new(log_btn.x - 84.0, body_bottom + 9.0, 76.0, 28.0);
        let l_rect = if log_expanded {
            Some(Rect::new(
                16.0,
                body_bottom + DRAWER_COLLAPSED_H,
                width - 32.0,
                DRAWER_LOG_H - 12.0,
            ))
        } else {
            None
        };
        (Some(d_rect), Some(log_btn), Some(cancel_btn), l_rect)
    } else {
        (None, None, None, None)
    };

    AppLayout {
        width,
        height,
        caption_rect,
        btn_min,
        btn_max,
        btn_close,
        sidebar_rect,
        nav_items,
        header_rect,
        search_box,
        btn_update_all,
        btn_refresh,
        btn_add_repo,
        content_rect,
        drawer_rect,
        drawer_log_toggle,
        drawer_cancel,
        log_rect,
    }
}

pub fn card_rect(content: Rect, index: usize, scroll_y: f32) -> Rect {
    let x = content.x + CONTENT_PAD_X;
    let w = (content.w - CONTENT_PAD_X * 2.0 - 8.0).max(200.0);
    let y = content.y + 8.0 + (index as f32) * (CARD_H + CARD_GAP) - scroll_y;
    Rect::new(x, y, w, CARD_H)
}

pub fn card_action_rects(card: Rect) -> (Rect, Rect) {
    let overflow = Rect::new(card.right() - 44.0, card.y + (card.h - 32.0) / 2.0, 32.0, 32.0);
    let primary = Rect::new(overflow.x - 98.0, card.y + (card.h - 32.0) / 2.0, 90.0, 32.0);
    (primary, overflow)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    None,
    CaptionMin,
    CaptionMax,
    CaptionClose,
    Nav(NavView),
    SearchBox,
    Refresh,
    UpdateAll,
    AddRepo,
    CardPrimary(usize),
    CardOverflow(usize),
    DrawerLogToggle,
    DrawerCancel,
    WingetSearchRowInstall(usize),
    DriversCheckOnline,
    DriverInstall(usize),
    SettingsCatalogEdit,
    SettingsCatalogReset,
    SettingsToggleAutoCheck,
    SettingsToggleTray,
    SettingsCycleTheme,
    SettingsOpenDataFolder,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_buttons_do_not_overlap() {
        let lay = compute_layout(980.0, 680.0, NavView::Discover, true, true, true);
        assert!(lay.btn_min.right() <= lay.btn_max.x + 0.1);
        assert!(lay.btn_max.right() <= lay.btn_close.x + 0.1);
        let upd = lay.btn_update_all.unwrap();
        let add = lay.btn_add_repo.unwrap();
        assert!(add.right() <= upd.x);
        assert!(upd.right() <= lay.btn_refresh.x);
        assert!(lay.search_box.right() <= add.x);
    }

    #[test]
    fn card_actions_stay_inside_card() {
        let lay = compute_layout(980.0, 680.0, NavView::AllApps, false, false, false);
        let c = card_rect(lay.content_rect, 0, 0.0);
        let (primary, overflow) = card_action_rects(c);
        assert!(primary.x > c.x);
        assert!(primary.right() < overflow.x);
        assert!(overflow.right() < c.right());
    }
}
