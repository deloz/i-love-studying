//! Pure progress aggregation, profile resolution, and courseware advance logic.

use std::collections::HashMap;
use std::sync::Arc;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};

use crate::config::SchoolConfig;
use crate::model::{
    CatalogAggregate, CatalogCourseItem, ChapterProgress, CourseKind, CourseProgressItem,
    CourseStatus, CoursewareProgress, LearnerProfile, RawCourseDetail, RawDurationSourceItem,
    RawHistoryItem, RawIntegrationDetailItem, RawPersonCard, RawStudyPlanDetail, RawStudyRecord,
};
use crate::urls::{
    build_course_detail_page_url, build_courseware_play_url, resolve_cover_image_url,
};

#[must_use]
pub fn floor_seconds(total_seconds: Decimal) -> i64 {
    total_seconds
        .max(Decimal::ZERO)
        .floor()
        .to_i64()
        .unwrap_or(0)
}

#[must_use]
pub fn round_integer(value: Decimal) -> i64 {
    value
        .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
        .to_i64()
        .unwrap_or(0)
}

#[must_use]
pub fn percent_to_ratio_f32(percent: Decimal) -> f32 {
    (percent.clamp(Decimal::ZERO, Decimal::ONE_HUNDRED) / Decimal::ONE_HUNDRED)
        .to_f32()
        .unwrap_or(0.0)
}

#[must_use]
pub fn format_total_hours(total_seconds: Decimal) -> String {
    let safe = floor_seconds(total_seconds);
    if safe == 0 {
        return "0分".to_string();
    }
    if safe < 60 {
        return format!("{safe}秒");
    }
    let hours = safe / 3600;
    let minutes = (safe % 3600) / 60;
    if hours > 0 {
        format!("{hours}时{minutes}分")
    } else {
        format!("{minutes}分")
    }
}

#[must_use]
pub fn format_section_time(total_seconds: Decimal) -> String {
    let safe = floor_seconds(total_seconds);
    if safe < 60 {
        return format!("{safe}秒");
    }
    let hours = safe / 3600;
    let minutes = (safe % 3600) / 60;
    let seconds = safe % 60;
    if hours > 0 {
        return format!("{hours}时{minutes}分{seconds}秒");
    }
    if seconds > 0 {
        format!("{minutes}分{seconds}秒")
    } else {
        format!("{minutes}分")
    }
}

#[must_use]
pub fn resolve_learner_profile(
    study_record: &RawStudyRecord,
    person_card: Option<&RawPersonCard>,
) -> LearnerProfile {
    let open_user_id: Arc<str> = if study_record.open_user_id.is_empty() {
        person_card.map_or("", |p| p.open_user_id.as_str()).into()
    } else {
        study_record.open_user_id.as_str().into()
    };
    let card_name = person_card.map(|p| p.name.trim()).filter(|s| {
        !s.is_empty()
            && *s != &*open_user_id
            && *s != study_record.open_user_id
            && !looks_like_open_user_id(s)
    });
    let display_name: Arc<str> = card_name.unwrap_or("企微学员").into();
    let department: Arc<str> = person_card
        .map_or("", |p| {
            if p.company_name.trim().is_empty() {
                p.depart_name.trim()
            } else {
                p.company_name.trim()
            }
        })
        .into();
    let avatar_url: Option<Arc<str>> = study_record
        .logo
        .as_deref()
        .or_else(|| person_card.and_then(|p| p.head_image.as_deref()))
        .map(Arc::from);
    LearnerProfile {
        user_id: study_record.user_id,
        open_user_id,
        display_name,
        department,
        avatar_url,
        total_credit: study_record.credit,
        total_duration_sec: study_record.total_duration_sec,
        today_duration_sec: study_record.today_duration_sec,
    }
}

fn looks_like_open_user_id(value: &str) -> bool {
    value.len() >= 24
        && value.starts_with("wo")
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[must_use]
pub fn round_one_decimal(value: Decimal) -> Decimal {
    let rounded = value
        .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero)
        .normalize();
    if rounded.is_zero() {
        Decimal::ZERO
    } else {
        rounded
    }
}

#[must_use]
pub fn format_credit(value: Decimal) -> String {
    let rounded = round_one_decimal(value);
    if rounded.fract().is_zero() {
        format!("{}", rounded.trunc())
    } else {
        format!("{rounded:.1}")
    }
}

fn normalize_date_prefix(raw_date: &str) -> Option<Arc<str>> {
    let trimmed = raw_date.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.split_once(' ') {
        Some((date, _)) if !date.is_empty() => Some(Arc::from(date)),
        _ => Some(Arc::from(trimmed)),
    }
}

fn pick_later_date(a: Option<Arc<str>>, b: Option<Arc<str>>) -> Option<Arc<str>> {
    match (a, b) {
        (None, Some(b)) => Some(b),
        (Some(a), None) => Some(a),
        (None, None) => None,
        (Some(a), Some(b)) => Some(if a >= b { a } else { b }),
    }
}

#[derive(Clone, Debug)]
pub struct MergedCourseRef {
    pub study_plan_id: i64,
    pub course_id: i64,
    pub name: String,
    pub cover_img_url: String,
    pub course_type: CourseKind,
    pub total_num: i64,
    pub finish_num: Option<i64>,
    pub is_finish: bool,
    pub last_studied_date: Option<Arc<str>>,
    pub watched_duration_from_history_sec: Decimal,
    pub earned_credit: Decimal,
    pub known_max_credit: Option<Decimal>,
}

/// Merge `my_history`, `duration_source`, and `integration/my-details` into unique
/// course references keyed by `study_plan_id`, preserving insertion order.
#[must_use]
pub fn merge_history_refs<S: std::hash::BuildHasher>(
    history_items: &[RawHistoryItem],
    duration_items: &[RawDurationSourceItem],
    integration_items: &[RawIntegrationDetailItem],
    catalog_credit_map: &HashMap<i64, Decimal, S>,
) -> Vec<MergedCourseRef> {
    let mut refs: Vec<MergedCourseRef> = Vec::new();
    let mut index_by_plan: HashMap<i64, usize> = HashMap::new();

    for item in history_items {
        if item.study_plan_id == 0 {
            continue;
        }
        let entry = MergedCourseRef {
            study_plan_id: item.study_plan_id,
            course_id: item.course_id,
            name: item.name.clone(),
            cover_img_url: item.cover_img_url.clone(),
            course_type: if item.kind == 1 {
                CourseKind::Compulsory
            } else {
                CourseKind::Public
            },
            total_num: item.total_num,
            finish_num: item.finish_num,
            is_finish: item.is_finish,
            last_studied_date: None,
            watched_duration_from_history_sec: Decimal::ZERO,
            earned_credit: Decimal::ZERO,
            known_max_credit: catalog_credit_map.get(&item.study_plan_id).copied(),
        };
        if let Some(&idx) = index_by_plan.get(&item.study_plan_id)
            && let Some(slot) = refs.get_mut(idx)
        {
            *slot = entry;
        } else {
            index_by_plan.insert(item.study_plan_id, refs.len());
            refs.push(entry);
        }
    }

    for dur in duration_items {
        if dur.study_plan_id == 0 {
            continue;
        }
        let course_type = if dur.module == "compulsory_plan" {
            CourseKind::Compulsory
        } else {
            CourseKind::Public
        };
        let date_str = normalize_date_prefix(&dur.date);
        if let Some(&idx) = index_by_plan.get(&dur.study_plan_id)
            && let Some(existing) = refs.get_mut(idx)
        {
            if existing.course_id == 0 {
                existing.course_id = dur.course_id;
            }
            if existing.name.is_empty() {
                existing.name.clone_from(&dur.name);
            }
            if existing.cover_img_url.is_empty() {
                existing.cover_img_url.clone_from(&dur.cover_img_url);
            }
            existing.last_studied_date =
                pick_later_date(existing.last_studied_date.take(), date_str);
            existing.watched_duration_from_history_sec += dur.duration_sec;
        } else {
            index_by_plan.insert(dur.study_plan_id, refs.len());
            refs.push(MergedCourseRef {
                study_plan_id: dur.study_plan_id,
                course_id: dur.course_id,
                name: dur.name.clone(),
                cover_img_url: dur.cover_img_url.clone(),
                course_type,
                total_num: 0,
                finish_num: None,
                is_finish: false,
                last_studied_date: date_str,
                watched_duration_from_history_sec: dur.duration_sec,
                earned_credit: Decimal::ZERO,
                known_max_credit: catalog_credit_map.get(&dur.study_plan_id).copied(),
            });
        }
    }

    for credit_item in integration_items {
        if credit_item.study_plan_id == 0 || !credit_item.is_add {
            continue;
        }
        let credit_date = normalize_date_prefix(&credit_item.create_time);
        let earned = credit_item.score.max(Decimal::ZERO);
        let finished_by_credit =
            credit_item.behavior_type == "STUDY_PLAN_FINISH" || earned > Decimal::ZERO;
        if let Some(&idx) = index_by_plan.get(&credit_item.study_plan_id)
            && let Some(existing) = refs.get_mut(idx)
        {
            existing.earned_credit += earned;
            existing.is_finish = existing.is_finish || finished_by_credit;
            existing.last_studied_date =
                pick_later_date(existing.last_studied_date.take(), credit_date);
        } else {
            let name = if credit_item.remark.is_empty() {
                format!("课程 #{}", credit_item.study_plan_id)
            } else {
                credit_item.remark.clone()
            };
            index_by_plan.insert(credit_item.study_plan_id, refs.len());
            refs.push(MergedCourseRef {
                study_plan_id: credit_item.study_plan_id,
                course_id: 0,
                name,
                cover_img_url: String::new(),
                course_type: CourseKind::Public,
                total_num: 0,
                finish_num: None,
                is_finish: finished_by_credit,
                last_studied_date: credit_date,
                watched_duration_from_history_sec: Decimal::ZERO,
                earned_credit: earned,
                known_max_credit: Some(
                    catalog_credit_map
                        .get(&credit_item.study_plan_id)
                        .copied()
                        .unwrap_or(earned),
                ),
            });
        }
    }

    refs
}

#[derive(Debug)]
pub struct BuildCourseProgressInput<'a> {
    pub config: &'a SchoolConfig,
    pub reference: &'a MergedCourseRef,
    pub course_detail: Option<&'a RawCourseDetail>,
    pub plan_detail: Option<&'a RawStudyPlanDetail>,
}

fn first_non_empty(values: &[&str]) -> Arc<str> {
    values
        .iter()
        .find(|v| !v.trim().is_empty())
        .map_or_else(|| Arc::from(""), |v| Arc::from(v.trim()))
}

fn determine_course_type(
    reference: &MergedCourseRef,
    course_detail: Option<&RawCourseDetail>,
    plan_detail: Option<&RawStudyPlanDetail>,
) -> CourseKind {
    if let Some(plan) = plan_detail {
        return if plan.kind == 1 {
            CourseKind::Compulsory
        } else {
            CourseKind::Public
        };
    }
    if course_detail.and_then(|d| d.is_compulsory) == Some(true) {
        return CourseKind::Compulsory;
    }
    reference.course_type
}

/// Select the active/next courseware index using the same precedence as 51vj.
#[must_use]
pub fn pick_active_courseware_index(items: &[(i64, bool)], resumed_id: Option<i64>) -> i32 {
    if items.is_empty() {
        return -1;
    }
    let resumed_idx = match resumed_id {
        Some(id) if id > 0 => items.iter().position(|(item_id, _)| *item_id == id),
        _ => None,
    };
    if let Some(idx) = resumed_idx
        && let Some((_, finished)) = items.get(idx)
        && !*finished
    {
        return i32::try_from(idx).unwrap_or(i32::MAX);
    }
    if let Some(idx) = resumed_idx
        && let Some((next_idx, _)) = items
            .iter()
            .enumerate()
            .skip(idx + 1)
            .find(|(_, (_, finished))| !*finished)
    {
        return i32::try_from(next_idx).unwrap_or(i32::MAX);
    }
    if let Some((idx, _)) = items
        .iter()
        .enumerate()
        .find(|(_, (_, finished))| !*finished)
    {
        return i32::try_from(idx).unwrap_or(i32::MAX);
    }
    resumed_idx.map_or(i32::try_from(items.len()).unwrap_or(i32::MAX) - 1, |idx| {
        i32::try_from(idx).unwrap_or(i32::MAX)
    })
}

#[must_use]
pub fn build_course_progress_item(input: &BuildCourseProgressInput<'_>) -> CourseProgressItem {
    let BuildCourseProgressInput {
        config,
        reference,
        course_detail,
        plan_detail,
    } = *input;

    let course_id = course_detail
        .map(|d| d.id)
        .filter(|id| *id > 0)
        .or_else(|| plan_detail.map(|p| p.course_id).filter(|id| *id > 0))
        .unwrap_or(reference.course_id);
    let name = first_non_empty(&[
        course_detail.map_or("", |d| d.name.as_str()),
        plan_detail.map_or("", |p| p.name.as_str()),
        reference.name.as_str(),
    ]);
    let cover_raw = first_non_empty(&[
        course_detail.map_or("", |d| d.cover_img_url.as_str()),
        plan_detail.map_or("", |p| p.cover_img_url.as_str()),
        reference.cover_img_url.as_str(),
    ]);
    let cover_url: Arc<str> = resolve_cover_image_url(&cover_raw).into();
    let course_type = determine_course_type(reference, course_detail, plan_detail);
    let category = first_non_empty(&[
        course_detail.map_or("", |d| d.category.as_str()),
        plan_detail.map_or("", |p| p.category.as_str()),
    ]);
    let study_plan_id = reference.study_plan_id;

    // Index tuples borrow directly from `chapters` instead of cloning each courseware.
    let mut chapters: Vec<ChapterProgress> = Vec::new();
    let mut flat_indices: Vec<(usize, usize)> = Vec::new();

    if let Some(detail) = course_detail {
        for (ch_idx, ch) in detail.chapters.iter().enumerate() {
            let chapter_title: Arc<str> = Arc::from(ch.title.as_str());
            let mut chapter_coursewares = Vec::with_capacity(ch.coursewares.len());
            for (cw_idx, cw) in ch.coursewares.iter().enumerate() {
                let effective_watched = if cw.finish {
                    cw.duration_sec
                } else if cw.duration_sec > Decimal::ZERO {
                    cw.study_duration_sec.min(cw.duration_sec)
                } else {
                    cw.study_duration_sec
                };
                let progress_percent = if cw.finish {
                    Decimal::ONE_HUNDRED
                } else if cw.duration_sec > Decimal::ZERO {
                    (effective_watched * Decimal::ONE_HUNDRED / cw.duration_sec)
                        .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED)
                } else {
                    Decimal::ZERO
                };
                let chapter_id = if cw.chapter_id > 0 {
                    cw.chapter_id
                } else {
                    ch.id
                };
                chapter_coursewares.push(CoursewareProgress {
                    id: cw.id,
                    chapter_id,
                    chapter_title: Arc::clone(&chapter_title),
                    title: Arc::from(cw.title.as_str()),
                    kind: cw.kind,
                    duration_sec: cw.duration_sec,
                    study_duration_sec: effective_watched,
                    finished: cw.finish,
                    progress_percent: round_one_decimal(progress_percent),
                    play_url: build_courseware_play_url(
                        config,
                        course_id,
                        study_plan_id,
                        chapter_id,
                        cw.id,
                    )
                    .into(),
                });
                flat_indices.push((ch_idx, cw_idx));
            }
            let completed_count = chapter_coursewares.iter().filter(|c| c.finished).count();
            let total_count = chapter_coursewares.len();
            chapters.push(ChapterProgress {
                id: ch.id,
                title: chapter_title,
                coursewares: Arc::from(chapter_coursewares),
                completed_count,
                total_count,
                finished: total_count > 0 && completed_count == total_count,
            });
        }
    }

    let lookup_cw = |pair: (usize, usize)| -> Option<(&ChapterProgress, &CoursewareProgress)> {
        let ch = chapters.get(pair.0)?;
        let cw = ch.coursewares.get(pair.1)?;
        Some((ch, cw))
    };

    let total_chapters = chapters.len();
    let completed_chapters = chapters.iter().filter(|ch| ch.finished).count();
    let total_sections: usize = if flat_indices.is_empty() {
        course_detail
            .map(|d| d.period)
            .filter(|v| *v > 0)
            .or_else(|| plan_detail.map(|p| p.period).filter(|v| *v > 0))
            .or_else(|| (reference.total_num > 0).then_some(reference.total_num))
            .unwrap_or(0) as usize
    } else {
        flat_indices.len()
    };

    let all_flat_finished = !flat_indices.is_empty()
        && flat_indices
            .iter()
            .filter_map(|&pair| lookup_cw(pair))
            .all(|(_, cw)| cw.finished);

    let is_finish = reference.is_finish
        || course_detail.is_some_and(|d| d.is_finish)
        || (total_sections > 0 && all_flat_finished);

    let completed_sections: usize = if is_finish {
        total_sections
    } else if !flat_indices.is_empty() {
        flat_indices
            .iter()
            .filter_map(|&pair| lookup_cw(pair))
            .filter(|(_, cw)| cw.finished)
            .count()
    } else {
        course_detail
            .and_then(|d| d.completed_period)
            .or(reference.finish_num)
            .unwrap_or(0)
            .max(0) as usize
    };

    let sum_duration_from_cw: Decimal = flat_indices
        .iter()
        .filter_map(|&pair| lookup_cw(pair))
        .map(|(_, cw)| cw.duration_sec)
        .sum();
    let total_duration_sec = if sum_duration_from_cw > Decimal::ZERO {
        sum_duration_from_cw
    } else {
        course_detail
            .map(|d| d.duration_sec)
            .filter(|v| *v > Decimal::ZERO)
            .or_else(|| {
                plan_detail
                    .map(|p| p.duration_sec)
                    .filter(|v| *v > Decimal::ZERO)
            })
            .unwrap_or(Decimal::ZERO)
    };
    let sum_watched_from_cw: Decimal = flat_indices
        .iter()
        .filter_map(|&pair| lookup_cw(pair))
        .map(|(_, cw)| cw.study_duration_sec)
        .sum();
    let watched_duration_sec = if is_finish {
        total_duration_sec
    } else if total_duration_sec > Decimal::ZERO && sum_watched_from_cw > Decimal::ZERO {
        sum_watched_from_cw.min(total_duration_sec)
    } else if total_duration_sec > Decimal::ZERO {
        reference
            .watched_duration_from_history_sec
            .min(total_duration_sec)
    } else {
        reference.watched_duration_from_history_sec
    };

    let progress_percent = if is_finish {
        Decimal::ONE_HUNDRED
    } else if total_duration_sec > Decimal::ZERO {
        round_one_decimal(watched_duration_sec * Decimal::ONE_HUNDRED / total_duration_sec)
            .min(Decimal::ONE_HUNDRED)
    } else if total_sections > 0 {
        round_one_decimal(
            Decimal::from(completed_sections) * Decimal::ONE_HUNDRED
                / Decimal::from(total_sections),
        )
        .min(Decimal::ONE_HUNDRED)
    } else {
        Decimal::ZERO
    };

    let pick_items: Vec<(i64, bool)> = flat_indices
        .iter()
        .filter_map(|&pair| lookup_cw(pair))
        .map(|(_, cw)| (cw.id, cw.finished))
        .collect();
    let active_idx =
        pick_active_courseware_index(&pick_items, course_detail.and_then(|d| d.resumed_id));
    let active_entry = if active_idx >= 0 {
        flat_indices
            .get(active_idx as usize)
            .copied()
            .and_then(|pair| {
                let (ch, cw) = lookup_cw(pair)?;
                Some((pair.0 + 1, ch, cw))
            })
    } else {
        None
    };

    let current_section_index = if active_entry.is_some() {
        active_idx as usize + 1
    } else if is_finish {
        total_sections
    } else {
        (completed_sections + usize::from(total_sections > 0)).min(total_sections)
    };
    let current_chapter_index = if let Some((chapter_idx_1, _, _)) = active_entry {
        chapter_idx_1
    } else if is_finish {
        total_chapters
    } else {
        usize::from(total_chapters > 0)
    };
    let current_chapter_title: Arc<str> = active_entry
        .map(|(_, ch, _)| Arc::clone(&ch.title))
        .filter(|s| !s.is_empty())
        .or_else(|| chapters.first().map(|c| Arc::clone(&c.title)))
        .unwrap_or_else(|| {
            if is_finish {
                Arc::from("全部章节")
            } else {
                Arc::from("待查看章节")
            }
        });
    let current_courseware_title: Arc<str> = active_entry
        .map(|(_, _, cw)| Arc::clone(&cw.title))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            course_detail
                .and_then(|d| d.resumed_title.as_deref())
                .map(Arc::from)
        })
        .unwrap_or_else(|| {
            if is_finish {
                Arc::from("已完成全部课件")
            } else {
                Arc::from("")
            }
        });

    let max_credit = plan_detail
        .map(|p| p.credit)
        .or(reference.known_max_credit)
        .unwrap_or(reference.earned_credit);
    let earned_credit = reference.earned_credit;

    let status = if is_finish || progress_percent >= Decimal::ONE_HUNDRED {
        CourseStatus::Completed
    } else if watched_duration_sec > Decimal::ZERO
        || completed_sections > 0
        || course_detail.is_some_and(|d| d.is_learning)
        || reference.last_studied_date.is_some()
    {
        CourseStatus::InProgress
    } else {
        CourseStatus::NotStarted
    };

    let detail_url: Arc<str> = if course_id > 0 {
        build_course_detail_page_url(config, course_id, study_plan_id).into()
    } else {
        build_course_detail_page_url(config, study_plan_id, study_plan_id).into()
    };
    let resume_url: Option<Arc<str>> = if let Some((_, _, cw)) = active_entry {
        Some(Arc::clone(&cw.play_url))
    } else {
        match course_detail.and_then(|d| Some((d.resumed_id?, d.resumed_chapter_id?))) {
            Some((resumed_id, resumed_chapter_id))
                if course_id > 0 && resumed_id > 0 && resumed_chapter_id > 0 =>
            {
                Some(
                    build_courseware_play_url(
                        config,
                        course_id,
                        study_plan_id,
                        resumed_chapter_id,
                        resumed_id,
                    )
                    .into(),
                )
            }
            _ => None,
        }
    };

    CourseProgressItem {
        study_plan_id,
        course_id,
        name,
        cover_url,
        course_type,
        category,
        chapters: Arc::from(chapters),
        current_chapter_title,
        current_courseware_title,
        current_chapter_index,
        total_chapters,
        current_section_index,
        completed_sections,
        total_sections,
        completed_chapters,
        watched_duration_sec,
        total_duration_sec,
        progress_percent,
        earned_credit,
        max_credit,
        status,
        last_studied_date: reference.last_studied_date.clone(),
        deadline: plan_detail
            .and_then(|p| p.end_time.as_deref())
            .map(Arc::from),
        detail_url,
        resume_url,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoursewareSequenceItem {
    pub id: i64,
    pub chapter_id: i64,
    pub chapter_title: Arc<str>,
    pub title: Arc<str>,
    pub kind: i64,
    pub finished: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoursewareAdvanceDecision {
    NotFound,
    NotFinished,
    Advance {
        target: CoursewareSequenceItem,
        is_adjacent_next: bool,
        crosses_chapter: bool,
    },
    BlockedByExam {
        exam_title: Arc<str>,
    },
    CourseCompleted,
}

#[must_use]
pub fn sequence_from_raw_course(detail: &RawCourseDetail) -> Vec<CoursewareSequenceItem> {
    let mut sequence = Vec::new();
    for ch in &detail.chapters {
        let chapter_title: Arc<str> = Arc::from(ch.title.as_str());
        for cw in &ch.coursewares {
            sequence.push(CoursewareSequenceItem {
                id: cw.id,
                chapter_id: if cw.chapter_id > 0 {
                    cw.chapter_id
                } else {
                    ch.id
                },
                chapter_title: Arc::clone(&chapter_title),
                title: Arc::from(cw.title.as_str()),
                kind: cw.kind,
                finished: cw.finish,
            });
        }
    }
    sequence
}

#[must_use]
pub fn sequence_from_course(course: &CourseProgressItem) -> Vec<CoursewareSequenceItem> {
    let mut sequence = Vec::new();
    for ch in course.chapters.iter() {
        for cw in ch.coursewares.iter() {
            sequence.push(CoursewareSequenceItem {
                id: cw.id,
                chapter_id: cw.chapter_id,
                chapter_title: Arc::clone(&ch.title),
                title: Arc::clone(&cw.title),
                kind: cw.kind,
                finished: cw.finished,
            });
        }
    }
    sequence
}

fn find_first_unfinished_in_range(
    items: &[CoursewareSequenceItem],
    start: usize,
    end: usize,
    current_chapter_id: i64,
    adjacent_index: Option<usize>,
) -> Option<CoursewareAdvanceDecision> {
    for (idx, item) in items.iter().enumerate().take(end).skip(start) {
        if item.finished {
            continue;
        }
        if item.kind == 7 {
            return Some(CoursewareAdvanceDecision::BlockedByExam {
                exam_title: Arc::clone(&item.title),
            });
        }
        return Some(CoursewareAdvanceDecision::Advance {
            target: item.clone(),
            is_adjacent_next: adjacent_index == Some(idx),
            crosses_chapter: item.chapter_id != current_chapter_id,
        });
    }
    None
}

/// Determine the next unfinished courseware across sections/chapters once the
/// current courseware is finished. Unfinished exams (`type == 7`) block the path.
#[must_use]
pub fn resolve_next_courseware_advance(
    items: &[CoursewareSequenceItem],
    current_chapter_id: i64,
    current_courseware_id: i64,
) -> CoursewareAdvanceDecision {
    if items.is_empty() {
        return CoursewareAdvanceDecision::NotFound;
    }
    let current_idx = items
        .iter()
        .position(|i| {
            i.id == current_courseware_id && i.chapter_id == current_chapter_id && i.kind != 7
        })
        .or_else(|| {
            items
                .iter()
                .position(|i| i.id == current_courseware_id && i.kind != 7)
        });
    let Some(current_idx) = current_idx else {
        return CoursewareAdvanceDecision::NotFound;
    };
    let Some(current) = items.get(current_idx) else {
        return CoursewareAdvanceDecision::NotFound;
    };
    if !current.finished {
        return CoursewareAdvanceDecision::NotFinished;
    }
    if let Some(found) = find_first_unfinished_in_range(
        items,
        current_idx + 1,
        items.len(),
        current.chapter_id,
        Some(current_idx + 1),
    ) {
        return found;
    }
    if let Some(found) =
        find_first_unfinished_in_range(items, 0, current_idx, current.chapter_id, None)
    {
        return found;
    }
    CoursewareAdvanceDecision::CourseCompleted
}

#[must_use]
pub fn resolve_first_unfinished_courseware_decision(
    items: &[CoursewareSequenceItem],
) -> CoursewareAdvanceDecision {
    for item in items {
        if item.finished {
            continue;
        }
        if item.kind == 7 {
            return CoursewareAdvanceDecision::BlockedByExam {
                exam_title: Arc::clone(&item.title),
            };
        }
        return CoursewareAdvanceDecision::Advance {
            target: item.clone(),
            is_adjacent_next: false,
            crosses_chapter: false,
        };
    }
    CoursewareAdvanceDecision::CourseCompleted
}

/// Link catalog plans with the latest learning history and recompute counters.
#[must_use]
pub fn summarize_catalog<S: std::hash::BuildHasher>(
    courses: &[CatalogCourseItem],
    history_by_plan_id: &HashMap<i64, &CourseProgressItem, S>,
) -> CatalogAggregate {
    let mut learnable_count = 0usize;
    let mut obtainable_credit = Decimal::ZERO;
    let mut linked = Vec::with_capacity(courses.len());
    for item in courses {
        let history = history_by_plan_id.get(&item.study_plan_id).copied();
        let history_status = history.map(|h| h.status);
        let earned_credit = history.map_or(Decimal::ZERO, |h| h.earned_credit);
        let remaining = if history_status == Some(CourseStatus::Completed) {
            Decimal::ZERO
        } else {
            (item.max_credit - earned_credit).max(Decimal::ZERO)
        };
        if remaining > Decimal::ZERO {
            learnable_count += 1;
        }
        obtainable_credit += remaining;
        let mut next = item.clone();
        next.history_status = history_status;
        next.earned_credit = earned_credit;
        linked.push(next);
    }
    CatalogAggregate {
        courses: Arc::from(linked),
        course_count: courses.len(),
        learnable_count,
        obtainable_credit: round_one_decimal(obtainable_credit),
    }
}

#[must_use]
pub fn reconcile_catalog_with_courses(
    catalog: &CatalogAggregate,
    courses: &[CourseProgressItem],
) -> CatalogAggregate {
    let history_map: HashMap<i64, &CourseProgressItem> =
        courses.iter().map(|c| (c.study_plan_id, c)).collect();
    summarize_catalog(&catalog.courses, &history_map)
}

#[must_use]
pub fn course_remaining_credit(course: &CatalogCourseItem) -> Decimal {
    if course.history_status == Some(CourseStatus::Completed) {
        Decimal::ZERO
    } else {
        (course.max_credit - course.earned_credit).max(Decimal::ZERO)
    }
}

#[cfg(test)]
mod tests;
