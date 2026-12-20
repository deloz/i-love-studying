//! Non-blocking API bridge and bounded-concurrency data synchronization.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use chrono::Local;
use crossbeam_channel::{Receiver, Select, Sender, select, unbounded};
use ils_domain::SchoolConfig;
use ils_domain::model::{
    CatalogCourseItem, CourseKind, CourseProgressItem, CourseStatus, LearningSnapshot, LoginState,
    RawCatalogPlanItem, RawCourseDetail, RawDurationSourceItem, RawHistoryItem,
    RawIntegrationDetailItem, RawStudyPlanCatalogPage, RawStudyPlanDetail,
};
use ils_domain::parse::{
    parse_catalog_page, parse_course_detail, parse_duration_source_page, parse_history_page,
    parse_integration_details_page, parse_person_card, parse_study_plan_detail, parse_study_record,
};
use ils_domain::progress::{
    BuildCourseProgressInput, MergedCourseRef, build_course_progress_item, merge_history_refs,
    reconcile_catalog_with_courses, resolve_learner_profile, round_one_decimal, summarize_catalog,
};
use ils_domain::urls::{
    build_catalog_api_url, build_course_detail_api_url, build_course_detail_page_url,
    build_duration_source_api_url, build_history_api_url, build_integration_details_api_url,
    build_my_card_api_url, build_my_lately_api_url, build_study_plan_detail_api_url,
    resolve_cover_image_url,
};
use rust_decimal::Decimal;
use serde_json::Value;

use crate::command::{ApiReply, UiWakeup, WebViewCmd};
use crate::engine::{
    API_TIMEOUT, ApiError, HISTORY_PAGE_SIZE, MAX_CATALOG_PAGES, MAX_HISTORY_PAGES,
    SYNC_BATCH_CONCURRENCY, StudyEngine, now_ms,
};

enum BatchSelected {
    Ctrl(Result<crate::command::EngineMsg, crossbeam_channel::RecvError>),
    Timeout,
    Reply(usize, Result<ApiReply, crossbeam_channel::RecvError>),
    None,
}

type BatchResult = (usize, Result<Value, ApiError>);

impl StudyEngine {
    fn register_api_call(&mut self, url: &str) -> (u64, Receiver<ApiReply>, bool) {
        let id = self.api_seq;
        self.api_seq = self.api_seq.saturating_add(1);
        let (tx, rx) = unbounded::<ApiReply>();
        if let Ok(mut pending) = self.shared.pending_api.lock() {
            pending.insert(id, tx);
        }
        let sent = self
            .ui_tx
            .try_send(UiWakeup::WebViewCmd(WebViewCmd::ApiRequest {
                id,
                url: url.to_string(),
            }))
            .is_ok();
        (id, rx, sent)
    }

    fn unregister_api_call(&self, id: u64) {
        if let Ok(mut pending) = self.shared.pending_api.lock() {
            pending.remove(&id);
        }
    }

    fn reply_to_result(reply: ApiReply) -> Result<Value, ApiError> {
        match reply {
            ApiReply::Ok(value) => Ok(value),
            ApiReply::Err { kind, message } => Err(match kind.as_str() {
                "auth" => ApiError::Auth(message),
                "timeout" => ApiError::Timeout(message),
                _ => ApiError::Network(message),
            }),
        }
    }

    /// Issue a single API request while continuing to service non-reentrant
    /// bridge/UI/shutdown messages on `self.rx` via `select!`.
    pub(crate) fn api_get_json(&mut self, url: &str) -> Result<Value, ApiError> {
        let (id, rx, send_ok) = self.register_api_call(url);
        if !send_ok {
            self.unregister_api_call(id);
            return Err(ApiError::Network("界面不可用".to_string()));
        }

        let deadline = Instant::now() + API_TIMEOUT;
        let timeout_rx = crossbeam_channel::at(deadline);
        let prev_wait = self.in_api_wait;
        self.in_api_wait = true;
        let result = loop {
            if self.shutting_down {
                break Err(ApiError::Network("应用正在退出".to_string()));
            }
            select! {
                recv(rx) -> msg => {
                    break match msg {
                        Ok(reply) => Self::reply_to_result(reply),
                        Err(_) => Err(ApiError::Timeout("请求通道已断开".to_string())),
                    };
                }
                recv(self.rx) -> msg => {
                    if let Ok(engine_msg) = msg {
                        self.handle_message(engine_msg, true);
                    } else {
                        self.shutting_down = true;
                        break Err(ApiError::Network("调度通道已关闭".to_string()));
                    }
                }
                recv(timeout_rx) -> _ => {
                    break Err(ApiError::Timeout("请求超时（桌面端）".to_string()));
                }
            }
        };
        self.in_api_wait = prev_wait;
        self.unregister_api_call(id);
        result
    }

    /// Fetch multiple URLs concurrently up to `concurrency` in flight while
    /// servicing read-only bridge queries and pause/shutdown messages.
    pub(crate) fn api_fetch_batch(
        &mut self,
        urls: &[String],
        concurrency: usize,
    ) -> Vec<Result<Value, ApiError>> {
        let count = urls.len();
        if count == 0 {
            return Vec::new();
        }
        let max_inflight = concurrency.max(1);
        let mut results: Vec<Option<Result<Value, ApiError>>> = (0..count).map(|_| None).collect();
        let (done_tx, done_rx): (Sender<BatchResult>, Receiver<BatchResult>) = unbounded();
        let mut inflight: HashMap<u64, (usize, Instant)> = HashMap::new();
        let mut pending_receivers: Vec<(u64, usize, Receiver<ApiReply>)> = Vec::new();
        let mut next_idx = 0usize;

        let prev_wait = self.in_api_wait;
        self.in_api_wait = true;

        let mut finished = 0usize;
        while finished < count && !self.shutting_down {
            while inflight.len() < max_inflight && next_idx < count {
                let Some(url) = urls.get(next_idx) else {
                    break;
                };
                let (id, rx, ok) = self.register_api_call(url);
                if ok {
                    inflight.insert(id, (next_idx, Instant::now() + API_TIMEOUT));
                    pending_receivers.push((id, next_idx, rx));
                } else {
                    self.unregister_api_call(id);
                    if let Some(slot) = results.get_mut(next_idx) {
                        *slot = Some(Err(ApiError::Network("界面不可用".to_string())));
                    }
                    finished += 1;
                }
                next_idx += 1;
            }
            if finished >= count {
                break;
            }

            // Reap any already-ready replies or timeouts without busy spinning.
            let now = Instant::now();
            let mut progressed = false;
            pending_receivers.retain(|(id, idx, rx)| match rx.try_recv() {
                Ok(reply) => {
                    let _ = done_tx.send((*idx, Self::reply_to_result(reply)));
                    inflight.remove(id);
                    self.unregister_api_call(*id);
                    progressed = true;
                    false
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    let _ =
                        done_tx.send((*idx, Err(ApiError::Timeout("请求通道已断开".to_string()))));
                    inflight.remove(id);
                    self.unregister_api_call(*id);
                    progressed = true;
                    false
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {
                    let expired = inflight.get(id).is_some_and(|(_, due)| now >= *due);
                    if expired {
                        let _ = done_tx.send((
                            *idx,
                            Err(ApiError::Timeout("请求超时（桌面端）".to_string())),
                        ));
                        inflight.remove(id);
                        self.unregister_api_call(*id);
                        progressed = true;
                        false
                    } else {
                        true
                    }
                }
            });

            while let Ok((idx, res)) = done_rx.try_recv() {
                if let Some(slot) = results.get_mut(idx) {
                    *slot = Some(res);
                }
                finished += 1;
            }
            if progressed || finished >= count {
                continue;
            }

            // Block until any API reply arrives, a control message arrives, or the earliest timeout expires.
            let earliest_due = inflight.values().map(|(_, due)| *due).min();
            let timeout_rx = earliest_due.map(crossbeam_channel::at);
            let selected = {
                let mut sel = Select::new();
                let ctrl_idx = sel.recv(&self.rx);
                let timeout_idx = timeout_rx.as_ref().map(|rx| sel.recv(rx));
                let mut rx_indices: Vec<usize> = Vec::with_capacity(pending_receivers.len());
                for (_, _, rx) in &pending_receivers {
                    rx_indices.push(sel.recv(rx));
                }
                let oper = sel.select();
                let op_idx = oper.index();
                if op_idx == ctrl_idx {
                    BatchSelected::Ctrl(oper.recv(&self.rx))
                } else if timeout_idx == Some(op_idx) {
                    if let Some(rx) = timeout_rx.as_ref() {
                        let _ = oper.recv(rx);
                    }
                    BatchSelected::Timeout
                } else if let Some(pos) = rx_indices.iter().position(|&i| i == op_idx)
                    && let Some((_, _, rx)) = pending_receivers.get(pos)
                {
                    BatchSelected::Reply(pos, oper.recv(rx))
                } else {
                    BatchSelected::None
                }
            };
            match selected {
                BatchSelected::Ctrl(Ok(engine_msg)) => self.handle_message(engine_msg, true),
                BatchSelected::Ctrl(Err(_)) => {
                    self.shutting_down = true;
                    break;
                }
                BatchSelected::Reply(pos, recv_res) => {
                    if let Some((id, idx)) =
                        pending_receivers.get(pos).map(|(id, idx, _)| (*id, *idx))
                    {
                        let res = match recv_res {
                            Ok(reply) => Self::reply_to_result(reply),
                            Err(_) => Err(ApiError::Timeout("请求通道已断开".to_string())),
                        };
                        let _ = done_tx.send((idx, res));
                        inflight.remove(&id);
                        self.unregister_api_call(id);
                        pending_receivers.swap_remove(pos);
                    }
                }
                BatchSelected::Timeout | BatchSelected::None => {}
            }
        }

        for (id, _, _) in pending_receivers {
            self.unregister_api_call(id);
        }
        self.in_api_wait = prev_wait;

        results
            .into_iter()
            .map(|item| item.unwrap_or_else(|| Err(ApiError::Network("请求已取消".to_string()))))
            .collect()
    }

    pub(crate) fn api_or_auth(&mut self, url: &str) -> Result<Value, String> {
        match self.api_get_json(url) {
            Ok(value) => Ok(value),
            Err(ApiError::Auth(message)) => {
                self.suspect_auth_lost(&message);
                Err(message)
            }
            Err(err) => Err(err.message().to_string()),
        }
    }

    pub(crate) fn api_opt(&mut self, url: &str) -> Result<Option<Value>, String> {
        match self.api_get_json(url) {
            Ok(value) => Ok(Some(value)),
            Err(ApiError::Auth(message)) => {
                self.suspect_auth_lost(&message);
                Err(message)
            }
            Err(_) => Ok(None),
        }
    }

    pub(crate) fn refresh_online_status(&mut self, reason: &str) {
        if self.login != LoginState::LoggedIn {
            return;
        }
        self.last_online_refresh_at = Some(Instant::now());
        let url = build_my_lately_api_url(&self.config);
        match self.api_get_json(&url) {
            Ok(raw) => match parse_study_record(&raw) {
                Ok(record) => {
                    let half_sec = Decimal::new(5, 1);
                    let profile_changed = self.snapshot.as_ref().is_some_and(|snapshot| {
                        snapshot.profile.total_credit != record.credit
                            || (snapshot.profile.total_duration_sec - record.total_duration_sec)
                                .abs()
                                > half_sec
                            || (snapshot.profile.today_duration_sec - record.today_duration_sec)
                                .abs()
                                > half_sec
                    });
                    if let Some(snapshot) = self.snapshot.as_mut() {
                        let mut profile = (*snapshot.profile).clone();
                        profile.total_credit = record.credit;
                        profile.total_duration_sec = record.total_duration_sec;
                        profile.today_duration_sec = record.today_duration_sec;
                        snapshot.profile = Arc::new(profile);
                    }
                    if reason != "定时任务" || profile_changed {
                        self.log_info("background", &format!("在线状态刷新成功（{reason}）"));
                    }
                    self.dirty = true;
                }
                Err(err) => {
                    self.log_warn(
                        "background",
                        &format!("在线状态刷新失败（{reason}）：{err}"),
                    );
                }
            },
            Err(ApiError::Auth(message)) => {
                self.suspect_auth_lost(&format!("在线状态刷新失败（{reason}）：{message}"));
            }
            Err(err) => {
                self.log_warn(
                    "background",
                    &format!("在线状态刷新失败（{reason}）：{}", err.message()),
                );
            }
        }
    }

    pub(crate) fn full_sync(&mut self) -> Result<(), String> {
        if self.login != LoginState::LoggedIn {
            return Err("尚未登录，请先扫码登录企业微信账号".to_string());
        }
        if self.syncing {
            return Err("正在同步中".to_string());
        }
        self.syncing = true;
        self.dirty = true;
        self.publish();
        let result = self.full_sync_inner();
        self.syncing = false;
        self.dirty = true;
        match result {
            Ok(snapshot) => {
                let course_count = snapshot.courses.len();
                let learnable = snapshot.catalog.learnable_count;
                let remaining = round_one_decimal(snapshot.catalog.obtainable_credit);
                self.snapshot = Some(snapshot);
                let now = Instant::now();
                self.last_dashboard_refresh_at = Some(now);
                self.last_online_refresh_at = Some(now);
                self.last_delta_refresh_at = Some(now);
                self.last_course_check_at = Some(now);
                self.send_set_config();
                self.log_info(
                    "background",
                    &format!(
                        "学习数据同步完成：{course_count} 门课程，可学 {learnable} 门，待学 {remaining} 学分"
                    ),
                );
                Ok(())
            }
            Err(message) => {
                if self.login == LoginState::LoggedIn {
                    self.log_warn("background", &format!("学习数据同步失败：{message}"));
                }
                Err(message)
            }
        }
    }

    fn full_sync_inner(&mut self) -> Result<LearningSnapshot, String> {
        let config = self.config.clone();

        let record_raw = self.api_or_auth(&build_my_lately_api_url(&config))?;
        let study_record = parse_study_record(&record_raw).map_err(|err| err.to_string())?;
        let person_card = self
            .api_opt(&build_my_card_api_url(&config))?
            .and_then(|raw| parse_person_card(&raw).ok());

        let mut history_items: Vec<RawHistoryItem> = Vec::new();
        {
            let first_raw =
                self.api_or_auth(&build_history_api_url(&config, 1, HISTORY_PAGE_SIZE))?;
            let first = parse_history_page(&first_raw).map_err(|err| err.to_string())?;
            let total = first.total_pages.min(MAX_HISTORY_PAGES);
            history_items.extend(first.items);
            for page in 2..=total {
                let raw =
                    self.api_or_auth(&build_history_api_url(&config, page, HISTORY_PAGE_SIZE))?;
                let parsed = parse_history_page(&raw).map_err(|err| err.to_string())?;
                history_items.extend(parsed.items);
            }
        }

        let mut duration_items: Vec<RawDurationSourceItem> = Vec::new();
        {
            let first_raw = self.api_or_auth(&build_duration_source_api_url(
                &config,
                1,
                HISTORY_PAGE_SIZE,
            ))?;
            let first = parse_duration_source_page(&first_raw).map_err(|err| err.to_string())?;
            let total = first.total_pages.min(MAX_HISTORY_PAGES);
            duration_items.extend(first.items);
            for page in 2..=total {
                let raw = self.api_or_auth(&build_duration_source_api_url(
                    &config,
                    page,
                    HISTORY_PAGE_SIZE,
                ))?;
                let parsed = parse_duration_source_page(&raw).map_err(|err| err.to_string())?;
                duration_items.extend(parsed.items);
            }
        }

        let catalog_first: Option<RawStudyPlanCatalogPage> = self
            .api_opt(&build_catalog_api_url(&config, 1, 50, 1, ""))?
            .and_then(|raw| parse_catalog_page(&raw).ok());

        let mut integration_items: Vec<RawIntegrationDetailItem> = Vec::new();
        if study_record.user_id > 0
            && let Some(first_raw) = self.api_opt(&build_integration_details_api_url(
                &config,
                study_record.user_id,
                1,
                HISTORY_PAGE_SIZE,
            ))?
            && let Ok(first) = parse_integration_details_page(&first_raw)
        {
            let total = first.total_pages.min(MAX_HISTORY_PAGES);
            integration_items.extend(first.items);
            for page in 2..=total {
                let Ok(Some(raw)) = self.api_opt(&build_integration_details_api_url(
                    &config,
                    study_record.user_id,
                    page,
                    HISTORY_PAGE_SIZE,
                )) else {
                    break;
                };
                match parse_integration_details_page(&raw) {
                    Ok(parsed) => integration_items.extend(parsed.items),
                    Err(_) => break,
                }
            }
        }

        let mut catalog_credit_map: HashMap<i64, Decimal> = HashMap::new();
        let mut catalog_plan_map: HashMap<i64, RawCatalogPlanItem> = HashMap::new();
        if let Some(first) = &catalog_first {
            for plan in &first.items {
                catalog_credit_map.insert(plan.study_plan_id, plan.credit);
                catalog_plan_map.insert(plan.study_plan_id, plan.clone());
            }
        }
        let mut refs = merge_history_refs(
            &history_items,
            &duration_items,
            &integration_items,
            &catalog_credit_map,
        );
        for reference in &mut refs {
            if reference.course_id == 0
                && let Some(plan) = catalog_plan_map.get(&reference.study_plan_id)
            {
                reference.course_id = plan.course_id;
            }
        }

        // Batch fetch course details and needed plan details with bounded concurrency.
        let mut detail_urls: Vec<String> = Vec::new();
        let mut course_url_idx: Vec<Option<usize>> = Vec::with_capacity(refs.len());
        let mut plan_url_idx: Vec<Option<usize>> = Vec::with_capacity(refs.len());
        for reference in &refs {
            let can_fetch_course = reference.course_id > 0;
            let needs_plan_detail = can_fetch_course
                && (!reference.is_finish
                    || reference.known_max_credit.is_none()
                    || reference.course_type == CourseKind::Compulsory);
            if can_fetch_course {
                course_url_idx.push(Some(detail_urls.len()));
                detail_urls.push(build_course_detail_api_url(
                    &config,
                    reference.course_id,
                    reference.study_plan_id,
                ));
            } else {
                course_url_idx.push(None);
            }
            if needs_plan_detail {
                plan_url_idx.push(Some(detail_urls.len()));
                detail_urls.push(build_study_plan_detail_api_url(
                    &config,
                    reference.course_id,
                    reference.study_plan_id,
                ));
            } else {
                plan_url_idx.push(None);
            }
        }

        let fetched = self.api_fetch_batch(&detail_urls, SYNC_BATCH_CONCURRENCY);
        for item in &fetched {
            if let Err(ApiError::Auth(message)) = item {
                self.suspect_auth_lost(message);
                return Err(message.clone());
            }
        }

        let mut courses: Vec<CourseProgressItem> = Vec::with_capacity(refs.len());
        for (i, reference) in refs.iter().enumerate() {
            let course_detail: Option<RawCourseDetail> = course_url_idx
                .get(i)
                .copied()
                .flatten()
                .and_then(|url_i| fetched.get(url_i))
                .and_then(|res| res.as_ref().ok())
                .and_then(|raw| parse_course_detail(raw).ok());
            let plan_detail: Option<RawStudyPlanDetail> = plan_url_idx
                .get(i)
                .copied()
                .flatten()
                .and_then(|url_i| fetched.get(url_i))
                .and_then(|res| res.as_ref().ok())
                .and_then(|raw| parse_study_plan_detail(raw).ok());
            courses.push(build_course_progress_item(&BuildCourseProgressInput {
                config: &config,
                reference,
                course_detail: course_detail.as_ref(),
                plan_detail: plan_detail.as_ref(),
            }));
        }

        let mut catalog_items: Vec<CatalogCourseItem> = Vec::new();
        if let Some(first) = catalog_first {
            let total = first.total_pages.min(MAX_CATALOG_PAGES);
            let mut by_id: HashMap<i64, usize> = HashMap::new();
            for plan in &first.items {
                push_catalog_plan(&config, plan, &mut catalog_items, &mut by_id);
            }
            for page in 2..=total {
                let Ok(Some(raw)) = self.api_opt(&build_catalog_api_url(&config, page, 50, 1, ""))
                else {
                    break;
                };
                match parse_catalog_page(&raw) {
                    Ok(parsed) => {
                        for plan in &parsed.items {
                            push_catalog_plan(&config, plan, &mut catalog_items, &mut by_id);
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        let history_by_plan: HashMap<i64, &CourseProgressItem> = courses
            .iter()
            .map(|course| (course.study_plan_id, course))
            .collect();
        let catalog = summarize_catalog(&catalog_items, &history_by_plan);
        let profile = Arc::new(resolve_learner_profile(&study_record, person_card.as_ref()));
        Ok(LearningSnapshot {
            profile,
            courses: Arc::from(courses),
            catalog,
            synced_at: now_ms(),
            config,
        })
    }

    pub(crate) fn delta_refresh(&mut self) {
        self.last_delta_refresh_at = Some(Instant::now());
        if self.login != LoginState::LoggedIn || self.syncing {
            return;
        }
        let Some(cached) = self.snapshot.as_ref() else {
            let _ = self.full_sync();
            return;
        };
        let target = match &self.current_target {
            Some(target) => Some((target.course_id, target.study_plan_id)),
            None => cached
                .courses
                .iter()
                .find(|course| course.status != CourseStatus::Completed)
                .map(|course| (course.course_id, course.study_plan_id)),
        };
        let Some((target_course_id, target_plan_id)) = target else {
            return;
        };
        let existing_idx = cached.courses.iter().position(|course| {
            course.study_plan_id == target_plan_id
                || (target_course_id > 0 && course.course_id == target_course_id)
        });
        let Some(existing_idx) = existing_idx else {
            let _ = self.full_sync();
            return;
        };
        let Some(existing) = cached.courses.get(existing_idx).cloned() else {
            return;
        };
        let prev_department = Arc::clone(&cached.profile.department);
        let prev_avatar = cached.profile.avatar_url.clone();
        let prev_total_credit = cached.profile.total_credit;

        let effective_course_id = if target_course_id > 0 {
            target_course_id
        } else {
            existing.course_id
        };
        if effective_course_id <= 0 {
            let _ = self.full_sync();
            return;
        }

        let record_url = build_my_lately_api_url(&self.config);
        let detail_url =
            build_course_detail_api_url(&self.config, effective_course_id, existing.study_plan_id);
        let mut responses = self.api_fetch_batch(&[record_url, detail_url], 2);
        let detail_res = responses.pop();
        let record_res = responses.pop();

        let record_raw = match record_res {
            Some(Ok(value)) => value,
            Some(Err(ApiError::Auth(message))) => {
                self.suspect_auth_lost(&message);
                return;
            }
            _ => return,
        };
        let detail_raw = match detail_res {
            Some(Ok(value)) => value,
            Some(Err(ApiError::Auth(message))) => {
                self.suspect_auth_lost(&message);
                return;
            }
            _ => return,
        };
        let Ok(record) = parse_study_record(&record_raw) else {
            return;
        };
        let Ok(course_detail) = parse_course_detail(&detail_raw) else {
            return;
        };

        let mut profile = resolve_learner_profile(&record, None);
        if profile.department.is_empty() {
            profile.department = prev_department;
        }
        if profile.avatar_url.is_none() {
            profile.avatar_url = prev_avatar;
        }
        let reference = MergedCourseRef {
            study_plan_id: existing.study_plan_id,
            course_id: if course_detail.id > 0 {
                course_detail.id
            } else {
                existing.course_id
            },
            name: existing.name.to_string(),
            cover_img_url: existing.cover_url.to_string(),
            course_type: existing.course_type,
            total_num: i64::try_from(existing.total_sections).unwrap_or(i64::MAX),
            finish_num: Some(i64::try_from(existing.completed_sections).unwrap_or(i64::MAX)),
            is_finish: existing.status == CourseStatus::Completed,
            last_studied_date: existing.last_studied_date.clone(),
            watched_duration_from_history_sec: existing.watched_duration_sec,
            earned_credit: existing.earned_credit,
            known_max_credit: Some(existing.max_credit),
        };
        let mut updated = build_course_progress_item(&BuildCourseProgressInput {
            config: &self.config,
            reference: &reference,
            course_detail: Some(&course_detail),
            plan_detail: None,
        });
        let progressed = updated.watched_duration_sec > existing.watched_duration_sec
            || updated.completed_sections > existing.completed_sections;
        updated.course_type = existing.course_type;
        updated.earned_credit = existing.earned_credit;
        updated.max_credit = existing.max_credit;
        updated.deadline.clone_from(&existing.deadline);
        updated.last_studied_date = if progressed {
            Some(Arc::from(Local::now().format("%Y-%m-%d").to_string()))
        } else {
            existing.last_studied_date
        };

        if (existing.status != CourseStatus::Completed && updated.status == CourseStatus::Completed)
            || profile.total_credit != prev_total_credit
        {
            let _ = self.full_sync();
            return;
        }

        let Some(cached) = self.snapshot.as_ref() else {
            return;
        };
        let mut next_courses: Vec<CourseProgressItem> = cached.courses.iter().cloned().collect();
        if let Some(slot) = next_courses.get_mut(existing_idx) {
            *slot = updated;
        }
        let catalog = reconcile_catalog_with_courses(&cached.catalog, &next_courses);
        self.snapshot = Some(LearningSnapshot {
            profile: Arc::new(profile),
            courses: Arc::from(next_courses),
            catalog,
            synced_at: now_ms(),
            config: self.config.clone(),
        });
        self.last_dashboard_refresh_at = Some(Instant::now());
        self.dirty = true;
    }
}

fn push_catalog_plan(
    config: &SchoolConfig,
    plan: &RawCatalogPlanItem,
    items: &mut Vec<CatalogCourseItem>,
    by_id: &mut HashMap<i64, usize>,
) {
    let item = CatalogCourseItem {
        study_plan_id: plan.study_plan_id,
        course_id: plan.course_id,
        name: Arc::from(plan.name.as_str()),
        cover_url: Arc::from(resolve_cover_image_url(&plan.cover_img_url)),
        course_type: if plan.kind == 1 {
            CourseKind::Compulsory
        } else {
            CourseKind::Public
        },
        total_sections: plan.period,
        max_credit: plan.credit,
        learners_count: plan.compulsory_num,
        detail_url: Arc::from(build_course_detail_page_url(
            config,
            plan.course_id,
            plan.study_plan_id,
        )),
        history_status: None,
        earned_credit: Decimal::ZERO,
    };
    if let Some(&idx) = by_id.get(&plan.study_plan_id)
        && let Some(slot) = items.get_mut(idx)
    {
        *slot = item;
    } else {
        by_id.insert(plan.study_plan_id, items.len());
        items.push(item);
    }
}
