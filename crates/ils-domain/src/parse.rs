//! Boundary JSON parsers converting 51vj API payloads into typed raw DTOs.

use std::str::FromStr;

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde_json::{Map, Value};

use crate::error::ParseError;
use crate::model::{
    RawCatalogPlanItem, RawChapter, RawCourseDetail, RawCourseware, RawDurationSourceItem,
    RawDurationSourcePage, RawHistoryItem, RawHistoryPage, RawIntegrationDetailItem,
    RawIntegrationDetailsPage, RawPersonCard, RawStudyPlanCatalogPage, RawStudyPlanDetail,
    RawStudyRecord,
};

type JsonMap = Map<String, Value>;

fn as_record<'a>(
    value: Option<&'a Value>,
    context: &'static str,
) -> Result<&'a JsonMap, ParseError> {
    match value {
        Some(Value::Object(map)) => Ok(map),
        _ => Err(ParseError::new(context, "expected JSON object")),
    }
}

fn assert_success(root: &JsonMap, context: &'static str) -> Result<(), ParseError> {
    if root.get("success").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    let msg = root
        .get("msg")
        .and_then(Value::as_str)
        .unwrap_or("请求失败");
    Err(ParseError::new(context, msg))
}

fn parse_decimal_str(raw: &str) -> Option<Decimal> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Decimal::from_str(trimmed)
        .or_else(|_| Decimal::from_scientific(trimmed))
        .ok()
}

fn decimal(value: Option<&Value>) -> Option<Decimal> {
    match value {
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Decimal::from)
            .or_else(|| n.as_u64().map(Decimal::from))
            .or_else(|| parse_decimal_str(&n.to_string())),
        Some(Value::String(s)) => parse_decimal_str(s),
        _ => None,
    }
}

fn dec(value: Option<&Value>, fallback: Decimal) -> Decimal {
    decimal(value).unwrap_or(fallback)
}

fn num_i64(value: Option<&Value>, fallback: i64) -> i64 {
    decimal(value)
        .and_then(|d| d.trunc().to_i64())
        .unwrap_or(fallback)
}

fn opt_i64(value: Option<&Value>) -> Option<i64> {
    decimal(value).and_then(|d| d.trunc().to_i64())
}

fn text(value: Option<&Value>, fallback: &str) -> String {
    value
        .and_then(Value::as_str)
        .map_or_else(|| fallback.to_string(), str::to_string)
}

fn opt_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn boolean(value: Option<&Value>, fallback: bool) -> bool {
    value.and_then(Value::as_bool).unwrap_or(fallback)
}

fn array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn max0(value: Decimal) -> Decimal {
    value.max(Decimal::ZERO)
}

fn max0_i64(value: i64) -> i64 {
    value.max(0)
}

pub fn parse_study_record(raw: &Value) -> Result<RawStudyRecord, ParseError> {
    const CTX: &str = "study_plan/my_lately";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let rec = as_record(root.get("study_record"), "study_record")?;
    let user_name = text(rec.get("user_name"), "");
    let account = text(rec.get("account"), "");
    Ok(RawStudyRecord {
        user_id: num_i64(rec.get("user_id"), 0),
        open_user_id: if user_name.is_empty() {
            account
        } else {
            user_name
        },
        logo: opt_text(rec.get("logo")),
        credit: dec(rec.get("credit"), Decimal::ZERO),
        total_duration_sec: max0(dec(rec.get("total_duration"), Decimal::ZERO)),
        today_duration_sec: max0(dec(rec.get("study_duration"), Decimal::ZERO)),
    })
}

pub fn parse_person_card(raw: &Value) -> Result<RawPersonCard, ParseError> {
    const CTX: &str = "contacts/person/my-card";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let person = as_record(root.get("person"), "person")?;
    let open_user_id = text(person.get("open_user_id"), "");
    let name = text(person.get("name"), "");
    Ok(RawPersonCard {
        open_user_id: if open_user_id.is_empty() {
            name.clone()
        } else {
            open_user_id
        },
        name,
        company_name: text(person.get("company_name"), ""),
        depart_name: text(person.get("depart_name"), ""),
        head_image: opt_text(person.get("head_image")),
    })
}

pub fn parse_history_page(raw: &Value) -> Result<RawHistoryPage, ParseError> {
    const CTX: &str = "user-study/my_history";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let mut items = Vec::new();
    for entry in array(root.get("user_study_new")) {
        let obj = as_record(Some(entry), "user_study_new[]")?;
        items.push(RawHistoryItem {
            study_plan_id: num_i64(obj.get("study_plan_id"), 0),
            course_id: num_i64(obj.get("course_id"), 0),
            name: text(obj.get("name"), ""),
            cover_img_url: text(obj.get("cover_img_url"), ""),
            kind: num_i64(obj.get("type"), 2),
            total_num: max0_i64(num_i64(obj.get("total_num"), 0)),
            finish_num: opt_i64(obj.get("finish_num")),
            is_finish: boolean(obj.get("is_finish"), false)
                || boolean(obj.get("complete_flag"), false),
        });
    }
    Ok(RawHistoryPage {
        total_pages: num_i64(root.get("total_pages"), 1).max(1) as usize,
        items,
    })
}

pub fn parse_duration_source_page(raw: &Value) -> Result<RawDurationSourcePage, ParseError> {
    const CTX: &str = "user-study/duration_source";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let mut items = Vec::new();
    for entry in array(root.get("mix_details")) {
        let obj = as_record(Some(entry), "mix_details[]")?;
        items.push(RawDurationSourceItem {
            study_plan_id: num_i64(obj.get("business_id"), 0),
            course_id: num_i64(obj.get("sec_business_id"), 0),
            name: text(obj.get("name"), ""),
            cover_img_url: text(obj.get("cover_img_url"), ""),
            module: text(obj.get("module"), ""),
            duration_sec: max0(dec(obj.get("duration"), Decimal::ZERO)),
            date: text(obj.get("date"), ""),
        });
    }
    Ok(RawDurationSourcePage {
        total_pages: num_i64(root.get("total_pages"), 1).max(1) as usize,
        items,
    })
}

pub fn parse_integration_details_page(
    raw: &Value,
) -> Result<RawIntegrationDetailsPage, ParseError> {
    const CTX: &str = "integration/my-details";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let mut items = Vec::new();
    for entry in array(root.get("person_integration_details")) {
        let obj = as_record(Some(entry), "person_integration_details[]")?;
        let plan_id = obj
            .get("business_id")
            .filter(|v| !v.is_null())
            .or_else(|| obj.get("unique_business_id"));
        items.push(RawIntegrationDetailItem {
            study_plan_id: num_i64(plan_id, 0),
            score: dec(obj.get("score"), Decimal::ZERO),
            is_add: boolean(obj.get("is_add"), true),
            create_time: text(obj.get("create_time"), ""),
            remark: text(obj.get("remark"), ""),
            behavior_type: text(obj.get("behavior_type"), ""),
        });
    }
    Ok(RawIntegrationDetailsPage {
        total_pages: num_i64(root.get("total_page"), 1).max(1) as usize,
        items,
    })
}

pub fn parse_catalog_page(raw: &Value) -> Result<RawStudyPlanCatalogPage, ParseError> {
    const CTX: &str = "microinstitute/study_plan";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let mut items = Vec::new();
    for entry in array(root.get("study_plans")) {
        let obj = as_record(Some(entry), "study_plans[]")?;
        items.push(RawCatalogPlanItem {
            study_plan_id: num_i64(obj.get("id"), 0),
            course_id: num_i64(obj.get("course_id"), 0),
            name: text(obj.get("name"), ""),
            period: max0_i64(num_i64(obj.get("period"), 0)),
            credit: max0(dec(obj.get("credit"), Decimal::ZERO)),
            compulsory_num: max0_i64(num_i64(obj.get("compulsory_num"), 0)),
            kind: num_i64(obj.get("type"), 2),
            cover_img_url: text(obj.get("cover_img_url"), ""),
        });
    }
    Ok(RawStudyPlanCatalogPage {
        total_pages: num_i64(root.get("total_pages"), 1).max(1) as usize,
        items,
    })
}

fn extract_first_channel_name(channels_raw: Option<&Value>) -> String {
    for item in array(channels_raw) {
        if let Some(rec) = item.as_object() {
            if let Some(name) = rec.get("name").and_then(Value::as_str)
                && !name.trim().is_empty()
            {
                return name.trim().to_string();
            }
            for candidate in array(rec.get("channel_name")) {
                if let Some(name) = candidate.as_str()
                    && !name.trim().is_empty()
                {
                    return name.trim().to_string();
                }
            }
        }
    }
    String::new()
}

fn parse_courseware_entry(
    entry: &Value,
    fallback_chapter_id: i64,
) -> Result<RawCourseware, ParseError> {
    let cw = as_record(Some(entry), "coursewares[]")?;
    Ok(RawCourseware {
        id: num_i64(cw.get("id"), 0),
        chapter_id: num_i64(cw.get("chapter_id"), fallback_chapter_id),
        title: text(cw.get("title"), ""),
        kind: num_i64(cw.get("type"), 3),
        duration_sec: max0(dec(cw.get("duration"), Decimal::ZERO)),
        study_duration_sec: max0(dec(cw.get("study_duration"), Decimal::ZERO)),
        finish: boolean(cw.get("finish"), false),
    })
}

pub fn parse_course_detail(raw: &Value) -> Result<RawCourseDetail, ParseError> {
    const CTX: &str = "microinstitute/course";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let course = as_record(root.get("course"), "course")?;

    let mut chapters = Vec::new();
    for ch_entry in array(course.get("chapters")) {
        let ch = as_record(Some(ch_entry), "chapters[]")?;
        let chapter_id = num_i64(ch.get("id"), 0);
        let mut coursewares = Vec::new();
        for cw_entry in array(ch.get("coursewares")) {
            coursewares.push(parse_courseware_entry(cw_entry, chapter_id)?);
        }
        chapters.push(RawChapter {
            id: chapter_id,
            title: text(ch.get("title"), ""),
            coursewares,
        });
    }

    if chapters.is_empty() {
        let mut flat = Vec::new();
        for cw_entry in array(course.get("coursewares")) {
            flat.push(parse_courseware_entry(cw_entry, 0)?);
        }
        if !flat.is_empty() {
            chapters.push(RawChapter {
                id: 0,
                title: String::new(),
                coursewares: flat,
            });
        }
    }

    Ok(RawCourseDetail {
        id: num_i64(course.get("id"), 0),
        plan_id: num_i64(course.get("plan_id"), 0),
        name: text(course.get("name"), ""),
        period: max0_i64(num_i64(course.get("period"), 0)),
        duration_sec: max0(dec(course.get("duration"), Decimal::ZERO)),
        cover_img_url: text(course.get("cover_img_url"), ""),
        category: extract_first_channel_name(course.get("channels")),
        chapters,
        is_finish: boolean(course.get("is_finish"), false),
        is_learning: boolean(course.get("is_learning"), false),
        is_compulsory: course.get("is_compulsory").and_then(Value::as_bool),
        completed_period: opt_i64(course.get("completed_period")),
        resumed_id: opt_i64(course.get("resumed_id")),
        resumed_chapter_id: opt_i64(course.get("resumed_chapter_id")),
        resumed_title: opt_text(course.get("resumed_title")),
    })
}

pub fn parse_study_plan_detail(raw: &Value) -> Result<RawStudyPlanDetail, ParseError> {
    const CTX: &str = "microinstitute/study_plan/detail";
    let root = as_record(Some(raw), CTX)?;
    assert_success(root, CTX)?;
    let plan = as_record(root.get("study_plan"), "study_plan")?;
    let name = text(plan.get("name"), "");
    Ok(RawStudyPlanDetail {
        id: num_i64(plan.get("id"), 0),
        course_id: num_i64(plan.get("course_id"), 0),
        name: if name.is_empty() {
            text(plan.get("course_name"), "")
        } else {
            name
        },
        credit: max0(dec(plan.get("credit"), Decimal::ZERO)),
        period: max0_i64(num_i64(plan.get("period"), 0)),
        duration_sec: max0(dec(plan.get("duration"), Decimal::ZERO)),
        kind: num_i64(plan.get("type"), 2),
        cover_img_url: text(plan.get("cover_img_url"), ""),
        end_time: opt_text(plan.get("end_time")),
        category: extract_first_channel_name(plan.get("channel_path")),
    })
}

#[cfg(test)]
mod tests;
