use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};

/// Validated 51vj courseware playback route.
///
/// The `route_key` is derived exclusively from the four identifiers so callers
/// cannot construct an inconsistent key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoursewareRoute {
    pub course_id: i64,
    pub study_plan_id: i64,
    pub chapter_id: i64,
    pub courseware_id: i64,
    pub route_key: Arc<str>,
}

impl CoursewareRoute {
    /// Validate identifiers and build a canonical route with derived `route_key`.
    #[must_use]
    pub fn new(
        course_id: i64,
        study_plan_id: i64,
        chapter_id: i64,
        courseware_id: i64,
    ) -> Option<Self> {
        if course_id <= 0 || study_plan_id <= 0 || chapter_id < 0 || courseware_id <= 0 {
            return None;
        }
        let route_key: Arc<str> =
            format!("{course_id}:{study_plan_id}:{chapter_id}:{courseware_id}").into();
        Some(Self {
            course_id,
            study_plan_id,
            chapter_id,
            courseware_id,
            route_key,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_field_names)]
struct RawRoute {
    course_id: i64,
    study_plan_id: i64,
    chapter_id: i64,
    courseware_id: i64,
}

impl<'de> Deserialize<'de> for CoursewareRoute {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawRoute::deserialize(deserializer)?;
        Self::new(
            raw.course_id,
            raw.study_plan_id,
            raw.chapter_id,
            raw.courseware_id,
        )
        .ok_or_else(|| serde::de::Error::custom("invalid courseware route identifiers"))
    }
}
