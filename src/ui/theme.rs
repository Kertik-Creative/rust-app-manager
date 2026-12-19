use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
};
use windows_core::BOOL;

use crate::core::config::ThemeMode;

pub const DEFAULT_WIN11_ACCENT_ARGB: u32 = 0xFF00_78D4;

#[inline]
pub const fn argb_to_color_f(argb: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((argb >> 16) & 0xFF) as f32 / 255.0,
        g: ((argb >> 8) & 0xFF) as f32 / 255.0,
        b: (argb & 0xFF) as f32 / 255.0,
        a: ((argb >> 24) & 0xFF) as f32 / 255.0,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub is_dark: bool,
    pub accent_argb: u32,
    pub bg_window: D2D1_COLOR_F,
    pub bg_sidebar: D2D1_COLOR_F,
    pub bg_card: D2D1_COLOR_F,
    pub bg_card_hover: D2D1_COLOR_F,
    pub bg_input: D2D1_COLOR_F,
    pub bg_pill: D2D1_COLOR_F,
    pub bg_drawer: D2D1_COLOR_F,
    pub bg_log: D2D1_COLOR_F,
    pub nav_active: D2D1_COLOR_F,
    pub nav_hover: D2D1_COLOR_F,
    pub button_secondary: D2D1_COLOR_F,
    pub button_secondary_hover: D2D1_COLOR_F,
    pub text_primary: D2D1_COLOR_F,
    pub text_secondary: D2D1_COLOR_F,
    pub text_muted: D2D1_COLOR_F,
    pub text_on_accent: D2D1_COLOR_F,
    pub border_hairline: D2D1_COLOR_F,
    pub border_card: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub accent_soft: D2D1_COLOR_F,
    pub success: D2D1_COLOR_F,
    pub warning: D2D1_COLOR_F,
    pub danger: D2D1_COLOR_F,
    pub close_hover: D2D1_COLOR_F,
    pub scrollbar_thumb: D2D1_COLOR_F,
}

impl ThemeTokens {
    pub fn from_system(is_dark: bool, accent_argb: u32) -> Self {
        let rgb = accent_argb & 0x00FF_FFFF;
        let accent = argb_to_color_f(0xFF00_0000 | rgb);
        let accent_hover = lighten(accent, if is_dark { 0.12 } else { -0.10 });
        if is_dark {
            Self {
                is_dark: true,
                accent_argb,
                bg_window: argb_to_color_f(0xFF1F_1F1F),
                bg_sidebar: argb_to_color_f(0xFF19_1919),
                bg_card: argb_to_color_f(0xFF28_2828),
                bg_card_hover: argb_to_color_f(0xFF30_3030),
                bg_input: argb_to_color_f(0xFF2C_2C2C),
                bg_pill: argb_to_color_f(0xFF38_3838),
                bg_drawer: argb_to_color_f(0xFF24_2424),
                bg_log: argb_to_color_f(0xFF14_1414),
                nav_active: argb_to_color_f(0xFF2F_2F2F),
                nav_hover: argb_to_color_f(0x12FF_FFFF),
                button_secondary: argb_to_color_f(0xFF36_3636),
                button_secondary_hover: argb_to_color_f(0xFF42_4242),
                text_primary: argb_to_color_f(0xFFF5_F5F5),
                text_secondary: argb_to_color_f(0xFFB5_B5B5),
                text_muted: argb_to_color_f(0xFF80_8080),
                text_on_accent: argb_to_color_f(0xFFFF_FFFF),
                border_hairline: argb_to_color_f(0xFF33_3333),
                border_card: argb_to_color_f(0xFF3A_3A3A),
                accent,
                accent_hover,
                accent_soft: argb_to_color_f(0x3300_0000 | rgb),
                success: argb_to_color_f(0xFF3F_B950),
                warning: argb_to_color_f(0xFFD2_9922),
                danger: argb_to_color_f(0xFFF8_5149),
                close_hover: argb_to_color_f(0xFFC4_2B1C),
                scrollbar_thumb: argb_to_color_f(0x66FF_FFFF),
            }
        } else {
            Self {
                is_dark: false,
                accent_argb,
                bg_window: argb_to_color_f(0xFFF4_F5F7),
                bg_sidebar: argb_to_color_f(0xFFEC_EEF2),
                bg_card: argb_to_color_f(0xFFFF_FFFF),
                bg_card_hover: argb_to_color_f(0xFFFA_FBFC),
                bg_input: argb_to_color_f(0xFFFF_FFFF),
                bg_pill: argb_to_color_f(0xFFE9_ECEF),
                bg_drawer: argb_to_color_f(0xFFFB_FCFD),
                bg_log: argb_to_color_f(0xFFF0_F2F5),
                nav_active: argb_to_color_f(0xFFFF_FFFF),
                nav_hover: argb_to_color_f(0x0D00_0000),
                button_secondary: argb_to_color_f(0xFFEA_EDF1),
                button_secondary_hover: argb_to_color_f(0xFFDD_E2E8),
                text_primary: argb_to_color_f(0xFF18_181B),
                text_secondary: argb_to_color_f(0xFF52_525B),
                text_muted: argb_to_color_f(0xFF71_717A),
                text_on_accent: argb_to_color_f(0xFFFF_FFFF),
                border_hairline: argb_to_color_f(0xFFDDE1E6),
                border_card: argb_to_color_f(0xFFE2_E6EC),
                accent,
                accent_hover,
                accent_soft: argb_to_color_f(0x2200_0000 | rgb),
                success: argb_to_color_f(0xFF16_A34A),
                warning: argb_to_color_f(0xFFB4_5309),
                danger: argb_to_color_f(0xFFDC_2626),
                close_hover: argb_to_color_f(0xFFC4_2B1C),
                scrollbar_thumb: argb_to_color_f(0x5500_0000),
            }
        }
    }

    pub fn resolve(mode: ThemeMode) -> Self {
        let (sys_dark, accent) = query_system_theme();
        let is_dark = match mode {
            ThemeMode::System => sys_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        Self::from_system(is_dark, accent)
    }
}

fn lighten(c: D2D1_COLOR_F, delta: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (c.r + delta).clamp(0.0, 1.0),
        g: (c.g + delta).clamp(0.0, 1.0),
        b: (c.b + delta).clamp(0.0, 1.0),
        a: c.a,
    }
}

fn read_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return None;
    }
    let mut data: u32 = 0;
    let mut data_len = std::mem::size_of::<u32>() as u32;
    let mut reg_type = REG_DWORD;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut reg_type),
            Some((&raw mut data).cast::<u8>()),
            Some(&mut data_len),
        )
    }
    .is_ok();
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    (ok && data_len == 4).then_some(data)
}

pub fn query_system_theme() -> (bool, u32) {
    let is_dark = read_hkcu_dword(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("AppsUseLightTheme"),
    ) == Some(0);
    let mut color = 0u32;
    let mut opaque = BOOL(0);
    let accent = if unsafe { DwmGetColorizationColor(&mut color, &mut opaque) }.is_ok()
        && (color & 0x00FF_FFFF) != 0
    {
        0xFF00_0000 | (color & 0x00FF_FFFF)
    } else {
        DEFAULT_WIN11_ACCENT_ARGB
    };
    (is_dark, accent)
}
