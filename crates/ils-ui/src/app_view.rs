//! Root GPUI view coordinating snapshots, `WebView` commands, tray events, and
//! dynamic power/sleep assertions without periodic polling.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use gpui::{
    ActivityGuard, AnyWindowHandle, ClipboardItem, Context, Entity, FocusHandle, Focusable, Render,
    ScrollHandle, SharedString, Subscription, Task, Window, actions, div, point, prelude::*, px,
    rgb,
};
use ils_domain::catalog_view::{
    CHAPTER_PAGE_SIZE, CourseFilter, CourseSort, filter_and_sort_indices,
};
use ils_domain::model::{CourseStatus, LoginState, RunStatus, UiSnapshot};
use ils_domain::{ConfigError, SchoolConfig};
use ils_engine::{
    EngineMsg, SharedState, UiAction, UiEffect, UiWakeup, WebViewCmd, WebViewLifecycleEvent,
};
use ils_platform::tray::TrayController;
use ils_storage::SessionVault;
use ils_webview::{NativeParentHandle, WebViewBounds, WebViewHost, WebViewHostConfig};

use crate::components::render_webview_slot;
use crate::components::text_input::{TextInput, TextInputEvent};
use crate::theme::{
    COLOR_BORDER, COLOR_GUARD_BORDER, COLOR_GUARD_TEXT, COLOR_NOTICE_BG, COLOR_PANEL, COLOR_ROOT,
    COLOR_TEXT, LEFT_PANEL_W, shared_str, ui_font_family,
};
use crate::views::{
    catalog::render_catalog,
    chapters::render_chapters_view,
    courses::render_courses,
    header::render_header,
    logs::{format_diagnostic_logs, render_logs},
    notice::render_notice_card,
    overview::render_overview,
    run_banner::render_run_banner,
    settings::render_settings,
    setup_modal::render_setup_modal,
    tabs::render_tabs,
};

actions!(root_view, [DismissOverlay]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListTab {
    Courses,
    Chapters,
    Catalog,
}

impl ListTab {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Courses => "课程",
            Self::Chapters => "章节",
            Self::Catalog => "目录",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageTarget {
    Courses,
    Chapters { plan_id: i64 },
    Coursewares { plan_id: i64, chapter_id: i64 },
    Catalog,
}

struct CourseListCache {
    courses_ptr: usize,
    courses_len: usize,
    filter: CourseFilter,
    sort: CourseSort,
    indices: Vec<usize>,
}

impl CourseListCache {
    fn new() -> Self {
        Self {
            courses_ptr: 0,
            courses_len: 0,
            filter: CourseFilter::All,
            sort: CourseSort::Default,
            indices: Vec::new(),
        }
    }

    fn get_or_recompute(
        &mut self,
        courses: &[ils_domain::model::CourseProgressItem],
        filter: CourseFilter,
        sort: CourseSort,
    ) -> &[usize] {
        let ptr = courses.as_ptr() as usize;
        let len = courses.len();
        if self.courses_ptr != ptr
            || self.courses_len != len
            || self.filter != filter
            || self.sort != sort
        {
            self.indices = filter_and_sort_indices(courses, filter, sort, "");
            self.courses_ptr = ptr;
            self.courses_len = len;
            self.filter = filter;
            self.sort = sort;
        }
        &self.indices
    }
}

/// UI-thread POD mailbox separating GPUI layout/observer callbacks from `WebViewHost` calls.
#[derive(Debug, Default)]
pub(crate) struct WebViewSlotState {
    last_queued_bounds: Option<WebViewBounds>,
    pending_bounds: Option<WebViewBounds>,
    invalidate_bounds: bool,
    pending_memory_low: Option<bool>,
    pending_visible: Option<bool>,
    show_companion: bool,
}

impl WebViewSlotState {
    pub(crate) fn queue_bounds(&mut self, next: WebViewBounds) -> bool {
        if !next.is_usable() {
            return false;
        }
        let changed = self
            .last_queued_bounds
            .is_none_or(|prev| next.differs_from(prev));
        if changed {
            self.last_queued_bounds = Some(next);
            self.pending_bounds = Some(next);
        }
        changed
    }

    fn request_invalidate(&mut self) {
        self.invalidate_bounds = true;
        self.last_queued_bounds = None;
    }
}

pub struct RootViewConfig {
    pub shared: SharedState,
    pub engine_tx: Sender<EngineMsg>,
    pub ui_tx: async_channel::Sender<UiWakeup>,
    pub ui_rx: async_channel::Receiver<UiWakeup>,
    pub parent_handle: Option<NativeParentHandle>,
    pub webview_data: Option<PathBuf>,
    pub initial_home_url: Option<String>,
    pub vault: SessionVault,
    pub tray: Option<TrayController>,
    pub window_handle: Option<AnyWindowHandle>,
    pub quitting: Arc<AtomicBool>,
    pub config_path_hint: String,
    pub log_dir_hint: String,
}

impl std::fmt::Debug for RootViewConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RootViewConfig")
            .field("config_path_hint", &self.config_path_hint)
            .field("log_dir_hint", &self.log_dir_hint)
            .finish_non_exhaustive()
    }
}

pub struct RootView {
    state: Arc<UiSnapshot>,
    shared: SharedState,
    engine_tx: Sender<EngineMsg>,
    ui_tx: async_channel::Sender<UiWakeup>,
    slot_state: Rc<RefCell<WebViewSlotState>>,
    is_companion: bool,
    webview_error: Option<String>,
    tray: Option<TrayController>,
    window_handle: Option<AnyWindowHandle>,
    quitting: Arc<AtomicBool>,
    config_path_hint: SharedString,
    log_dir_hint: SharedString,
    course_cache: CourseListCache,
    logs_expanded: bool,
    logs_copied: bool,
    logs_copy_reset_task: Option<Task<()>>,
    overview_collapsed: bool,
    settings_open: bool,
    editing_account: bool,
    config_form_error: Option<SharedString>,
    focus_handle: FocusHandle,
    corpid_input: Entity<TextInput>,
    appid_input: Entity<TextInput>,
    course_appid_input: Entity<TextInput>,
    draft_refresh: u64,
    draft_course_check_min: u64,
    draft_auto_advance: bool,
    draft_muted: bool,
    log_scroll: ScrollHandle,
    body_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    last_log_marker: Arc<str>,
    list_tab: ListTab,
    course_filter: CourseFilter,
    list_sort: CourseSort,
    course_page: usize,
    chapter_plan_id: Option<i64>,
    chapter_page: usize,
    chapterware_page: usize,
    expanded_chapter_id: Option<i64>,
    catalog_page: usize,
    _wakeup_task: Task<()>,
    _subscriptions: Vec<Subscription>,
    app_nap_guard: Option<ActivityGuard>,
    idle_sleep_guard: Option<ActivityGuard>,
    idle_sleep_task: Option<Task<()>>,
}

impl std::fmt::Debug for RootView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RootView")
            .field("list_tab", &self.list_tab)
            .field("logs_expanded", &self.logs_expanded)
            .field("settings_open", &self.settings_open)
            .finish_non_exhaustive()
    }
}

impl RootView {
    pub fn new(config: RootViewConfig, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let initial_state = config.shared.take_snapshot();
        let last_log_marker = initial_state
            .logs
            .last()
            .map_or_else(|| Arc::from(""), |entry| Arc::clone(&entry.id));
        let ui_tx = config.ui_tx;
        let ui_rx = config.ui_rx;
        let slot_state = Rc::new(RefCell::new(WebViewSlotState::default()));

        let worker_slot = Rc::clone(&slot_state);
        let worker_shared = config.shared.clone();
        let worker_engine_tx = config.engine_tx.clone();
        let worker_ui_tx = ui_tx.clone();
        let parent_handle = config.parent_handle;
        let webview_data = config.webview_data;
        let initial_home_url = config.initial_home_url;
        let vault_path = config.vault.path().to_path_buf();

        // Own and drive `WebViewHost` exclusively outside `this.update` so nested
        // OS message pumps (WebView2 COM, GTK, AppKit) never re-enter `App::borrow_mut`.
        let wakeup_task = cx.spawn(async move |this, cx| {
            let create_webview = |home_url: String| -> (Option<WebViewHost>, Option<String>) {
                match parent_handle {
                    Some(parent) => match WebViewHost::create(
                        &parent,
                        WebViewHostConfig {
                            data_dir: webview_data.clone(),
                            home_url,
                        },
                        SessionVault::new(vault_path.clone()),
                        &worker_shared,
                        &worker_engine_tx,
                        worker_ui_tx.clone(),
                    ) {
                        Ok(host) => (Some(host), None),
                        Err(err) => {
                            let msg = err.to_string();
                            tracing::error!(error = %msg, "failed to create WebView host");
                            let _ = worker_engine_tx.send(EngineMsg::WebViewEvent(
                                WebViewLifecycleEvent::InitFailed(msg.clone()),
                            ));
                            (None, Some(msg))
                        }
                    },
                    None => (None, Some("未能获取原生窗口句柄".to_string())),
                }
            };

            let (mut webview, init_error) = match initial_home_url {
                Some(home_url) => create_webview(home_url),
                None => (None, None),
            };

            let is_companion = webview
                .as_ref()
                .is_some_and(WebViewHost::is_companion_window);
            if let Some(wv) = &mut webview {
                apply_slot_state(wv, &worker_slot, true);
            }
            if this
                .update(cx, |root: &mut RootView, cx| {
                    root.is_companion = is_companion;
                    root.webview_error = init_error;
                    cx.notify();
                })
                .is_err()
            {
                if let Some(wv) = &mut webview
                    && let Err(err) = wv.snapshot_cookies()
                {
                    tracing::warn!(error = %err, "failed to snapshot cookies on early exit");
                }
                return;
            }

            let mut retry_task: Option<Task<()>> = None;

            while let Ok(first) = ui_rx.recv().await {
                let mut batch = vec![first];
                while let Ok(next) = ui_rx.try_recv() {
                    batch.push(next);
                }

                // Phase A: run all native WebView/COM/GTK calls with zero GPUI `App` borrow held.
                let mut ui_batch = Vec::with_capacity(batch.len());
                let mut needs_retry_check = false;
                let mut host_state_update: Option<(bool, Option<String>)> = None;
                for wakeup in batch {
                    match wakeup {
                        UiWakeup::WebViewCmd(cmd) => {
                            if webview.is_none()
                                && let WebViewCmd::Navigate(url) = &cmd
                                && !url.is_empty()
                                && url != "about:blank"
                            {
                                let (created, err) = create_webview(url.clone());
                                let companion = created
                                    .as_ref()
                                    .is_some_and(WebViewHost::is_companion_window);
                                webview = created;
                                if let Some(wv) = &mut webview {
                                    apply_slot_state(wv, &worker_slot, true);
                                    needs_retry_check = true;
                                }
                                host_state_update = Some((companion, err));
                                continue;
                            }
                            if let Some(wv) = &mut webview {
                                execute_webview_cmd(wv, cmd, &mut needs_retry_check);
                            }
                        }
                        UiWakeup::SyncWebView => {}
                        UiWakeup::LinuxGtkPending => {
                            if let Some(wv) = &webview {
                                wv.drain_platform_events();
                            }
                        }
                        UiWakeup::HideMainWindow => {
                            let native_hidden = parent_handle
                                .as_ref()
                                .is_some_and(ils_platform::hide_native_window);
                            if let Some(wv) = &mut webview
                                && wv.is_companion_window()
                            {
                                wv.set_visible(false);
                            }
                            if !native_hidden {
                                ui_batch.push(UiWakeup::HideMainWindow);
                            }
                        }
                        UiWakeup::ShowMainWindow => {
                            if let Some(wv) = &mut webview {
                                if wv.is_companion_window() {
                                    wv.set_visible(true);
                                    wv.show_companion();
                                } else {
                                    worker_slot.borrow_mut().request_invalidate();
                                }
                            }
                            if let Some(parent) = &parent_handle {
                                let _ = ils_platform::show_native_window(parent);
                            }
                            ui_batch.push(UiWakeup::ShowMainWindow);
                        }
                        UiWakeup::QuitRequested => {
                            if let Some(wv) = &mut webview
                                && let Err(err) = wv.snapshot_cookies()
                            {
                                tracing::warn!(error = %err, "failed to snapshot cookies on quit");
                            }
                            ui_batch.push(UiWakeup::QuitRequested);
                        }
                        other => ui_batch.push(other),
                    }
                }
                if let Some(wv) = &mut webview {
                    apply_slot_state(wv, &worker_slot, false);
                }
                if needs_retry_check {
                    let deadline = webview.as_ref().and_then(WebViewHost::next_retry_deadline);
                    retry_task = deadline.map(|due| {
                        let delay = due.saturating_duration_since(Instant::now());
                        let retry_tx = worker_ui_tx.clone();
                        let bg = cx.background_executor().clone();
                        let timer_bg = bg.clone();
                        bg.spawn(async move {
                            timer_bg.timer(delay).await;
                            let _ = retry_tx
                                .try_send(UiWakeup::WebViewCmd(WebViewCmd::Eval(String::new())));
                        })
                    });
                }

                // Phase B: update pure GPUI state only when non-WebView wakeups or host changes arrive.
                if (!ui_batch.is_empty() || host_state_update.is_some())
                    && this
                        .update(cx, |root: &mut RootView, cx| {
                            if let Some((companion, err)) = host_state_update {
                                root.is_companion = companion;
                                root.webview_error = err;
                                cx.notify();
                            }
                            if !ui_batch.is_empty() {
                                root.handle_ui_wakeups(ui_batch, cx);
                            }
                        })
                        .is_err()
                {
                    break;
                }
            }
            drop(retry_task);

            if let Some(wv) = &mut webview
                && let Err(err) = wv.snapshot_cookies()
            {
                tracing::warn!(error = %err, "failed to snapshot cookies on teardown");
            }
        });

        let corpid_input = cx.new(|cx| {
            TextInput::new(
                "input-corpid",
                "请输入企业 ID（例如 wp... / ww...）",
                &initial_state.config.corpid,
                cx,
            )
        });
        let appid_input = cx.new(|cx| {
            TextInput::new(
                "input-appid",
                "请输入应用 ID（例如 1003）",
                &initial_state.config.appid,
                cx,
            )
        });
        let course_appid_input = cx.new(|cx| {
            TextInput::new(
                "input-course-appid",
                "默认 35",
                &initial_state.config.course_appid,
                cx,
            )
        });

        if initial_state.login == LoginState::NeedConfig {
            window.focus(&corpid_input.focus_handle(cx), cx);
        }

        let bounds_slot = Rc::clone(&slot_state);
        let bounds_tx = ui_tx.clone();
        let display_slot = Rc::clone(&slot_state);
        let display_tx = ui_tx.clone();
        let vis_slot = Rc::clone(&slot_state);
        let vis_tx = ui_tx.clone();

        let subscriptions = vec![
            cx.observe_window_bounds(window, move |_this, _window, cx| {
                bounds_slot.borrow_mut().request_invalidate();
                let _ = bounds_tx.try_send(UiWakeup::SyncWebView);
                cx.notify();
            }),
            cx.observe_window_display(window, move |_this, _window, cx| {
                display_slot.borrow_mut().request_invalidate();
                let _ = display_tx.try_send(UiWakeup::SyncWebView);
                cx.notify();
            }),
            cx.observe_window_visibility(window, move |_this, visibility, _window, _cx| {
                vis_slot.borrow_mut().pending_memory_low = Some(!visibility.is_visible());
                let _ = vis_tx.try_send(UiWakeup::SyncWebView);
            }),
            cx.subscribe_in(&corpid_input, window, |this, _, event, window, cx| {
                this.handle_input_event(0, *event, window, cx);
            }),
            cx.subscribe_in(&appid_input, window, |this, _, event, window, cx| {
                this.handle_input_event(1, *event, window, cx);
            }),
            cx.subscribe_in(&course_appid_input, window, |this, _, event, window, cx| {
                this.handle_input_event(2, *event, window, cx);
            }),
        ];

        let initial_config_error = (initial_state.login == LoginState::NeedConfig
            && (!initial_state.config.corpid.is_empty() || !initial_state.config.appid.is_empty()))
        .then(|| initial_state.config.validate_school_ids().err())
        .flatten()
        .map(|err| SharedString::from(err.to_string()));

        let mut view = Self {
            draft_refresh: initial_state.config.auto_refresh_sec,
            draft_course_check_min: initial_state.config.course_check_interval_min,
            draft_auto_advance: initial_state.config.auto_advance,
            draft_muted: initial_state.config.muted_autoplay,
            state: initial_state,
            shared: config.shared,
            engine_tx: config.engine_tx,
            ui_tx,
            slot_state,
            is_companion: false,
            webview_error: None,
            tray: config.tray,
            window_handle: config.window_handle,
            quitting: config.quitting,
            config_path_hint: SharedString::from(config.config_path_hint),
            log_dir_hint: SharedString::from(config.log_dir_hint),
            course_cache: CourseListCache::new(),
            logs_expanded: false,
            logs_copied: false,
            logs_copy_reset_task: None,
            overview_collapsed: false,
            settings_open: false,
            editing_account: false,
            config_form_error: initial_config_error,
            focus_handle: cx.focus_handle(),
            corpid_input,
            appid_input,
            course_appid_input,
            log_scroll: ScrollHandle::new(),
            body_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            last_log_marker,
            list_tab: ListTab::Courses,
            course_filter: CourseFilter::All,
            list_sort: CourseSort::Default,
            course_page: 0,
            chapter_plan_id: None,
            chapter_page: 0,
            chapterware_page: 0,
            expanded_chapter_id: None,
            catalog_page: 0,
            _wakeup_task: wakeup_task,
            _subscriptions: subscriptions,
            app_nap_guard: None,
            idle_sleep_guard: None,
            idle_sleep_task: None,
        };
        view.ensure_chapter_selection();
        view.reconcile_power_guards(cx);
        view
    }

    #[must_use]
    pub fn state(&self) -> &Arc<UiSnapshot> {
        &self.state
    }

    #[must_use]
    pub fn webview_error(&self) -> Option<&str> {
        self.webview_error.as_deref()
    }

    #[must_use]
    pub fn is_companion_webview(&self) -> bool {
        self.is_companion
    }

    pub(crate) fn webview_slot_state(&self) -> Rc<RefCell<WebViewSlotState>> {
        Rc::clone(&self.slot_state)
    }

    pub(crate) fn ui_tx(&self) -> &async_channel::Sender<UiWakeup> {
        &self.ui_tx
    }

    pub fn show_companion_webview(&self) {
        self.slot_state.borrow_mut().show_companion = true;
        let _ = self.ui_tx.try_send(UiWakeup::SyncWebView);
    }

    #[must_use]
    pub fn list_tab(&self) -> ListTab {
        self.list_tab
    }

    pub fn set_list_tab(&mut self, tab: ListTab) {
        if self.list_tab != tab {
            self.list_tab = tab;
            self.reset_list_scroll();
        }
    }

    #[must_use]
    pub fn course_filter(&self) -> CourseFilter {
        self.course_filter
    }

    #[must_use]
    pub fn course_sort(&self) -> CourseSort {
        self.list_sort
    }

    #[must_use]
    pub fn course_page(&self) -> usize {
        self.course_page
    }

    pub fn set_course_page(&mut self, page: usize) {
        self.course_page = page;
    }

    #[must_use]
    pub fn chapter_plan_id(&self) -> Option<i64> {
        self.chapter_plan_id
    }

    #[must_use]
    pub fn chapter_page(&self) -> usize {
        self.chapter_page
    }

    #[must_use]
    pub fn chapterware_page(&self) -> usize {
        self.chapterware_page
    }

    #[must_use]
    pub fn expanded_chapter_id(&self) -> Option<i64> {
        self.expanded_chapter_id
    }

    #[must_use]
    pub fn catalog_page(&self) -> usize {
        self.catalog_page
    }

    #[must_use]
    pub fn logs_expanded(&self) -> bool {
        self.logs_expanded
    }

    #[must_use]
    pub fn logs_copied(&self) -> bool {
        self.logs_copied
    }

    #[must_use]
    pub fn log_dir_hint(&self) -> &SharedString {
        &self.log_dir_hint
    }

    pub fn copy_diagnostic_logs(&mut self, cx: &mut Context<'_, Self>) {
        let report = format_diagnostic_logs(&self.state, self.log_dir_hint.as_ref());
        cx.write_to_clipboard(ClipboardItem::new_string(report));
        self.logs_copied = true;
        self.logs_copy_reset_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |root: &mut RootView, cx| {
                root.logs_copied = false;
                root.logs_copy_reset_task = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    #[must_use]
    pub(crate) fn overview_collapsed(&self) -> bool {
        self.overview_collapsed
    }

    pub(crate) fn toggle_overview(&mut self) {
        self.overview_collapsed = !self.overview_collapsed;
    }

    #[must_use]
    pub fn log_scroll(&self) -> &ScrollHandle {
        &self.log_scroll
    }

    #[must_use]
    pub(crate) fn settings_scroll(&self) -> &ScrollHandle {
        &self.settings_scroll
    }

    pub(crate) fn reset_list_scroll(&self) {
        self.body_scroll.set_offset(point(px(0.0), px(0.0)));
    }

    #[must_use]
    pub fn draft_refresh(&self) -> u64 {
        self.draft_refresh
    }

    pub fn set_draft_refresh(&mut self, value: u64) {
        self.draft_refresh = value;
    }

    #[must_use]
    pub fn draft_course_check_min(&self) -> u64 {
        self.draft_course_check_min
    }

    pub fn set_draft_course_check_min(&mut self, value: u64) {
        self.draft_course_check_min = value;
    }

    #[must_use]
    pub fn draft_auto_advance(&self) -> bool {
        self.draft_auto_advance
    }

    pub fn toggle_draft_auto_advance(&mut self) {
        self.draft_auto_advance = !self.draft_auto_advance;
    }

    #[must_use]
    pub fn draft_muted(&self) -> bool {
        self.draft_muted
    }

    pub fn toggle_draft_muted(&mut self) {
        self.draft_muted = !self.draft_muted;
    }

    #[must_use]
    pub fn config_path_hint(&self) -> &SharedString {
        &self.config_path_hint
    }

    #[must_use]
    pub(crate) fn editing_account(&self) -> bool {
        self.editing_account
    }

    #[must_use]
    pub(crate) fn config_form_error(&self) -> Option<&SharedString> {
        self.config_form_error.as_ref()
    }

    pub(crate) fn corpid_input(&self) -> &Entity<TextInput> {
        &self.corpid_input
    }

    pub(crate) fn appid_input(&self) -> &Entity<TextInput> {
        &self.appid_input
    }

    pub(crate) fn course_appid_input(&self) -> &Entity<TextInput> {
        &self.course_appid_input
    }

    fn sync_account_inputs(&self, cx: &mut Context<'_, Self>) {
        let cfg = &self.state.config;
        let corpid = cfg.corpid.clone();
        let appid = cfg.appid.clone();
        let course_appid = cfg.course_appid.clone();
        self.corpid_input
            .update(cx, |input, cx| input.set_value(&corpid, cx));
        self.appid_input
            .update(cx, |input, cx| input.set_value(&appid, cx));
        self.course_appid_input
            .update(cx, |input, cx| input.set_value(&course_appid, cx));
    }

    fn clear_input_invalid_states(&self, cx: &mut Context<'_, Self>) {
        self.corpid_input
            .update(cx, |input, cx| input.set_invalid(false, cx));
        self.appid_input
            .update(cx, |input, cx| input.set_invalid(false, cx));
        self.course_appid_input
            .update(cx, |input, cx| input.set_invalid(false, cx));
    }

    fn apply_config_error(
        &mut self,
        err: ConfigError,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.clear_input_invalid_states(cx);
        let target = match err {
            ConfigError::MissingCorpId | ConfigError::InvalidCorpId => &self.corpid_input,
            ConfigError::SwappedSchoolIds => {
                self.appid_input
                    .update(cx, |input, cx| input.set_invalid(true, cx));
                &self.corpid_input
            }
            ConfigError::MissingAppId
            | ConfigError::InvalidAppId
            | ConfigError::AppIdMatchesCourseAppId => &self.appid_input,
            ConfigError::InvalidCourseAppId => &self.course_appid_input,
        };
        target.update(cx, |input, cx| input.set_invalid(true, cx));
        window.focus(&target.focus_handle(cx), cx);
        self.config_form_error = Some(SharedString::from(err.to_string()));
        cx.notify();
    }

    fn dismiss_overlay(
        &mut self,
        _action: &DismissOverlay,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.editing_account {
            self.editing_account = false;
            self.config_form_error = None;
            self.clear_input_invalid_states(cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else if self.settings_open {
            self.close_settings();
            self.clear_input_invalid_states(cx);
            cx.notify();
        }
    }

    pub(crate) fn toggle_account_edit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.editing_account = !self.editing_account;
        self.config_form_error = None;
        self.clear_input_invalid_states(cx);
        if self.editing_account {
            self.sync_account_inputs(cx);
            window.focus(&self.corpid_input.focus_handle(cx), cx);
        } else {
            window.focus(&self.focus_handle, cx);
        }
        cx.notify();
    }

    fn handle_input_event(
        &mut self,
        index: usize,
        event: TextInputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let in_setup = self.state.login == LoginState::NeedConfig;
        match event {
            TextInputEvent::Changed => {
                if self.config_form_error.is_some() {
                    self.config_form_error = None;
                    cx.notify();
                }
            }
            TextInputEvent::Submit => {
                if in_setup {
                    self.submit_setup_config(window, cx);
                } else if self.settings_open {
                    self.submit_settings(window, cx);
                }
            }
            TextInputEvent::FocusNext => {
                let target = if in_setup {
                    if index == 0 {
                        &self.appid_input
                    } else {
                        &self.corpid_input
                    }
                } else {
                    match index {
                        0 => &self.appid_input,
                        1 => &self.course_appid_input,
                        _ => &self.corpid_input,
                    }
                };
                window.focus(&target.focus_handle(cx), cx);
            }
            TextInputEvent::FocusPrev => {
                let target = if in_setup {
                    if index == 0 {
                        &self.appid_input
                    } else {
                        &self.corpid_input
                    }
                } else {
                    match index {
                        0 => &self.course_appid_input,
                        1 => &self.corpid_input,
                        _ => &self.appid_input,
                    }
                };
                window.focus(&target.focus_handle(cx), cx);
            }
        }
    }

    pub(crate) fn submit_setup_config(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut corpid = self.corpid_input.read(cx).value().to_string();
        let mut appid = self.appid_input.read(cx).value().to_string();
        let current = &self.state.config;
        let mut course_appid = current.course_appid.clone();
        if let Some(parsed) = ils_domain::urls::parse_school_url_ids(&corpid)
            .or_else(|| ils_domain::urls::parse_school_url_ids(&appid))
        {
            if let Some(c) = parsed.corpid {
                corpid = c;
                self.corpid_input
                    .update(cx, |input, cx| input.set_value(&corpid, cx));
            }
            if let Some(a) = parsed.appid {
                appid = a;
                self.appid_input
                    .update(cx, |input, cx| input.set_value(&appid, cx));
            }
            if let Some(ca) = parsed.course_appid {
                course_appid = ca;
                self.course_appid_input
                    .update(cx, |input, cx| input.set_value(&course_appid, cx));
            }
        }
        let next = SchoolConfig {
            appid,
            corpid,
            course_appid,
            auto_refresh_sec: current.auto_refresh_sec,
            course_check_interval_min: current.course_check_interval_min,
            auto_advance: current.auto_advance,
            muted_autoplay: current.muted_autoplay,
        }
        .normalized();
        if let Err(err) = next.validate_school_ids() {
            self.apply_config_error(err, window, cx);
            return;
        }
        self.config_form_error = None;
        self.clear_input_invalid_states(cx);
        self.save_config(next);
        cx.notify();
    }

    pub(crate) fn submit_settings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let current = &self.state.config;
        let (appid, corpid, course_appid) = if self.editing_account {
            let mut appid = self.appid_input.read(cx).value().to_string();
            let mut corpid = self.corpid_input.read(cx).value().to_string();
            let mut course_appid = self.course_appid_input.read(cx).value().to_string();
            if let Some(parsed) = ils_domain::urls::parse_school_url_ids(&corpid)
                .or_else(|| ils_domain::urls::parse_school_url_ids(&appid))
                .or_else(|| ils_domain::urls::parse_school_url_ids(&course_appid))
            {
                if let Some(c) = parsed.corpid {
                    corpid = c;
                    self.corpid_input
                        .update(cx, |input, cx| input.set_value(&corpid, cx));
                }
                if let Some(a) = parsed.appid {
                    appid = a;
                    self.appid_input
                        .update(cx, |input, cx| input.set_value(&appid, cx));
                }
                if let Some(ca) = parsed.course_appid {
                    course_appid = ca;
                    self.course_appid_input
                        .update(cx, |input, cx| input.set_value(&course_appid, cx));
                }
            }
            (appid, corpid, course_appid)
        } else {
            (
                current.appid.clone(),
                current.corpid.clone(),
                current.course_appid.clone(),
            )
        };
        let next = SchoolConfig {
            appid,
            corpid,
            course_appid,
            auto_refresh_sec: self.draft_refresh,
            course_check_interval_min: self.draft_course_check_min,
            auto_advance: self.draft_auto_advance,
            muted_autoplay: self.draft_muted,
        }
        .normalized();
        if self.editing_account
            && let Err(err) = next.validate_school_ids()
        {
            self.apply_config_error(err, window, cx);
            return;
        }
        self.config_form_error = None;
        self.clear_input_invalid_states(cx);
        self.editing_account = false;
        self.save_config(next);
        self.close_settings();
        cx.notify();
    }

    pub(crate) fn request_quit(&self) {
        let _ = self.ui_tx.try_send(UiWakeup::QuitRequested);
    }

    pub fn filtered_course_indices(&mut self) -> &[usize] {
        self.course_cache
            .get_or_recompute(&self.state.courses, self.course_filter, self.list_sort)
    }

    pub(crate) fn set_course_filter(&mut self, filter: CourseFilter) {
        if self.course_filter != filter {
            self.course_filter = filter;
            self.course_page = 0;
            self.reset_list_scroll();
        }
    }

    #[allow(dead_code)]
    pub fn cycle_course_filter(&mut self) {
        let next = match self.course_filter {
            CourseFilter::All => CourseFilter::InProgress,
            CourseFilter::InProgress => CourseFilter::Completed,
            CourseFilter::Completed => CourseFilter::All,
        };
        self.set_course_filter(next);
    }

    pub fn cycle_course_sort(&mut self) {
        self.list_sort = match self.list_sort {
            CourseSort::Default => CourseSort::ProgressAsc,
            CourseSort::ProgressAsc => CourseSort::ProgressDesc,
            CourseSort::ProgressDesc => CourseSort::Name,
            CourseSort::Name => CourseSort::Default,
        };
        self.course_page = 0;
        self.reset_list_scroll();
    }

    pub fn page_prev(&mut self, target: PageTarget) -> bool {
        let current = self.page_mut(target);
        if *current > 0 {
            *current -= 1;
            self.reset_list_scroll();
            true
        } else {
            false
        }
    }

    pub fn page_next(&mut self, target: PageTarget, total_pages: usize) -> bool {
        let current = self.page_mut(target);
        if *current + 1 < total_pages {
            *current += 1;
            self.reset_list_scroll();
            true
        } else {
            false
        }
    }

    fn page_mut(&mut self, target: PageTarget) -> &mut usize {
        match target {
            PageTarget::Courses => &mut self.course_page,
            PageTarget::Chapters { .. } => &mut self.chapter_page,
            PageTarget::Coursewares { .. } => &mut self.chapterware_page,
            PageTarget::Catalog => &mut self.catalog_page,
        }
    }

    pub fn select_chapter_course(&mut self, study_plan_id: i64) {
        if self.chapter_plan_id != Some(study_plan_id) {
            self.chapter_plan_id = Some(study_plan_id);
        }
        self.chapter_page = self.default_chapter_page();
        self.chapterware_page = 0;
        self.expanded_chapter_id = self.default_chapter_id(study_plan_id);
        self.list_tab = ListTab::Chapters;
        self.reset_list_scroll();
    }

    pub fn toggle_chapter(&mut self, chapter_id: i64) {
        self.expanded_chapter_id = if self.expanded_chapter_id == Some(chapter_id) {
            None
        } else {
            Some(chapter_id)
        };
        self.chapterware_page = 0;
    }

    pub fn open_settings(&mut self) {
        self.draft_refresh = self.state.config.auto_refresh_sec;
        self.draft_course_check_min = self.state.config.course_check_interval_min;
        self.draft_auto_advance = self.state.config.auto_advance;
        self.draft_muted = self.state.config.muted_autoplay;
        self.editing_account = false;
        self.config_form_error = None;
        self.settings_scroll.set_offset(point(px(0.0), px(0.0)));
        self.settings_open = true;
        self.shared.ui_settings_open.store(true, Ordering::Relaxed);
    }

    pub(crate) fn open_settings_in_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_settings();
        self.clear_input_invalid_states(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn close_settings_in_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_settings();
        self.clear_input_invalid_states(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub fn close_settings(&mut self) {
        self.settings_open = false;
        self.editing_account = false;
        self.config_form_error = None;
        self.shared.ui_settings_open.store(false, Ordering::Relaxed);
    }

    pub fn toggle_logs(&mut self) {
        self.logs_expanded = !self.logs_expanded;
        self.shared
            .ui_logs_expanded
            .store(self.logs_expanded, Ordering::Relaxed);
        if self.logs_expanded {
            self.log_scroll.scroll_to_bottom();
        }
    }

    pub fn start_run(&self) {
        let _ = self.engine_tx.send(EngineMsg::UiAction(UiAction::StartRun));
    }

    pub fn pause_run(&self) {
        let _ = self.engine_tx.send(EngineMsg::UiAction(UiAction::PauseRun));
    }

    pub fn sync_now(&self, silent: bool) {
        let _ = self
            .engine_tx
            .send(EngineMsg::UiAction(UiAction::SyncNow { silent }));
    }

    pub fn reload_home(&self) {
        let _ = self
            .engine_tx
            .send(EngineMsg::UiAction(UiAction::ReloadHome));
    }

    pub fn clear_logs(&self) {
        let _ = self
            .engine_tx
            .send(EngineMsg::UiAction(UiAction::ClearLogs));
    }

    pub fn launch_course(&self, study_plan_id: i64, courseware_id: Option<i64>) {
        let _ = self
            .engine_tx
            .send(EngineMsg::UiAction(UiAction::LaunchCourse {
                study_plan_id,
                courseware_id,
            }));
    }

    pub fn save_config(&self, config: SchoolConfig) {
        let _ = self
            .engine_tx
            .send(EngineMsg::UiAction(UiAction::UpdateConfig(config)));
    }

    pub fn reset_config(&mut self) {
        let defaults = SchoolConfig::default();
        self.draft_refresh = defaults.auto_refresh_sec;
        self.draft_course_check_min = defaults.course_check_interval_min;
        self.draft_auto_advance = defaults.auto_advance;
        self.draft_muted = defaults.muted_autoplay;
        let _ = self
            .engine_tx
            .send(EngineMsg::UiAction(UiAction::ResetConfig));
    }

    fn handle_ui_wakeups(&mut self, batch: Vec<UiWakeup>, cx: &mut Context<'_, Self>) {
        let mut needs_notify = false;
        let mut snapshot_changed = false;
        let mut check_tray = false;

        for wakeup in batch {
            match wakeup {
                UiWakeup::SnapshotUpdated => {
                    snapshot_changed = true;
                }
                UiWakeup::UiEffect(effect) => {
                    match effect {
                        UiEffect::SetLogsExpanded(expanded) => {
                            self.logs_expanded = expanded;
                            self.shared
                                .ui_logs_expanded
                                .store(expanded, Ordering::Relaxed);
                            if expanded {
                                self.log_scroll.scroll_to_bottom();
                            }
                        }
                        UiEffect::OpenSettings => self.open_settings(),
                        UiEffect::CloseDialog => self.close_settings(),
                    }
                    needs_notify = true;
                }
                UiWakeup::TrayEvent => {
                    check_tray = true;
                }
                UiWakeup::HideMainWindow => {
                    self.hide_main_window(cx);
                }
                UiWakeup::ShowMainWindow => {
                    self.show_main_window(cx);
                }
                UiWakeup::QuitRequested => {
                    self.initiate_quit(cx);
                }
                UiWakeup::WebViewCmd(_) | UiWakeup::LinuxGtkPending | UiWakeup::SyncWebView => {}
            }
        }

        if snapshot_changed {
            let next = self.shared.take_snapshot();
            let newest_marker = next
                .logs
                .last()
                .map_or_else(|| Arc::from(""), |entry| Arc::clone(&entry.id));
            if newest_marker != self.last_log_marker {
                self.last_log_marker = newest_marker;
                if self.logs_expanded && self.logs_pinned_to_bottom() {
                    self.log_scroll.scroll_to_bottom();
                }
            }
            let prev_login = self.state.login;
            self.state = next;
            if (prev_login == LoginState::NeedConfig)
                != (self.state.login == LoginState::NeedConfig)
            {
                let should_show = self.state.login != LoginState::NeedConfig;
                self.slot_state.borrow_mut().pending_visible = Some(should_show);
                let _ = self.ui_tx.try_send(UiWakeup::SyncWebView);
            }
            self.ensure_chapter_selection();
            self.reconcile_power_guards(cx);
            check_tray = true;
            needs_notify = true;
        }

        if check_tray {
            self.handle_tray_events();
        }

        if needs_notify {
            cx.notify();
        }
    }

    fn reconcile_power_guards(&mut self, cx: &mut Context<'_, Self>) {
        let running = self.state.run.status() == RunStatus::Running;
        if running {
            if self.app_nap_guard.is_none() {
                self.app_nap_guard =
                    Some(cx.background_executor().prevent_app_nap("自动学习播放中"));
            }
            if self.idle_sleep_guard.is_none() && self.idle_sleep_task.is_none() {
                let task = cx.prevent_idle_sleep("自动学习播放中");
                self.idle_sleep_task = Some(cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |root: &mut RootView, _cx| {
                        root.idle_sleep_task = None;
                        if root.state.run.status() == RunStatus::Running {
                            match result {
                                Ok(guard) => root.idle_sleep_guard = Some(guard),
                                Err(err) => {
                                    tracing::debug!(error = %err, "idle sleep prevention unavailable");
                                }
                            }
                        }
                    });
                }));
            }
        } else {
            self.app_nap_guard = None;
            self.idle_sleep_guard = None;
            self.idle_sleep_task = None;
        }
    }

    fn handle_tray_events(&mut self) {
        let Some(tray) = self.tray.as_mut() else {
            return;
        };
        let events = tray.tick(&self.state);
        if events.show_window {
            // Route through `wakeup_task` so native window restoration runs outside `App::borrow_mut`.
            let _ = self.ui_tx.try_send(UiWakeup::ShowMainWindow);
        }
        if events.quit {
            let _ = self.engine_tx.send(EngineMsg::ExternalLog {
                level: "info".to_string(),
                source: "tray".to_string(),
                message: "用户从托盘菜单退出".to_string(),
            });
            // Route through `wakeup_task` so cookie snapshotting runs outside `App::borrow_mut`.
            let _ = self.ui_tx.try_send(UiWakeup::QuitRequested);
        }
    }

    fn hide_main_window(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(tray) = self.tray.as_mut() {
            tray.hide_popup();
        }
        #[cfg(target_os = "macos")]
        {
            cx.hide();
        }
        #[cfg(not(target_os = "macos"))]
        {
            if let Some(handle) = self.window_handle {
                let _ = handle.update(cx, |_, window, _| window.minimize_window());
            }
        }
    }

    fn show_main_window(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(tray) = self.tray.as_mut() {
            tray.hide_popup();
        }
        cx.activate(true);
        if let Some(handle) = self.window_handle {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
        cx.notify();
    }

    fn initiate_quit(&mut self, cx: &mut Context<'_, Self>) {
        if self.quitting.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(tray) = self.tray.as_mut() {
            tray.hide_popup();
        }
        let Some(handle) = self.window_handle else {
            self.quitting.store(false, Ordering::Release);
            return;
        };
        if handle
            .update(cx, |_, window, _| window.remove_window())
            .is_err()
        {
            self.quitting.store(false, Ordering::Release);
        }
    }

    fn logs_pinned_to_bottom(&self) -> bool {
        let offset = self.log_scroll.offset().y.as_f32();
        let max = self.log_scroll.max_offset().y.as_f32();
        max <= 1.0 || -offset >= max - 16.0
    }

    fn ensure_chapter_selection(&mut self) {
        let selected_exists = self.chapter_plan_id.is_some_and(|id| {
            self.state
                .courses
                .iter()
                .any(|course| course.study_plan_id == id)
        });
        if !selected_exists {
            self.chapter_plan_id = self.default_chapter_plan_id();
            self.chapter_page = self.default_chapter_page();
            self.chapterware_page = 0;
            self.expanded_chapter_id = self
                .chapter_plan_id
                .and_then(|id| self.default_chapter_id(id));
        }
    }

    fn default_chapter_page(&self) -> usize {
        let Some(plan_id) = self.chapter_plan_id else {
            return 0;
        };
        let Some(course) = self
            .state
            .courses
            .iter()
            .find(|course| course.study_plan_id == plan_id)
        else {
            return 0;
        };
        course
            .chapters
            .iter()
            .position(|chapter| !chapter.finished)
            .unwrap_or(0)
            / CHAPTER_PAGE_SIZE
    }

    fn default_chapter_id(&self, study_plan_id: i64) -> Option<i64> {
        let course = self
            .state
            .courses
            .iter()
            .find(|course| course.study_plan_id == study_plan_id)?;
        course
            .chapters
            .iter()
            .find(|chapter| !chapter.finished)
            .or_else(|| course.chapters.first())
            .map(|chapter| chapter.id)
    }

    fn default_chapter_plan_id(&self) -> Option<i64> {
        let running = self.state.run.course_title.as_ref();
        self.state
            .courses
            .iter()
            .find(|course| course.status == CourseStatus::InProgress)
            .or_else(|| {
                self.state
                    .courses
                    .iter()
                    .find(|course| !running.is_empty() && course.name.as_ref() == running)
            })
            .or_else(|| self.state.courses.first())
            .map(|course| course.study_plan_id)
    }

    fn render_top_deck(&self, cx: &mut Context<'_, Self>) -> gpui::AnyElement {
        let notice = render_notice_card(self, cx);
        let guard_note = self.state.record_guard_note.as_ref().map(shared_str);
        let banner = render_run_banner(self, cx);
        let overview = render_overview(self, cx);

        div()
            .flex_none()
            .w_full()
            .min_w(px(0.0))
            .px_3()
            .pt_2p5()
            .pb_2()
            .flex()
            .flex_col()
            .gap_2()
            .children(notice)
            .when_some(guard_note, |el, note| {
                el.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(rgb(COLOR_NOTICE_BG))
                        .border_1()
                        .border_color(rgb(COLOR_GUARD_BORDER))
                        .text_size(px(11.5))
                        .text_color(rgb(COLOR_GUARD_TEXT))
                        .child(format!("⚠ 计时请求护栏：{note}")),
                )
            })
            .child(banner)
            .child(overview)
            .into_any_element()
    }

    fn render_list_viewport(&mut self, cx: &mut Context<'_, Self>) -> gpui::AnyElement {
        let list = match self.list_tab {
            ListTab::Courses => render_courses(self, cx),
            ListTab::Chapters => render_chapters_view(self, cx),
            ListTab::Catalog => render_catalog(self, cx),
        };
        div()
            .id("body-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .min_w(px(0.0))
            .overflow_x_hidden()
            .overflow_y_scroll()
            .track_scroll(&self.body_scroll)
            .px_3()
            .pb_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(list)
            .into_any_element()
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let header = render_header(self, cx);
        let top_deck = self.render_top_deck(cx);
        let tabs = div()
            .flex_none()
            .w_full()
            .min_w(px(0.0))
            .px_3()
            .pb_2()
            .child(render_tabs(self, cx));
        let list_viewport = self.render_list_viewport(cx);
        let logs = render_logs(self, cx);
        let settings = self.settings_open.then(|| render_settings(self, cx));
        let setup_modal =
            (self.state.login == LoginState::NeedConfig).then(|| render_setup_modal(self, cx));
        let webview_slot = render_webview_slot(self, cx);

        let panel = div()
            .relative()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::dismiss_overlay))
            .w(px(LEFT_PANEL_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(COLOR_PANEL))
            .border_r_1()
            .border_color(rgb(COLOR_BORDER))
            .text_color(rgb(COLOR_TEXT))
            .font_family(ui_font_family())
            .overflow_hidden()
            .child(header)
            .child(top_deck)
            .child(tabs)
            .child(list_viewport)
            .child(logs)
            .children(settings);

        div()
            .relative()
            .flex()
            .flex_row()
            .size_full()
            .bg(rgb(COLOR_ROOT))
            .child(panel)
            .child(webview_slot)
            .children(setup_modal)
    }
}

fn apply_slot_state(
    wv: &mut WebViewHost,
    slot_state: &Rc<RefCell<WebViewSlotState>>,
    use_cached_bounds: bool,
) {
    let (invalidate, bounds, memory_low, visible, show_companion) = {
        let mut guard = slot_state.borrow_mut();
        let invalidate = std::mem::take(&mut guard.invalidate_bounds);
        let bounds = guard.pending_bounds.take().or_else(|| {
            use_cached_bounds
                .then_some(guard.last_queued_bounds)
                .flatten()
        });
        let memory_low = guard.pending_memory_low.take();
        let visible = guard.pending_visible.take();
        let show_companion = std::mem::take(&mut guard.show_companion);
        (invalidate, bounds, memory_low, visible, show_companion)
    };
    if invalidate || use_cached_bounds {
        wv.invalidate_bounds();
    }
    if let Some(rect) = bounds {
        wv.sync_bounds(rect);
    }
    if let Some(low) = memory_low {
        wv.set_memory_low(low);
    }
    if let Some(show) = visible {
        wv.set_visible(show);
    }
    if show_companion {
        wv.show_companion();
    }
}

fn execute_webview_cmd(wv: &mut WebViewHost, cmd: WebViewCmd, needs_retry_check: &mut bool) {
    match cmd {
        WebViewCmd::ApiRequest { id, url } => {
            wv.enqueue_api(id, url);
            *needs_retry_check = true;
        }
        WebViewCmd::Eval(script) => {
            if script.is_empty() {
                wv.flush_api_queue();
                *needs_retry_check = true;
            } else {
                wv.eval(&script);
            }
        }
        WebViewCmd::Navigate(url) => wv.load_url(&url),
        WebViewCmd::Reload => wv.reload(),
        WebViewCmd::SnapshotCookies => {
            if let Err(err) = wv.snapshot_cookies() {
                tracing::warn!(error = %err, "periodic cookie snapshot failed");
            }
        }
        WebViewCmd::ClearCookiesVault => {
            if let Err(err) = wv.clear_cookies_vault() {
                tracing::warn!(error = %err, "failed to clear cookie vault");
            }
        }
        WebViewCmd::SetMemoryLow(low) => wv.set_memory_low(low),
    }
}
