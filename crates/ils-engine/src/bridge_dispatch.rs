//! Local HTTP control bridge command dispatcher preserving all 11 actions.

use std::str::FromStr;
use std::sync::atomic::Ordering;

use ils_domain::model::{LogLevel, LoginState};
use ils_domain::urls::host_of;
use ils_domain::{ALLOWED_COURSE_CHECK_MINS, ALLOWED_REFRESH_SECS, SchoolConfig};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::{Value, json};

use crate::command::{UiAction, UiEffect, UiWakeup};
use crate::engine::{PauseReason, StudyEngine};

fn json_i64(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64().or_else(|| {
            Decimal::from_str(&n.to_string())
                .ok()
                .and_then(|d| d.trunc().to_i64())
        }),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

impl StudyEngine {
    pub(crate) fn ui_json(&self) -> Value {
        json!({
            "logsExpanded": self.shared.ui_logs_expanded.load(Ordering::Relaxed),
            "settingsOpen": self.shared.ui_settings_open.load(Ordering::Relaxed),
        })
    }

    pub(crate) fn learning_run_json(&self) -> Value {
        json!({
            "status": self.run_status.as_str(),
            "tabId": Value::Null,
            "startedAt": self.run_started_at,
            "updatedAt": self.run_updated_at,
            "completedCount": self.completed_count,
            "message": &*self.run_message,
            "courseTitle": self.current_target.as_ref().map_or("", |t| &*t.course_title),
            "coursewareTitle": self.current_target.as_ref().map_or("", |t| &*t.courseware_title),
            "routeKey": self.track.active_route.as_ref().map_or("", |r| &*r.route_key),
            "currentUrl": &*self.page_url,
            "videoTime": self.track.video_time,
            "videoDuration": self.track.video_duration,
            "videoPaused": self.track.video_paused,
            "videoEnded": self.track.video_ended,
            "percent": self.track.dom_percent,
            "bestPercent": self.track.best_percent,
            "idleCheck": self.track.idle_check,
            "manualPaused": self.track.manual_paused,
            "recordCalls5s": self.track.record_calls_5s,
            "watchingNewCourses": self.is_auto_watch_active(),
            "nextCourseCheckAt": self.next_course_check_at_ms(std::time::Instant::now()),
        })
    }

    pub(crate) fn get_state_json(&self) -> Value {
        json!({
            "config": &self.config,
            "snapshot": &self.snapshot,
            "activeAlerts": [],
            "learningRun": self.learning_run_json(),
            "logs": self.logs.entries_arc(),
            "ui": self.ui_json(),
            "page": {
                "clientId": "desktop",
                "url": &*self.page_url,
                "title": &*self.page_title,
                "host": host_of(&self.page_url),
                "visibility": "visible",
            },
            "desktop": {
                "version": env!("CARGO_PKG_VERSION"),
                "login": self.login.as_str(),
                "loginLabel": self.login.label(),
                "syncing": self.syncing,
                "bridgeUrl": &*self.bridge_url,
                "bridgePort": self.bridge_port,
                "notice": self.notice.as_deref(),
                "recordGuardNote": self.track.record_guard_note.as_deref(),
                "recordCalls5s": self.track.record_calls_5s,
            },
        })
    }

    fn parse_config_patch(&self, raw: &Value) -> Result<SchoolConfig, (String, String)> {
        let Some(object) = raw.as_object() else {
            return Err((
                "invalid_params".to_string(),
                "config 必须是对象".to_string(),
            ));
        };
        let mut next = self.config.clone();
        let mut touched_ids = false;
        if let Some(value) = object.get("appid") {
            let Some(text) = value.as_str() else {
                return Err((
                    "invalid_params".to_string(),
                    "config.appid 必须是字符串".to_string(),
                ));
            };
            next.appid = text.to_string();
            touched_ids = true;
        }
        if let Some(value) = object.get("corpid") {
            let Some(text) = value.as_str() else {
                return Err((
                    "invalid_params".to_string(),
                    "config.corpid 必须是字符串".to_string(),
                ));
            };
            next.corpid = text.to_string();
            touched_ids = true;
        }
        if let Some(value) = object.get("courseAppid") {
            let Some(text) = value.as_str() else {
                return Err((
                    "invalid_params".to_string(),
                    "config.courseAppid 必须是字符串".to_string(),
                ));
            };
            next.course_appid = text.to_string();
            touched_ids = true;
        }
        if let Some(value) = object.get("autoRefreshSec") {
            let Some(sec) = value.as_u64() else {
                return Err((
                    "invalid_params".to_string(),
                    "config.autoRefreshSec 必须是数字".to_string(),
                ));
            };
            if !ALLOWED_REFRESH_SECS.contains(&sec) {
                return Err((
                    "invalid_params".to_string(),
                    "config.autoRefreshSec 取值无效".to_string(),
                ));
            }
            next.auto_refresh_sec = sec;
        }
        if let Some(value) = object.get("courseCheckIntervalMin") {
            let Some(min) = value.as_u64() else {
                return Err((
                    "invalid_params".to_string(),
                    "config.courseCheckIntervalMin 必须是数字".to_string(),
                ));
            };
            if !ALLOWED_COURSE_CHECK_MINS.contains(&min) {
                return Err((
                    "invalid_params".to_string(),
                    "config.courseCheckIntervalMin 取值无效".to_string(),
                ));
            }
            next.course_check_interval_min = min;
        }
        if let Some(value) = object.get("autoAdvance") {
            let Some(flag) = value.as_bool() else {
                return Err((
                    "invalid_params".to_string(),
                    "config.autoAdvance 必须是布尔值".to_string(),
                ));
            };
            next.auto_advance = flag;
        }
        if let Some(value) = object.get("mutedAutoplay") {
            let Some(flag) = value.as_bool() else {
                return Err((
                    "invalid_params".to_string(),
                    "config.mutedAutoplay 必须是布尔值".to_string(),
                ));
            };
            next.muted_autoplay = flag;
        }
        let normalized = next.normalized();
        if touched_ids {
            normalized
                .validate_school_ids()
                .map_err(|err| ("invalid_params".to_string(), err.to_string()))?;
        }
        Ok(normalized)
    }

    pub(crate) fn handle_bridge_command(
        &mut self,
        action: &str,
        params: &Value,
    ) -> Result<Value, (String, String)> {
        match action {
            "get_state" => Ok(self.get_state_json()),
            "sync" => {
                if self.login == LoginState::NeedConfig {
                    return Err((
                        "config_required".to_string(),
                        "请先配置企业 ID（corpid）和应用 ID（appid）".to_string(),
                    ));
                }
                if self.login != LoginState::LoggedIn {
                    return Err((
                        "auth_required".to_string(),
                        "尚未登录，请先扫码登录企业微信账号".to_string(),
                    ));
                }
                let result = self.full_sync();
                if result.is_ok() && self.is_auto_watch_active() {
                    self.try_auto_start_from_snapshot("控制桥同步");
                }
                let outcome = match &result {
                    Ok(()) => json!({"ok": true, "snapshot": &self.snapshot}),
                    Err(message) => json!({"ok": false, "message": message}),
                };
                Ok(json!({
                    "sync": outcome,
                    "notice": self.notice.as_deref(),
                    "ui": self.ui_json(),
                }))
            }
            "start_learning_run" => {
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
                self.start_learning_run();
                Ok(json!({
                    "learningRun": self.learning_run_json(),
                    "notice": self.notice.as_deref(),
                    "ui": self.ui_json(),
                }))
            }
            "pause_learning_run" => {
                self.pause_learning_run("已手动暂停自动轮换", true, PauseReason::Manual);
                Ok(json!({
                    "learningRun": self.learning_run_json(),
                    "notice": self.notice.as_deref(),
                    "ui": self.ui_json(),
                }))
            }
            "launch_course" => {
                let Some(study_plan_id) = json_i64(params.get("studyPlanId")) else {
                    return Err((
                        "invalid_params".to_string(),
                        "studyPlanId 必须为正整数".to_string(),
                    ));
                };
                let courseware_id = match params.get("coursewareId") {
                    None | Some(Value::Null) => None,
                    Some(value) => match json_i64(Some(value)) {
                        Some(id) if id > 0 => Some(id),
                        _ => {
                            return Err((
                                "invalid_params".to_string(),
                                "coursewareId 必须为正整数".to_string(),
                            ));
                        }
                    },
                };
                self.launch_course(study_plan_id, courseware_id)
            }
            "focus_study_tab" => Ok(json!({"focused": true})),
            "close_dialog" => {
                let dialog = params
                    .get("dialog")
                    .and_then(Value::as_str)
                    .unwrap_or("all");
                if dialog == "settings" || dialog == "all" {
                    self.shared.ui_settings_open.store(false, Ordering::Relaxed);
                }
                let _ = self
                    .ui_tx
                    .try_send(UiWakeup::UiEffect(UiEffect::CloseDialog));
                Ok(json!({ "ui": self.ui_json() }))
            }
            "set_logs_expanded" => {
                let Some(expanded) = params.get("expanded").and_then(Value::as_bool) else {
                    return Err((
                        "invalid_params".to_string(),
                        "expanded 必须是布尔值".to_string(),
                    ));
                };
                self.shared
                    .ui_logs_expanded
                    .store(expanded, Ordering::Relaxed);
                let _ = self
                    .ui_tx
                    .try_send(UiWakeup::UiEffect(UiEffect::SetLogsExpanded(expanded)));
                Ok(json!({ "ui": self.ui_json() }))
            }
            "clear_logs" => {
                self.handle_ui_action(UiAction::ClearLogs);
                Ok(json!({"ok": true, "ui": self.ui_json()}))
            }
            "open_settings" => {
                self.shared.ui_settings_open.store(true, Ordering::Relaxed);
                let _ = self
                    .ui_tx
                    .try_send(UiWakeup::UiEffect(UiEffect::OpenSettings));
                Ok(json!({ "ui": self.ui_json() }))
            }
            "update_settings" => {
                let next = match params.get("config") {
                    Some(config_value) if config_value.is_object() => {
                        self.parse_config_patch(config_value)?
                    }
                    Some(_) => {
                        return Err((
                            "invalid_params".to_string(),
                            "config 必须是对象".to_string(),
                        ));
                    }
                    None => self.config.clone(),
                };
                if let Some(theme) = params.get("theme")
                    && !matches!(theme.as_str(), Some("system" | "light" | "dark"))
                {
                    return Err((
                        "invalid_params".to_string(),
                        "theme 只能是 system、light 或 dark".to_string(),
                    ));
                }
                self.apply_config(next);
                let mut outcome = json!({"ok": true});
                if self.login == LoginState::LoggedIn {
                    match self.full_sync() {
                        Ok(()) => {
                            if self.is_auto_watch_active() {
                                self.try_auto_start_from_snapshot("控制桥更新配置");
                            }
                            outcome = json!({"ok": true, "snapshot": &self.snapshot});
                        }
                        Err(message) => outcome = json!({"ok": false, "message": message}),
                    }
                }
                Ok(json!({
                    "config": &self.config,
                    "theme": params.get("theme").and_then(Value::as_str).unwrap_or("system"),
                    "sync": outcome,
                    "ui": self.ui_json(),
                }))
            }
            "append_log" => {
                let Some(message) = params.get("message").and_then(Value::as_str) else {
                    return Err((
                        "invalid_params".to_string(),
                        "message 为必填字段".to_string(),
                    ));
                };
                let level = params
                    .get("level")
                    .and_then(Value::as_str)
                    .unwrap_or("info");
                let source = params
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("external");
                self.log(LogLevel::from_str_lossy(level), source, message);
                Ok(json!({"ok": true}))
            }
            other => Err((
                "unsupported_action".to_string(),
                format!("桌面版不支持该命令：{other}"),
            )),
        }
    }
}
