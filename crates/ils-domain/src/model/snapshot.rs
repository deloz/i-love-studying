use std::sync::Arc;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::config::SchoolConfig;

use super::catalog::{CatalogAggregate, CatalogCourseItem};
use super::course::CourseProgressItem;
use super::log::LogEntry;
use super::profile::LearnerProfile;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LearningSnapshot {
    pub profile: Arc<LearnerProfile>,
    pub courses: Arc<[CourseProgressItem]>,
    pub catalog: CatalogAggregate,
    pub synced_at: i64,
    pub config: SchoolConfig,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginState {
    NeedConfig,
    Booting,
    NeedLogin,
    WaitingQr,
    VerifyingSession,
    LoggedIn,
}

impl LoginState {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NeedConfig => "等待配置账号",
            Self::Booting => "正在打开学院…",
            Self::NeedLogin => "等待扫码登录",
            Self::WaitingQr => "请用企业微信扫码",
            Self::VerifyingSession => "正在确认登录态…",
            Self::LoggedIn => "已登录",
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NeedConfig => "need_config",
            Self::Booting => "booting",
            Self::NeedLogin => "need_login",
            Self::WaitingQr => "waiting_qr",
            Self::VerifyingSession => "verifying_session",
            Self::LoggedIn => "logged_in",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Idle,
    Running,
    Paused,
    Completed,
}

impl RunStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RunView {
    pub status: Option<RunStatus>,
    pub message: Arc<str>,
    pub course_title: Arc<str>,
    pub courseware_title: Arc<str>,
    pub completed_count: u32,
    pub video_time: Decimal,
    pub video_duration: Decimal,
    pub percent: Option<Decimal>,
    pub route_key: Arc<str>,
    pub idle_check: bool,
    pub manual_paused: bool,
    pub watching_new_courses: bool,
    pub next_course_check_at: Option<i64>,
}

impl Default for RunView {
    fn default() -> Self {
        let empty: Arc<str> = Arc::from("");
        Self {
            status: None,
            message: Arc::clone(&empty),
            course_title: Arc::clone(&empty),
            courseware_title: Arc::clone(&empty),
            completed_count: 0,
            video_time: Decimal::ZERO,
            video_duration: Decimal::ZERO,
            percent: None,
            route_key: empty,
            idle_check: false,
            manual_paused: false,
            watching_new_courses: false,
            next_course_check_at: None,
        }
    }
}

impl RunView {
    #[must_use]
    pub fn status(&self) -> RunStatus {
        self.status.unwrap_or(RunStatus::Idle)
    }
}

#[derive(Clone, Debug)]
pub struct UiSnapshot {
    pub revision: u64,
    pub login: LoginState,
    pub page_url: Arc<str>,
    pub page_title: Arc<str>,
    pub profile: Option<Arc<LearnerProfile>>,
    pub courses: Arc<[CourseProgressItem]>,
    pub catalog_courses: Arc<[CatalogCourseItem]>,
    pub catalog_learnable_count: usize,
    pub catalog_obtainable_credit: Decimal,
    pub total_credit: Decimal,
    pub remaining_credit: Decimal,
    pub learnable_count: usize,
    pub catalog_course_count: usize,
    pub completed_courses: usize,
    pub total_duration_sec: Decimal,
    pub today_duration_sec: Decimal,
    pub synced_at: Option<i64>,
    pub syncing: bool,
    pub config: SchoolConfig,
    pub run: RunView,
    pub logs: Arc<[LogEntry]>,
    pub bridge_url: Arc<str>,
    pub bridge_port: u16,
    pub notice: Option<Arc<str>>,
    pub record_guard_note: Option<Arc<str>>,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        let empty: Arc<str> = Arc::from("");
        Self {
            revision: 0,
            login: LoginState::NeedConfig,
            page_url: Arc::clone(&empty),
            page_title: Arc::clone(&empty),
            profile: None,
            courses: Arc::from([]),
            catalog_courses: Arc::from([]),
            catalog_learnable_count: 0,
            catalog_obtainable_credit: Decimal::ZERO,
            total_credit: Decimal::ZERO,
            remaining_credit: Decimal::ZERO,
            learnable_count: 0,
            catalog_course_count: 0,
            completed_courses: 0,
            total_duration_sec: Decimal::ZERO,
            today_duration_sec: Decimal::ZERO,
            synced_at: None,
            syncing: false,
            config: SchoolConfig::default(),
            run: RunView::default(),
            logs: Arc::from([]),
            bridge_url: empty,
            bridge_port: 0,
            notice: None,
            record_guard_note: None,
        }
    }
}
