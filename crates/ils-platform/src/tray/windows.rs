use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::size_of;
use std::pin::Pin;
use std::ptr::{null, null_mut};

use ils_domain::model::UiSnapshot;
use ils_domain::tray_summary::{TrayStatusTone, TraySummary};
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
    CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DT_CALCRECT, DT_EDITCONTROL, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, Ellipse, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetDC, GetMonitorInfoW,
    GetStockObject, HDC, HFONT, HGDIOBJ, HMONITOR, InvalidateRect, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint, NULL_PEN, PAINTSTRUCT, PS_SOLID, ReleaseDC, RoundRect, SRCCOPY,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetSystemMetrics, GetWindowLongPtrW, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, LoadCursorW,
    MA_NOACTIVATE, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_DESTROY, WM_ERASEBKGND, WM_MOUSEACTIVATE,
    WM_NCCREATE, WM_NCHITTEST, WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::{TRAY_OPEN_ID, TRAY_QUIT_ID, TrayEventState, drain_tray_and_menu_events, load_icon};

const WINDOW_CLASS: &str = "IlsTrayHoverCard";

const POPUP_WIDTH: f32 = 392.0;
const POPUP_PADDING: f32 = 14.0;
const POPUP_GAP: f32 = 10.0;

const COLOR_BACKGROUND: u32 = 0x000f_172a;
const COLOR_CARD: u32 = 0x0011_1d32;
const COLOR_BORDER: u32 = 0x0026_3750;
const COLOR_TEXT: u32 = 0x00f1_f5f9;
const COLOR_MUTED: u32 = 0x0094_a3b8;
const COLOR_ACCENT: u32 = 0x0038_bdf8;
const COLOR_ACTIVE: u32 = 0x0022_c55e;
const COLOR_PAUSED: u32 = 0x00f5_9e0b;
const COLOR_IDLE: u32 = 0x0064_748b;
const COLOR_TRACK: u32 = 0x0024_344d;

fn encode_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

const fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xff) << 16) | (((rgb >> 8) & 0xff) << 8) | ((rgb >> 16) & 0xff)
}

const fn tone_color(tone: TrayStatusTone) -> u32 {
    match tone {
        TrayStatusTone::Active => COLOR_ACTIVE,
        TrayStatusTone::Paused => COLOR_PAUSED,
        TrayStatusTone::Completed => COLOR_ACCENT,
        TrayStatusTone::Idle => COLOR_IDLE,
    }
}

fn scaled(dpi: u32, logical: f32) -> i32 {
    (logical * dpi as f32 / 96.0).round() as i32
}

struct FontSet {
    dpi: u32,
    title: HFONT,
    body: HFONT,
    metric: HFONT,
    small: HFONT,
}

impl FontSet {
    fn new(dpi: u32) -> Self {
        let make = |face: &str, height: i32, weight: i32| -> HFONT {
            let wide = encode_wide(face);
            // SAFETY: `wide` is NUL-terminated and all font parameters are valid.
            unsafe {
                CreateFontW(
                    -height.max(1),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    u32::from(DEFAULT_CHARSET),
                    0,
                    0,
                    u32::from(CLEARTYPE_QUALITY),
                    0,
                    wide.as_ptr(),
                )
            }
        };
        let face = "Microsoft YaHei UI";
        Self {
            dpi,
            title: make(face, scaled(dpi, 11.0), FW_SEMIBOLD.cast_signed()),
            body: make(face, scaled(dpi, 10.0), FW_NORMAL.cast_signed()),
            metric: make(face, scaled(dpi, 15.0), FW_SEMIBOLD.cast_signed()),
            small: make(face, scaled(dpi, 8.5), FW_NORMAL.cast_signed()),
        }
    }
}

impl Drop for FontSet {
    fn drop(&mut self) {
        for font in [self.title, self.body, self.metric, self.small] {
            if !font.is_null() {
                // SAFETY: Each font handle was created by `CreateFontW` and owned by `self`.
                unsafe {
                    DeleteObject(font.cast());
                }
            }
        }
    }
}

struct GdiObject(HGDIOBJ);

impl Drop for GdiObject {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned GDI handle released once on drop.
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

struct SelectedObject<'a> {
    dc: HDC,
    previous: HGDIOBJ,
    _marker: PhantomData<&'a HDC>,
}

impl Drop for SelectedObject<'_> {
    fn drop(&mut self) {
        // SAFETY: Restores the previous GDI object before the new one is deleted.
        unsafe {
            SelectObject(self.dc, self.previous);
        }
    }
}

unsafe fn select<'a>(dc: HDC, object: HGDIOBJ) -> SelectedObject<'a> {
    // SAFETY: Caller guarantees `dc` and `object` are valid live GDI handles.
    let previous = unsafe { SelectObject(dc, object) };
    SelectedObject {
        dc,
        previous,
        _marker: PhantomData,
    }
}

unsafe fn draw_text(dc: HDC, text: &str, mut rect: RECT, format: u32) {
    let wide = encode_wide(text);
    let length = i32::try_from(wide.len().saturating_sub(1)).unwrap_or(i32::MAX);
    // SAFETY: `dc` is valid and `wide` lives for the call duration.
    unsafe {
        DrawTextW(
            dc,
            wide.as_ptr(),
            length,
            &raw mut rect,
            format | DT_NOPREFIX,
        );
    }
}

unsafe fn measure_text(dc: HDC, text: &str, font: HFONT, format: u32, width: i32) -> i32 {
    // SAFETY: Caller guarantees `dc` and `font` are valid.
    let _font = unsafe { select(dc, font.cast()) };
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width.max(1),
        bottom: 0,
    };
    let wide = encode_wide(text);
    let length = i32::try_from(wide.len().saturating_sub(1)).unwrap_or(i32::MAX);
    // SAFETY: `wide` lives for the call duration and `rect` is writable.
    unsafe {
        DrawTextW(
            dc,
            wide.as_ptr(),
            length,
            &raw mut rect,
            format | DT_NOPREFIX | DT_CALCRECT,
        );
    }
    (rect.bottom - rect.top).max(1)
}

unsafe fn rounded_rect(dc: HDC, rect: RECT, radius: i32, fill: u32, border: u32) {
    // SAFETY: Valid GDI primitives created for this call and restored via RAII guards.
    unsafe {
        let brush = GdiObject(CreateSolidBrush(colorref(fill)).cast());
        let pen = GdiObject(CreatePen(PS_SOLID, 1, colorref(border)).cast());
        let _brush_selected = select(dc, brush.0);
        let _pen_selected = select(dc, pen.0);
        RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
    }
}

fn calculate_height(dpi: u32, video_height: i32) -> i32 {
    let video_card =
        scaled(dpi, 12.0) + scaled(dpi, 15.0) + scaled(dpi, 4.0) + video_height + scaled(dpi, 12.0);
    let progress_card = scaled(dpi, 12.0)
        + scaled(dpi, 20.0)
        + scaled(dpi, 7.0)
        + scaled(dpi, 7.0)
        + scaled(dpi, 10.0)
        + scaled(dpi, 18.0)
        + scaled(dpi, 10.0);
    let metrics = scaled(dpi, 62.0);
    let footer = scaled(dpi, 25.0);
    scaled(dpi, POPUP_PADDING)
        + scaled(dpi, 26.0)
        + scaled(dpi, 8.0)
        + video_card
        + scaled(dpi, 8.0)
        + progress_card
        + scaled(dpi, 8.0)
        + metrics
        + scaled(dpi, 8.0)
        + footer
        + scaled(dpi, POPUP_PADDING)
}

struct PopupState {
    hwnd: HWND,
    summary: Option<TraySummary>,
    fonts: Option<FontSet>,
    video_height: i32,
    visible: bool,
    last_paint_key: Option<(u64, u64, u64)>,
    dpi: u32,
    visible_dpi: u32,
    visible_video_height: i32,
    visible_x: i32,
    visible_y: i32,
}

impl PopupState {
    fn new() -> Self {
        Self {
            hwnd: null_mut(),
            summary: None,
            fonts: None,
            video_height: scaled(96, 19.0),
            visible: false,
            last_paint_key: None,
            dpi: 96,
            visible_dpi: 0,
            visible_video_height: 0,
            visible_x: i32::MIN,
            visible_y: i32::MIN,
        }
    }

    fn ensure_fonts(&mut self, dpi: u32) -> &FontSet {
        let needs_rebuild = self.fonts.as_ref().is_none_or(|f| f.dpi != dpi);
        if needs_rebuild {
            self.fonts = Some(FontSet::new(dpi));
        }
        // FontSet was just inserted if it was absent.
        match self.fonts.as_ref() {
            Some(fonts) => fonts,
            None => unreachable!("fonts initialized immediately above"),
        }
    }
}

unsafe extern "system" fn popup_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: `GWLP_USERDATA` holds a pointer to the heap-pinned `PopupState`,
    // cleared to 0 on `WM_DESTROY` before the `Pin<Box<PopupState>>` is dropped.
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => isize::try_from(MA_NOACTIVATE).unwrap_or(3),
            WM_NCCREATE => {
                let create = &*(lparam as *const CREATESTRUCTW);
                let state = create.lpCreateParams.cast::<PopupState>();
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopupState;
                if let Some(state) = state_ptr.as_mut()
                    && let Some(summary) = state.summary.clone()
                {
                    let dpi = state.dpi.max(96);
                    let video_height = state.video_height;
                    let fonts = state.ensure_fonts(dpi);
                    paint_popup(hwnd, &summary, dpi, video_height, fonts);
                } else {
                    // Always validate the update region so Windows does not repost WM_PAINT endlessly.
                    let mut paint = PAINTSTRUCT::default();
                    BeginPaint(hwnd, &raw mut paint);
                    EndPaint(hwnd, &raw const paint);
                }
                0
            }
            WM_DESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn register_window_class() -> Result<(), String> {
    // SAFETY: Registers a static window class name pointing to `popup_proc`.
    unsafe {
        let instance = GetModuleHandleW(null());
        if instance.is_null() {
            return Err("GetModuleHandleW failed".to_string());
        }
        let class_name = encode_wide(WINDOW_CLASS);
        let window_class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(popup_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };
        if RegisterClassExW(&raw const window_class) == 0 {
            let error = std::io::Error::last_os_error();
            // ERROR_CLASS_ALREADY_EXISTS (1410) is benign when re-creating the tray.
            if error.raw_os_error() != Some(1410) {
                return Err(error.to_string());
            }
        }
    }
    Ok(())
}

unsafe fn create_popup_window(state: *mut PopupState) -> Result<HWND, String> {
    register_window_class()?;
    let class_name = encode_wide(WINDOW_CLASS);
    let title = encode_wide("我爱学习学习状态");
    // SAFETY: Passing `null()` returns the current executable module handle.
    let instance = unsafe { GetModuleHandleW(null()) };
    // SAFETY: `state` points to a heap-pinned `PopupState` that outlives `hwnd`.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            8,
            8,
            null_mut(),
            null_mut(),
            instance,
            state.cast::<c_void>(),
        )
    };
    if hwnd.is_null() {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(hwnd)
    }
}

unsafe fn paint_popup(
    hwnd: HWND,
    summary: &TraySummary,
    dpi: u32,
    video_height: i32,
    fonts: &FontSet,
) {
    // SAFETY: All GDI objects created here are released before `EndPaint`.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &raw mut paint);
        let mut client = RECT::default();
        GetClientRect(hwnd, &raw mut client);
        let width = (client.right - client.left).max(1);
        let height = (client.bottom - client.top).max(1);
        let memory_dc = CreateCompatibleDC(dc);
        let bitmap = GdiObject(CreateCompatibleBitmap(dc, width, height).cast());
        let bitmap_selected = select(memory_dc, bitmap.0);

        let background = GdiObject(CreateSolidBrush(colorref(COLOR_BACKGROUND)).cast());
        FillRect(memory_dc, &raw const client, background.0);
        SetBkMode(memory_dc, TRANSPARENT.cast_signed());

        let pad = scaled(dpi, POPUP_PADDING);
        let card_left = pad;
        let card_right = width - pad;
        let card_width = card_right - card_left;
        let inner_pad = scaled(dpi, 12.0);
        let mut y = pad;

        let dot = scaled(dpi, 7.0);
        let dot_x = card_left + scaled(dpi, 2.0);
        let dot_top = y + (scaled(dpi, 26.0) - dot) / 2;
        {
            let dot_brush = GdiObject(CreateSolidBrush(colorref(tone_color(summary.tone))).cast());
            let null_pen = GdiObject(GetStockObject(NULL_PEN).cast());
            let _brush_selected = select(memory_dc, dot_brush.0);
            let _pen_selected = select(memory_dc, null_pen.0);
            Ellipse(memory_dc, dot_x, dot_top, dot_x + dot, dot_top + dot);
        }
        {
            let _title_font = select(memory_dc, fonts.title.cast());
            let _title_color = SetTextColor(memory_dc, colorref(COLOR_TEXT));
            let title = format!("我爱学习 · {}", summary.status_label);
            draw_text(
                memory_dc,
                &title,
                RECT {
                    left: dot_x + dot + scaled(dpi, 8.0),
                    top: y,
                    right: card_right,
                    bottom: y + scaled(dpi, 26.0),
                },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
        y += scaled(dpi, 26.0) + scaled(dpi, 8.0);

        let video_card_height = scaled(dpi, 12.0)
            + scaled(dpi, 15.0)
            + scaled(dpi, 4.0)
            + video_height
            + scaled(dpi, 12.0);
        rounded_rect(
            memory_dc,
            RECT {
                left: card_left,
                top: y,
                right: card_right,
                bottom: y + video_card_height,
            },
            scaled(dpi, 8.0),
            COLOR_CARD,
            COLOR_BORDER,
        );
        {
            let _small_font = select(memory_dc, fonts.small.cast());
            let _muted = SetTextColor(memory_dc, colorref(COLOR_MUTED));
            draw_text(
                memory_dc,
                "当前视频",
                RECT {
                    left: card_left + inner_pad,
                    top: y + scaled(dpi, 12.0),
                    right: card_right - inner_pad,
                    bottom: y + scaled(dpi, 12.0) + scaled(dpi, 15.0),
                },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }
        {
            let _body_font = select(memory_dc, fonts.body.cast());
            let _text = SetTextColor(memory_dc, colorref(COLOR_TEXT));
            draw_text(
                memory_dc,
                &summary.video_text,
                RECT {
                    left: card_left + inner_pad,
                    top: y + scaled(dpi, 12.0) + scaled(dpi, 15.0) + scaled(dpi, 4.0),
                    right: card_right - inner_pad,
                    bottom: y
                        + scaled(dpi, 12.0)
                        + scaled(dpi, 15.0)
                        + scaled(dpi, 4.0)
                        + video_height,
                },
                DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL,
            );
        }
        y += video_card_height + scaled(dpi, 8.0);

        let progress_card_height = scaled(dpi, 12.0)
            + scaled(dpi, 20.0)
            + scaled(dpi, 7.0)
            + scaled(dpi, 7.0)
            + scaled(dpi, 10.0)
            + scaled(dpi, 18.0)
            + scaled(dpi, 10.0);
        rounded_rect(
            memory_dc,
            RECT {
                left: card_left,
                top: y,
                right: card_right,
                bottom: y + progress_card_height,
            },
            scaled(dpi, 8.0),
            COLOR_CARD,
            COLOR_BORDER,
        );
        {
            let _body_font = select(memory_dc, fonts.body.cast());
            let _text = SetTextColor(memory_dc, colorref(COLOR_TEXT));
            draw_text(
                memory_dc,
                &format!("当前进度 {}", summary.percent_text),
                RECT {
                    left: card_left + inner_pad,
                    top: y + scaled(dpi, 12.0),
                    right: card_right - inner_pad,
                    bottom: y + scaled(dpi, 12.0) + scaled(dpi, 20.0),
                },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }
        let bar_top = y + scaled(dpi, 12.0) + scaled(dpi, 20.0) + scaled(dpi, 7.0);
        let bar_height = scaled(dpi, 7.0).max(1);
        let bar = RECT {
            left: card_left + inner_pad,
            top: bar_top,
            right: card_right - inner_pad,
            bottom: bar_top + bar_height,
        };
        {
            let track_brush = GdiObject(CreateSolidBrush(colorref(COLOR_TRACK)).cast());
            let _selected = select(memory_dc, track_brush.0);
            RoundRect(
                memory_dc, bar.left, bar.top, bar.right, bar.bottom, bar_height, bar_height,
            );
        }
        let ratio = summary.progress_ratio_f32();
        let fill_width = ((bar.right - bar.left) as f32 * ratio).round() as i32;
        if fill_width > 0 {
            let fill_color = if ratio >= 1.0 {
                COLOR_ACTIVE
            } else {
                COLOR_ACCENT
            };
            let fill_brush = GdiObject(CreateSolidBrush(colorref(fill_color)).cast());
            let _selected = select(memory_dc, fill_brush.0);
            RoundRect(
                memory_dc,
                bar.left,
                bar.top,
                bar.left + fill_width.max(1),
                bar.bottom,
                bar_height,
                bar_height,
            );
        }
        {
            let _small_font = select(memory_dc, fonts.small.cast());
            let _muted = SetTextColor(memory_dc, colorref(COLOR_MUTED));
            let time_line = format!("用了时间 / 总用时：{}", summary.progress_text);
            draw_text(
                memory_dc,
                &time_line,
                RECT {
                    left: card_left + inner_pad,
                    top: bar.bottom + scaled(dpi, 10.0),
                    right: card_right - inner_pad,
                    bottom: bar.bottom + scaled(dpi, 10.0) + scaled(dpi, 18.0),
                },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
        y += progress_card_height + scaled(dpi, 8.0);

        let metric_gap = scaled(dpi, 6.0);
        let metric_width = (card_width - metric_gap * 2) / 3;
        let metric_height = scaled(dpi, 62.0);
        let metrics = [
            ("总得分", summary.total_credit.as_str(), COLOR_TEXT),
            ("已得分", summary.earned_credit.as_str(), COLOR_ACTIVE),
            ("可学学分", summary.remaining_credit.as_str(), COLOR_TEXT),
        ];
        for (index, (label, value, value_color)) in metrics.iter().enumerate() {
            let left = card_left + i32::try_from(index).unwrap_or(0) * (metric_width + metric_gap);
            rounded_rect(
                memory_dc,
                RECT {
                    left,
                    top: y,
                    right: left + metric_width,
                    bottom: y + metric_height,
                },
                scaled(dpi, 8.0),
                COLOR_CARD,
                COLOR_BORDER,
            );
            {
                let _metric_font = select(memory_dc, fonts.metric.cast());
                let _value_color = SetTextColor(memory_dc, colorref(*value_color));
                draw_text(
                    memory_dc,
                    value,
                    RECT {
                        left: left + scaled(dpi, 9.0),
                        top: y + scaled(dpi, 6.0),
                        right: left + metric_width - scaled(dpi, 6.0),
                        bottom: y + scaled(dpi, 36.0),
                    },
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
            {
                let _small_font = select(memory_dc, fonts.small.cast());
                let _muted = SetTextColor(memory_dc, colorref(COLOR_MUTED));
                draw_text(
                    memory_dc,
                    label,
                    RECT {
                        left: left + scaled(dpi, 9.0),
                        top: y + metric_height - scaled(dpi, 23.0),
                        right: left + metric_width - scaled(dpi, 6.0),
                        bottom: y + metric_height - scaled(dpi, 8.0),
                    },
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }
        y += metric_height + scaled(dpi, 8.0);
        {
            let _small_font = select(memory_dc, fonts.small.cast());
            let _muted = SetTextColor(memory_dc, colorref(COLOR_MUTED));
            draw_text(
                memory_dc,
                "左键显示主窗口 · 右键菜单可退出",
                RECT {
                    left: card_left,
                    top: y,
                    right: card_right,
                    bottom: y + scaled(dpi, 25.0),
                },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
        BitBlt(dc, 0, 0, width, height, memory_dc, 0, 0, SRCCOPY);
        drop(bitmap_selected);
        drop(bitmap);
        let _ = DeleteDC(memory_dc);
        EndPaint(hwnd, &raw const paint);
    }
}

pub struct TrayController {
    tray: TrayIcon,
    _open_item: MenuItem,
    _quit_item: MenuItem,
    // Heap-pinned so `GWLP_USERDATA` remains valid across moves of `TrayController`.
    popup: Pin<Box<PopupState>>,
}

impl std::fmt::Debug for TrayController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayController")
            .field("popup_visible", &self.popup.visible)
            .finish_non_exhaustive()
    }
}

impl TrayController {
    #[must_use]
    pub fn new() -> Option<Self> {
        let menu = Menu::new();
        let open_item = MenuItem::with_id(TRAY_OPEN_ID, "显示主窗口", true, None);
        let separator = PredefinedMenuItem::separator();
        let quit_item = MenuItem::with_id(TRAY_QUIT_ID, "退出", true, None);
        menu.append_items(&[&open_item, &separator, &quit_item])
            .ok()?;
        let icon = load_icon()?;
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(true)
            .build()
            .ok()?;

        let mut popup = Box::pin(PopupState::new());
        // SAFETY: `popup` is pinned on the heap; moving `Pin<Box<PopupState>>` never
        // relocates the inner `PopupState`. `Drop` destroys `hwnd` before freeing `popup`.
        let state_ptr: *mut PopupState = unsafe { popup.as_mut().get_unchecked_mut() };
        // SAFETY: `state_ptr` points to the heap-pinned `PopupState` stored in `GWLP_USERDATA`.
        let hwnd = unsafe { create_popup_window(state_ptr) }.ok()?;
        // SAFETY: No re-entrant `WM_PAINT` runs yet because the window is hidden.
        unsafe {
            popup.as_mut().get_unchecked_mut().hwnd = hwnd;
        }

        Some(Self {
            tray,
            _open_item: open_item,
            _quit_item: quit_item,
            popup,
        })
    }

    pub fn hide_popup(&mut self) {
        let hwnd = self.popup.hwnd;
        if self.popup.visible && !hwnd.is_null() {
            // SAFETY: `hwnd` is owned by `self`.
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
        // SAFETY: Updating a field inside our pinned state without moving it.
        unsafe {
            self.popup.as_mut().get_unchecked_mut().visible = false;
        }
    }

    pub fn tick(&mut self, snapshot: &UiSnapshot) -> TrayEventState {
        let events = drain_tray_and_menu_events();
        if self.popup.visible && self.tray.rect().is_none() {
            self.hide_popup();
        }
        if events.hover_changed && !events.hovered {
            self.hide_popup();
        } else if events.hover_changed && events.hovered {
            let summary = TraySummary::from_snapshot(snapshot);
            self.show_popup(summary);
        } else if events.hovered || (self.popup.visible && !events.hover_changed) {
            let summary = TraySummary::from_snapshot(snapshot);
            let key = summary.paint_key();
            let needs_paint = !self.popup.visible
                || self.popup.last_paint_key != Some(key)
                || self.popup.summary.as_ref() != Some(&summary)
                || !self.is_positioned_at_tray();
            if needs_paint {
                self.show_popup(summary);
            }
        }
        events
    }

    fn is_positioned_at_tray(&self) -> bool {
        if !self.popup.visible || self.popup.hwnd.is_null() {
            return false;
        }
        let Some(tray_rect) = self.tray.rect() else {
            return false;
        };
        let width = scaled(self.popup.visible_dpi, POPUP_WIDTH);
        let height = calculate_height(self.popup.visible_dpi, self.popup.visible_video_height);
        let gap = scaled(self.popup.visible_dpi, POPUP_GAP);
        let center_x = (tray_rect.position.x + f64::from(tray_rect.size.width) / 2.0) as i32;
        let tray_top = tray_rect.position.y as i32;
        let tray_bottom = tray_top + tray_rect.size.height.cast_signed();
        let anchored_x = center_x - width / 2;
        let x_matches = (self.popup.visible_x - anchored_x).abs() <= gap
            || self.popup.visible_x <= tray_rect.position.x as i32 + gap
            || self.popup.visible_x + width
                >= tray_rect.position.x as i32 + tray_rect.size.width.cast_signed() - gap;
        let above = self.popup.visible_y + height + gap == tray_top;
        let below = self.popup.visible_y - gap == tray_bottom;
        x_matches && (above || below)
    }

    fn show_popup(&mut self, summary: TraySummary) {
        let hwnd = self.popup.hwnd;
        if hwnd.is_null() {
            return;
        }
        let tray_rect = self.tray.rect();
        let monitor_point = tray_rect.map_or(POINT { x: 0, y: 0 }, |rect| POINT {
            x: (rect.position.x + f64::from(rect.size.width) / 2.0) as i32,
            y: (rect.position.y + f64::from(rect.size.height) / 2.0) as i32,
        });
        // SAFETY: `monitor_point` is a valid screen coordinate.
        let monitor = unsafe { MonitorFromPoint(monitor_point, MONITOR_DEFAULTTONEAREST) };
        let dpi = monitor_dpi(monitor).unwrap_or_else(|| {
            // SAFETY: `GetDpiForSystem` takes no pointers.
            unsafe { GetDpiForSystem().max(96) }
        });
        let video_height = {
            // SAFETY: `hwnd` is valid; DC is released after measuring.
            let dc = unsafe { GetDC(hwnd) };
            if dc.is_null() {
                scaled(dpi, 19.0)
            } else {
                let height = {
                    // SAFETY: Mutable borrow is scoped before `SetWindowPos`/`UpdateWindow`.
                    let state = unsafe { self.popup.as_mut().get_unchecked_mut() };
                    let fonts = state.ensure_fonts(dpi);
                    let width = scaled(dpi, POPUP_WIDTH)
                        - scaled(dpi, POPUP_PADDING) * 2
                        - scaled(dpi, 12.0) * 2;
                    // SAFETY: `dc` and cached `fonts.body` are valid live handles.
                    unsafe {
                        measure_text(
                            dc,
                            &summary.video_text,
                            fonts.body,
                            DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL,
                            width.max(40),
                        )
                        .max(scaled(dpi, 19.0))
                    }
                };
                // SAFETY: Release the DC retrieved by `GetDC`.
                unsafe {
                    ReleaseDC(hwnd, dc);
                }
                height
            }
        };
        let width = scaled(dpi, POPUP_WIDTH);
        let height = calculate_height(dpi, video_height);
        // SAFETY: Only updating fields inside heap-pinned `PopupState`.
        unsafe {
            let state = self.popup.as_mut().get_unchecked_mut();
            state.video_height = video_height;
            state.dpi = dpi;
            state.last_paint_key = Some(summary.paint_key());
            state.summary = Some(summary);
        }
        let tray_rect = tray_rect.unwrap_or_else(|| tray_icon::Rect {
            size: tray_icon::dpi::PhysicalSize::new(width.max(1) as u32, height.max(1) as u32),
            position: tray_icon::dpi::PhysicalPosition::new(0.0, 0.0),
        });
        let tray_left = tray_rect.position.x;
        let tray_top = tray_rect.position.y;
        let tray_right = tray_left + f64::from(tray_rect.size.width);
        let tray_bottom = tray_top + f64::from(tray_rect.size.height);
        let center = POINT {
            x: f64::midpoint(tray_left, tray_right) as i32,
            y: f64::midpoint(tray_top, tray_bottom) as i32,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info.cbSize` is initialized as required by `GetMonitorInfoW`.
        let work = if !monitor.is_null() && unsafe { GetMonitorInfoW(monitor, &raw mut info) } != 0
        {
            info.rcWork
        } else {
            // SAFETY: `GetSystemMetrics` takes integer indices.
            unsafe {
                RECT {
                    left: 0,
                    top: 0,
                    right: GetSystemMetrics(0),
                    bottom: GetSystemMetrics(1),
                }
            }
        };
        let gap = scaled(dpi, POPUP_GAP);
        let max_x = (work.right - width - gap).max(work.left + gap);
        let x = (center.x - width / 2).clamp(work.left + gap, max_x);
        let y_above = tray_top as i32 - height - gap;
        let y_below = tray_bottom as i32 + gap;
        let y = if y_above >= work.top + gap {
            y_above
        } else if y_below + height <= work.bottom - gap {
            y_below
        } else {
            y_above
                .max(work.top + gap)
                .min((work.bottom - height - gap).max(work.top + gap))
        };

        let resized =
            self.popup.visible_dpi != dpi || self.popup.visible_video_height != video_height;
        let moved = self.popup.visible_x != x || self.popup.visible_y != y;
        let was_visible = self.popup.visible;
        // SAFETY: `hwnd` is owned by `self` and `GWLP_USERDATA` points to `self.popup`.
        unsafe {
            if !was_visible || resized || moved {
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                InvalidateRect(hwnd, null(), 1);
                UpdateWindow(hwnd);
            } else {
                // Repaint in place without moving/resizing to avoid pointer flicker.
                InvalidateRect(hwnd, null(), 0);
                UpdateWindow(hwnd);
            }
            if !was_visible {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        // SAFETY: Update cached geometry inside pinned state.
        unsafe {
            let state = self.popup.as_mut().get_unchecked_mut();
            state.visible = true;
            state.visible_dpi = dpi;
            state.visible_video_height = video_height;
            state.visible_x = x;
            state.visible_y = y;
        }
    }
}

fn monitor_dpi(monitor: HMONITOR) -> Option<u32> {
    if monitor.is_null() {
        return None;
    }
    let mut dpi_x = 0_u32;
    let mut dpi_y = 0_u32;
    // SAFETY: `dpi_x` and `dpi_y` are valid writable out-parameters.
    let result =
        unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) };
    if result == 0 && dpi_x >= 96 {
        Some(dpi_x.min(480))
    } else {
        None
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        let hwnd = self.popup.hwnd;
        if !hwnd.is_null() {
            // SAFETY: Destroy the window BEFORE `self.popup` is freed so `WM_DESTROY`
            // clears `GWLP_USERDATA` while `PopupState` is still alive.
            unsafe {
                DestroyWindow(hwnd);
                self.popup.as_mut().get_unchecked_mut().hwnd = null_mut();
            }
        }
    }
}
