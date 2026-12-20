//! Cross-platform system tray icon, hover status card (Windows), and status menu (Unix).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tray_icon::menu::MenuEvent;
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconEvent};

pub(crate) const TRAY_OPEN_ID: &str = "ils.tray.open";
pub(crate) const TRAY_QUIT_ID: &str = "ils.tray.quit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ShowMainWindow,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayEventState {
    pub hovered: bool,
    pub hover_changed: bool,
    pub show_window: bool,
    pub quit: bool,
}

pub fn apply_tray_event(state: &mut TrayEventState, event: &TrayIconEvent) {
    match event {
        TrayIconEvent::Enter { .. } | TrayIconEvent::Move { .. } => {
            state.hovered = true;
            state.hover_changed = true;
        }
        TrayIconEvent::Leave { .. }
        | TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up | MouseButtonState::Down,
            ..
        } => {
            state.hovered = false;
            state.hover_changed = true;
        }
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
        | TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => {
            state.hovered = false;
            state.hover_changed = true;
            state.show_window = true;
        }
        _ => {}
    }
}

pub fn apply_menu_event(state: &mut TrayEventState, id: &str) {
    match id {
        TRAY_OPEN_ID => state.show_window = true,
        TRAY_QUIT_ID => state.quit = true,
        _ => {}
    }
}

/// Register global tray and menu event callbacks that wake the UI event loop
/// immediately without periodic polling.
pub fn install_event_handlers<F>(on_notify: F)
where
    F: Fn() + Send + Sync + 'static,
{
    let notify = Arc::new(on_notify);
    let tray_notify = Arc::clone(&notify);
    let menu_notify = notify;
    let coalesce = Arc::new(AtomicBool::new(false));
    let tray_flag = Arc::clone(&coalesce);
    let menu_flag = coalesce;

    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let Ok(mut queue) = event_queue().lock() {
            queue.tray.push(event);
        }
        if !tray_flag.swap(true, Ordering::AcqRel) {
            tray_notify();
            tray_flag.store(false, Ordering::Release);
        }
    }));

    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Ok(mut queue) = event_queue().lock() {
            queue.menu.push(event);
        }
        if !menu_flag.swap(true, Ordering::AcqRel) {
            menu_notify();
            menu_flag.store(false, Ordering::Release);
        }
    })));
}

#[derive(Default)]
struct PendingEvents {
    tray: Vec<TrayIconEvent>,
    menu: Vec<MenuEvent>,
}

fn event_queue() -> &'static std::sync::Mutex<PendingEvents> {
    static QUEUE: std::sync::OnceLock<std::sync::Mutex<PendingEvents>> = std::sync::OnceLock::new();
    QUEUE.get_or_init(|| std::sync::Mutex::new(PendingEvents::default()))
}

pub(crate) fn drain_tray_and_menu_events() -> TrayEventState {
    let mut state = TrayEventState::default();
    let (tray_events, menu_events) = event_queue().lock().map_or_else(
        |_| (Vec::new(), Vec::new()),
        |mut q| (std::mem::take(&mut q.tray), std::mem::take(&mut q.menu)),
    );
    for event in &tray_events {
        apply_tray_event(&mut state, event);
    }
    while let Ok(event) = TrayIconEvent::receiver().try_recv() {
        apply_tray_event(&mut state, &event);
    }
    if state.hovered && state.show_window {
        state.hovered = false;
    }
    for event in &menu_events {
        apply_menu_event(&mut state, &event.id.0);
    }
    while let Ok(event) = MenuEvent::receiver().try_recv() {
        apply_menu_event(&mut state, &event.id.0);
    }
    state
}

pub(crate) fn load_icon() -> Option<Icon> {
    const PNG_DATA: &[u8] = include_bytes!("../../../../assets/icons/icon-32.png");
    let decode = || -> Result<Icon, String> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(PNG_DATA));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
        let size = reader.output_buffer_size().ok_or("PNG 尺寸无效")?;
        let mut buffer = vec![0_u8; size];
        let frame = reader
            .next_frame(&mut buffer)
            .map_err(|error| error.to_string())?;
        let bytes = buffer.get(..frame.buffer_size()).ok_or("PNG 缓冲越界")?;
        let rgba = match frame.color_type {
            png::ColorType::Rgba => bytes.to_vec(),
            png::ColorType::Rgb => bytes
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[r, g, b]| [r, g, b, 255])
                .collect(),
            other => return Err(format!("unsupported tray icon color type: {other:?}")),
        };
        Icon::from_rgba(rgba, frame.width, frame.height).map_err(|error| error.to_string())
    };
    decode().ok().or_else(|| {
        let (width, height) = (16_u32, 16_u32);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                if (3..13).contains(&x) && (3..13).contains(&y) {
                    rgba.extend_from_slice(&[56, 189, 248, 255]);
                } else {
                    rgba.extend_from_slice(&[15, 23, 42, 0]);
                }
            }
        }
        Icon::from_rgba(rgba, width, height).ok()
    })
}

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::TrayController;

#[cfg(not(target_os = "windows"))]
mod unix;
#[cfg(not(target_os = "windows"))]
pub use unix::TrayController;

#[cfg(test)]
mod tests;
