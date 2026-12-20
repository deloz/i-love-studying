//! Shared domain types for courses, learners, logs, cookies, routes, and UI snapshots.

mod catalog;
mod cookie;
mod course;
mod log;
mod profile;
mod raw;
mod route;
mod snapshot;

pub use catalog::{CatalogAggregate, CatalogCourseItem};
pub use cookie::{CookieSameSite, PersistedCookie, is_school_cookie_domain};
pub use course::{
    ChapterProgress, CourseKind, CourseProgressItem, CourseStatus, CoursewareProgress,
};
pub use log::{LogEntry, LogLevel, MAX_STUDY_LOG_ENTRIES};
pub use profile::LearnerProfile;
pub use raw::{
    RawCatalogPlanItem, RawChapter, RawCourseDetail, RawCourseware, RawDurationSourceItem,
    RawDurationSourcePage, RawHistoryItem, RawHistoryPage, RawIntegrationDetailItem,
    RawIntegrationDetailsPage, RawPersonCard, RawStudyPlanCatalogPage, RawStudyPlanDetail,
    RawStudyRecord,
};
pub use route::CoursewareRoute;
pub use snapshot::{LearningSnapshot, LoginState, RunStatus, RunView, UiSnapshot};

#[cfg(test)]
mod tests;
