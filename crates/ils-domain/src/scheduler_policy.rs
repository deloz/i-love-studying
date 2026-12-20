//! Course ranking and next-target resolution for automated study rotation.

use std::collections::HashSet;
use std::sync::Arc;

use rust_decimal::Decimal;

use crate::config::SchoolConfig;
use crate::model::{CatalogCourseItem, CourseProgressItem, CourseStatus, CoursewareProgress};
use crate::urls::{build_courseware_play_url, parse_courseware_route};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearningRunTarget {
    pub course_id: i64,
    pub study_plan_id: i64,
    pub chapter_id: i64,
    pub courseware_id: i64,
    pub course_title: Arc<str>,
    pub courseware_title: Arc<str>,
    pub url: Arc<str>,
}

fn is_nearly_finished_playable_courseware(cw: &CoursewareProgress) -> bool {
    cw.finished
        && cw.progress_percent >= Decimal::from(98)
        && parse_courseware_route(&cw.play_url).is_some()
}

fn find_nearly_finished_target(course: &CourseProgressItem) -> Option<LearningRunTarget> {
    for chapter in course.chapters.iter() {
        for cw in chapter.coursewares.iter() {
            if !is_nearly_finished_playable_courseware(cw) {
                continue;
            }
            return Some(LearningRunTarget {
                course_id: course.course_id,
                study_plan_id: course.study_plan_id,
                chapter_id: cw.chapter_id,
                courseware_id: cw.id,
                course_title: Arc::clone(&course.name),
                courseware_title: Arc::clone(&cw.title),
                url: Arc::clone(&cw.play_url),
            });
        }
    }
    None
}

fn resolve_progress_course_target(
    course: &CourseProgressItem,
    config: &SchoolConfig,
) -> Option<LearningRunTarget> {
    let has_coursewares = course.chapters.iter().any(|ch| !ch.coursewares.is_empty());
    if !has_coursewares {
        let url = course
            .resume_url
            .clone()
            .unwrap_or_else(|| Arc::clone(&course.detail_url));
        if url.is_empty() {
            return None;
        }
        return Some(LearningRunTarget {
            course_id: course.course_id,
            study_plan_id: course.study_plan_id,
            chapter_id: 0,
            courseware_id: 0,
            course_title: Arc::clone(&course.name),
            courseware_title: if course.current_courseware_title.is_empty() {
                Arc::from("待解析课件")
            } else {
                Arc::clone(&course.current_courseware_title)
            },
            url,
        });
    }

    for chapter in course.chapters.iter() {
        for cw in chapter.coursewares.iter() {
            if cw.finished || cw.kind == 7 {
                continue;
            }
            return Some(LearningRunTarget {
                course_id: course.course_id,
                study_plan_id: course.study_plan_id,
                chapter_id: chapter.id,
                courseware_id: cw.id,
                course_title: Arc::clone(&course.name),
                courseware_title: Arc::clone(&cw.title),
                url: build_courseware_play_url(
                    config,
                    course.course_id,
                    course.study_plan_id,
                    chapter.id,
                    cw.id,
                )
                .into(),
            });
        }
    }
    None
}

fn resolve_catalog_course_target(catalog_course: &CatalogCourseItem) -> LearningRunTarget {
    LearningRunTarget {
        course_id: catalog_course.course_id,
        study_plan_id: catalog_course.study_plan_id,
        chapter_id: 0,
        courseware_id: 0,
        course_title: Arc::clone(&catalog_course.name),
        courseware_title: Arc::from("待解析课件"),
        url: Arc::clone(&catalog_course.detail_url),
    }
}

struct RankedCandidate<'a> {
    max_credit: Decimal,
    order: usize,
    progress_course: Option<&'a CourseProgressItem>,
    catalog_course: Option<&'a CatalogCourseItem>,
}

fn rank_course_candidates<'a, S: std::hash::BuildHasher>(
    courses: &'a [CourseProgressItem],
    catalog_courses: &'a [CatalogCourseItem],
    excluded_plan_ids: &HashSet<i64, S>,
) -> Vec<RankedCandidate<'a>> {
    let mut known_plan_ids: HashSet<i64> = HashSet::new();
    let mut candidates: Vec<RankedCandidate<'a>> = Vec::new();
    let mut order = 0usize;

    for course in courses {
        known_plan_ids.insert(course.study_plan_id);
        if course.status == CourseStatus::Completed
            || excluded_plan_ids.contains(&course.study_plan_id)
        {
            continue;
        }
        candidates.push(RankedCandidate {
            max_credit: course.max_credit,
            order,
            progress_course: Some(course),
            catalog_course: None,
        });
        order += 1;
    }
    for catalog_course in catalog_courses {
        if known_plan_ids.contains(&catalog_course.study_plan_id)
            || excluded_plan_ids.contains(&catalog_course.study_plan_id)
        {
            continue;
        }
        if catalog_course.history_status == Some(CourseStatus::Completed) {
            continue;
        }
        candidates.push(RankedCandidate {
            max_credit: catalog_course.max_credit,
            order,
            progress_course: None,
            catalog_course: Some(catalog_course),
        });
        order += 1;
    }
    candidates.sort_by(|a, b| {
        b.max_credit
            .cmp(&a.max_credit)
            .then_with(|| a.order.cmp(&b.order))
    });
    candidates
}

/// Select the highest-credit unfinished course while skipping `excluded_plan_ids`.
#[must_use]
pub fn resolve_learning_run_target_excluding<S: std::hash::BuildHasher>(
    courses: &[CourseProgressItem],
    config: &SchoolConfig,
    catalog_courses: &[CatalogCourseItem],
    excluded_plan_ids: &HashSet<i64, S>,
) -> Option<LearningRunTarget> {
    let ranked = rank_course_candidates(courses, catalog_courses, excluded_plan_ids);
    let first = ranked.first()?;
    let top_credit = first.max_credit;
    for candidate in &ranked {
        if candidate.max_credit != top_credit {
            break;
        }
        if let Some(course) = candidate.progress_course
            && let Some(nearly_finished) = find_nearly_finished_target(course)
        {
            return Some(nearly_finished);
        }
    }
    for candidate in &ranked {
        if let Some(course) = candidate.progress_course {
            if let Some(target) = resolve_progress_course_target(course, config) {
                return Some(target);
            }
            continue;
        }
        if let Some(catalog_course) = candidate.catalog_course {
            return Some(resolve_catalog_course_target(catalog_course));
        }
    }
    None
}

/// Select the highest-credit unfinished course first, including unstarted catalog
/// courses. Equal-credit courses preserve dashboard order, while a nearly finished
/// playable courseware resumes first to trigger advance. Exams are never auto-played.
#[must_use]
pub fn resolve_learning_run_target(
    courses: &[CourseProgressItem],
    config: &SchoolConfig,
    catalog_courses: &[CatalogCourseItem],
) -> Option<LearningRunTarget> {
    resolve_learning_run_target_excluding(courses, config, catalog_courses, &HashSet::new())
}

#[cfg(test)]
mod tests;
