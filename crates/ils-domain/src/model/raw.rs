//! Raw boundary DTOs parsed once from 51vj JSON responses.

use rust_decimal::Decimal;

#[derive(Clone, Debug, Default)]
pub struct RawStudyRecord {
    pub user_id: i64,
    pub open_user_id: String,
    pub logo: Option<String>,
    pub credit: Decimal,
    pub total_duration_sec: Decimal,
    pub today_duration_sec: Decimal,
}

#[derive(Clone, Debug, Default)]
pub struct RawPersonCard {
    pub open_user_id: String,
    pub name: String,
    pub company_name: String,
    pub depart_name: String,
    pub head_image: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RawHistoryItem {
    pub study_plan_id: i64,
    pub course_id: i64,
    pub name: String,
    pub cover_img_url: String,
    pub kind: i64,
    pub total_num: i64,
    pub finish_num: Option<i64>,
    pub is_finish: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RawHistoryPage {
    pub total_pages: usize,
    pub items: Vec<RawHistoryItem>,
}

#[derive(Clone, Debug, Default)]
pub struct RawDurationSourceItem {
    pub study_plan_id: i64,
    pub course_id: i64,
    pub name: String,
    pub cover_img_url: String,
    pub module: String,
    pub duration_sec: Decimal,
    pub date: String,
}

#[derive(Clone, Debug, Default)]
pub struct RawDurationSourcePage {
    pub total_pages: usize,
    pub items: Vec<RawDurationSourceItem>,
}

#[derive(Clone, Debug, Default)]
pub struct RawIntegrationDetailItem {
    pub study_plan_id: i64,
    pub score: Decimal,
    pub is_add: bool,
    pub create_time: String,
    pub remark: String,
    pub behavior_type: String,
}

#[derive(Clone, Debug, Default)]
pub struct RawIntegrationDetailsPage {
    pub total_pages: usize,
    pub items: Vec<RawIntegrationDetailItem>,
}

#[derive(Clone, Debug, Default)]
pub struct RawCatalogPlanItem {
    pub study_plan_id: i64,
    pub course_id: i64,
    pub name: String,
    pub period: i64,
    pub credit: Decimal,
    pub compulsory_num: i64,
    pub kind: i64,
    pub cover_img_url: String,
}

#[derive(Clone, Debug, Default)]
pub struct RawStudyPlanCatalogPage {
    pub total_pages: usize,
    pub items: Vec<RawCatalogPlanItem>,
}

#[derive(Clone, Debug, Default)]
pub struct RawCourseware {
    pub id: i64,
    pub chapter_id: i64,
    pub title: String,
    pub kind: i64,
    pub duration_sec: Decimal,
    pub study_duration_sec: Decimal,
    pub finish: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RawChapter {
    pub id: i64,
    pub title: String,
    pub coursewares: Vec<RawCourseware>,
}

#[derive(Clone, Debug, Default)]
pub struct RawCourseDetail {
    pub id: i64,
    pub plan_id: i64,
    pub name: String,
    pub period: i64,
    pub duration_sec: Decimal,
    pub cover_img_url: String,
    pub category: String,
    pub chapters: Vec<RawChapter>,
    pub is_finish: bool,
    pub is_learning: bool,
    pub is_compulsory: Option<bool>,
    pub completed_period: Option<i64>,
    pub resumed_id: Option<i64>,
    pub resumed_chapter_id: Option<i64>,
    pub resumed_title: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RawStudyPlanDetail {
    pub id: i64,
    pub course_id: i64,
    pub name: String,
    pub credit: Decimal,
    pub period: i64,
    pub duration_sec: Decimal,
    pub kind: i64,
    pub cover_img_url: String,
    pub end_time: Option<String>,
    pub category: String,
}
