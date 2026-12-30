//! Core event-driven engine state machine and exact-deadline loop.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::Sender as UiSender;
use chrono::Local;
use crossbeam_channel::{Receiver, RecvTimeoutError};
use ils_domain::SchoolConfig;
use ils_domain::model::{
    CourseStatus, CoursewareRoute, LearningSnapshot, LogEntry, LogLevel, LoginState, RunStatus,
    RunView, UiSnapshot,
};
use ils_domain::scheduler_policy::LearningRunTarget;
use ils_domain::urls::{
    build_school_home_url, format_appid_for_log, mask_secret, redact_url_for_log,
};
use ils_storage::{AppPaths, LogStore, save_config_atomic};
use rust_decimal::Decimal;
use serde_json::json;

use crate::agent_dispatch::AgentMessage;
use crate::command::{
    BridgeReply, EngineMsg, SharedState, UiAction, UiWakeup, WebViewCmd, WebViewLifecycleEvent,
};

pub(crate) const LOGIN_PROBE_INTERVAL: Duration = Duration::from_secs(4);
pub(crate) const AUTH_VERIFY_DELAY: Duration = Duration::from_millis(1500);
pub(crate) const WAKE_PROBE_DELAY: Duration = Duration::from_secs(2);
pub(crate) const WAKE_COURSE_CHECK_COOLDOWN: Duration = Duration::from_secs(60);
pub(crate) const ONLINE_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
pub(crate) const COOKIE_SNAPSHOT_INTERVAL: Duration = Duration::from_secs(600);
pub(crate) const FORCE_NAV_THROTTLE: Duration = Duration::from_secs(3);
pub(crate) const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(20);
pub(crate) const HEARTBEAT_FRESH_WINDOW: Duration = Duration::from_secs(5);
pub(crate) const MAX_HEARTBEAT_RELOADS: u32 = 3;
pub(crate) const VERIFY_COOLDOWN: Duration = Duration::from_millis(1200);
pub(crate) const VERIFY_RETRY_DELAY: Duration = Duration::from_millis(3000);
pub(crate) const WAIT_CONFIRM_RETRY_DELAY: Duration = Duration::from_millis(2000);
pub(crate) const REPLAY_THROTTLE: Duration = Duration::from_millis(1500);
pub(crate) const REPLAY_ABSOLUTE_LIMIT: u32 = 120;
pub(crate) const REPLAY_STALL_COUNT: u32 = 6;
pub(crate) const REPLAY_STALL_WINDOW: Duration = Duration::from_mins(15);
pub(crate) const ROUTE_STALL_LIMIT: Duration = Duration::from_mins(45);
pub(crate) const VERIFY_LOG_THROTTLE: Duration = Duration::from_secs(30);
pub(crate) const RECORD_STORM_THRESHOLD: u32 = 25;
pub(crate) const RECORD_STORM_CLEAR_BELOW: u32 = 10;
pub(crate) const RECORD_STORM_RELOAD_AFTER: Duration = Duration::from_secs(3);
pub(crate) const RECORD_STORM_RELOAD_COOLDOWN: Duration = Duration::from_secs(30);
pub(crate) const RECORD_STORM_RELOAD_LIMIT: usize = 3;
pub(crate) const RECORD_STORM_RELOAD_WINDOW: Duration = Duration::from_secs(120);
pub(crate) const API_TIMEOUT: Duration = Duration::from_secs(20);
pub(crate) const SYNC_BATCH_CONCURRENCY: usize = 4;
pub(crate) const HISTORY_PAGE_SIZE: usize = 50;
pub(crate) const MAX_HISTORY_PAGES: usize = 10;
pub(crate) const MAX_CATALOG_PAGES: usize = 20;
const MAX_PENDING_UI_ACTIONS: usize = 16;
const MAX_PENDING_AGENT_MSGS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunScope {
    Global,
    Manual { plan_id: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PauseReason {
    Manual,
    Guard,
    SessionReset,
}

#[derive(Debug, Clone)]
pub(crate) enum ApiError {
    Auth(String),
    Timeout(String),
    Network(String),
}

impl ApiError {
    pub(crate) fn message(&self) -> &str {
        match self {
            Self::Auth(m) | Self::Timeout(m) | Self::Network(m) => m,
        }
    }
}

pub(crate) fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}

pub(crate) fn on_off(value: bool) -> &'static str {
    if value { "开" } else { "关" }
}

#[derive(Default)]
pub(crate) struct RouteTracker {
    pub(crate) active_route: Option<CoursewareRoute>,
    pub(crate) route_started_at: Option<Instant>,
    pub(crate) last_heartbeat_at: Option<Instant>,
    pub(crate) heartbeat_reloads: u32,
    pub(crate) video_time: Decimal,
    pub(crate) video_duration: Decimal,
    pub(crate) video_ended: bool,
    pub(crate) video_paused: bool,
    pub(crate) dom_percent: Option<Decimal>,
    pub(crate) best_percent: Decimal,
    pub(crate) last_percent_progress_at: Option<Instant>,
    pub(crate) manual_paused: bool,
    pub(crate) idle_check: bool,
    pub(crate) replay_count: u32,
    pub(crate) last_replay_at: Option<Instant>,
    pub(crate) pending_verify_at: Option<Instant>,
    pub(crate) last_verify_at: Option<Instant>,
    pub(crate) last_verify_log_at: Option<Instant>,
    pub(crate) last_verify_log_key: String,
    pub(crate) storm_since: Option<Instant>,
    pub(crate) last_storm_reload_at: Option<Instant>,
    pub(crate) storm_reload_events: Vec<Instant>,
    pub(crate) record_calls_5s: u32,
    pub(crate) record_guard_note: Option<Arc<str>>,
    pub(crate) last_blocked_log_at: Option<Instant>,
    pub(crate) last_idle_confirm_log_at: Option<Instant>,
    pub(crate) identity_name: Option<Arc<str>>,
    pub(crate) identity_dept: Option<Arc<str>>,
}

#[must_use]
pub fn initial_ui_snapshot(
    config: SchoolConfig,
    logs: Arc<[LogEntry]>,
    bridge_url: &str,
    bridge_port: u16,
) -> UiSnapshot {
    let configured = config.is_configured();
    UiSnapshot {
        login: if configured {
            LoginState::Booting
        } else {
            LoginState::NeedConfig
        },
        notice: (!configured).then(|| Arc::from("请先配置企业 ID（corpid）和应用 ID（appid）")),
        config,
        logs,
        bridge_url: Arc::from(bridge_url),
        bridge_port,
        ..UiSnapshot::default()
    }
}

pub struct StudyEngine {
    pub(crate) paths: AppPaths,
    pub(crate) config: SchoolConfig,
    pub(crate) logs: LogStore,
    pub(crate) shared: SharedState,
    pub(crate) ui_tx: UiSender<UiWakeup>,
    pub(crate) rx: Receiver<EngineMsg>,
    pub(crate) api_seq: u64,
    pub(crate) snapshot: Option<LearningSnapshot>,
    pub(crate) login: LoginState,
    pub(crate) run_status: RunStatus,
    pub(crate) pause_reason: Option<PauseReason>,
    pub(crate) run_message: Arc<str>,
    pub(crate) scope: RunScope,
    pub(crate) current_target: Option<LearningRunTarget>,
    pub(crate) completed_count: u32,
    pub(crate) run_started_at: i64,
    pub(crate) run_updated_at: i64,
    pub(crate) page_url: Arc<str>,
    pub(crate) page_title: Arc<str>,
    pub(crate) syncing: bool,
    pub(crate) in_api_wait: bool,
    pub(crate) dirty: bool,
    pub(crate) shutting_down: bool,
    pub(crate) sleeping: bool,
    pub(crate) revision: u64,
    pub(crate) bridge_url: Arc<str>,
    pub(crate) bridge_port: u16,
    pub(crate) notice: Option<Arc<str>>,
    pub(crate) last_online_refresh_at: Option<Instant>,
    pub(crate) last_delta_refresh_at: Option<Instant>,
    pub(crate) last_dashboard_refresh_at: Option<Instant>,
    pub(crate) last_course_check_at: Option<Instant>,
    pub(crate) unplayable_plans: HashMap<i64, i64>,
    pub(crate) last_login_probe_at: Option<Instant>,
    pub(crate) last_forced_nav_at: Option<Instant>,
    pub(crate) last_cookie_snapshot_at: Option<Instant>,
    pub(crate) last_logged_nav_url: Option<String>,
    pub(crate) last_probe_auth_log: Option<String>,
    pub(crate) last_login_error_log_key: Option<String>,
    pub(crate) pending_auth_verify_at: Option<Instant>,
    pub(crate) pending_auth_reason: Option<String>,
    pub(crate) pending_wake_probe_at: Option<Instant>,
    pub(crate) one_shot_play: bool,
    pub(crate) pending_ui_actions: VecDeque<UiAction>,
    pub(crate) pending_agent_msgs: VecDeque<AgentMessage>,
    pub(crate) track: RouteTracker,
}

impl std::fmt::Debug for StudyEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StudyEngine")
            .field("login", &self.login)
            .field("run_status", &self.run_status)
            .field("revision", &self.revision)
            .field("syncing", &self.syncing)
            .finish_non_exhaustive()
    }
}

impl StudyEngine {
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        paths: AppPaths,
        config: SchoolConfig,
        logs: LogStore,
        shared: SharedState,
        ui_tx: UiSender<UiWakeup>,
        rx: Receiver<EngineMsg>,
        bridge_url: String,
        bridge_port: u16,
    ) -> Self {
        let configured = config.is_configured();
        Self {
            paths,
            config,
            logs,
            shared,
            ui_tx,
            rx,
            api_seq: 1,
            snapshot: None,
            login: if configured {
                LoginState::Booting
            } else {
                LoginState::NeedConfig
            },
            run_status: RunStatus::Idle,
            pause_reason: None,
            run_message: Arc::from(""),
            scope: RunScope::Global,
            current_target: None,
            completed_count: 0,
            run_started_at: 0,
            run_updated_at: 0,
            page_url: Arc::from(""),
            page_title: Arc::from(""),
            syncing: false,
            in_api_wait: false,
            dirty: true,
            shutting_down: false,
            sleeping: false,
            revision: 0,
            bridge_url: Arc::from(bridge_url),
            bridge_port,
            notice: (!configured).then(|| Arc::from("请先配置企业 ID（corpid）和应用 ID（appid）")),
            last_online_refresh_at: None,
            last_delta_refresh_at: None,
            last_dashboard_refresh_at: None,
            last_course_check_at: None,
            unplayable_plans: HashMap::new(),
            last_login_probe_at: None,
            last_forced_nav_at: None,
            last_cookie_snapshot_at: None,
            last_logged_nav_url: None,
            last_probe_auth_log: None,
            last_login_error_log_key: None,
            pending_auth_verify_at: None,
            pending_auth_reason: None,
            pending_wake_probe_at: None,
            one_shot_play: false,
            pending_ui_actions: VecDeque::new(),
            pending_agent_msgs: VecDeque::new(),
            track: RouteTracker::default(),
        }
    }

    pub(crate) fn send_webview(&self, cmd: WebViewCmd) {
        let _ = self.ui_tx.try_send(UiWakeup::WebViewCmd(cmd));
    }

    pub(crate) fn log(&mut self, level: LogLevel, source: &str, message: &str) {
        self.logs.push(level, source, message);
        self.dirty = true;
    }

    pub(crate) fn log_info(&mut self, source: &str, message: &str) {
        self.log(LogLevel::Info, source, message);
    }

    pub(crate) fn log_warn(&mut self, source: &str, message: &str) {
        self.log(LogLevel::Warn, source, message);
    }

    pub(crate) fn log_error(&mut self, source: &str, message: &str) {
        self.log(LogLevel::Error, source, message);
    }

    pub(crate) fn touch_run_updated(&mut self) {
        self.run_updated_at = now_ms();
    }

    pub(crate) fn reset_route_tracking(&mut self) {
        self.track = RouteTracker::default();
    }

    pub(crate) fn is_auto_watch_active(&self) -> bool {
        self.config.auto_watch_enabled()
            && self.login == LoginState::LoggedIn
            && !self.sleeping
            && !self.shutting_down
            && matches!(self.run_status, RunStatus::Idle | RunStatus::Completed)
            && self.pause_reason.is_none()
    }

    pub(crate) fn compute_course_check_deadline(&self, now: Instant) -> Option<Instant> {
        if !self.is_auto_watch_active() {
            return None;
        }
        let interval =
            Duration::from_secs(self.config.course_check_interval_min.saturating_mul(60));
        Some(self.last_course_check_at.map_or(now, |at| at + interval))
    }

    pub(crate) fn next_course_check_at_ms(&self, now: Instant) -> Option<i64> {
        let due = self.compute_course_check_deadline(now)?;
        let remaining_ms =
            i64::try_from(due.saturating_duration_since(now).as_millis()).unwrap_or(i64::MAX);
        Some(now_ms().saturating_add(remaining_ms))
    }

    pub(crate) fn send_set_config_opts(&self, pause_video: bool) {
        let open_user_id = self
            .snapshot
            .as_ref()
            .map_or("", |snapshot| &*snapshot.profile.open_user_id);
        let payload = json!({
            "autoPlay": self.run_status == RunStatus::Running,
            "oneShotPlay": self.one_shot_play,
            "pauseVideo": pause_video,
            "muted": self.config.muted_autoplay,
            "openUserId": open_user_id,
        });
        self.send_webview(WebViewCmd::Eval(format!(
            "window.__ILS_AGENT__&&window.__ILS_AGENT__.setConfig({payload})"
        )));
    }

    pub(crate) fn send_set_config(&self) {
        self.send_set_config_opts(true);
    }

    pub(crate) fn drain_deferred(&mut self) {
        while !self.shutting_down && !self.in_api_wait {
            if let Some(agent_msg) = self.pending_agent_msgs.pop_front() {
                self.handle_agent(&agent_msg);
                if self.dirty {
                    self.publish();
                }
                continue;
            }
            if let Some(action) = self.pending_ui_actions.pop_front() {
                self.handle_ui_action(action);
                if self.dirty {
                    self.publish();
                }
                continue;
            }
            break;
        }
    }

    pub(crate) fn config_log_summary(&self) -> String {
        format!(
            "corpid={}，appid={}，courseAppid={}",
            mask_secret(&self.config.corpid),
            format_appid_for_log(&self.config.appid),
            format_appid_for_log(&self.config.course_appid)
        )
    }

    pub(crate) fn clear_login_log_dedup(&mut self) {
        self.last_logged_nav_url = None;
        self.last_probe_auth_log = None;
        self.last_login_error_log_key = None;
    }

    /// Run the engine loop until `EngineMsg::Shutdown` or channel disconnection.
    pub fn run(mut self) {
        let version = env!("CARGO_PKG_VERSION");
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        if self.login == LoginState::NeedConfig {
            self.log_info(
                "desktop",
                &format!("桌面版 v{version} 已启动（{os}/{arch}），等待配置企业参数"),
            );
        } else {
            let summary = self.config_log_summary();
            self.log_info(
                "desktop",
                &format!("桌面版 v{version} 已启动（{os}/{arch}，{summary}），等待登录"),
            );
        }
        self.publish();
        while !self.shutting_down {
            self.drain_deferred();
            if self.shutting_down {
                break;
            }
            let next_msg = match self.compute_next_deadline(Instant::now()) {
                Some(deadline) => match self.rx.recv_deadline(deadline) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match self.rx.recv() {
                    Ok(msg) => Some(msg),
                    Err(_) => break,
                },
            };

            if let Some(msg) = next_msg {
                self.handle_message(msg, false);
            }
            self.drain_deferred();
            if self.shutting_down {
                break;
            }
            self.on_tick(Instant::now());
            self.drain_deferred();
            if self.dirty {
                self.publish();
            }
        }
        self.log_info("desktop", "桌面版正在退出");
        self.logs.flush();
        self.publish();
    }

    /// Compute the earliest instant when any engine timer needs service.
    /// Returns `None` when completely idle so the thread sleeps without polling.
    pub(crate) fn compute_next_deadline(&self, now: Instant) -> Option<Instant> {
        if self.sleeping || self.shutting_down {
            return None;
        }
        let mut earliest: Option<Instant> = None;
        let mut consider = |candidate: Instant| {
            earliest = Some(match earliest {
                Some(current) => current.min(candidate),
                None => candidate,
            });
        };

        if let Some(due) = self.pending_wake_probe_at {
            consider(due);
        }

        if self.login == LoginState::Booting {
            if let Some(last) = self.last_login_probe_at {
                consider(last + LOGIN_PROBE_INTERVAL);
            }
            return earliest;
        }

        if self.login == LoginState::VerifyingSession {
            if let Some(due) = self.pending_auth_verify_at {
                consider(due);
            }
            return earliest;
        }

        if self.login != LoginState::LoggedIn {
            return earliest;
        }

        consider(
            self.last_online_refresh_at
                .map_or(now, |at| at + ONLINE_REFRESH_INTERVAL),
        );
        consider(
            self.last_cookie_snapshot_at
                .map_or(now + COOKIE_SNAPSHOT_INTERVAL, |at| {
                    at + COOKIE_SNAPSHOT_INTERVAL
                }),
        );
        if let Some(due) = self.compute_course_check_deadline(now) {
            consider(due);
        }

        if self.run_status == RunStatus::Running {
            if self.track.active_route.is_some()
                && let Some(last_hb) = self.track.last_heartbeat_at
            {
                consider(last_hb + HEARTBEAT_TIMEOUT);
            }
            if self.config.auto_advance
                && !self.track.manual_paused
                && let Some(due) = self.track.pending_verify_at
            {
                consider(due);
            }
            if let Some(progress_at) = self
                .track
                .last_percent_progress_at
                .or(self.track.route_started_at)
                && self.track.best_percent < Decimal::ONE_HUNDRED
            {
                consider(progress_at + ROUTE_STALL_LIMIT);
            }
            if self.config.auto_refresh_sec > 0
                && self.track.active_route.is_some()
                && let Some(last_hb) = self.track.last_heartbeat_at
                && now.duration_since(last_hb) < HEARTBEAT_FRESH_WINDOW
            {
                let interval = Duration::from_secs(self.config.auto_refresh_sec);
                consider(self.last_delta_refresh_at.map_or(now, |at| at + interval));
            }
        } else if self.config.auto_refresh_sec > 0 && self.snapshot.is_some() {
            let interval = Duration::from_secs(self.config.auto_refresh_sec);
            consider(self.last_delta_refresh_at.map_or(now, |at| at + interval));
        }

        earliest
    }

    /// Handle an incoming engine message. When `during_api_wait` is true, only
    /// non-reentrant handlers execute so nested API calls never deadlock.
    pub(crate) fn handle_message(&mut self, msg: EngineMsg, during_api_wait: bool) {
        match msg {
            EngineMsg::Shutdown => {
                self.shutting_down = true;
            }
            EngineMsg::SystemSleep => {
                self.on_system_sleep();
            }
            EngineMsg::SystemWake => {
                self.on_system_wake(Instant::now());
            }
            EngineMsg::ExternalLog {
                level,
                source,
                message,
            } => {
                self.log(LogLevel::from_str_lossy(&level), &source, &message);
            }
            EngineMsg::WebViewEvent(ev) => match ev {
                WebViewLifecycleEvent::Ready {
                    restored_cookies,
                    restore_error,
                } => {
                    if let Some(error) = restore_error {
                        self.log_warn(
                            "webview",
                            &format!("WebView 已就绪，但恢复登录 Cookie 失败：{error}"),
                        );
                    } else {
                        self.log_info(
                            "webview",
                            &format!("WebView 已就绪（已恢复 {restored_cookies} 条登录 Cookie）"),
                        );
                    }
                }
                WebViewLifecycleEvent::NavigationStarting { url } => {
                    self.log_webview_navigation("页面跳转", &url);
                }
                WebViewLifecycleEvent::PageLoadFinished { url } => {
                    self.log_webview_navigation("页面加载完成", &url);
                }
                WebViewLifecycleEvent::PopupRedirected { url } => {
                    self.log_info(
                        "webview",
                        &format!("拦截弹窗并转为页内跳转：{}", redact_url_for_log(&url)),
                    );
                }
                WebViewLifecycleEvent::PopupBlocked { url } => {
                    self.log_warn(
                        "webview",
                        &format!("已拦截非允许域名弹窗：{}", redact_url_for_log(&url)),
                    );
                }
                WebViewLifecycleEvent::NavigationFailed { url, error } => {
                    self.log_warn(
                        "webview",
                        &format!("页面导航失败（{}）：{error}", redact_url_for_log(&url)),
                    );
                }
                WebViewLifecycleEvent::ProcessTerminated => {
                    self.log_warn("webview", "渲染进程异常退出，正在自动重载");
                    self.send_webview(WebViewCmd::Reload);
                }
                WebViewLifecycleEvent::InitFailed(reason) => {
                    self.log_error("webview", &format!("WebView 初始化失败：{reason}"));
                }
            },
            EngineMsg::Agent(agent_msg) => {
                if let AgentMessage::ApiResult {
                    id,
                    ok,
                    data,
                    error_kind,
                    message,
                } = &agent_msg
                {
                    let parsed_id = match id {
                        serde_json::Value::Number(num) => num.as_u64(),
                        serde_json::Value::String(text) => text.parse::<u64>().ok(),
                        _ => None,
                    };
                    if let Some(call_id) = parsed_id {
                        let reply = if *ok {
                            crate::command::ApiReply::Ok(
                                data.clone().unwrap_or(serde_json::Value::Null),
                            )
                        } else {
                            crate::command::ApiReply::Err {
                                kind: error_kind.clone().unwrap_or_else(|| "network".to_string()),
                                message: message.clone().unwrap_or_else(|| "请求失败".to_string()),
                            }
                        };
                        let _ = self.shared.deliver_api_reply(call_id, reply);
                    }
                    return;
                }
                if during_api_wait {
                    if let AgentMessage::Status(status) = agent_msg {
                        self.handle_status_passive(&status);
                    } else {
                        if self.pending_agent_msgs.len() >= MAX_PENDING_AGENT_MSGS {
                            self.pending_agent_msgs.pop_front();
                        }
                        self.pending_agent_msgs.push_back(agent_msg);
                    }
                } else {
                    self.handle_agent(&agent_msg);
                }
            }
            EngineMsg::UiAction(action) => {
                if during_api_wait {
                    if matches!(action, UiAction::PauseRun) {
                        self.pause_learning_run("已手动暂停自动轮换", true, PauseReason::Manual);
                    } else if matches!(action, UiAction::ClearLogs) {
                        self.logs.clear();
                        self.dirty = true;
                    } else {
                        if self.pending_ui_actions.len() >= MAX_PENDING_UI_ACTIONS {
                            self.pending_ui_actions.pop_front();
                        }
                        self.pending_ui_actions.push_back(action);
                    }
                } else {
                    self.handle_ui_action(action);
                }
            }
            EngineMsg::BridgeCommand {
                action,
                params,
                reply,
            } => {
                if during_api_wait {
                    let result = if action == "get_state" {
                        Ok(self.get_state_json())
                    } else if action == "pause_learning_run" {
                        self.pause_learning_run("已手动暂停自动轮换", true, PauseReason::Manual);
                        Ok(json!({
                            "learningRun": self.learning_run_json(),
                            "notice": self.notice,
                            "ui": self.ui_json(),
                        }))
                    } else if action == "clear_logs" {
                        self.logs.clear();
                        self.dirty = true;
                        Ok(json!({"ok": true, "ui": self.ui_json()}))
                    } else {
                        Err((
                            "busy".to_string(),
                            "引擎正在同步数据，请稍后重试".to_string(),
                        ))
                    };
                    let _ = reply.send(match result {
                        Ok(value) => BridgeReply::Ok(value),
                        Err((code, message)) => BridgeReply::Err { code, message },
                    });
                } else {
                    let result = self.handle_bridge_command(&action, &params);
                    let _ = reply.send(match result {
                        Ok(value) => BridgeReply::Ok(value),
                        Err((code, message)) => BridgeReply::Err { code, message },
                    });
                }
            }
        }
        if self.dirty {
            self.publish();
        }
    }

    pub(crate) fn on_tick(&mut self, now: Instant) {
        if self.sleeping {
            return;
        }
        if let Some(due) = self.pending_wake_probe_at
            && now >= due
        {
            self.pending_wake_probe_at = None;
            self.handle_wake_probe();
        }

        if self.login == LoginState::Booting {
            if let Some(last) = self.last_login_probe_at
                && now.duration_since(last) >= LOGIN_PROBE_INTERVAL
            {
                self.probe_login();
            }
            return;
        }
        if self.login == LoginState::VerifyingSession {
            if let Some(due) = self.pending_auth_verify_at
                && now >= due
            {
                self.pending_auth_verify_at = None;
                self.complete_auth_verification();
            }
            return;
        }
        if self.login != LoginState::LoggedIn {
            return;
        }

        if self
            .last_online_refresh_at
            .is_none_or(|at| now.duration_since(at) >= ONLINE_REFRESH_INTERVAL)
        {
            self.refresh_online_status("定时任务");
            if self.login != LoginState::LoggedIn {
                return;
            }
        }

        if self
            .last_cookie_snapshot_at
            .is_some_and(|at| now.duration_since(at) >= COOKIE_SNAPSHOT_INTERVAL)
        {
            self.last_cookie_snapshot_at = Some(now);
            self.send_webview(WebViewCmd::SnapshotCookies);
        }

        if self.run_status == RunStatus::Running {
            self.tick_running(now);
        } else {
            if let Some(due) = self.compute_course_check_deadline(now)
                && now >= due
            {
                self.check_for_new_courses("定时巡检");
                if self.login != LoginState::LoggedIn || self.run_status == RunStatus::Running {
                    return;
                }
            }
            if self.config.auto_refresh_sec > 0
                && self.snapshot.is_some()
                && self.last_delta_refresh_at.is_none_or(|at| {
                    now.duration_since(at) >= Duration::from_secs(self.config.auto_refresh_sec)
                })
            {
                self.delta_refresh();
            }
        }
    }

    pub(crate) fn publish(&mut self) {
        self.revision = self.revision.saturating_add(1);
        let (
            profile,
            courses,
            catalog_courses,
            total_credit,
            remaining_credit,
            learnable_count,
            catalog_course_count,
            completed_courses,
            total_duration_sec,
            today_duration_sec,
            synced_at,
            catalog_learnable_count,
            catalog_obtainable_credit,
        ) = match &self.snapshot {
            Some(snapshot) => {
                let mut profile = Arc::clone(&snapshot.profile);
                if self.track.identity_name.is_some() || self.track.identity_dept.is_some() {
                    let mut updated = (*profile).clone();
                    if let Some(name) = &self.track.identity_name {
                        updated.display_name = Arc::clone(name);
                    }
                    if let Some(dept) = &self.track.identity_dept {
                        updated.department = Arc::clone(dept);
                    }
                    profile = Arc::new(updated);
                }
                (
                    Some(profile),
                    Arc::clone(&snapshot.courses),
                    Arc::clone(&snapshot.catalog.courses),
                    snapshot.profile.total_credit,
                    snapshot.catalog.obtainable_credit,
                    snapshot.catalog.learnable_count,
                    snapshot.catalog.course_count,
                    snapshot
                        .courses
                        .iter()
                        .filter(|course| course.status == CourseStatus::Completed)
                        .count(),
                    snapshot.profile.total_duration_sec,
                    snapshot.profile.today_duration_sec,
                    Some(snapshot.synced_at),
                    snapshot.catalog.learnable_count,
                    snapshot.catalog.obtainable_credit,
                )
            }
            None => (
                None,
                Arc::from([]),
                Arc::from([]),
                Decimal::ZERO,
                Decimal::ZERO,
                0,
                0,
                0,
                Decimal::ZERO,
                Decimal::ZERO,
                None,
                0,
                Decimal::ZERO,
            ),
        };

        let now = Instant::now();
        let empty: Arc<str> = Arc::from("");
        let run = RunView {
            status: Some(self.run_status),
            message: Arc::clone(&self.run_message),
            course_title: self.current_target.as_ref().map_or_else(
                || Arc::clone(&empty),
                |target| Arc::clone(&target.course_title),
            ),
            courseware_title: self.current_target.as_ref().map_or_else(
                || Arc::clone(&empty),
                |target| Arc::clone(&target.courseware_title),
            ),
            completed_count: self.completed_count,
            video_time: self.track.video_time,
            video_duration: self.track.video_duration,
            percent: self.track.dom_percent,
            route_key: self
                .track
                .active_route
                .as_ref()
                .map_or(empty, |route| Arc::clone(&route.route_key)),
            idle_check: self.track.idle_check,
            manual_paused: self.track.manual_paused,
            watching_new_courses: self.is_auto_watch_active(),
            next_course_check_at: self.next_course_check_at_ms(now),
        };

        let ui_snapshot = UiSnapshot {
            revision: self.revision,
            login: self.login,
            page_url: Arc::clone(&self.page_url),
            page_title: Arc::clone(&self.page_title),
            profile,
            courses,
            catalog_courses,
            catalog_learnable_count,
            catalog_obtainable_credit,
            total_credit,
            remaining_credit,
            learnable_count,
            catalog_course_count,
            completed_courses,
            total_duration_sec,
            today_duration_sec,
            synced_at,
            syncing: self.syncing,
            config: self.config.clone(),
            run,
            logs: self.logs.entries_arc(),
            bridge_url: Arc::clone(&self.bridge_url),
            bridge_port: self.bridge_port,
            notice: self.notice.clone(),
            record_guard_note: self.track.record_guard_note.clone(),
        };
        self.shared.publish_snapshot(ui_snapshot, &self.ui_tx);
        self.dirty = false;
    }

    pub(crate) fn apply_config(&mut self, next: SchoolConfig) {
        let next = next.normalized();
        let was_configured = self.config.is_configured();
        let was_auto_watch = self.config.auto_watch_enabled();
        let is_configured = next.is_configured();
        let corp_changed = self.config.corpid != next.corpid;
        let identity_changed = corp_changed
            || self.config.appid != next.appid
            || self.config.course_appid != next.course_appid;
        if let Err(err) = save_config_atomic(&self.paths.config_file, &next) {
            self.log_warn("desktop", &format!("保存设置失败：{err}"));
        }
        self.config = next.clone();

        if !is_configured {
            if self.run_status == RunStatus::Running {
                self.pause_learning_run(
                    "企业配置已清空，已暂停自动轮换",
                    true,
                    PauseReason::SessionReset,
                );
            }
            self.snapshot = None;
            self.current_target = None;
            self.reset_route_tracking();
            self.syncing = false;
            self.last_online_refresh_at = None;
            self.last_delta_refresh_at = None;
            self.last_dashboard_refresh_at = None;
            self.last_course_check_at = None;
            self.unplayable_plans.clear();
            self.last_cookie_snapshot_at = None;
            self.pending_auth_verify_at = None;
            self.pending_auth_reason = None;
            self.login = LoginState::NeedConfig;
            self.notice = Some(Arc::from("请先配置企业 ID（corpid）和应用 ID（appid）"));
            self.log_warn("desktop", "企业参数未配置完整，已返回配置引导");
            self.dirty = true;
            return;
        }

        if !was_configured {
            self.login = LoginState::Booting;
            self.notice = None;
            self.last_login_probe_at = None;
            self.clear_login_log_dedup();
            let summary = self.config_log_summary();
            self.log_info(
                "desktop",
                &format!("企业参数已配置（{summary}），正在打开学院登录页"),
            );
            self.send_webview(WebViewCmd::Navigate(build_school_home_url(&next)));
            self.dirty = true;
            return;
        }

        if identity_changed {
            if self.run_status == RunStatus::Running {
                self.pause_learning_run(
                    "企业配置已变更，已暂停自动轮换",
                    true,
                    PauseReason::SessionReset,
                );
            }
            self.snapshot = None;
            self.current_target = None;
            self.reset_route_tracking();
            self.syncing = false;
            self.last_online_refresh_at = None;
            self.last_delta_refresh_at = None;
            self.last_dashboard_refresh_at = None;
            self.last_course_check_at = None;
            self.unplayable_plans.clear();
            self.last_login_probe_at = None;
            self.last_cookie_snapshot_at = None;
            self.clear_login_log_dedup();
            self.pending_auth_verify_at = None;
            self.pending_auth_reason = None;
            self.login = LoginState::Booting;
            self.notice = None;
            if corp_changed {
                self.send_webview(WebViewCmd::ClearCookiesVault);
            }
            let summary = self.config_log_summary();
            self.log_info(
                "desktop",
                &format!("企业参数已更新（{summary}），正在重新进入学院登录页"),
            );
            self.send_webview(WebViewCmd::Navigate(build_school_home_url(&next)));
            self.dirty = true;
            return;
        }

        if !was_auto_watch && next.auto_watch_enabled() && self.last_course_check_at.is_none() {
            self.last_course_check_at = Some(Instant::now());
        }
        if let Some(snapshot) = self.snapshot.as_mut() {
            snapshot.config = next.clone();
        }
        let check_label = if next.course_check_interval_min == 0 {
            "关闭".to_string()
        } else {
            format!("{}分钟", next.course_check_interval_min)
        };
        self.log_info(
            "desktop",
            &format!(
                "设置已更新：自动切换={}，静音播放={}，自动刷新={}秒，新课巡检={check_label}",
                on_off(next.auto_advance),
                on_off(next.muted_autoplay),
                next.auto_refresh_sec
            ),
        );
        self.send_set_config();
        self.dirty = true;
    }

    pub(crate) fn handle_ui_action(&mut self, action: UiAction) {
        match action {
            UiAction::StartRun => self.start_learning_run(),
            UiAction::PauseRun => {
                self.pause_learning_run("已手动暂停自动轮换", true, PauseReason::Manual);
            }
            UiAction::LaunchCourse {
                study_plan_id,
                courseware_id,
            } => {
                if let Err((_, message)) = self.launch_course(study_plan_id, courseware_id) {
                    self.notice = Some(Arc::from(message.as_str()));
                    self.log_warn("desktop", &message);
                    self.dirty = true;
                }
            }
            UiAction::SyncNow { silent } => {
                if self.login == LoginState::NeedConfig {
                    if !silent {
                        self.log_warn("desktop", "尚未配置企业参数，无法同步学习数据");
                    }
                    return;
                }
                if self.login != LoginState::LoggedIn {
                    if !silent {
                        self.log_warn("desktop", "尚未登录，无法同步学习数据");
                    }
                    return;
                }
                if self.full_sync().is_ok() && self.is_auto_watch_active() {
                    self.try_auto_start_from_snapshot("手动刷新");
                }
            }
            UiAction::UpdateConfig(config) => {
                self.apply_config(config);
                if self.login == LoginState::LoggedIn
                    && self.full_sync().is_ok()
                    && self.is_auto_watch_active()
                {
                    self.try_auto_start_from_snapshot("更新配置");
                }
            }
            UiAction::ResetConfig => {
                self.apply_config(self.config.with_reset_preferences());
                if self.login == LoginState::LoggedIn
                    && self.full_sync().is_ok()
                    && self.is_auto_watch_active()
                {
                    self.try_auto_start_from_snapshot("恢复默认配置");
                }
            }
            UiAction::ClearLogs => {
                self.logs.clear();
                self.dirty = true;
            }
            UiAction::ReloadHome => {
                if !self.config.is_configured() {
                    self.log_warn("desktop", "尚未配置企业参数，无法打开学院首页");
                    self.dirty = true;
                    return;
                }
                if self.run_status == RunStatus::Running {
                    self.pause_learning_run(
                        "已返回学院首页，暂停自动轮换",
                        true,
                        PauseReason::Manual,
                    );
                }
                self.one_shot_play = false;
                self.current_target = None;
                self.reset_route_tracking();
                self.clear_login_log_dedup();
                self.notice = None;
                self.log_info("desktop", "重新打开学院首页");
                self.send_webview(WebViewCmd::Navigate(build_school_home_url(&self.config)));
                self.send_set_config_opts(false);
                self.dirty = true;
            }
        }
    }
}

#[cfg(test)]
mod tests;
