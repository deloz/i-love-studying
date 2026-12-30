//! Playback state tracking, completion verification, guardrails, and course launch.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ils_domain::model::{LoginState, RunStatus};
use ils_domain::parse::parse_course_detail;
use ils_domain::progress::{
    CoursewareAdvanceDecision, pick_active_courseware_index, resolve_next_courseware_advance,
    round_integer, sequence_from_raw_course,
};
use ils_domain::scheduler_policy::{LearningRunTarget, resolve_learning_run_target_excluding};
use ils_domain::urls::{
    build_course_detail_api_url, build_courseware_play_url, build_school_home_url,
    parse_courseware_route,
};
use rust_decimal::Decimal;
use serde_json::{Value, json};

use crate::agent_dispatch::{AgentEventPayload, AgentMessage, AgentStatusPayload};
use crate::command::WebViewCmd;
use crate::engine::{
    ApiError, HEARTBEAT_FRESH_WINDOW, HEARTBEAT_TIMEOUT, MAX_HEARTBEAT_RELOADS, PauseReason,
    RECORD_STORM_CLEAR_BELOW, RECORD_STORM_RELOAD_AFTER, RECORD_STORM_RELOAD_COOLDOWN,
    RECORD_STORM_RELOAD_LIMIT, RECORD_STORM_RELOAD_WINDOW, RECORD_STORM_THRESHOLD,
    REPLAY_ABSOLUTE_LIMIT, REPLAY_STALL_COUNT, REPLAY_STALL_WINDOW, REPLAY_THROTTLE,
    ROUTE_STALL_LIMIT, RunScope, StudyEngine, VERIFY_COOLDOWN, VERIFY_LOG_THROTTLE,
    VERIFY_RETRY_DELAY, WAIT_CONFIRM_RETRY_DELAY, now_ms,
};

pub(crate) enum MaterializeError {
    Unplayable,
    Transient(String),
}

impl StudyEngine {
    pub(crate) fn tick_running(&mut self, now: Instant) {
        if self.track.active_route.is_some()
            && let Some(last_heartbeat) = self.track.last_heartbeat_at
            && now.duration_since(last_heartbeat) > HEARTBEAT_TIMEOUT
        {
            if self.track.heartbeat_reloads >= MAX_HEARTBEAT_RELOADS {
                let msg = "学习页无响应，已暂停自动轮换";
                self.log_error("guard", msg);
                self.pause_learning_run(msg, false, PauseReason::Guard);
                return;
            }
            self.track.heartbeat_reloads = self.track.heartbeat_reloads.saturating_add(1);
            self.track.last_heartbeat_at = Some(now);
            self.log_warn(
                "guard",
                &format!(
                    "学习页超过 20 秒无心跳，正在刷新页面（第 {} 次）",
                    self.track.heartbeat_reloads
                ),
            );
            self.send_webview(WebViewCmd::Reload);
        }

        if self.config.auto_advance
            && !self.track.manual_paused
            && let Some(due) = self.track.pending_verify_at
            && now >= due
        {
            self.track.pending_verify_at = None;
            self.maybe_verify_completion();
        }
        if self.run_status != RunStatus::Running {
            return;
        }

        if let Some(progress_at) = self
            .track
            .last_percent_progress_at
            .or(self.track.route_started_at)
            && now.duration_since(progress_at) > ROUTE_STALL_LIMIT
            && self.track.best_percent < Decimal::ONE_HUNDRED
        {
            let percent = round_integer(self.track.dom_percent.unwrap_or(self.track.best_percent));
            let msg = format!("当前课件长时间未达标（进度 {percent}%），已暂停自动轮换");
            self.log_error("guard", &msg);
            self.pause_learning_run(&msg, false, PauseReason::Guard);
            return;
        }

        let heartbeat_fresh = self
            .track
            .last_heartbeat_at
            .is_some_and(|at| now.duration_since(at) < HEARTBEAT_FRESH_WINDOW);
        if self.next_delta_refresh_due(now, heartbeat_fresh) {
            self.delta_refresh();
        }
    }

    pub(crate) fn next_delta_refresh_due(&self, now: Instant, heartbeat_fresh: bool) -> bool {
        if self.run_status != RunStatus::Running
            || self.config.auto_refresh_sec == 0
            || self.track.active_route.is_none()
            || !heartbeat_fresh
        {
            return false;
        }
        self.last_delta_refresh_at.is_none_or(|at| {
            now.duration_since(at) >= Duration::from_secs(self.config.auto_refresh_sec)
        })
    }

    pub(crate) fn handle_agent(&mut self, msg: &AgentMessage) {
        match msg {
            AgentMessage::Hello { href, title } => self.on_hello(href, title),
            AgentMessage::Route { href, title } => self.on_route(href, title),
            AgentMessage::Status(status) => self.handle_status(status),
            AgentMessage::Event(event) => self.handle_event(event),
            AgentMessage::ApiAck { .. }
            | AgentMessage::ApiResult { .. }
            | AgentMessage::Pong
            | AgentMessage::Unknown => {}
        }
    }

    /// Lightweight status update safe to run while waiting on API calls.
    pub(crate) fn handle_status_passive(&mut self, status: &AgentStatusPayload) {
        let route_key = status.route.as_ref().map_or("", |r| r.route_key.as_str());
        let active_key = self
            .track
            .active_route
            .as_ref()
            .map_or("", |r| &*r.route_key);
        if !active_key.is_empty() && route_key == active_key {
            self.track.last_heartbeat_at = Some(Instant::now());
            self.track.heartbeat_reloads = 0;
        }
    }

    fn handle_status(&mut self, status: &AgentStatusPayload) {
        let route_key = status.route.as_ref().map_or("", |r| r.route_key.as_str());
        let active_key = self
            .track
            .active_route
            .as_ref()
            .map_or_else(String::new, |current| current.route_key.to_string());

        if let Some(identity) = &status.identity {
            let name = identity.display_name.trim();
            if !name.is_empty() && self.track.identity_name.as_deref() != Some(name) {
                self.track.identity_name = Some(Arc::from(name));
                self.dirty = true;
            }
            let dept = identity.department.trim();
            if !dept.is_empty() && self.track.identity_dept.as_deref() != Some(dept) {
                self.track.identity_dept = Some(Arc::from(dept));
                self.dirty = true;
            }
        }

        if status.route.is_none() {
            if active_key.is_empty() && !status.href.is_empty() && *self.page_url != status.href {
                self.page_url = Arc::from(status.href.as_str());
                if !status.title.is_empty() {
                    self.page_title = Arc::from(status.title.as_str());
                }
                self.dirty = true;
            }
            return;
        }

        if active_key.is_empty() {
            if self.run_status == RunStatus::Running
                && let Some(target) = self.current_target.clone()
            {
                let target_key = parse_courseware_route(&target.url).map(|r| r.route_key);
                if target_key.as_deref() == Some(route_key)
                    && let Some(parsed) = parse_courseware_route(&status.href)
                {
                    self.activate_route(&parsed);
                }
            }
            return;
        }
        if route_key != active_key {
            return;
        }

        let now = Instant::now();
        if !status.href.is_empty() && *self.page_url != status.href {
            self.page_url = Arc::from(status.href.as_str());
            self.dirty = true;
        }
        if !status.title.is_empty() && *self.page_title != status.title {
            self.page_title = Arc::from(status.title.as_str());
            self.dirty = true;
        }
        self.track.last_heartbeat_at = Some(now);
        self.track.heartbeat_reloads = 0;

        let (video_exists, video_time, video_duration, video_ended, video_paused) = status
            .video
            .as_ref()
            .map_or((false, Decimal::ZERO, Decimal::ZERO, false, true), |v| {
                (v.exists, v.current_time, v.duration, v.ended, v.paused)
            });
        let heartbeat_eps = Decimal::new(5, 2);
        if (self.track.video_time - video_time).abs() > heartbeat_eps
            || self.track.video_ended != video_ended
            || self.track.video_paused != video_paused
            || (self.track.video_duration - video_duration).abs() > heartbeat_eps
        {
            self.dirty = true;
        }
        if video_exists {
            self.track.video_time = video_time;
            self.track.video_duration = video_duration;
            self.track.video_ended = video_ended;
            self.track.video_paused = video_paused;
        } else {
            self.track.video_ended = false;
            self.track.video_paused = true;
        }

        if self.track.dom_percent != status.percent {
            self.track.dom_percent = status.percent;
            self.dirty = true;
        }
        if let Some(percent) = status.percent
            && percent > self.track.best_percent
        {
            self.track.best_percent = percent;
            self.track.last_percent_progress_at = Some(now);
        }

        if self.track.idle_check != status.idle_check {
            self.track.idle_check = status.idle_check;
            self.dirty = true;
        }
        if self.track.manual_paused != status.manual_paused {
            self.track.manual_paused = status.manual_paused;
            self.dirty = true;
        }

        let record_calls = status.record_calls_5s;
        self.track.record_calls_5s = record_calls;
        if record_calls >= RECORD_STORM_THRESHOLD {
            if self.track.storm_since.is_none() {
                self.track.storm_since = Some(now);
                self.log_warn(
                    "guard",
                    &format!(
                        "检测到计时请求异常高频（5 秒内 {record_calls} 次），可能拖慢或卡死播放页"
                    ),
                );
            }
            let since = self.track.storm_since.unwrap_or(now);
            if now.duration_since(since) > RECORD_STORM_RELOAD_AFTER {
                self.track
                    .storm_reload_events
                    .retain(|at| now.duration_since(*at) < RECORD_STORM_RELOAD_WINDOW);
                if self.track.storm_reload_events.len() >= RECORD_STORM_RELOAD_LIMIT {
                    let msg = "计时请求持续高频，页面可能已卡死，已暂停自动轮换";
                    self.log_error("guard", msg);
                    self.pause_learning_run(msg, false, PauseReason::Guard);
                    return;
                }
                let reload_due = self
                    .track
                    .last_storm_reload_at
                    .is_none_or(|at| now.duration_since(at) >= RECORD_STORM_RELOAD_COOLDOWN);
                if reload_due {
                    self.track.storm_reload_events.push(now);
                    self.track.last_storm_reload_at = Some(now);
                    self.log_warn("guard", "计时请求持续高频，尝试刷新学习页");
                    self.send_webview(WebViewCmd::Reload);
                }
            }
            self.track.record_guard_note =
                Some(Arc::from(format!("计时请求高频：5 秒内 {record_calls} 次")));
            self.dirty = true;
        } else if record_calls < RECORD_STORM_CLEAR_BELOW {
            self.track.storm_since = None;
            if self.track.record_guard_note.is_some() {
                self.track.record_guard_note = None;
                self.dirty = true;
            }
        }

        let near_done = video_ended || status.percent.is_some_and(|p| p >= Decimal::from(98));
        if self.run_status == RunStatus::Running
            && self.config.auto_advance
            && !self.track.manual_paused
            && near_done
            && self.track.pending_verify_at.is_none()
        {
            let cooldown_ok = self
                .track
                .last_verify_at
                .is_none_or(|at| now.duration_since(at) >= VERIFY_COOLDOWN);
            if cooldown_ok {
                self.track.pending_verify_at = Some(now + Duration::from_millis(1500));
            }
        }
    }

    fn handle_event(&mut self, payload: &AgentEventPayload) {
        let active_key = self
            .track
            .active_route
            .as_ref()
            .map_or("", |current| &*current.route_key);
        match payload.event.as_str() {
            "ended" => {
                if self.run_status == RunStatus::Running
                    && !active_key.is_empty()
                    && (payload.route_key.is_empty() || payload.route_key == active_key)
                {
                    let now = Instant::now();
                    self.track.video_ended = true;
                    if let Some(percent) = payload.percent {
                        self.track.dom_percent = Some(percent);
                        if percent > self.track.best_percent {
                            self.track.best_percent = percent;
                            self.track.last_percent_progress_at = Some(now);
                        }
                    }
                    self.track.pending_verify_at = Some(now + Duration::from_millis(1500));
                    self.dirty = true;
                }
            }
            "idle_confirm" => {
                let now = Instant::now();
                let due = self
                    .track
                    .last_idle_confirm_log_at
                    .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(5));
                if due {
                    self.track.last_idle_confirm_log_at = Some(now);
                    self.log_info("content", "已自动确认「你还在屏幕前吗？」");
                }
            }
            "conflict" => {
                let message = payload.message.as_deref().unwrap_or("页面出现冲突提示");
                self.log_warn("content", &format!("检测到冲突提示：{message}"));
                if self.run_status == RunStatus::Running {
                    self.pause_learning_run(
                        &format!("页面出现冲突提示，已暂停自动轮换：{message}"),
                        true,
                        PauseReason::Guard,
                    );
                }
            }
            "resumed" => {
                let label = payload.label.as_deref().unwrap_or("");
                if label.is_empty() {
                    self.log_info("content", "已从上次进度继续播放");
                } else {
                    self.log_info("content", &format!("已从上次进度继续播放（{label}）"));
                }
            }
            "play_blocked" => {
                let now = Instant::now();
                let due = self
                    .track
                    .last_blocked_log_at
                    .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(5));
                if due {
                    self.track.last_blocked_log_at = Some(now);
                    let message = payload.message.as_deref().unwrap_or("blocked");
                    self.log_warn("content", &format!("自动播放被浏览器拦截：{message}"));
                }
            }
            "manual_pause"
                if self.run_status == RunStatus::Running
                    && (payload.route_key.is_empty() || payload.route_key == active_key) =>
            {
                self.track.manual_paused = true;
                self.log_info("content", "检测到手动暂停播放，本轮保持暂停");
                self.dirty = true;
            }
            "qr_login_click" => {
                let label = payload
                    .label
                    .as_deref()
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or("二维码按钮");
                self.log_info("login", &format!("已自动触发扫码登录入口（{label}）"));
            }
            "login_error" => {
                let href = if payload.href.trim().is_empty() {
                    self.page_url.to_string()
                } else {
                    payload.href.clone()
                };
                self.handle_login_error(&href, payload.message.as_deref());
            }
            "access_denied" => {
                let message = payload
                    .message
                    .as_deref()
                    .unwrap_or("页面提示「无权访问」（您的信息不在微加通讯录）");
                let hint = format!(
                    "{message}，请打开「设置」确认应用 ID（appid）为学院首页参数（课程页为 parentid，不能填课程模块 ID 35）"
                );
                self.notice = Some(Arc::from(hint.as_str()));
                self.log_error("guard", &hint);
                if self.run_status == RunStatus::Running {
                    self.pause_learning_run(&hint, true, PauseReason::Guard);
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn verify_log_throttled(&mut self, level: ils_domain::model::LogLevel, message: &str) {
        let now = Instant::now();
        let duplicate = self.track.last_verify_log_key == message
            && self
                .track
                .last_verify_log_at
                .is_some_and(|at| now.duration_since(at) < VERIFY_LOG_THROTTLE);
        if duplicate {
            return;
        }
        self.track.last_verify_log_key = message.to_string();
        self.track.last_verify_log_at = Some(now);
        self.log(level, "background", message);
    }

    fn try_replay(&mut self, reason: &str) {
        let now = Instant::now();
        if let Some(last) = self.track.last_replay_at
            && now.duration_since(last) < REPLAY_THROTTLE
        {
            return;
        }
        if self.track.replay_count >= REPLAY_ABSOLUTE_LIMIT {
            let msg = "当前课件重播次数过多仍未达标，已暂停自动轮换";
            self.log_error("guard", &format!("{msg}（{reason}）"));
            self.pause_learning_run(msg, false, PauseReason::Guard);
            return;
        }
        if self.track.replay_count >= REPLAY_STALL_COUNT {
            let last_progress = self.track.last_percent_progress_at.unwrap_or(now);
            if now.duration_since(last_progress) > REPLAY_STALL_WINDOW {
                let msg = format!(
                    "当前课件长时间未达标（进度 {}%），已暂停自动轮换",
                    self.track.best_percent
                );
                self.log_error("guard", &msg);
                self.pause_learning_run(&msg, false, PauseReason::Guard);
                return;
            }
        }
        self.track.last_replay_at = Some(now);
        self.track.replay_count = self.track.replay_count.saturating_add(1);
        self.track.video_ended = false;
        self.track.pending_verify_at = None;
        self.send_webview(WebViewCmd::Eval(
            "window.__ILS_AGENT__&&window.__ILS_AGENT__.replay()".to_string(),
        ));
        self.log_info(
            "content",
            &format!("{reason}，从头重播（第 {} 次）", self.track.replay_count),
        );
        self.dirty = true;
    }

    pub(crate) fn maybe_verify_completion(&mut self) {
        if self.run_status != RunStatus::Running
            || !self.config.auto_advance
            || self.track.manual_paused
        {
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.track.last_verify_at
            && now.duration_since(last) < VERIFY_COOLDOWN
        {
            self.track.pending_verify_at =
                Some(last + VERIFY_COOLDOWN + Duration::from_millis(100));
            return;
        }
        let Some(route) = self.track.active_route.clone() else {
            return;
        };
        if let Some(target) = &self.current_target
            && let Some(target_route) = parse_courseware_route(&target.url)
            && target_route.route_key != route.route_key
        {
            return;
        }
        self.track.last_verify_at = Some(now);

        let detail_url =
            build_course_detail_api_url(&self.config, route.course_id, route.study_plan_id);
        let raw = match self.api_get_json(&detail_url) {
            Ok(value) => value,
            Err(ApiError::Auth(message)) => {
                self.suspect_auth_lost(&message);
                return;
            }
            Err(err) => {
                self.verify_log_throttled(
                    ils_domain::model::LogLevel::Warn,
                    &format!(
                        "完成校验失败 course={} courseware={}：{}",
                        route.course_id,
                        route.courseware_id,
                        err.message()
                    ),
                );
                self.track.pending_verify_at = Some(Instant::now() + VERIFY_RETRY_DELAY);
                return;
            }
        };
        let detail = match parse_course_detail(&raw) {
            Ok(detail) => detail,
            Err(err) => {
                self.verify_log_throttled(
                    ils_domain::model::LogLevel::Warn,
                    &format!(
                        "完成校验失败 course={} courseware={}：{err}",
                        route.course_id, route.courseware_id
                    ),
                );
                self.track.pending_verify_at = Some(Instant::now() + VERIFY_RETRY_DELAY);
                return;
            }
        };
        let sequence = sequence_from_raw_course(&detail);
        let decision =
            resolve_next_courseware_advance(&sequence, route.chapter_id, route.courseware_id);
        match decision {
            CoursewareAdvanceDecision::NotFound => {
                self.verify_log_throttled(
                    ils_domain::model::LogLevel::Warn,
                    &format!(
                        "完成校验未返回状态 course={} courseware={}",
                        route.course_id, route.courseware_id
                    ),
                );
                self.track.pending_verify_at = Some(Instant::now() + VERIFY_RETRY_DELAY);
            }
            CoursewareAdvanceDecision::NotFinished => {
                self.verify_log_throttled(
                    ils_domain::model::LogLevel::Info,
                    &format!(
                        "完成校验等待服务端确认 course={} courseware={}",
                        route.course_id, route.courseware_id
                    ),
                );
                let percent = self.track.dom_percent.unwrap_or(self.track.best_percent);
                if self.track.video_ended && percent < Decimal::ONE_HUNDRED {
                    self.try_replay("视频已结束但进度未到 100%");
                } else {
                    self.track.pending_verify_at = Some(Instant::now() + WAIT_CONFIRM_RETRY_DELAY);
                }
            }
            CoursewareAdvanceDecision::Advance { target, .. } => {
                let course_title: Arc<str> = self.current_target.as_ref().map_or_else(
                    || Arc::from("当前课程"),
                    |current| Arc::clone(&current.course_title),
                );
                self.completed_count = self.completed_count.saturating_add(1);
                self.touch_run_updated();
                let url = build_courseware_play_url(
                    &self.config,
                    route.course_id,
                    route.study_plan_id,
                    target.chapter_id,
                    target.id,
                );
                let route_key =
                    parse_courseware_route(&url).map_or_else(|| Arc::from("未知"), |r| r.route_key);
                let next_target = LearningRunTarget {
                    course_id: route.course_id,
                    study_plan_id: route.study_plan_id,
                    chapter_id: target.chapter_id,
                    courseware_id: target.id,
                    course_title: Arc::clone(&course_title),
                    courseware_title: Arc::clone(&target.title),
                    url: Arc::from(url.as_str()),
                };
                self.reset_route_tracking();
                self.current_target = Some(next_target);
                self.run_message = Arc::from(format!("{course_title} · {}", target.title));
                self.log_info(
                    "background",
                    &format!(
                        "自动切换至：{course_title} · {} route={route_key}",
                        target.title
                    ),
                );
                self.send_webview(WebViewCmd::Navigate(url));
                self.send_set_config();
                self.dirty = true;
            }
            CoursewareAdvanceDecision::BlockedByExam { exam_title } => {
                self.log_warn(
                    "background",
                    &format!("遇到未完成考试，停止自动播放：{exam_title}"),
                );
                self.pause_learning_run(
                    &format!("遇到未完成考试：{exam_title}"),
                    false,
                    PauseReason::Guard,
                );
            }
            CoursewareAdvanceDecision::CourseCompleted => {
                self.handle_course_completed(&route);
            }
        }
    }

    pub(crate) fn handle_course_completed(&mut self, route: &ils_domain::model::CoursewareRoute) {
        let course_title: Arc<str> = self.current_target.as_ref().map_or_else(
            || Arc::from(format!("课程 #{}", route.course_id)),
            |current| Arc::clone(&current.course_title),
        );
        self.completed_count = self.completed_count.saturating_add(1);
        self.touch_run_updated();
        self.log_info("background", &format!("当前课程已完成：{course_title}"));

        let resumed_global = if matches!(self.scope, RunScope::Manual { .. }) {
            self.scope = RunScope::Global;
            self.log_info(
                "background",
                &format!("手动学习课程已完成：{course_title}，恢复全局自动轮换"),
            );
            true
        } else {
            false
        };

        if self.full_sync().is_err() {
            if self.login == LoginState::LoggedIn {
                self.pause_learning_run(
                    "学习数据同步失败，已暂停自动轮换",
                    false,
                    PauseReason::Guard,
                );
            }
            return;
        }
        match self.resolve_and_materialize_next_target() {
            Ok(None) => {
                let message = if resumed_global {
                    Arc::from(format!(
                        "手动学习课程已完成：{course_title}；所有可自动播放课件已完成"
                    ))
                } else {
                    Arc::from("所有可自动播放课件已完成")
                };
                self.enter_completed_state(message, Some("自动轮换完成：所有可自动播放课件已完成"));
            }
            Ok(Some(target)) => {
                let label: Arc<str> = Arc::from(format!(
                    "{} · {}",
                    target.course_title, target.courseware_title
                ));
                let route_key = parse_courseware_route(&target.url)
                    .map_or_else(|| Arc::from("未知"), |r| r.route_key);
                let continue_label = if resumed_global {
                    "手动课程结束，继续自动轮换"
                } else {
                    "当前课程结束，继续下一个课件"
                };
                self.begin_running_target(
                    target,
                    RunScope::Global,
                    false,
                    Arc::clone(&label),
                    &format!("{continue_label}：{label} route={route_key}"),
                );
            }
            Err(message) => {
                if self.login == LoginState::LoggedIn {
                    self.pause_learning_run(
                        &format!("无法解析后继课件：{message}"),
                        true,
                        PauseReason::Guard,
                    );
                }
            }
        }
    }

    fn observed_plan_sections(&self, study_plan_id: i64) -> i64 {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return 0;
        };
        if let Some(catalog) = snapshot
            .catalog
            .courses
            .iter()
            .find(|course| course.study_plan_id == study_plan_id)
        {
            return catalog.total_sections;
        }
        snapshot
            .courses
            .iter()
            .find(|course| course.study_plan_id == study_plan_id)
            .map_or(0, |course| {
                i64::try_from(course.total_sections).unwrap_or(i64::MAX)
            })
    }

    fn prune_unplayable_plans(&mut self) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            self.unplayable_plans.clear();
            return;
        };
        self.unplayable_plans.retain(|&plan_id, &mut sections| {
            let current = snapshot
                .catalog
                .courses
                .iter()
                .find(|course| course.study_plan_id == plan_id)
                .map(|course| course.total_sections)
                .or_else(|| {
                    snapshot
                        .courses
                        .iter()
                        .find(|course| course.study_plan_id == plan_id)
                        .map(|course| i64::try_from(course.total_sections).unwrap_or(i64::MAX))
                });
            current == Some(sections)
        });
    }

    pub(crate) fn resolve_and_materialize_next_target(
        &mut self,
    ) -> Result<Option<LearningRunTarget>, String> {
        self.prune_unplayable_plans();
        let max_attempts = self.snapshot.as_ref().map_or(1, |snapshot| {
            snapshot.courses.len() + snapshot.catalog.courses.len() + 1
        });
        for _ in 0..max_attempts {
            let excluded: HashSet<i64> = self.unplayable_plans.keys().copied().collect();
            let candidate = self.snapshot.as_ref().and_then(|snapshot| {
                resolve_learning_run_target_excluding(
                    &snapshot.courses,
                    &self.config,
                    &snapshot.catalog.courses,
                    &excluded,
                )
            });
            let Some(candidate) = candidate else {
                return Ok(None);
            };
            let plan_id = candidate.study_plan_id;
            let course_title = Arc::clone(&candidate.course_title);
            match self.materialize_target(candidate) {
                Ok(target) => return Ok(Some(target)),
                Err(MaterializeError::Unplayable) => {
                    let sections = self.observed_plan_sections(plan_id);
                    self.unplayable_plans.insert(plan_id, sections);
                    self.log_info(
                        "background",
                        &format!("跳过无可用视频课件的课程：{course_title}（plan={plan_id}）"),
                    );
                }
                Err(MaterializeError::Transient(message)) => return Err(message),
            }
        }
        Ok(None)
    }

    pub(crate) fn stop_active_playback_for_switch(&mut self, message: &str) {
        self.send_webview(WebViewCmd::Eval(format!(
            "window.__ILS_AGENT__&&window.__ILS_AGENT__.setConfig({{\"autoPlay\":false,\"muted\":{}}})",
            self.config.muted_autoplay
        )));
        self.run_message = Arc::from(message);
        self.reset_route_tracking();
        self.touch_run_updated();
        self.dirty = true;
    }

    pub(crate) fn begin_running_target(
        &mut self,
        target: LearningRunTarget,
        scope: RunScope,
        reset_completed: bool,
        run_message: Arc<str>,
        log_line: &str,
    ) {
        let url = target.url.to_string();
        self.reset_route_tracking();
        self.one_shot_play = false;
        self.last_forced_nav_at = Some(Instant::now());
        self.scope = scope;
        self.current_target = Some(target);
        self.run_status = RunStatus::Running;
        self.pause_reason = None;
        if reset_completed {
            self.completed_count = 0;
            self.run_started_at = now_ms();
        }
        self.touch_run_updated();
        self.run_message = run_message;
        self.log_info("background", log_line);
        self.send_webview(WebViewCmd::Navigate(url));
        self.send_set_config();
        self.dirty = true;
    }

    pub(crate) fn enter_completed_state(&mut self, message: Arc<str>, log_line: Option<&str>) {
        let return_to_home = self.config.is_configured()
            && (self.track.active_route.is_some()
                || parse_courseware_route(&self.page_url).is_some());
        self.run_status = RunStatus::Completed;
        self.pause_reason = None;
        self.one_shot_play = false;
        self.run_message = message;
        self.current_target = None;
        self.last_course_check_at = Some(Instant::now());
        self.reset_route_tracking();
        self.send_set_config();
        if return_to_home {
            self.send_webview(WebViewCmd::Navigate(build_school_home_url(&self.config)));
        }
        self.touch_run_updated();
        if let Some(line) = log_line {
            self.log_info("background", line);
        }
        self.dirty = true;
    }

    pub(crate) fn try_auto_start_from_snapshot(&mut self, reason: &str) {
        if !self.is_auto_watch_active() {
            return;
        }
        match self.resolve_and_materialize_next_target() {
            Ok(Some(target)) => {
                let label: Arc<str> = Arc::from(format!(
                    "{} · {}",
                    target.course_title, target.courseware_title
                ));
                let route_key = parse_courseware_route(&target.url)
                    .map_or_else(|| Arc::from("未知"), |route| route.route_key);
                self.begin_running_target(
                    target,
                    RunScope::Global,
                    true,
                    Arc::clone(&label),
                    &format!("自动巡检发现可学课程（{reason}）：{label} route={route_key}"),
                );
            }
            Ok(None) => {
                if self.run_status == RunStatus::Completed {
                    self.last_course_check_at = Some(Instant::now());
                    self.dirty = true;
                } else {
                    let interval = self.config.course_check_interval_min;
                    self.enter_completed_state(
                        Arc::from("所有可自动播放课件已完成"),
                        Some(&format!(
                            "当前暂无可自动播放课件，已进入自动巡检待命（每 {interval} 分钟检查一次）"
                        )),
                    );
                }
            }
            Err(message) => {
                if self.login == LoginState::LoggedIn {
                    self.log_warn(
                        "background",
                        &format!("自动检查首课解析失败（{reason}），等待下次巡检：{message}"),
                    );
                    self.last_course_check_at = Some(Instant::now());
                    self.dirty = true;
                }
            }
        }
    }

    pub(crate) fn check_for_new_courses(&mut self, reason: &str) {
        if !self.is_auto_watch_active() || self.syncing {
            return;
        }
        self.last_course_check_at = Some(Instant::now());
        if self.full_sync().is_err() {
            self.last_course_check_at = Some(Instant::now());
            self.dirty = true;
            return;
        }
        // Re-check after sync in case user paused, system slept, or auth was lost while waiting.
        if !self.is_auto_watch_active() {
            return;
        }
        self.try_auto_start_from_snapshot(reason);
    }

    pub(crate) fn materialize_target(
        &mut self,
        mut target: LearningRunTarget,
    ) -> Result<LearningRunTarget, MaterializeError> {
        if target.chapter_id > 0
            && target.courseware_id > 0
            && parse_courseware_route(&target.url).is_some()
        {
            return Ok(target);
        }
        if target.chapter_id == 0 && target.courseware_id == 0 {
            let url =
                build_course_detail_api_url(&self.config, target.course_id, target.study_plan_id);
            let raw = match self.api_get_json(&url) {
                Ok(value) => value,
                Err(ApiError::Auth(message)) => {
                    self.suspect_auth_lost(&message);
                    return Err(MaterializeError::Transient(message));
                }
                Err(err) => {
                    self.log_warn(
                        "background",
                        &format!(
                            "首课解析失败 course={} plan={}：{}",
                            target.course_id,
                            target.study_plan_id,
                            err.message()
                        ),
                    );
                    return Err(MaterializeError::Transient(err.message().to_string()));
                }
            };
            let detail = match parse_course_detail(&raw) {
                Ok(detail) => detail,
                Err(err) => {
                    self.log_warn(
                        "background",
                        &format!(
                            "首课解析失败 course={} plan={}：{err}",
                            target.course_id, target.study_plan_id
                        ),
                    );
                    return Err(MaterializeError::Transient(err.to_string()));
                }
            };
            let mut playable: Vec<(i64, i64, String, bool)> = Vec::new();
            for chapter in &detail.chapters {
                for courseware in &chapter.coursewares {
                    if courseware.kind == 7 {
                        continue;
                    }
                    let chapter_id = if courseware.chapter_id > 0 {
                        courseware.chapter_id
                    } else {
                        chapter.id
                    };
                    playable.push((
                        courseware.id,
                        chapter_id,
                        courseware.title.clone(),
                        courseware.finish,
                    ));
                }
            }
            let pairs: Vec<(i64, bool)> = playable
                .iter()
                .map(|(id, _, _, finished)| (*id, *finished))
                .collect();
            let picked = pick_active_courseware_index(&pairs, detail.resumed_id);
            let Some((id, chapter_id, title, _)) = (picked >= 0)
                .then(|| playable.get(picked as usize))
                .flatten()
            else {
                self.log_warn(
                    "background",
                    &format!(
                        "首课解析失败 course={} plan={}：未返回可播放课件",
                        target.course_id, target.study_plan_id
                    ),
                );
                return Err(MaterializeError::Unplayable);
            };
            if detail.id > 0 {
                target.course_id = detail.id;
            }
            target.chapter_id = *chapter_id;
            target.courseware_id = *id;
            target.courseware_title = Arc::from(title.as_str());
            let built_url = build_courseware_play_url(
                &self.config,
                target.course_id,
                target.study_plan_id,
                target.chapter_id,
                target.courseware_id,
            );
            if parse_courseware_route(&built_url).is_some() {
                target.url = Arc::from(built_url);
                return Ok(target);
            }
            return Err(MaterializeError::Unplayable);
        }
        if parse_courseware_route(&target.url).is_some()
            || (target.course_id > 0 && target.study_plan_id > 0 && target.courseware_id > 0)
        {
            let rebuilt = build_courseware_play_url(
                &self.config,
                target.course_id,
                target.study_plan_id,
                target.chapter_id,
                target.courseware_id,
            );
            if parse_courseware_route(&rebuilt).is_some() {
                target.url = Arc::from(rebuilt);
                return Ok(target);
            }
        }
        self.log_warn(
            "background",
            &format!(
                "课件地址不可播放 course={} courseware={}",
                target.course_id, target.courseware_id
            ),
        );
        Err(MaterializeError::Unplayable)
    }

    pub(crate) fn pause_learning_run(&mut self, message: &str, log_it: bool, reason: PauseReason) {
        let previous = self.run_status;
        let was_watching = self.is_auto_watch_active();
        let pause_watch =
            previous == RunStatus::Completed && reason == PauseReason::Manual && was_watching;
        self.one_shot_play = false;
        self.send_webview(WebViewCmd::Eval(format!(
            "window.__ILS_AGENT__&&window.__ILS_AGENT__.setConfig({{\"autoPlay\":false,\"oneShotPlay\":false,\"pauseVideo\":true,\"muted\":{}}})",
            self.config.muted_autoplay
        )));
        self.pause_reason = Some(reason);
        self.run_status = if pause_watch {
            RunStatus::Paused
        } else if previous == RunStatus::Completed {
            RunStatus::Completed
        } else {
            RunStatus::Paused
        };
        self.run_message = Arc::from(message);
        self.reset_route_tracking();
        self.touch_run_updated();
        if log_it {
            if pause_watch {
                self.log_info("background", &format!("自动巡检暂停：{message}"));
            } else if matches!(previous, RunStatus::Running | RunStatus::Paused) {
                self.log_info("background", &format!("自动轮换暂停：{message}"));
            }
        }
        self.dirty = true;
    }

    pub(crate) fn start_learning_run(&mut self) {
        self.log_info("background", "收到启动自动轮换请求");
        if self.login == LoginState::NeedConfig {
            self.run_status = RunStatus::Paused;
            self.run_message = Arc::from("请先配置企业 ID（corpid）和应用 ID（appid）");
            self.touch_run_updated();
            self.dirty = true;
            return;
        }
        if self.login != LoginState::LoggedIn {
            self.run_status = RunStatus::Paused;
            self.run_message = Arc::from("尚未登录，请先扫码登录企业微信账号");
            self.touch_run_updated();
            self.dirty = true;
            return;
        }
        self.pause_reason = None;
        self.unplayable_plans.clear();
        self.stop_active_playback_for_switch("正在切换自动轮换");
        self.scope = RunScope::Global;
        if let Err(message) = self.full_sync() {
            if self.login == LoginState::LoggedIn {
                self.run_status = RunStatus::Paused;
                self.pause_reason = Some(PauseReason::Guard);
                self.run_message = Arc::from(message.as_str());
                self.touch_run_updated();
                self.log_error("background", &format!("启动失败：{message}"));
                self.dirty = true;
            }
            return;
        }
        match self.resolve_and_materialize_next_target() {
            Ok(None) => {
                self.enter_completed_state(
                    Arc::from("没有可自动播放的未完成课件"),
                    Some("启动结束：没有可自动播放的未完成课件"),
                );
            }
            Ok(Some(target)) => {
                let label: Arc<str> = Arc::from(format!(
                    "{} · {}",
                    target.course_title, target.courseware_title
                ));
                let route_key = parse_courseware_route(&target.url)
                    .map_or_else(|| Arc::from("未知"), |route| route.route_key);
                self.begin_running_target(
                    target,
                    RunScope::Global,
                    true,
                    Arc::clone(&label),
                    &format!("自动轮换已启动：{label} route={route_key}"),
                );
            }
            Err(message) => {
                if self.login == LoginState::LoggedIn {
                    let msg = format!("无法解析首课：{message}");
                    self.run_status = RunStatus::Paused;
                    self.pause_reason = Some(PauseReason::Guard);
                    self.run_message = Arc::from(msg.as_str());
                    self.current_target = None;
                    self.touch_run_updated();
                    self.log_error("background", &format!("启动暂停：{msg}"));
                    self.dirty = true;
                }
            }
        }
    }

    pub(crate) fn launch_course(
        &mut self,
        study_plan_id: i64,
        courseware_id: Option<i64>,
    ) -> Result<Value, (String, String)> {
        if self.login == LoginState::NeedConfig {
            return Err((
                "config_required".to_string(),
                "请先配置企业 ID（corpid）和应用 ID（appid）".to_string(),
            ));
        }
        if self.login != LoginState::LoggedIn {
            return Err((
                "auth_required".to_string(),
                "请先扫码登录企业微信账号".to_string(),
            ));
        }
        if study_plan_id <= 0 {
            return Err((
                "invalid_params".to_string(),
                "studyPlanId 必须为正整数".to_string(),
            ));
        }
        if let Some(id) = courseware_id
            && id <= 0
        {
            return Err((
                "invalid_params".to_string(),
                "coursewareId 必须为正整数".to_string(),
            ));
        }
        self.pause_learning_run("正在切换到手动学习", false, PauseReason::Guard);
        if self.snapshot.is_none() {
            let _ = self.full_sync();
        }
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Err(("not_found".to_string(), "尚无学习数据快照".to_string()));
        };
        let (mut course_id, fallback_name) = if let Some(course) = snapshot
            .courses
            .iter()
            .find(|course| course.study_plan_id == study_plan_id)
        {
            (course.course_id, Arc::clone(&course.name))
        } else if let Some(catalog_course) = snapshot
            .catalog
            .courses
            .iter()
            .find(|course| course.study_plan_id == study_plan_id)
        {
            (catalog_course.course_id, Arc::clone(&catalog_course.name))
        } else {
            return Err((
                "not_found".to_string(),
                format!("未找到课程 plan={study_plan_id}"),
            ));
        };

        let detail_url = build_course_detail_api_url(&self.config, course_id, study_plan_id);
        let raw = match self.api_get_json(&detail_url) {
            Ok(value) => value,
            Err(ApiError::Auth(message)) => {
                self.suspect_auth_lost(&message);
                return Err(("auth_required".to_string(), message));
            }
            Err(err) => return Err(("network".to_string(), err.message().to_string())),
        };
        let detail =
            parse_course_detail(&raw).map_err(|err| ("parse".to_string(), err.to_string()))?;
        if detail.id > 0 {
            course_id = detail.id;
        }
        let course_title: Arc<str> = if detail.name.trim().is_empty() {
            fallback_name
        } else {
            Arc::from(detail.name.as_str())
        };
        let sequence = sequence_from_raw_course(&detail);

        let (chapter_id, picked_id, picked_title, picked_finished): (i64, i64, Arc<str>, bool) =
            if let Some(wanted) = courseware_id {
                let Some(item) = sequence.iter().find(|item| item.id == wanted) else {
                    return Err(("not_found".to_string(), format!("未找到课件 id={wanted}")));
                };
                if item.kind == 7 {
                    return Err((
                        "unsupported".to_string(),
                        "不支持自动播放考试课件".to_string(),
                    ));
                }
                (
                    item.chapter_id,
                    item.id,
                    Arc::clone(&item.title),
                    item.finished,
                )
            } else {
                let playable: Vec<(i64, i64, Arc<str>, bool)> = sequence
                    .iter()
                    .filter(|item| item.kind != 7)
                    .map(|item| {
                        (
                            item.id,
                            item.chapter_id,
                            Arc::clone(&item.title),
                            item.finished,
                        )
                    })
                    .collect();
                let pairs: Vec<(i64, bool)> = playable
                    .iter()
                    .map(|(id, _, _, finished)| (*id, *finished))
                    .collect();
                let picked = pick_active_courseware_index(&pairs, detail.resumed_id);
                let Some((id, chapter_id, title, finished)) = (picked >= 0)
                    .then(|| playable.get(picked as usize))
                    .flatten()
                else {
                    return Err(("not_found".to_string(), "该课程没有可播放地址".to_string()));
                };
                (*chapter_id, *id, Arc::clone(title), *finished)
            };

        let url = build_courseware_play_url(
            &self.config,
            course_id,
            study_plan_id,
            chapter_id,
            picked_id,
        );
        if parse_courseware_route(&url).is_none() {
            return Err(("not_found".to_string(), "该课程没有可播放地址".to_string()));
        }
        let target = LearningRunTarget {
            course_id,
            study_plan_id,
            chapter_id,
            courseware_id: picked_id,
            course_title: Arc::clone(&course_title),
            courseware_title: Arc::clone(&picked_title),
            url: Arc::from(url.as_str()),
        };
        self.reset_route_tracking();
        if picked_finished {
            self.scope = RunScope::Global;
            self.current_target = Some(target);
            self.run_status = RunStatus::Paused;
            self.pause_reason = Some(PauseReason::Manual);
            self.one_shot_play = true;
            self.notice = None;
            self.touch_run_updated();
            self.run_message = Arc::from(format!("复习观看：{course_title} · {picked_title}"));
            self.log_info(
                "background",
                &format!("打开复习观看：{course_title} · {picked_title}"),
            );
            self.send_webview(WebViewCmd::Navigate(url.clone()));
            self.send_set_config_opts(false);
        } else {
            self.scope = RunScope::Manual {
                plan_id: study_plan_id,
            };
            self.current_target = Some(target);
            self.run_status = RunStatus::Running;
            self.pause_reason = None;
            self.one_shot_play = false;
            self.notice = None;
            self.last_forced_nav_at = Some(Instant::now());
            self.completed_count = 0;
            self.run_started_at = now_ms();
            self.touch_run_updated();
            self.run_message = Arc::from(format!(
                "手动学习：{course_title} · {picked_title}（完成后继续自动轮换）"
            ));
            self.log_info(
                "background",
                &format!("手动开始学习：{course_title} · {picked_title}（完成后继续自动轮换）"),
            );
            self.send_webview(WebViewCmd::Navigate(url.clone()));
            self.send_set_config();
        }
        self.dirty = true;
        Ok(json!({
            "tabId": Value::Null,
            "url": url,
            "studyPlanId": study_plan_id,
            "coursewareId": picked_id,
        }))
    }
}
