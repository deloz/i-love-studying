use std::sync::Arc;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseKind {
    Compulsory,
    Public,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseStatus {
    Completed,
    InProgress,
    NotStarted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoursewareProgress {
    pub id: i64,
    pub chapter_id: i64,
    pub chapter_title: Arc<str>,
    pub title: Arc<str>,
    #[serde(rename = "type")]
    pub kind: i64,
    pub duration_sec: Decimal,
    pub study_duration_sec: Decimal,
    pub finished: bool,
    pub progress_percent: Decimal,
    pub play_url: Arc<str>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterProgress {
    pub id: i64,
    pub title: Arc<str>,
    pub coursewares: Arc<[CoursewareProgress]>,
    pub completed_count: usize,
    pub total_count: usize,
    pub finished: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseProgressItem {
    pub study_plan_id: i64,
    pub course_id: i64,
    pub name: Arc<str>,
    pub cover_url: Arc<str>,
    pub course_type: CourseKind,
    pub category: Arc<str>,
    pub chapters: Arc<[ChapterProgress]>,
    pub current_chapter_title: Arc<str>,
    pub current_courseware_title: Arc<str>,
    pub current_chapter_index: usize,
    pub total_chapters: usize,
    pub current_section_index: usize,
    pub completed_sections: usize,
    pub total_sections: usize,
    pub completed_chapters: usize,
    pub watched_duration_sec: Decimal,
    pub total_duration_sec: Decimal,
    pub progress_percent: Decimal,
    pub earned_credit: Decimal,
    pub max_credit: Decimal,
    pub status: CourseStatus,
    pub last_studied_date: Option<Arc<str>>,
    pub deadline: Option<Arc<str>>,
    pub detail_url: Arc<str>,
    pub resume_url: Option<Arc<str>>,
}
