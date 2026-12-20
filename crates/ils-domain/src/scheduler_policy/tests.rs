use super::*;
use crate::model::{ChapterProgress, CourseKind};

fn make_course(
    id: i64,
    name: &str,
    credit: Decimal,
    kind: i64,
    finished: bool,
) -> CourseProgressItem {
    let cw = CoursewareProgress {
        id: 401,
        chapter_id: 301,
        chapter_title: Arc::from("Chapter A"),
        title: Arc::from("Video 1"),
        kind,
        duration_sec: Decimal::from(60),
        study_duration_sec: if finished {
            Decimal::from(60)
        } else {
            Decimal::ZERO
        },
        finished,
        progress_percent: if finished {
            Decimal::ONE_HUNDRED
        } else {
            Decimal::ZERO
        },
        play_url: Arc::from(""),
    };
    let chapter = ChapterProgress {
        id: 301,
        title: Arc::from("Chapter A"),
        coursewares: Arc::from([cw]),
        completed_count: usize::from(finished),
        total_count: 1,
        finished,
    };
    CourseProgressItem {
        study_plan_id: 100 + id,
        course_id: 200 + id,
        name: Arc::from(name),
        cover_url: Arc::from(""),
        course_type: CourseKind::Public,
        category: Arc::from(""),
        chapters: Arc::from([chapter]),
        current_chapter_title: Arc::from("Chapter A"),
        current_courseware_title: Arc::from("Video 1"),
        current_chapter_index: 1,
        total_chapters: 1,
        current_section_index: 1,
        completed_sections: usize::from(finished),
        total_sections: 1,
        completed_chapters: usize::from(finished),
        watched_duration_sec: if finished {
            Decimal::from(60)
        } else {
            Decimal::ZERO
        },
        total_duration_sec: Decimal::from(60),
        progress_percent: if finished {
            Decimal::ONE_HUNDRED
        } else {
            Decimal::ZERO
        },
        earned_credit: Decimal::ZERO,
        max_credit: credit,
        status: if finished {
            CourseStatus::Completed
        } else {
            CourseStatus::NotStarted
        },
        last_studied_date: None,
        deadline: None,
        detail_url: Arc::from(""),
        resume_url: None,
    }
}

#[test]
fn selects_first_unfinished_courseware_and_builds_url() {
    let config = SchoolConfig::default();
    let courses = vec![
        make_course(1, "Done", Decimal::from(10), 1, true),
        make_course(2, "Course B", Decimal::from(5), 1, false),
    ];
    let Some(target) = resolve_learning_run_target(&courses, &config, &[]) else {
        panic!("expected target");
    };
    assert_eq!(target.course_id, 202);
    assert_eq!(target.study_plan_id, 102);
    assert_eq!(target.chapter_id, 301);
    assert_eq!(target.courseware_id, 401);
    assert!(target.url.contains("/app/weschool/courseware/301/401"));
    assert!(target.url.contains("courseId=202"));
    assert!(target.url.contains("planId=102"));
}

#[test]
fn selects_highest_credit_unfinished_course_regardless_of_order() {
    let config = SchoolConfig::default();
    let courses = vec![
        make_course(1, "Low", Decimal::from(4), 1, false),
        make_course(2, "High", Decimal::from(12), 1, false),
        make_course(3, "Done", Decimal::from(30), 1, true),
    ];
    let Some(target) = resolve_learning_run_target(&courses, &config, &[]) else {
        panic!("expected target");
    };
    assert_eq!(&*target.course_title, "High");
}

#[test]
fn ranks_unstarted_catalog_courses_and_skips_exams_as_initial_target() {
    let config = SchoolConfig::default();
    let exam_only = make_course(4, "ExamCourse", Decimal::from(2), 7, false);
    let catalog_course = CatalogCourseItem {
        study_plan_id: 103,
        course_id: 203,
        name: Arc::from("New 20 Credit"),
        cover_url: Arc::from(""),
        course_type: CourseKind::Public,
        total_sections: 2,
        max_credit: Decimal::from(20),
        learners_count: 8,
        detail_url: Arc::from(
            "https://qy.51vj.cn/app/weschool/courseDetails/menu?courseId=203&planId=103",
        ),
        history_status: None,
        earned_credit: Decimal::ZERO,
    };
    let Some(target) = resolve_learning_run_target(
        &[make_course(1, "Known 6 Credit", Decimal::from(6), 1, false)],
        &config,
        &[catalog_course],
    ) else {
        panic!("expected catalog target");
    };
    assert_eq!(&*target.course_title, "New 20 Credit");
    assert_eq!(target.chapter_id, 0);

    assert!(resolve_learning_run_target(&[exam_only], &config, &[]).is_none());
    assert!(resolve_learning_run_target(&[], &config, &[]).is_none());
}

#[test]
fn equal_decimal_credits_tie_break_without_float_drift() {
    let config = SchoolConfig::default();
    let courses = vec![
        make_course(
            1,
            "First 0.3",
            Decimal::new(1, 1) + Decimal::new(2, 1),
            1,
            false,
        ),
        make_course(2, "Second 0.3", Decimal::new(3, 1), 1, false),
    ];
    let Some(target) = resolve_learning_run_target(&courses, &config, &[]) else {
        panic!("expected target");
    };
    assert_eq!(&*target.course_title, "First 0.3");
}

#[test]
fn excludes_unplayable_plan_ids_without_falling_through_to_catalog() {
    let config = SchoolConfig::default();
    let high_progress = make_course(1, "High Progress", Decimal::from(20), 1, false);
    let low_progress = make_course(2, "Low Progress", Decimal::from(5), 1, false);
    let high_catalog = CatalogCourseItem {
        study_plan_id: 101,
        course_id: 201,
        name: Arc::from("High Progress Catalog Mirror"),
        cover_url: Arc::from(""),
        course_type: CourseKind::Public,
        total_sections: 1,
        max_credit: Decimal::from(20),
        learners_count: 1,
        detail_url: Arc::from(
            "https://qy.51vj.cn/app/weschool/courseDetails/menu?courseId=201&planId=101",
        ),
        history_status: None,
        earned_credit: Decimal::ZERO,
    };
    let excluded_catalog = CatalogCourseItem {
        study_plan_id: 103,
        course_id: 203,
        name: Arc::from("Exam Only Catalog"),
        cover_url: Arc::from(""),
        course_type: CourseKind::Public,
        total_sections: 1,
        max_credit: Decimal::from(15),
        learners_count: 1,
        detail_url: Arc::from(
            "https://qy.51vj.cn/app/weschool/courseDetails/menu?courseId=203&planId=103",
        ),
        history_status: None,
        earned_credit: Decimal::ZERO,
    };
    let excluded: HashSet<i64> = [101, 103].into_iter().collect();
    let Some(target) = resolve_learning_run_target_excluding(
        &[high_progress.clone(), low_progress.clone()],
        &config,
        &[high_catalog.clone(), excluded_catalog.clone()],
        &excluded,
    ) else {
        panic!("expected fallback target");
    };
    assert_eq!(target.study_plan_id, 102);

    let all_excluded: HashSet<i64> = [101, 102, 103].into_iter().collect();
    assert!(
        resolve_learning_run_target_excluding(
            &[high_progress, low_progress],
            &config,
            &[high_catalog, excluded_catalog],
            &all_excluded,
        )
        .is_none()
    );
}
