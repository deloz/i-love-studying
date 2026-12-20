use serde_json::json;

use super::*;

#[test]
fn rejects_failed_payloads() {
    let Err(err) = parse_study_record(&json!({"success": false, "msg": "未登录"})) else {
        panic!("expected parse error");
    };
    assert!(err.message.contains("未登录"));
    assert!(parse_person_card(&json!({"success": true})).is_err());
}

#[test]
fn parses_study_record_and_person_card() {
    let Ok(record) = parse_study_record(&json!({
        "success": true,
        "study_record": {"user_id": 10001, "user_name": "demo_user_01", "credit": 10, "total_duration": 3600, "study_duration": 60, "logo": "https://x/a.png"}
    })) else {
        panic!("expected study record");
    };
    assert_eq!(record.user_id, 10001);
    assert_eq!(record.open_user_id, "demo_user_01");
    assert_eq!(record.total_duration_sec, Decimal::from(3600));
    assert_eq!(record.today_duration_sec, Decimal::from(60));

    let Ok(card) = parse_person_card(&json!({
        "success": true,
        "person": {"id": 1, "open_user_id": "demo_user_01", "company_name": "示例企业", "depart_name": "示例部门"}
    })) else {
        panic!("expected person card");
    };
    assert_eq!(card.company_name, "示例企业");
    assert_eq!(card.open_user_id, "demo_user_01");
}

#[test]
fn parses_history_and_catalog_pages() {
    let Ok(history) = parse_history_page(&json!({
        "success": true, "page": 1, "total_pages": 2,
        "user_study_new": [{"study_plan_id": 100, "course_id": 200, "name": "课程 0", "type": 1, "total_num": 3, "finish_num": 1, "is_finish": false}]
    })) else {
        panic!("expected history page");
    };
    assert_eq!(history.total_pages, 2);
    assert_eq!(history.items.first().map(|i| i.kind), Some(1));
    assert_eq!(history.items.first().and_then(|i| i.finish_num), Some(1));

    let Ok(catalog) = parse_catalog_page(&json!({
        "success": true, "total_pages": 1,
        "study_plans": [{"id": 101, "course_id": 201, "name": "课程 1", "period": 2, "credit": 5, "compulsory_num": 10, "type": 2}]
    })) else {
        panic!("expected catalog page");
    };
    assert_eq!(
        catalog.items.first().map(|i| i.credit),
        Some(Decimal::from(5))
    );
    assert_eq!(catalog.items.first().map(|i| i.study_plan_id), Some(101));
}

#[test]
fn parses_nested_and_flat_course_details() {
    let Ok(nested) = parse_course_detail(&json!({
        "success": true,
        "course": {
            "id": 200, "plan_id": 100, "name": "课程 0", "period": 1, "duration": 120,
            "channels": [{"channel_name": ["", "产品知识"]}],
            "chapters": [{"id": 1, "title": "章节一", "coursewares": [{"id": 10, "title": "1-1.mp4", "type": 3, "duration": 120, "study_duration": 15, "finish": false}]}],
            "resumed_id": 10, "resumed_chapter_id": 1
        }
    })) else {
        panic!("expected nested course");
    };
    assert_eq!(nested.category, "产品知识");
    assert_eq!(
        nested
            .chapters
            .first()
            .and_then(|c| c.coursewares.first())
            .map(|cw| cw.chapter_id),
        Some(1)
    );
    assert_eq!(nested.resumed_id, Some(10));

    let Ok(flat) = parse_course_detail(&json!({
        "success": true,
        "course": {"id": 5, "name": "扁平", "coursewares": [{"id": 8, "title": "a", "finish": true}]}
    })) else {
        panic!("expected flat course");
    };
    assert_eq!(flat.chapters.len(), 1);
    let cw = flat.chapters.first().and_then(|c| c.coursewares.first());
    assert_eq!(flat.chapters.first().map(|c| c.id), Some(0));
    assert_eq!(cw.map(|c| c.finish), Some(true));
    assert_eq!(cw.map(|c| c.kind), Some(3));
}

#[test]
fn parses_exact_decimals_from_numbers_strings_and_scientific_notation() {
    let Ok(record) = parse_study_record(&json!({
        "success": true,
        "study_record": {
            "user_id": 1,
            "user_name": "u1",
            "credit": 12.35,
            "total_duration": "0.3",
            "study_duration": "1.5e1"
        }
    })) else {
        panic!("expected study record");
    };
    assert_eq!(record.credit, Decimal::new(1235, 2));
    assert_eq!(record.total_duration_sec, Decimal::new(3, 1));
    assert_eq!(record.today_duration_sec, Decimal::from(15));
    assert_eq!(
        Decimal::new(1, 1) + Decimal::new(2, 1),
        record.total_duration_sec
    );

    let Ok(fallback) = parse_study_record(&json!({
        "success": true,
        "study_record": {"user_id": 1, "credit": "invalid", "total_duration": null}
    })) else {
        panic!("expected fallback study record");
    };
    assert_eq!(fallback.credit, Decimal::ZERO);
    assert_eq!(fallback.total_duration_sec, Decimal::ZERO);
}
