//! Pure pagination, filtering, sorting, and formatting helpers for catalog views.

use rust_decimal::Decimal;

use crate::model::{
    CatalogCourseItem, ChapterProgress, CourseProgressItem, CourseStatus, CoursewareProgress,
    RunView,
};
use crate::progress::{floor_seconds, round_integer};

pub const CHAPTER_PAGE_SIZE: usize = 4;
pub const COURSEWARE_PAGE_SIZE: usize = 6;
pub const CATALOG_PAGE_SIZE: usize = 6;
pub const COURSE_PAGE_SIZE: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseFilter {
    All,
    InProgress,
    Completed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseSort {
    Default,
    ProgressAsc,
    ProgressDesc,
    Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSlice {
    pub page_index: usize,
    pub page_number: usize,
    pub total_pages: usize,
    pub start: usize,
    pub end: usize,
    pub total: usize,
}

impl PageSlice {
    #[must_use]
    pub fn empty(page_size: usize) -> Self {
        Self::new(page_size, 0, 0)
    }

    #[must_use]
    pub fn new(page_size: usize, page_index: usize, total: usize) -> Self {
        let page_size = page_size.max(1);
        let total_pages = total.div_ceil(page_size).max(1);
        let page_index = page_index.min(total_pages - 1);
        let start = page_index * page_size;
        let end = (start + page_size).min(total);
        Self {
            page_index,
            page_number: page_index + 1,
            total_pages,
            start,
            end,
            total,
        }
    }

    #[must_use]
    pub const fn has_prev(&self) -> bool {
        self.page_index > 0
    }

    #[must_use]
    pub const fn has_next(&self) -> bool {
        self.page_number < self.total_pages
    }
}

/// Clamp `page` inside the current bounds and return the active slice.
pub fn clamp_page(page: &mut usize, page_size: usize, total: usize) -> PageSlice {
    let slice = PageSlice::new(page_size, *page, total);
    *page = slice.page_index;
    slice
}

#[must_use]
pub fn course_matches(course: &CourseProgressItem, filter: CourseFilter, query: &str) -> bool {
    let status_ok = match filter {
        CourseFilter::All => true,
        CourseFilter::InProgress => course.status == CourseStatus::InProgress,
        CourseFilter::Completed => course.status == CourseStatus::Completed,
    };
    if !status_ok {
        return false;
    }
    let query = query.trim().to_lowercase();
    query.is_empty()
        || course.name.to_lowercase().contains(&query)
        || course.category.to_lowercase().contains(&query)
}

#[must_use]
pub fn filter_courses<'a>(
    courses: &'a [CourseProgressItem],
    filter: CourseFilter,
    query: &str,
) -> Vec<&'a CourseProgressItem> {
    courses
        .iter()
        .filter(|course| course_matches(course, filter, query))
        .collect()
}

pub fn sort_courses(courses: &mut [&CourseProgressItem], sort: CourseSort) {
    match sort {
        CourseSort::Default => {}
        CourseSort::ProgressAsc => courses.sort_by(|a, b| {
            a.progress_percent
                .cmp(&b.progress_percent)
                .then_with(|| a.name.cmp(&b.name))
        }),
        CourseSort::ProgressDesc => courses.sort_by(|a, b| {
            b.progress_percent
                .cmp(&a.progress_percent)
                .then_with(|| a.name.cmp(&b.name))
        }),
        CourseSort::Name => courses.sort_by(|a, b| a.name.cmp(&b.name)),
    }
}

/// Compute sorted/filtered indices into `courses` for UI memoization caches.
#[must_use]
pub fn filter_and_sort_indices(
    courses: &[CourseProgressItem],
    filter: CourseFilter,
    sort: CourseSort,
    query: &str,
) -> Vec<usize> {
    let mut indices: Vec<usize> = courses
        .iter()
        .enumerate()
        .filter(|(_, c)| course_matches(c, filter, query))
        .map(|(i, _)| i)
        .collect();
    match sort {
        CourseSort::Default => {}
        CourseSort::ProgressAsc => {
            indices.sort_by(|&a, &b| match (courses.get(a), courses.get(b)) {
                (Some(ca), Some(cb)) => ca
                    .progress_percent
                    .cmp(&cb.progress_percent)
                    .then_with(|| ca.name.cmp(&cb.name)),
                _ => std::cmp::Ordering::Equal,
            });
        }
        CourseSort::ProgressDesc => {
            indices.sort_by(|&a, &b| match (courses.get(a), courses.get(b)) {
                (Some(ca), Some(cb)) => cb
                    .progress_percent
                    .cmp(&ca.progress_percent)
                    .then_with(|| ca.name.cmp(&cb.name)),
                _ => std::cmp::Ordering::Equal,
            });
        }
        CourseSort::Name => indices.sort_by(|&a, &b| match (courses.get(a), courses.get(b)) {
            (Some(ca), Some(cb)) => ca.name.cmp(&cb.name),
            _ => std::cmp::Ordering::Equal,
        }),
    }
    indices
}

#[must_use]
pub fn chapter_page_slice(page_index: usize, total_chapters: usize) -> PageSlice {
    PageSlice::new(CHAPTER_PAGE_SIZE, page_index, total_chapters)
}

#[must_use]
pub fn courseware_page_slice(page_index: usize, total_coursewares: usize) -> PageSlice {
    PageSlice::new(COURSEWARE_PAGE_SIZE, page_index, total_coursewares)
}

#[must_use]
pub fn catalog_page_slice(page_index: usize, total_courses: usize) -> PageSlice {
    PageSlice::new(CATALOG_PAGE_SIZE, page_index, total_courses)
}

#[must_use]
pub fn course_page_slice(page_index: usize, total_courses: usize) -> PageSlice {
    PageSlice::new(COURSE_PAGE_SIZE, page_index, total_courses)
}

#[must_use]
pub fn format_video_progress(run: &RunView) -> String {
    let current = run.video_time.max(Decimal::ZERO);
    let duration = run.video_duration.max(Decimal::ZERO);
    let min_time = Decimal::new(5, 2);
    if duration < Decimal::ONE && current < min_time {
        return "等待播放器就绪".to_string();
    }
    let percent = run
        .percent
        .or_else(|| (duration > Decimal::ZERO).then(|| current * Decimal::ONE_HUNDRED / duration))
        .unwrap_or(Decimal::ZERO)
        .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED);
    format!(
        "{} / {} · {} 秒 · {}%",
        format_mmss(current),
        if duration > Decimal::ZERO {
            format_mmss(duration)
        } else {
            "--:--".to_string()
        },
        floor_seconds(current),
        round_integer(percent)
    )
}

#[must_use]
pub fn format_mmss(seconds: Decimal) -> String {
    let total = floor_seconds(seconds);
    format!("{:02}:{:02}", total / 60, total % 60)
}

#[must_use]
pub fn flatten_chapter_coursewares(chapters: &[ChapterProgress]) -> Vec<&CoursewareProgress> {
    chapters
        .iter()
        .flat_map(|chapter| chapter.coursewares.iter())
        .collect()
}

#[must_use]
pub fn coursewares_of(chapter: &ChapterProgress, page_index: usize) -> &[CoursewareProgress] {
    let slice = courseware_page_slice(page_index, chapter.coursewares.len());
    chapter
        .coursewares
        .get(slice.start..slice.end)
        .unwrap_or(&[])
}

#[must_use]
pub fn catalog_matches(course: &CatalogCourseItem, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || course.name.to_lowercase().contains(&query)
        || course
            .history_status
            .is_some_and(|status| status_label(status).to_lowercase().contains(&query))
}

#[must_use]
pub const fn status_label(status: CourseStatus) -> &'static str {
    match status {
        CourseStatus::Completed => "已完成",
        CourseStatus::InProgress => "学习中",
        CourseStatus::NotStarted => "未开始",
    }
}

#[must_use]
pub const fn courseware_kind_label(kind: i64) -> &'static str {
    if kind == 7 { "考试" } else { "视频" }
}

#[cfg(test)]
mod tests;
