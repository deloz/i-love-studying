use std::sync::Arc;

use super::*;
use crate::model::{
    CatalogCourseItem, CourseKind, CourseProgressItem, CourseStatus, LearnerProfile,
};

fn profile(
    total_credit: Decimal,
    total_duration_sec: Decimal,
    today_duration_sec: Decimal,
) -> Arc<LearnerProfile> {
    Arc::new(LearnerProfile {
        user_id: 1,
        open_user_id: Arc::from(""),
        display_name: Arc::from("学员"),
        department: Arc::from(""),
        avatar_url: None,
        total_credit,
        total_duration_sec,
        today_duration_sec,
    })
}

fn course(earned_credit: Decimal) -> CourseProgressItem {
    CourseProgressItem {
        study_plan_id: 1,
        course_id: 1,
        name: Arc::from("课程"),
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
        progress_percent: Decimal::ZERO,
        earned_credit,
        max_credit: Decimal::ZERO,
        status: CourseStatus::Completed,
        last_studied_date: None,
        deadline: None,
        detail_url: Arc::from(""),
        resume_url: None,
    }
}

fn catalog_course(earned_credit: Decimal) -> CatalogCourseItem {
    CatalogCourseItem {
        study_plan_id: 1,
        course_id: 1,
        name: Arc::from("目录课程"),
        cover_url: Arc::from(""),
        course_type: CourseKind::Public,
        total_sections: 0,
        max_credit: Decimal::ZERO,
        learners_count: 0,
        detail_url: Arc::from(""),
        history_status: None,
        earned_credit,
    }
}

#[test]
fn empty_snapshot_is_idle_and_zeroed() {
    let summary = TraySummary::from_snapshot(&UiSnapshot::default());
    assert_eq!(summary.status, RunStatus::Idle);
    assert_eq!(summary.tone, TrayStatusTone::Idle);
    assert_eq!(summary.status_label, "未开始");
    assert_eq!(summary.video_text, "尚未开始自动学习");
    assert_eq!(summary.progress_text, "尚未开始");
    assert_eq!(summary.percent_text, "--");
    assert_eq!(summary.progress_ratio, Decimal::ZERO);
    assert_eq!(summary.total_credit, "0");
    assert_eq!(summary.earned_credit, "0");
    assert_eq!(summary.remaining_credit, "0");
    assert_eq!(summary.learnable_count, "0");
    assert_eq!(summary.elapsed_text, "等待播放");
}

#[test]
fn running_summary_shows_video_progress_and_credits() {
    let mut snapshot = UiSnapshot {
        profile: Some(profile(
            Decimal::from(120),
            Decimal::from(3600),
            Decimal::from(600),
        )),
        total_credit: Decimal::from(120),
        remaining_credit: Decimal::from(40),
        catalog_obtainable_credit: Decimal::from(40),
        learnable_count: 10,
        catalog_learnable_count: 10,
        courses: Arc::from([course(Decimal::from(50)), course(Decimal::from(70))]),
        ..UiSnapshot::default()
    };
    snapshot.run.status = Some(RunStatus::Running);
    snapshot.run.course_title = Arc::from("示例课程标题");
    snapshot.run.courseware_title = Arc::from("2-1.mp4");
    snapshot.run.video_time = Decimal::from(300);
    snapshot.run.video_duration = Decimal::from(600);
    snapshot.run.percent = Some(Decimal::from(50));

    let summary = TraySummary::from_snapshot(&snapshot);
    assert_eq!(summary.tone, TrayStatusTone::Active);
    assert_eq!(summary.status_label, "运行中");
    assert_eq!(summary.video_text, "示例课程标题 · 2-1.mp4");
    assert_eq!(summary.progress_text, "05:00 / 10:00");
    assert_eq!(summary.percent_text, "50%");
    assert_eq!(summary.progress_ratio, Decimal::new(5, 1));
    assert_eq!(summary.total_credit, "120");
    assert_eq!(summary.earned_credit, "120");
    assert_eq!(summary.remaining_credit, "40");
    assert_eq!(summary.learnable_count, "10");
    assert_eq!(summary.elapsed_text, "已用 05:00");
    let text = summary.plain_text();
    assert!(text.contains("当前视频：示例课程标题 · 2-1.mp4"));
    assert!(text.contains("进度：50% · 用了时间 / 总用时：05:00 / 10:00"));
    assert!(text.contains("总得分：120  已得分：120  可学学分：40（10 门）"));
}

#[test]
fn derives_percent_and_decimal_credits_when_missing() {
    let mut snapshot = UiSnapshot {
        total_credit: Decimal::from(7),
        remaining_credit: Decimal::new(25, 1),
        courses: Arc::from([course(Decimal::new(125, 2)), course(Decimal::new(125, 2))]),
        catalog_courses: Arc::from([catalog_course(Decimal::from(9))]),
        ..UiSnapshot::default()
    };
    snapshot.run.status = Some(RunStatus::Running);
    snapshot.run.course_title = Arc::from("只有课程");
    snapshot.run.video_time = Decimal::from(30);
    snapshot.run.video_duration = Decimal::from(120);

    let summary = TraySummary::from_snapshot(&snapshot);
    assert_eq!(summary.video_text, "只有课程");
    assert_eq!(summary.progress_text, "00:30 / 02:00");
    assert_eq!(summary.percent_text, "25%");
    assert_eq!(summary.earned_credit, "2.5");
    assert_eq!(summary.remaining_credit, "2.5");
}

#[test]
fn falls_back_to_catalog_earned_credit_and_message() {
    let mut snapshot = UiSnapshot {
        catalog_courses: Arc::from([
            catalog_course(Decimal::from(3)),
            catalog_course(Decimal::new(15, 1)),
        ]),
        remaining_credit: Decimal::from(4),
        ..UiSnapshot::default()
    };
    snapshot.run.status = Some(RunStatus::Paused);
    snapshot.run.message = Arc::from("已手动暂停自动轮换");
    snapshot.run.video_time = Decimal::from(10);
    snapshot.run.video_duration = Decimal::ZERO;
    snapshot.run.percent = Some(Decimal::from(10));

    let summary = TraySummary::from_snapshot(&snapshot);
    assert_eq!(summary.tone, TrayStatusTone::Paused);
    assert_eq!(summary.video_text, "已手动暂停自动轮换");
    assert_eq!(summary.progress_text, "00:10 / --:--");
    assert_eq!(summary.percent_text, "10%");
    assert_eq!(summary.earned_credit, "4.5");
    assert_eq!(summary.learnable_count, "0");
}

#[test]
fn completed_without_times_reports_full_progress() {
    let mut snapshot = UiSnapshot::default();
    snapshot.run.status = Some(RunStatus::Completed);
    let summary = TraySummary::from_snapshot(&snapshot);
    assert_eq!(summary.tone, TrayStatusTone::Completed);
    assert_eq!(summary.status_label, "已完成");
    assert_eq!(summary.video_text, "所有可播放课件已完成");
    assert_eq!(summary.progress_text, "已完成");
    assert_eq!(summary.percent_text, "100%");
    assert_eq!(summary.progress_ratio, Decimal::ONE);
}

#[test]
fn completed_watching_reports_standby_label_and_prompt() {
    let mut snapshot = UiSnapshot::default();
    snapshot.run.status = Some(RunStatus::Completed);
    snapshot.run.watching_new_courses = true;
    snapshot.run.message = Arc::from("所有可自动播放课件已完成");
    let summary = TraySummary::from_snapshot(&snapshot);
    assert_eq!(summary.tone, TrayStatusTone::Completed);
    assert_eq!(summary.status_label, "巡检待命");
    assert_eq!(summary.video_text, "已学完，正在自动巡检新课程");
    assert_eq!(summary.progress_text, "已完成");
    assert_eq!(summary.percent_text, "100%");
    assert_eq!(summary.progress_ratio, Decimal::ONE);
}
