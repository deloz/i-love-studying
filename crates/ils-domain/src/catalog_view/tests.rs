use std::sync::Arc;

use super::*;
use crate::model::CourseKind;

fn course(id: i64, name: &str, status: CourseStatus, percent: Decimal) -> CourseProgressItem {
    CourseProgressItem {
        study_plan_id: id,
        course_id: id,
        name: Arc::from(name),
        cover_url: Arc::from(""),
        course_type: CourseKind::Compulsory,
        category: Arc::from(""),
        chapters: Arc::from([]),
        current_chapter_title: Arc::from(""),
        current_courseware_title: Arc::from(""),
        current_chapter_index: 0,
        total_chapters: 0,
        current_section_index: 0,
        completed_sections: 0,
        total_sections: 0,
        completed_chapters: 0,
        watched_duration_sec: Decimal::ZERO,
        total_duration_sec: Decimal::ZERO,
        progress_percent: percent,
        earned_credit: Decimal::ZERO,
        max_credit: Decimal::ZERO,
        status,
        last_studied_date: None,
        deadline: None,
        detail_url: Arc::from(""),
        resume_url: None,
    }
}

#[test]
fn page_slice_clamps_and_reports_edges() {
    let mut page = 9;
    let slice = clamp_page(&mut page, 5, 12);
    assert_eq!(page, 2);
    assert_eq!(slice.page_number, 3);
    assert_eq!(slice.total_pages, 3);
    assert_eq!((slice.start, slice.end, slice.total), (10, 12, 12));
    assert!(slice.has_prev());
    assert!(!slice.has_next());

    let first = PageSlice::new(5, 0, 12);
    assert!(!first.has_prev());
    assert!(first.has_next());
    assert_eq!((first.start, first.end), (0, 5));

    let empty = PageSlice::new(5, 3, 0);
    assert_eq!(empty.page_number, 1);
    assert_eq!(empty.total_pages, 1);
    assert_eq!((empty.start, empty.end), (0, 0));
    assert!(!empty.has_prev());
    assert!(!empty.has_next());
}

#[test]
fn filters_and_sorts_courses_without_reordering_source() {
    let courses = vec![
        course(1, "乙课程", CourseStatus::InProgress, Decimal::from(20)),
        course(2, "甲课程", CourseStatus::Completed, Decimal::ONE_HUNDRED),
        course(3, "丙课程", CourseStatus::InProgress, Decimal::from(80)),
    ];
    assert_eq!(
        filter_courses(&courses, CourseFilter::InProgress, "").len(),
        2
    );
    assert_eq!(
        filter_courses(&courses, CourseFilter::Completed, "").len(),
        1
    );

    let mut active = filter_courses(&courses, CourseFilter::InProgress, "");
    sort_courses(&mut active, CourseSort::ProgressAsc);
    assert_eq!(active.first().map(|c| c.study_plan_id), Some(1));
    assert_eq!(active.get(1).map(|c| c.study_plan_id), Some(3));
    sort_courses(&mut active, CourseSort::ProgressDesc);
    assert_eq!(active.first().map(|c| c.study_plan_id), Some(3));
    sort_courses(&mut active, CourseSort::Name);
    assert_eq!(active.first().map(|c| &*c.name), Some("丙课程"));
    assert_eq!(active.get(1).map(|c| &*c.name), Some("乙课程"));
    assert_eq!(courses.first().map(|c| c.study_plan_id), Some(1));

    let idx = filter_and_sort_indices(
        &courses,
        CourseFilter::InProgress,
        CourseSort::ProgressDesc,
        "",
    );
    assert_eq!(idx, vec![2, 0]);
}

#[test]
fn video_progress_reports_seconds_and_updates_per_frame() {
    let mut run = RunView {
        video_time: Decimal::new(619, 1),
        video_duration: Decimal::new(72634, 2),
        ..RunView::default()
    };
    assert_eq!(format_video_progress(&run), "01:01 / 12:06 · 61 秒 · 9%");
    run.video_time = Decimal::new(629, 1);
    assert_eq!(format_video_progress(&run), "01:02 / 12:06 · 62 秒 · 9%");
    assert_eq!(format_video_progress(&RunView::default()), "等待播放器就绪");
}

#[test]
fn catalog_and_chapter_pages_use_dedicated_sizes() {
    let chapter = ChapterProgress {
        id: 1,
        title: Arc::from("第一章"),
        coursewares: Arc::from(
            (1..=7)
                .map(|id| CoursewareProgress {
                    id,
                    chapter_id: 1,
                    chapter_title: Arc::from("第一章"),
                    title: Arc::from(format!("{id}.mp4")),
                    kind: 3,
                    duration_sec: Decimal::from(10),
                    study_duration_sec: Decimal::ZERO,
                    finished: false,
                    progress_percent: Decimal::ZERO,
                    play_url: Arc::from(""),
                })
                .collect::<Vec<_>>(),
        ),
        completed_count: 0,
        total_count: 7,
        finished: false,
    };
    let slice = coursewares_of(&chapter, 1);
    assert_eq!(slice.len(), 1);
    assert_eq!(slice.first().map(|cw| cw.id), Some(7));
    assert_eq!(catalog_page_slice(1, 78).page_number, 2);
    assert_eq!(courseware_kind_label(7), "考试");
    assert_eq!(courseware_kind_label(3), "视频");
}
