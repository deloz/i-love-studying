use super::*;

fn seq(items: &[(i64, i64, i64, bool, &str)]) -> Vec<CoursewareSequenceItem> {
    items
        .iter()
        .map(
            |(id, chapter_id, kind, finished, title)| CoursewareSequenceItem {
                id: *id,
                chapter_id: *chapter_id,
                chapter_title: Arc::from(""),
                title: Arc::from(*title),
                kind: *kind,
                finished: *finished,
            },
        )
        .collect()
}

#[test]
fn picks_resumed_unfinished_else_first_unfinished() {
    let items = [(10, true), (11, false), (12, false)];
    assert_eq!(pick_active_courseware_index(&items, Some(9)), 1);
    assert_eq!(pick_active_courseware_index(&items, Some(12)), 2);
    assert_eq!(pick_active_courseware_index(&items, Some(10)), 1);
    assert_eq!(pick_active_courseware_index(&items, None), 1);
    let all_done = [(10, true), (11, true)];
    assert_eq!(pick_active_courseware_index(&all_done, Some(10)), 0);
    assert_eq!(pick_active_courseware_index(&all_done, None), 1);
    assert_eq!(pick_active_courseware_index(&[], None), -1);
}

#[test]
fn advances_across_chapters_and_wraps() {
    let items = seq(&[
        (10, 1, 3, true, "a"),
        (11, 1, 3, true, "b"),
        (20, 2, 3, true, "c"),
        (21, 2, 3, false, "d"),
    ]);
    match resolve_next_courseware_advance(&items, 1, 11) {
        CoursewareAdvanceDecision::Advance {
            target,
            is_adjacent_next,
            crosses_chapter,
        } => {
            assert_eq!(target.id, 21);
            assert!(crosses_chapter);
            assert!(!is_adjacent_next);
        }
        other => panic!("unexpected {other:?}"),
    }
    let items = seq(&[
        (10, 1, 3, true, "a"),
        (12, 1, 3, false, "b"),
        (21, 2, 3, true, "c"),
    ]);
    match resolve_next_courseware_advance(&items, 2, 21) {
        CoursewareAdvanceDecision::Advance {
            target,
            is_adjacent_next,
            crosses_chapter,
        } => {
            assert_eq!(target.id, 12);
            assert!(crosses_chapter);
            assert!(!is_adjacent_next);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn exam_blocks_and_not_finished_waits() {
    let items = seq(&[(10, 1, 3, true, "a"), (11, 1, 7, false, "期末考试")]);
    assert_eq!(
        resolve_next_courseware_advance(&items, 1, 10),
        CoursewareAdvanceDecision::BlockedByExam {
            exam_title: Arc::from("期末考试"),
        }
    );
    let items = seq(&[(10, 1, 3, false, "a")]);
    assert_eq!(
        resolve_next_courseware_advance(&items, 1, 10),
        CoursewareAdvanceDecision::NotFinished
    );
    let items = seq(&[(10, 1, 3, true, "a"), (12, 1, 3, true, "b")]);
    assert_eq!(
        resolve_next_courseware_advance(&items, 1, 12),
        CoursewareAdvanceDecision::CourseCompleted
    );
}

#[test]
fn formats_durations() {
    assert_eq!(format_total_hours(Decimal::ZERO), "0分");
    assert_eq!(format_total_hours(Decimal::from(42)), "42秒");
    assert_eq!(format_total_hours(Decimal::from(3932)), "1时5分");
    assert_eq!(format_section_time(Decimal::from(65)), "1分5秒");
    assert_eq!(format_section_time(Decimal::from(3665)), "1时1分5秒");
}

#[test]
fn decimal_rounding_and_json_number_serialization_are_exact() {
    assert_eq!(Decimal::new(1, 1) + Decimal::new(2, 1), Decimal::new(3, 1));
    assert_eq!(format_credit(Decimal::new(125, 2)), "1.3");
    assert_eq!(format_credit(Decimal::new(20, 1)), "2");
    assert_eq!(format_credit(Decimal::new(-1, 2)), "0");

    let cw = CoursewareProgress {
        id: 1,
        chapter_id: 1,
        chapter_title: Arc::from("c"),
        title: Arc::from("t"),
        kind: 3,
        duration_sec: Decimal::new(125, 1),
        study_duration_sec: Decimal::ZERO,
        finished: false,
        progress_percent: Decimal::ZERO,
        play_url: Arc::from(""),
    };
    let serialized = serde_json::to_value(&cw);
    assert_eq!(
        serialized
            .ok()
            .and_then(|v| v.get("durationSec").and_then(serde_json::Value::as_f64)),
        Some(12.5)
    );
}

#[test]
fn learner_name_falls_back_when_person_name_is_open_id() {
    let open_id = "woExampleOpenUserId00000001";
    let record = RawStudyRecord {
        user_id: 1,
        open_user_id: open_id.into(),
        logo: None,
        credit: Decimal::ZERO,
        total_duration_sec: Decimal::ZERO,
        today_duration_sec: Decimal::ZERO,
    };
    let card_as_open_id = RawPersonCard {
        open_user_id: open_id.into(),
        name: open_id.into(),
        company_name: "示例企业".into(),
        depart_name: "示例部门".into(),
        head_image: None,
    };
    let fallback = resolve_learner_profile(&record, Some(&card_as_open_id));
    assert_eq!(&*fallback.display_name, "企微学员");
    assert_eq!(&*fallback.department, "示例企业");

    let real_card = RawPersonCard {
        name: "示例学员".into(),
        ..card_as_open_id
    };
    let named = resolve_learner_profile(&record, Some(&real_card));
    assert_eq!(&*named.display_name, "示例学员");
    assert_eq!(
        &*resolve_learner_profile(&record, None).display_name,
        "企微学员"
    );
}
