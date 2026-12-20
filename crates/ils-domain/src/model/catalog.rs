use std::sync::Arc;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::course::{CourseKind, CourseStatus};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCourseItem {
    pub study_plan_id: i64,
    pub course_id: i64,
    pub name: Arc<str>,
    pub cover_url: Arc<str>,
    pub course_type: CourseKind,
    pub total_sections: i64,
    pub max_credit: Decimal,
    pub learners_count: i64,
    pub detail_url: Arc<str>,
    pub history_status: Option<CourseStatus>,
    pub earned_credit: Decimal,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogAggregate {
    pub courses: Arc<[CatalogCourseItem]>,
    pub course_count: usize,
    pub learnable_count: usize,
    pub obtainable_credit: Decimal,
}

impl CatalogAggregate {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            courses: Arc::from([]),
            course_count: 0,
            learnable_count: 0,
            obtainable_credit: Decimal::ZERO,
        }
    }
}
