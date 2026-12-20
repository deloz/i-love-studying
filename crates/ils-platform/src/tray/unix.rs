use ils_domain::model::UiSnapshot;
use ils_domain::tray_summary::TraySummary;
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

use super::{TRAY_OPEN_ID, TRAY_QUIT_ID, TrayEventState, drain_tray_and_menu_events, load_icon};

const TRAY_STATUS_ID: &str = "ils.tray.status";
const TRAY_PROGRESS_ID: &str = "ils.tray.progress";

fn truncate_menu_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

pub struct TrayController {
    tray: TrayIcon,
    status_item: MenuItem,
    progress_item: MenuItem,
    _open_item: MenuItem,
    _quit_item: MenuItem,
    last_paint_key: Option<(u64, u64, u64)>,
}

impl std::fmt::Debug for TrayController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayController")
            .field("last_paint_key", &self.last_paint_key)
            .finish_non_exhaustive()
    }
}

impl TrayController {
    #[must_use]
    pub fn new() -> Option<Self> {
        let menu = Menu::new();
        let status_item = MenuItem::with_id(TRAY_STATUS_ID, "我爱学习 · 未开始", false, None);
        let progress_item = MenuItem::with_id(TRAY_PROGRESS_ID, "进度：尚未开始", false, None);
        let sep1 = PredefinedMenuItem::separator();
        let open_item = MenuItem::with_id(TRAY_OPEN_ID, "显示主窗口", true, None);
        let sep2 = PredefinedMenuItem::separator();
        let quit_item = MenuItem::with_id(TRAY_QUIT_ID, "退出", true, None);
        menu.append_items(&[
            &status_item,
            &progress_item,
            &sep1,
            &open_item,
            &sep2,
            &quit_item,
        ])
        .ok()?;
        let icon = load_icon()?;
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_tooltip("我爱学习")
            .with_menu_on_left_click(true)
            .build()
            .ok()?;
        Some(Self {
            tray,
            status_item,
            progress_item,
            _open_item: open_item,
            _quit_item: quit_item,
            last_paint_key: None,
        })
    }

    pub fn hide_popup(&mut self) {}

    pub fn tick(&mut self, snapshot: &UiSnapshot) -> TrayEventState {
        let events = drain_tray_and_menu_events();
        let summary = TraySummary::from_snapshot(snapshot);
        let key = summary.paint_key();
        if self.last_paint_key != Some(key) {
            self.status_item.set_text(format!(
                "{} · {}",
                summary.status_label,
                truncate_menu_text(&summary.video_text, 44)
            ));
            self.progress_item.set_text(format!(
                "进度 {} ({}) · 可学 {}",
                summary.percent_text, summary.progress_text, summary.remaining_credit
            ));
            let _ = self.tray.set_tooltip(Some(summary.plain_text()));
            self.last_paint_key = Some(key);
        }
        events
    }
}
