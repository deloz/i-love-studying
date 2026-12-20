//! Layout constants, color tokens, font selection, and pure display formatters.

use std::sync::Arc;

use chrono::{DateTime, Local};
use gpui::SharedString;
use ils_domain::progress::floor_seconds;
use rust_decimal::Decimal;

pub const LEFT_PANEL_W: f32 = 416.0;
pub const WINDOW_W: f32 = 1440.0;
pub const WINDOW_H: f32 = 900.0;
pub const MIN_WINDOW_W: f32 = 960.0;
pub const MIN_WINDOW_H: f32 = 640.0;

pub const COLOR_ROOT: u32 = 0x000c_1118;
pub const COLOR_PANEL: u32 = 0x0012_1822;
pub const COLOR_SURFACE_INSET: u32 = 0x0015_1d29;
pub const COLOR_CARD: u32 = 0x0019_2230;
pub const COLOR_CARD_ACTIVE: u32 = 0x001b_2a3e;
pub const COLOR_CARD_HOVER: u32 = 0x0021_2e40;
pub const COLOR_BORDER: u32 = 0x0026_3345;
pub const COLOR_BORDER_CONTROL: u32 = 0x0036_475e;
pub const COLOR_BORDER_ACTIVE: u32 = 0x004a_6688;
pub const COLOR_TEXT: u32 = 0x00e2_e8f0;
pub const COLOR_TEXT_BRIGHT: u32 = 0x00f8_fafc;
pub const COLOR_MUTED: u32 = 0x00a3_b2c6;
pub const COLOR_DIM: u32 = 0x008e_9fb5;
pub const COLOR_ACCENT: u32 = 0x0038_bdf8;
pub const COLOR_ACCENT_SOFT: u32 = 0x0013_324c;
pub const COLOR_ACCENT_SOFT_HOVER: u32 = 0x001b_4568;
pub const COLOR_ACCENT_TEXT: u32 = 0x007d_d3fc;
pub const COLOR_GREEN: u32 = 0x0022_c55e;
pub const COLOR_GREEN_SOFT: u32 = 0x0011_3222;
pub const COLOR_AMBER: u32 = 0x00f5_9e0b;
pub const COLOR_AMBER_SOFT: u32 = 0x0038_230c;
pub const COLOR_RED: u32 = 0x00f8_7171;
pub const COLOR_RED_SOFT: u32 = 0x0035_161b;
pub const COLOR_RED_BORDER: u32 = 0x00b9_1c1c;
pub const COLOR_HOVER: u32 = 0x0028_374d;
pub const COLOR_ACCENT_HOVER: u32 = 0x007d_d3fc;
pub const COLOR_GREEN_HOVER: u32 = 0x004a_de80;
pub const COLOR_AMBER_HOVER: u32 = 0x00fb_bf24;
pub const COLOR_AMBER_BG_HOVER: u32 = 0x004c_3011;
pub const COLOR_NOTICE_BG: u32 = 0x0022_1b14;
pub const COLOR_NOTICE_TEXT: u32 = 0x00e7_e2dc;
pub const COLOR_NOTICE_BTN_TEXT: u32 = 0x00fe_f3c7;
pub const COLOR_SUBTLE_BORDER: u32 = 0x0036_475e;
pub const COLOR_SUBTLE_TEXT: u32 = 0x00cb_d5e1;
pub const COLOR_GUARD_BORDER: u32 = 0x009a_3412;
pub const COLOR_GUARD_TEXT: u32 = 0x00fd_ba74;
pub const COLOR_DARK_ON_ACCENT: u32 = 0x0006_1829;
pub const COLOR_DARK_ON_ACCENT_BTN: u32 = 0x0006_1829;
pub const COLOR_DARK_ON_GREEN: u32 = 0x0004_2411;
pub const COLOR_DARK_ON_AMBER: u32 = 0x002c_1102;

/// Preferred CJK UI font family for the current operating system.
#[must_use]
pub const fn ui_font_family() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "Microsoft YaHei"
    }
    #[cfg(target_os = "macos")]
    {
        "PingFang SC"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "Noto Sans CJK SC"
    }
}

/// Convert an `Arc<str>` into a GPUI `SharedString` cleanly.
#[must_use]
pub fn shared_str(value: &Arc<str>) -> SharedString {
    SharedString::from(value.as_ref())
}

#[must_use]
pub fn format_clock(seconds: Decimal) -> String {
    let total = floor_seconds(seconds);
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

#[must_use]
pub fn format_clock_of_day(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms).map_or_else(
        || "--:--:--".to_string(),
        |dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string(),
    )
}

#[must_use]
pub fn format_hm_of_day(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms).map_or_else(
        || "--:--".to_string(),
        |dt| dt.with_timezone(&Local).format("%H:%M").to_string(),
    )
}

#[must_use]
pub fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 10 {
        return "••••••".to_string();
    }
    let head: String = chars.get(..4).into_iter().flatten().copied().collect();
    let tail_start = chars.len().saturating_sub(4);
    let tail: String = chars
        .get(tail_start..)
        .into_iter()
        .flatten()
        .copied()
        .collect();
    format!("{head}••••••{tail}")
}

#[cfg(test)]
fn linearize_channel(byte: u32) -> f64 {
    let normalized = f64::from(byte & 0xff) / 255.0;
    if normalized <= 0.03928 {
        normalized / 12.92
    } else {
        ((normalized + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
fn relative_luminance(color: u32) -> f64 {
    let r = linearize_channel(color >> 16);
    let g = linearize_channel(color >> 8);
    let b = linearize_channel(color);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[cfg(test)]
pub(crate) fn contrast_ratio(fg: u32, bg: u32) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (bright + 0.05) / (dark + 0.05)
}

#[cfg(test)]
mod tests;
