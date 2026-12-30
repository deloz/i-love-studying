//! Login state detection, two-stage auth-loss confirmation, and sleep/wake handling.

use std::sync::Arc;
use std::time::Instant;

use ils_domain::model::{LoginState, RunStatus};
use ils_domain::parse::parse_study_record;
use ils_domain::urls::{
    build_my_lately_api_url, build_school_home_url, host_of, path_of, redact_url_for_log,
};

use crate::command::WebViewCmd;
use crate::engine::{
    AUTH_VERIFY_DELAY, ApiError, FORCE_NAV_THROTTLE, LOGIN_PROBE_INTERVAL, PauseReason,
    StudyEngine, WAKE_COURSE_CHECK_COOLDOWN, WAKE_PROBE_DELAY,
};

const LOGIN_ERROR_NOTICE: &str = "登录失败（51vj 返回错误页），请检查设置中的企业 ID（corpid）与应用 ID（appid）是否正确，并确认手机企业微信扫码时已切换至对应企业且拥有应用权限";

fn is_login_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("pcbrowserwechatlogin")
        || lower.contains("/wechat/login")
        || lower == "/login"
        || lower.starts_with("/login/")
}

fn is_login_error_path(path: &str) -> bool {
    path.to_ascii_lowercase().contains("/error/login_error")
}

fn is_other_error_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("/error/") && !is_login_path(&lower) && !is_login_error_path(&lower)
}

fn is_qr_login_host(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "open.work.weixin.qq.com" | "login.work.weixin.qq.com"
    )
}

fn is_school_host(host: &str) -> bool {
    host == "qy.51vj.cn" || host.ends_with(".51vj.cn")
}

impl StudyEngine {
    pub(crate) fn log_webview_navigation(&mut self, stage: &str, raw_url: &str) {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
            return;
        }
        let host = host_of(trimmed);
        let path = path_of(trimmed);
        if self.login == LoginState::LoggedIn
            && is_school_host(&host)
            && !is_login_path(&path)
            && !is_login_error_path(&path)
            && !is_other_error_path(&path)
        {
            return;
        }
        let redacted = redact_url_for_log(trimmed);
        if self.last_logged_nav_url.as_deref() == Some(&redacted) {
            return;
        }
        self.last_logged_nav_url = Some(redacted.clone());
        self.log_info("webview", &format!("{stage}：{redacted}"));
    }

    pub(crate) fn handle_login_error(&mut self, href: &str, detail: Option<&str>) {
        if matches!(
            self.login,
            LoginState::LoggedIn | LoginState::VerifyingSession
        ) {
            self.pending_auth_verify_at = None;
            self.pending_auth_reason = None;
            self.syncing = false;
            self.last_online_refresh_at = None;
            self.last_course_check_at = None;
            self.unplayable_plans.clear();
            self.last_cookie_snapshot_at = None;
            self.send_webview(WebViewCmd::ClearCookiesVault);
            if self.run_status == RunStatus::Running {
                self.pause_learning_run(
                    "登录失败，已暂停自动轮换",
                    true,
                    PauseReason::SessionReset,
                );
            }
        }
        self.login = LoginState::NeedLogin;
        self.notice = Some(Arc::from(LOGIN_ERROR_NOTICE));

        let target_href = if href.trim().is_empty() {
            self.page_url.as_ref()
        } else {
            href
        };
        let redacted = redact_url_for_log(target_href);
        let clean_detail = detail.map(str::trim).filter(|text| !text.is_empty());
        let dedup_key = format!("{redacted}|{}", clean_detail.unwrap_or(""));
        if self.last_login_error_log_key.as_deref() != Some(&dedup_key) {
            self.last_login_error_log_key = Some(dedup_key);
            let summary = self.config_log_summary();
            let message = match clean_detail {
                Some(text) => {
                    format!("登录失败（url={redacted}，页面提示=「{text}」，当前配置 {summary}）")
                }
                None => format!("登录失败（url={redacted}，当前配置 {summary}）"),
            };
            self.log_warn("login", &message);
        }
        self.dirty = true;
    }

    pub(crate) fn force_navigate(&mut self, url: &str) {
        let now = Instant::now();
        if let Some(last) = self.last_forced_nav_at
            && now.duration_since(last) < FORCE_NAV_THROTTLE
        {
            return;
        }
        self.last_forced_nav_at = Some(now);
        self.send_webview(WebViewCmd::Navigate(url.to_string()));
    }

    /// Stage 1 of auth-loss handling: debounce transient API 401/HTML errors with
    /// an independent confirmation probe before invalidating the session vault.
    pub(crate) fn suspect_auth_lost(&mut self, message: &str) {
        if self.login != LoginState::LoggedIn {
            if self.login == LoginState::VerifyingSession {
                self.confirm_auth_lost(message);
            }
            return;
        }
        self.login = LoginState::VerifyingSession;
        self.pending_auth_verify_at = Some(Instant::now() + AUTH_VERIFY_DELAY);
        self.pending_auth_reason = Some(message.to_string());
        self.log_warn(
            "desktop",
            &format!("检测到登录态异常，正在二次确认：{message}"),
        );
        self.dirty = true;
    }

    pub(crate) fn complete_auth_verification(&mut self) {
        let reason = self
            .pending_auth_reason
            .take()
            .unwrap_or_else(|| "登录状态已失效，请重新扫码登录".to_string());
        let url = build_my_lately_api_url(&self.config);
        match self.api_get_json(&url) {
            Ok(raw) if parse_study_record(&raw).is_ok() => {
                self.login = LoginState::LoggedIn;
                self.notice = None;
                self.log_info("desktop", "登录态二次确认有效，继续保持会话");
                self.last_cookie_snapshot_at = Some(Instant::now());
                self.send_webview(WebViewCmd::SnapshotCookies);
                self.dirty = true;
            }
            Err(ApiError::Timeout(_) | ApiError::Network(_)) => {
                // Transient network outage must not discard a valid session.
                self.login = LoginState::LoggedIn;
                self.log_warn("desktop", "登录态二次确认网络异常，保留当前会话等待重试");
                self.dirty = true;
            }
            _ => {
                self.confirm_auth_lost(&reason);
            }
        }
    }

    /// Stage 2: confirmed auth loss clears the persisted session vault and returns
    /// to the QR login page.
    pub(crate) fn confirm_auth_lost(&mut self, message: &str) {
        let was_active = matches!(
            self.login,
            LoginState::LoggedIn | LoginState::VerifyingSession
        );
        self.login = LoginState::NeedLogin;
        self.pending_auth_verify_at = None;
        self.pending_auth_reason = None;
        self.notice = Some(Arc::from("登录状态已失效，请重新扫码登录"));
        self.syncing = false;
        self.last_online_refresh_at = None;
        self.last_course_check_at = None;
        self.unplayable_plans.clear();
        self.last_cookie_snapshot_at = None;
        if was_active {
            self.log_warn("desktop", message);
        }
        self.send_webview(WebViewCmd::ClearCookiesVault);
        if self.run_status == RunStatus::Running {
            self.pause_learning_run(
                "登录状态已失效，已暂停自动轮换",
                true,
                PauseReason::SessionReset,
            );
        }
        self.force_navigate(&build_school_home_url(&self.config));
        self.dirty = true;
    }

    pub(crate) fn on_system_sleep(&mut self) {
        if self.sleeping {
            return;
        }
        self.sleeping = true;
        self.pending_wake_probe_at = None;
        self.log_info("desktop", "系统即将休眠，已冻结心跳与卡顿检测");
    }

    pub(crate) fn on_system_wake(&mut self, now: Instant) {
        if !self.sleeping {
            return;
        }
        self.sleeping = false;
        if self.track.active_route.is_some() {
            self.track.last_heartbeat_at = Some(now);
            self.track.heartbeat_reloads = 0;
        }
        self.pending_wake_probe_at = Some(now + WAKE_PROBE_DELAY);
        self.log_info("desktop", "系统已唤醒，稍后自动探测网络与登录状态");
    }

    pub(crate) fn handle_wake_probe(&mut self) {
        if !self.config.is_configured() || self.login == LoginState::NeedConfig {
            return;
        }
        if self.login == LoginState::LoggedIn {
            self.refresh_online_status("系统唤醒");
            if self.login != LoginState::LoggedIn {
                return;
            }
            if self.run_status == RunStatus::Running {
                self.send_set_config();
            } else if self.is_auto_watch_active() {
                let due = self.last_course_check_at.is_none_or(|at| {
                    Instant::now().duration_since(at) >= WAKE_COURSE_CHECK_COOLDOWN
                });
                if due {
                    self.check_for_new_courses("系统唤醒");
                }
            }
        } else if matches!(
            self.login,
            LoginState::Booting | LoginState::VerifyingSession
        ) {
            self.probe_login();
        }
    }

    pub(crate) fn probe_login(&mut self) -> bool {
        if !self.config.is_configured() || self.login == LoginState::NeedConfig {
            return false;
        }
        let now = Instant::now();
        self.last_login_probe_at = Some(now);
        let url = build_my_lately_api_url(&self.config);
        match self.api_get_json(&url) {
            Ok(raw) => match parse_study_record(&raw) {
                Ok(_) => {
                    self.login = LoginState::LoggedIn;
                    self.pending_auth_verify_at = None;
                    self.pending_auth_reason = None;
                    self.last_probe_auth_log = None;
                    self.last_login_error_log_key = None;
                    self.notice = None;
                    if self.pause_reason == Some(PauseReason::SessionReset) {
                        self.pause_reason = None;
                        if self.run_status == RunStatus::Paused {
                            self.run_status = RunStatus::Idle;
                        }
                    }
                    self.last_cookie_snapshot_at = Some(now);
                    self.send_webview(WebViewCmd::SnapshotCookies);
                    let page_summary = redact_url_for_log(&self.page_url);
                    if page_summary.is_empty() {
                        self.log_info("desktop", "登录成功");
                    } else {
                        self.log_info("desktop", &format!("登录成功（当前页 {page_summary}）"));
                    }
                    match self.full_sync() {
                        Ok(()) => {
                            if self.is_auto_watch_active() {
                                self.try_auto_start_from_snapshot("登录后自动检查");
                            }
                        }
                        Err(_) => {
                            self.last_course_check_at = Some(Instant::now());
                        }
                    }
                    self.login == LoginState::LoggedIn
                }
                Err(err) => {
                    self.login = LoginState::NeedLogin;
                    self.log_warn("desktop", &format!("登录状态检测失败：{err}"));
                    false
                }
            },
            Err(ApiError::Auth(message)) => {
                let was_booting = self.login == LoginState::Booting;
                self.login = LoginState::NeedLogin;
                self.notice = Some(Arc::from("请使用企业微信扫描右侧二维码登录"));
                let page_summary = redact_url_for_log(&self.page_url);
                let dedup_key = format!("{page_summary}|{message}");
                if self.last_probe_auth_log.as_deref() != Some(&dedup_key) {
                    self.last_probe_auth_log = Some(dedup_key);
                    self.log_info(
                        "login",
                        &format!("登录态探测未通过（当前页 {page_summary}）：{message}"),
                    );
                }
                if was_booting {
                    self.force_navigate(&build_school_home_url(&self.config));
                }
                self.dirty = true;
                false
            }
            Err(ApiError::Timeout(message) | ApiError::Network(message)) => {
                if self.login != LoginState::Booting {
                    self.log_warn("desktop", &format!("登录状态检测失败：{message}"));
                }
                false
            }
        }
    }

    pub(crate) fn classify_location(&mut self, href: &str, from_hello: bool) {
        if !self.config.is_configured() || self.login == LoginState::NeedConfig {
            return;
        }
        let host = host_of(href);
        let path = path_of(href);
        if is_qr_login_host(&host) {
            if self.login != LoginState::LoggedIn && self.login != LoginState::WaitingQr {
                self.login = LoginState::WaitingQr;
                self.notice = Some(Arc::from("请使用企业微信扫描右侧二维码登录"));
                let redacted = redact_url_for_log(href);
                self.last_logged_nav_url = Some(redacted.clone());
                self.log_info("login", &format!("已进入企业微信扫码页：{redacted}"));
                self.dirty = true;
            }
            return;
        }
        if !is_school_host(&host) {
            if self.login != LoginState::LoggedIn
                && !href.trim().is_empty()
                && !href.trim().eq_ignore_ascii_case("about:blank")
            {
                let redacted = redact_url_for_log(href);
                if self.last_logged_nav_url.as_deref() != Some(&redacted) {
                    self.last_logged_nav_url = Some(redacted.clone());
                    self.log_warn("login", &format!("登录过程中跳转到非预期域名：{redacted}"));
                }
            }
            return;
        }
        if is_login_error_path(&path) {
            self.handle_login_error(href, None);
            return;
        }
        if is_login_path(&path) {
            if matches!(
                self.login,
                LoginState::LoggedIn | LoginState::VerifyingSession
            ) {
                self.confirm_auth_lost("登录状态已失效，请重新扫码登录");
            } else if self.login != LoginState::NeedLogin {
                self.login = LoginState::NeedLogin;
                self.notice = Some(Arc::from("请使用企业微信扫描右侧二维码登录"));
                let redacted = redact_url_for_log(href);
                self.last_logged_nav_url = Some(redacted.clone());
                self.log_info("login", &format!("已进入登录入口页：{redacted}"));
                self.dirty = true;
            }
            return;
        }

        if self.login != LoginState::LoggedIn && is_other_error_path(&path) {
            let redacted = redact_url_for_log(href);
            if self.last_logged_nav_url.as_deref() != Some(&redacted) {
                self.last_logged_nav_url = Some(redacted.clone());
                self.log_warn("login", &format!("访问 51vj 返回错误页：{redacted}"));
            }
        }

        if self.login != LoginState::LoggedIn && self.login != LoginState::VerifyingSession {
            let now = Instant::now();
            let due = from_hello
                || self
                    .last_login_probe_at
                    .is_none_or(|at| now.duration_since(at) >= LOGIN_PROBE_INTERVAL);
            if due {
                self.probe_login();
            }
            if self.login != LoginState::LoggedIn {
                return;
            }
        }

        if self.run_status == RunStatus::Running
            && let Some(target) = self.current_target.clone()
        {
            let target_key =
                ils_domain::urls::parse_courseware_route(&target.url).map(|route| route.route_key);
            match ils_domain::urls::parse_courseware_route(href) {
                Some(route) if Some(Arc::clone(&route.route_key)) == target_key => {
                    self.activate_route(&route);
                }
                _ if self.track.active_route.is_some() => {
                    let prev_name = self.track.identity_name.clone();
                    let prev_dept = self.track.identity_dept.clone();
                    self.run_status = RunStatus::Paused;
                    self.pause_reason = Some(PauseReason::Manual);
                    self.one_shot_play = false;
                    self.current_target = None;
                    self.reset_route_tracking();
                    self.track.identity_name = prev_name;
                    self.track.identity_dept = prev_dept;
                    if let Some(route) = ils_domain::urls::parse_courseware_route(href) {
                        self.current_target = self.lookup_target_from_snapshot(&route, href);
                        self.track.active_route = Some(route);
                    }
                    self.run_message = Arc::from("已切换至手动浏览，已暂停自动轮换");
                    self.touch_run_updated();
                    self.log_info("background", "检测到页面手动跳转，已暂停自动轮换");
                    self.send_set_config_opts(false);
                    self.dirty = true;
                }
                _ => {
                    if from_hello {
                        self.force_navigate(&target.url);
                    }
                }
            }
            return;
        }

        if let Some(route) = ils_domain::urls::parse_courseware_route(href) {
            let same = self
                .track
                .active_route
                .as_ref()
                .is_some_and(|current| current.route_key == route.route_key);
            if !same {
                let prev_name = self.track.identity_name.clone();
                let prev_dept = self.track.identity_dept.clone();
                self.reset_route_tracking();
                self.track.identity_name = prev_name;
                self.track.identity_dept = prev_dept;
                self.track.active_route = Some(route.clone());
                let target_matches = self.current_target.as_ref().is_some_and(|target| {
                    ils_domain::urls::parse_courseware_route(&target.url)
                        .is_some_and(|parsed| parsed.route_key == route.route_key)
                });
                if !target_matches {
                    self.one_shot_play = false;
                    self.current_target = self.lookup_target_from_snapshot(&route, href);
                }
                self.dirty = true;
            }
        } else if self.track.active_route.is_some()
            || self.one_shot_play
            || self.current_target.is_some()
        {
            let prev_name = self.track.identity_name.clone();
            let prev_dept = self.track.identity_dept.clone();
            self.reset_route_tracking();
            self.track.identity_name = prev_name;
            self.track.identity_dept = prev_dept;
            self.one_shot_play = false;
            self.current_target = None;
            if self.run_message.starts_with("复习观看：") {
                self.run_message = Arc::from("");
            }
            self.dirty = true;
        }
    }

    fn lookup_target_from_snapshot(
        &self,
        route: &ils_domain::model::CoursewareRoute,
        href: &str,
    ) -> Option<ils_domain::scheduler_policy::LearningRunTarget> {
        let snapshot = self.snapshot.as_ref()?;
        let course = snapshot
            .courses
            .iter()
            .find(|c| c.study_plan_id == route.study_plan_id || c.course_id == route.course_id)?;
        let courseware_title = course
            .chapters
            .iter()
            .flat_map(|ch| ch.coursewares.iter())
            .find(|cw| cw.id == route.courseware_id)
            .map_or_else(|| Arc::from(""), |cw| Arc::clone(&cw.title));
        Some(ils_domain::scheduler_policy::LearningRunTarget {
            course_id: route.course_id,
            study_plan_id: route.study_plan_id,
            chapter_id: route.chapter_id,
            courseware_id: route.courseware_id,
            course_title: Arc::clone(&course.name),
            courseware_title,
            url: Arc::from(href),
        })
    }

    pub(crate) fn on_hello(&mut self, href: &str, title: &str) {
        if !self.config.is_configured() || self.login == LoginState::NeedConfig {
            return;
        }
        self.page_url = Arc::from(href);
        if !title.is_empty() {
            self.page_title = Arc::from(title);
        }
        self.dirty = true;
        self.classify_location(href, true);
        self.send_set_config();
    }

    pub(crate) fn on_route(&mut self, href: &str, title: &str) {
        if !self.config.is_configured() || self.login == LoginState::NeedConfig {
            return;
        }
        self.page_url = Arc::from(href);
        if !title.is_empty() {
            self.page_title = Arc::from(title);
        }
        self.dirty = true;
        self.classify_location(href, false);
    }

    pub(crate) fn activate_route(&mut self, route: &ils_domain::model::CoursewareRoute) {
        let now = Instant::now();
        let same = self.track.route_started_at.is_some()
            && self
                .track
                .active_route
                .as_ref()
                .is_some_and(|current| current.route_key == route.route_key);
        if same {
            self.track.last_heartbeat_at = Some(now);
            self.send_set_config();
            self.dirty = true;
            return;
        }
        self.reset_route_tracking();
        self.track.active_route = Some(route.clone());
        self.track.route_started_at = Some(now);
        self.track.last_heartbeat_at = Some(now);
        self.track.last_percent_progress_at = Some(now);
        self.send_set_config();
        self.dirty = true;
    }
}
