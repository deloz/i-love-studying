use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::unbounded;
use ils_domain::SchoolConfig;
use ils_domain::model::{
    CatalogAggregate, CoursewareRoute, LearnerProfile, LearningSnapshot, LoginState, RunStatus,
    UiSnapshot,
};
use ils_domain::scheduler_policy::LearningRunTarget;
use ils_domain::urls::{build_courseware_play_url, parse_courseware_route};
use ils_storage::{AppPaths, LogStore};
use serde_json::json;

use super::*;
use crate::command::{ApiReply, BridgeReply, EngineMsg, SharedState, UiWakeup, WebViewCmd};

fn test_paths(tag: &str) -> AppPaths {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "ils-engine-test-{}-{tag}-{nanos}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    AppPaths {
        config_dir: dir.clone(),
        config_file: dir.join("config.json"),
        data_dir: dir.clone(),
        state_dir: dir.clone(),
        log_dir: dir.join("logs"),
        session_vault_file: dir.join("session_cookies.dat"),
        webview_data: Some(dir.join("webview2")),
    }
}

fn api_reply_for(url: &str) -> ApiReply {
    let path =
        url::Url::parse(url).map_or_else(|_| String::new(), |parsed| parsed.path().to_string());
    let body = match path.as_str() {
        "/microinstitute/study_plan/my_lately" => json!({
            "success": true,
            "study_record": {"user_id": 0, "user_name": "tester", "credit": 5, "total_duration": 3600, "study_duration": 60}
        }),
        "/contacts/person/my-card" => json!({
            "success": true,
            "person": {"open_user_id": "tester", "name": "测试员", "company_name": "公司", "depart_name": "部门"}
        }),
        "/microinstitute/user-study/my_history" => json!({
            "success": true,
            "total_pages": 1,
            "user_study_new": [
                {"study_plan_id": 1001, "course_id": 2001, "name": "手动课程", "type": 2, "total_num": 1, "finish_num": 1, "is_finish": true},
                {"study_plan_id": 1002, "course_id": 2002, "name": "下一门课程", "type": 2, "total_num": 1, "finish_num": 0, "is_finish": false}
            ]
        }),
        "/microinstitute/user-study/duration_source" => json!({
            "success": true, "total_pages": 1, "mix_details": []
        }),
        "/microinstitute/study_plan" => json!({
            "success": true, "total_pages": 1, "study_plans": []
        }),
        "/microinstitute/course/2001" => json!({
            "success": true,
            "course": {
                "id": 2001, "plan_id": 1001, "name": "手动课程", "period": 1, "duration": 120,
                "chapters": [{"id": 3001, "title": "第一章", "coursewares": [
                    {"id": 4001, "chapter_id": 3001, "title": "03.mp4", "type": 3, "duration": 120, "study_duration": 120, "finish": true}
                ]}]
            }
        }),
        "/microinstitute/course/2002" => json!({
            "success": true,
            "course": {
                "id": 2002, "plan_id": 1002, "name": "下一门课程", "period": 1, "duration": 120,
                "chapters": [{"id": 3002, "title": "第一章", "coursewares": [
                    {"id": 4002, "chapter_id": 3002, "title": "01.mp4", "type": 3, "duration": 120, "study_duration": 0, "finish": false}
                ]}]
            }
        }),
        "/microinstitute/study_plan/2001/1001" => json!({
            "success": true,
            "study_plan": {"id": 1001, "course_id": 2001, "name": "手动课程", "credit": 5, "period": 1, "duration": 120, "type": 2}
        }),
        "/microinstitute/study_plan/2002/1002" => json!({
            "success": true,
            "study_plan": {"id": 1002, "course_id": 2002, "name": "下一门课程", "credit": 10, "period": 1, "duration": 120, "type": 2}
        }),
        other => {
            return ApiReply::Err {
                kind: "network".to_string(),
                message: format!("unexpected: {other}"),
            };
        }
    };
    ApiReply::Ok(body)
}

fn spawn_ui_responder(
    ui_rx: async_channel::Receiver<UiWakeup>,
    shared: SharedState,
    auth_mode: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> std::thread::JoinHandle<Vec<WebViewCmd>> {
    std::thread::spawn(move || {
        let mut cmds = Vec::new();
        while let Ok(msg) = ui_rx.recv_blocking() {
            if let UiWakeup::WebViewCmd(cmd) = msg {
                match cmd {
                    WebViewCmd::ApiRequest { id, url } => {
                        let reply = if auth_mode
                            .as_ref()
                            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                        {
                            ApiReply::Err {
                                kind: "auth".to_string(),
                                message: "unauthorized".to_string(),
                            }
                        } else {
                            api_reply_for(&url)
                        };
                        let _ = shared.deliver_api_reply(id, reply);
                    }
                    other => cmds.push(other),
                }
            }
        }
        cmds
    })
}

fn demo_config() -> SchoolConfig {
    SchoolConfig {
        appid: "1001".to_string(),
        corpid: "corp-demo-001".to_string(),
        course_appid: "35".to_string(),
        auto_refresh_sec: 5,
        course_check_interval_min: 15,
        auto_advance: true,
        muted_autoplay: true,
    }
}

fn build_test_engine_with_config(
    tag: &str,
    config: SchoolConfig,
    auth_fail: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> (
    StudyEngine,
    crossbeam_channel::Sender<EngineMsg>,
    std::thread::JoinHandle<Vec<WebViewCmd>>,
) {
    let paths = test_paths(tag);
    let logs = LogStore::new(paths.log_dir.clone());
    let (ui_tx, ui_rx) = async_channel::unbounded();
    let (engine_tx, engine_rx) = unbounded();
    let shared = SharedState::new(UiSnapshot::default());
    let responder = spawn_ui_responder(ui_rx, shared.clone(), auth_fail);
    let engine = StudyEngine::new(
        paths,
        config,
        logs,
        shared,
        ui_tx,
        engine_rx,
        "http://127.0.0.1:17864".to_string(),
        17864,
    );
    (engine, engine_tx, responder)
}

fn build_test_engine(
    tag: &str,
    auth_fail: Option<Arc<std::sync::atomic::AtomicBool>>,
) -> (
    StudyEngine,
    crossbeam_channel::Sender<EngineMsg>,
    std::thread::JoinHandle<Vec<WebViewCmd>>,
) {
    build_test_engine_with_config(tag, demo_config(), auth_fail)
}

#[test]
fn manual_course_completion_restores_global_rotation() {
    let (mut engine, _tx, responder) = build_test_engine("manual-completion", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;
    engine.scope = RunScope::Manual { plan_id: 1001 };
    engine.completed_count = 2;
    let manual_url = build_courseware_play_url(&engine.config, 2001, 1001, 3001, 4001);
    let Some(route) = parse_courseware_route(&manual_url) else {
        panic!("expected valid manual route");
    };
    engine.track.active_route = Some(route.clone());
    engine.current_target = Some(LearningRunTarget {
        course_id: 2001,
        study_plan_id: 1001,
        chapter_id: 3001,
        courseware_id: 4001,
        course_title: Arc::from("手动课程"),
        courseware_title: Arc::from("03.mp4"),
        url: Arc::from(manual_url),
    });

    engine.handle_course_completed(&route);

    assert_eq!(engine.scope, RunScope::Global);
    assert_eq!(engine.run_status, RunStatus::Running);
    let Some(next) = engine.current_target.as_ref() else {
        panic!("expected next target after manual course");
    };
    assert_eq!(next.course_id, 2002);
    assert_eq!(next.study_plan_id, 1002);
    assert_eq!(next.chapter_id, 3002);
    assert_eq!(next.courseware_id, 4002);
    assert!(engine.logs.entries_arc().iter().any(|entry| {
        entry.message.contains("手动学习课程已完成") && entry.message.contains("恢复全局自动轮换")
    }));

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(sent.iter().any(|msg| {
        matches!(msg, WebViewCmd::Navigate(url) if url.contains("/app/weschool/courseware/3002/4002"))
    }));
    assert!(sent.iter().any(|msg| {
        matches!(msg, WebViewCmd::Eval(script) if script.contains("\"autoPlay\":true"))
    }));
}

#[test]
fn periodic_online_refresh_logs_once_while_profile_unchanged() {
    let (mut engine, _tx, responder) = build_test_engine("online-refresh-quiet", None);
    engine.login = LoginState::LoggedIn;
    engine.snapshot = Some(LearningSnapshot {
        profile: Arc::new(LearnerProfile {
            user_id: 0,
            open_user_id: Arc::from("tester"),
            display_name: Arc::from("测试员"),
            department: Arc::from("部门"),
            avatar_url: None,
            total_credit: ils_domain::Decimal::from(5),
            total_duration_sec: ils_domain::Decimal::from(3600),
            today_duration_sec: ils_domain::Decimal::from(60),
        }),
        courses: Arc::from([]),
        catalog: CatalogAggregate::empty(),
        synced_at: 0,
        config: engine.config.clone(),
    });

    engine.refresh_online_status("定时任务");
    engine.refresh_online_status("定时任务");
    let quiet_count = engine
        .logs
        .entries_arc()
        .iter()
        .filter(|entry| entry.message.contains("在线状态刷新成功"))
        .count();
    assert_eq!(quiet_count, 0);

    engine.refresh_online_status("手动刷新");
    let manual_count = engine
        .logs
        .entries_arc()
        .iter()
        .filter(|entry| entry.message.contains("在线状态刷新成功"))
        .count();
    assert_eq!(manual_count, 1);

    drop(engine);
    let _ = responder.join();
}

#[test]
fn delta_refresh_interval_is_configurable_and_respects_heartbeat() {
    let (mut engine, _tx, responder) = build_test_engine("delta-refresh-interval", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;
    engine.scope = RunScope::Global;
    let now = Instant::now();
    engine.track.active_route = CoursewareRoute::new(2002, 1002, 3002, 4002);
    engine.last_delta_refresh_at = Some(now);

    for configured in [5_u64, 15, 30, 60] {
        engine.config.auto_refresh_sec = configured;
        assert!(!engine.next_delta_refresh_due(now + Duration::from_secs(configured - 1), true));
        assert!(engine.next_delta_refresh_due(now + Duration::from_secs(configured), true));
    }
    engine.config.auto_refresh_sec = 5;
    assert!(!engine.next_delta_refresh_due(now + Duration::from_secs(30), false));
    engine.config.auto_refresh_sec = 0;
    assert!(!engine.next_delta_refresh_due(now + Duration::from_secs(30), true));
    engine.config.auto_refresh_sec = 5;
    engine.last_delta_refresh_at = None;
    assert!(engine.next_delta_refresh_due(now, true));
    engine.run_status = RunStatus::Paused;
    assert!(!engine.next_delta_refresh_due(now, true));

    drop(engine);
    let _ = responder.join();
}

#[test]
fn two_stage_auth_verification_debounces_transient_errors() {
    let auth_fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (mut engine, _tx, responder) =
        build_test_engine("auth-debounce", Some(Arc::clone(&auth_fail)));
    engine.login = LoginState::LoggedIn;

    // Single transient auth error enters VerifyingSession instead of logging out.
    engine.suspect_auth_lost("proxy hiccup");
    assert_eq!(engine.login, LoginState::VerifyingSession);

    // Confirmation succeeds -> session stays alive.
    engine.complete_auth_verification();
    assert_eq!(engine.login, LoginState::LoggedIn);

    // Persistent auth failure -> confirmed logout and cookie vault cleared.
    auth_fail.store(true, std::sync::atomic::Ordering::Release);
    engine.suspect_auth_lost("expired token");
    assert_eq!(engine.login, LoginState::VerifyingSession);
    engine.complete_auth_verification();
    assert_eq!(engine.login, LoginState::NeedLogin);

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(
        sent.iter()
            .any(|c| matches!(c, WebViewCmd::ClearCookiesVault))
    );
}

#[test]
fn sleep_freezes_deadlines_and_wake_resets_heartbeat() {
    let (mut engine, _tx, responder) = build_test_engine("sleep-wake", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;
    engine.track.active_route = CoursewareRoute::new(1, 2, 3, 4);
    let old = Instant::now();
    engine.track.last_heartbeat_at = Some(old);
    engine.track.heartbeat_reloads = 2;

    engine.on_system_sleep();
    assert!(engine.compute_next_deadline(old).is_none());

    let wake = old + Duration::from_secs(300);
    engine.on_system_wake(wake);
    assert_eq!(engine.track.heartbeat_reloads, 0);
    assert_eq!(engine.track.last_heartbeat_at, Some(wake));
    assert!(engine.compute_next_deadline(wake).is_some());

    drop(engine);
    let _ = responder.join();
}

#[test]
fn idle_engine_without_timers_returns_no_deadline() {
    let (mut engine, _tx, responder) = build_test_engine("idle-deadline", None);
    engine.login = LoginState::NeedLogin;
    assert!(engine.compute_next_deadline(Instant::now()).is_none());

    drop(engine);
    let _ = responder.join();
}

#[test]
fn get_state_bridge_command_works_during_api_wait() {
    let (mut engine, _tx, responder) = build_test_engine("bridge-during-wait", None);
    engine.login = LoginState::LoggedIn;
    let (reply_tx, reply_rx) = unbounded();
    engine.handle_message(
        EngineMsg::BridgeCommand {
            action: "get_state".to_string(),
            params: json!({}),
            reply: reply_tx,
        },
        true,
    );
    assert!(matches!(reply_rx.try_recv(), Ok(BridgeReply::Ok(_))));

    drop(engine);
    let _ = responder.join();
}

#[test]
fn unconfigured_engine_starts_in_need_config_and_does_not_probe_or_navigate() {
    let (mut engine, _tx, responder) =
        build_test_engine_with_config("need-config-start", SchoolConfig::default(), None);
    assert_eq!(engine.login, LoginState::NeedConfig);
    assert!(engine.compute_next_deadline(Instant::now()).is_none());
    assert!(!engine.probe_login());
    engine.on_hello("https://qy.51vj.cn/app/home/school", "学院");
    engine.handle_ui_action(UiAction::ReloadHome);
    assert_eq!(engine.login, LoginState::NeedConfig);

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert_eq!(sent, []);
}

#[test]
fn completing_config_transitions_need_config_to_booting_and_navigates() {
    let (mut engine, _tx, responder) =
        build_test_engine_with_config("complete-config", SchoolConfig::default(), None);
    assert_eq!(engine.login, LoginState::NeedConfig);

    let cfg = demo_config();
    engine.handle_ui_action(UiAction::UpdateConfig(cfg.clone()));
    assert_eq!(engine.login, LoginState::Booting);
    assert!(engine.notice.is_none());
    assert_eq!(engine.config, cfg);

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(sent.iter().any(|cmd| {
        matches!(
            cmd,
            WebViewCmd::Navigate(url)
                if url.contains("corpid=corp-demo-001") && url.contains("appid=1001")
        )
    }));
}

#[test]
fn changing_corpid_clears_vault_and_restarts_login() {
    let (mut engine, _tx, responder) = build_test_engine("change-corpid", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;

    let next = SchoolConfig {
        corpid: "corp-demo-002".to_string(),
        ..demo_config()
    };
    engine.handle_ui_action(UiAction::UpdateConfig(next));
    assert_eq!(engine.login, LoginState::Booting);
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert!(engine.snapshot.is_none());

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(
        sent.iter()
            .any(|cmd| matches!(cmd, WebViewCmd::ClearCookiesVault))
    );
    assert!(sent.iter().any(|cmd| {
        matches!(cmd, WebViewCmd::Navigate(url) if url.contains("corpid=corp-demo-002"))
    }));
}

#[test]
fn reset_config_preserves_corpid_and_appid() {
    let initial = SchoolConfig {
        appid: "1001".to_string(),
        corpid: "corp-demo-001".to_string(),
        course_appid: "88".to_string(),
        auto_refresh_sec: 60,
        course_check_interval_min: 60,
        auto_advance: false,
        muted_autoplay: false,
    };
    let (mut engine, _tx, responder) =
        build_test_engine_with_config("reset-keeps-ids", initial, None);
    engine.login = LoginState::Booting;
    engine.handle_ui_action(UiAction::ResetConfig);
    assert_eq!(engine.config.appid, "1001");
    assert_eq!(engine.config.corpid, "corp-demo-001");
    assert_eq!(engine.config.course_appid, "35");
    assert_eq!(engine.config.auto_refresh_sec, 5);
    assert_eq!(engine.config.course_check_interval_min, 15);
    assert!(engine.config.auto_advance);
    assert!(engine.config.muted_autoplay);

    drop(engine);
    let _ = responder.join();
}

#[test]
fn bridge_rejects_sync_when_unconfigured_and_validates_config_patch() {
    let (mut engine, _tx, responder) =
        build_test_engine_with_config("bridge-need-config", SchoolConfig::default(), None);
    let sync_res = engine.handle_bridge_command("sync", &json!({}));
    assert_eq!(
        sync_res.as_ref().err().map(|(code, _)| code.as_str()),
        Some("config_required")
    );
    let run_res = engine.handle_bridge_command("start_learning_run", &json!({}));
    assert_eq!(
        run_res.as_ref().err().map(|(code, _)| code.as_str()),
        Some("config_required")
    );
    let bad_patch = engine.handle_bridge_command(
        "update_settings",
        &json!({ "config": { "corpid": "   ", "appid": "1001" } }),
    );
    assert_eq!(
        bad_patch.as_ref().err().map(|(code, _)| code.as_str()),
        Some("invalid_params")
    );
    let ok_patch = engine.handle_bridge_command(
        "update_settings",
        &json!({ "config": { "corpid": "corp-demo-001", "appid": "1001" } }),
    );
    assert!(ok_patch.is_ok());
    assert_eq!(engine.login, LoginState::Booting);

    drop(engine);
    let _ = responder.join();
}

fn spawn_custom_responder<F>(
    ui_rx: async_channel::Receiver<UiWakeup>,
    shared: SharedState,
    handler: F,
) -> std::thread::JoinHandle<Vec<WebViewCmd>>
where
    F: Fn(&str) -> ApiReply + Send + 'static,
{
    std::thread::spawn(move || {
        let mut cmds = Vec::new();
        while let Ok(msg) = ui_rx.recv_blocking() {
            if let UiWakeup::WebViewCmd(cmd) = msg {
                match cmd {
                    WebViewCmd::ApiRequest { id, url } => {
                        let _ = shared.deliver_api_reply(id, handler(&url));
                    }
                    other => cmds.push(other),
                }
            }
        }
        cmds
    })
}

fn build_custom_test_engine<F>(
    tag: &str,
    config: SchoolConfig,
    handler: F,
) -> (
    StudyEngine,
    crossbeam_channel::Sender<EngineMsg>,
    std::thread::JoinHandle<Vec<WebViewCmd>>,
)
where
    F: Fn(&str) -> ApiReply + Send + 'static,
{
    let paths = test_paths(tag);
    let logs = LogStore::new(paths.log_dir.clone());
    let (ui_tx, ui_rx) = async_channel::unbounded();
    let (engine_tx, engine_rx) = unbounded();
    let shared = SharedState::new(UiSnapshot::default());
    let responder = spawn_custom_responder(ui_rx, shared.clone(), handler);
    let engine = StudyEngine::new(
        paths,
        config,
        logs,
        shared,
        ui_tx,
        engine_rx,
        "http://127.0.0.1:17864".to_string(),
        17864,
    );
    (engine, engine_tx, responder)
}

#[test]
fn login_auto_starts_when_auto_watch_enabled_and_stays_idle_when_disabled() {
    let (mut engine, _tx, responder) = build_test_engine("login-auto-start-on", None);
    assert!(engine.probe_login());
    assert_eq!(engine.login, LoginState::LoggedIn);
    assert_eq!(engine.run_status, RunStatus::Running);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1002)
    );
    drop(engine);
    let _ = responder.join();

    let disabled = SchoolConfig {
        course_check_interval_min: 0,
        ..demo_config()
    };
    let (mut engine_off, _tx_off, responder_off) =
        build_test_engine_with_config("login-auto-start-off", disabled, None);
    assert!(engine_off.probe_login());
    assert_eq!(engine_off.login, LoginState::LoggedIn);
    assert_eq!(engine_off.run_status, RunStatus::Idle);
    assert!(engine_off.current_target.is_none());
    drop(engine_off);
    let _ = responder_off.join();
}

#[test]
fn completed_auto_watch_checks_on_deadline_and_starts_new_course() {
    let phase = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let phase_cb = Arc::clone(&phase);
    let (mut engine, _tx, responder) = build_custom_test_engine(
        "completed-auto-watch",
        demo_config(),
        move |url| {
            let path = url::Url::parse(url)
                .map_or_else(|_| String::new(), |parsed| parsed.path().to_string());
            let has_new = phase_cb.load(std::sync::atomic::Ordering::Acquire) > 0;
            let body = match path.as_str() {
                "/microinstitute/study_plan/my_lately" => json!({
                    "success": true,
                    "study_record": {"user_id": 0, "user_name": "tester", "credit": 5, "total_duration": 3600, "study_duration": 60}
                }),
                "/contacts/person/my-card" => json!({
                    "success": true,
                    "person": {"open_user_id": "tester", "name": "测试员", "company_name": "公司", "depart_name": "部门"}
                }),
                "/microinstitute/user-study/my_history" => json!({
                    "success": true,
                    "total_pages": 1,
                    "user_study_new": [
                        {"study_plan_id": 1001, "course_id": 2001, "name": "已完成课程", "type": 2, "total_num": 1, "finish_num": 1, "is_finish": true}
                    ]
                }),
                "/microinstitute/user-study/duration_source" => json!({
                    "success": true, "total_pages": 1, "mix_details": []
                }),
                "/microinstitute/study_plan" => json!({
                    "success": true,
                    "total_pages": 1,
                    "study_plans": if has_new {
                        vec![json!({"id": 1009, "course_id": 2009, "name": "新上线课程", "period": 1, "credit": 8, "compulsory_num": 1, "type": 2, "cover_img_url": ""})]
                    } else {
                        vec![]
                    }
                }),
                "/microinstitute/course/2001" => json!({
                    "success": true,
                    "course": {
                        "id": 2001, "plan_id": 1001, "name": "已完成课程", "period": 1, "duration": 120,
                        "chapters": [{"id": 3001, "title": "第一章", "coursewares": [
                            {"id": 4001, "chapter_id": 3001, "title": "01.mp4", "type": 3, "duration": 120, "study_duration": 120, "finish": true}
                        ]}]
                    }
                }),
                "/microinstitute/course/2009" => json!({
                    "success": true,
                    "course": {
                        "id": 2009, "plan_id": 1009, "name": "新上线课程", "period": 1, "duration": 120,
                        "chapters": [{"id": 3009, "title": "第一章", "coursewares": [
                            {"id": 4009, "chapter_id": 3009, "title": "01.mp4", "type": 3, "duration": 120, "study_duration": 0, "finish": false}
                        ]}]
                    }
                }),
                other => {
                    return ApiReply::Err {
                        kind: "network".to_string(),
                        message: format!("unexpected: {other}"),
                    };
                }
            };
            ApiReply::Ok(body)
        },
    );

    assert!(engine.probe_login());
    assert_eq!(engine.run_status, RunStatus::Completed);
    assert!(engine.is_auto_watch_active());

    let now = Instant::now();
    // Before 15 minutes have elapsed, on_tick does not trigger a new-course check.
    phase.store(1, std::sync::atomic::Ordering::Release);
    engine.last_course_check_at = Some(now);
    engine.last_online_refresh_at = Some(now);
    engine.last_delta_refresh_at = Some(now);
    engine.last_cookie_snapshot_at = Some(now);
    engine.on_tick(now + Duration::from_mins(14));
    assert_eq!(engine.run_status, RunStatus::Completed);

    // At 15 minutes, on_tick runs full_sync and auto-starts the new course.
    engine.on_tick(now + Duration::from_mins(15));
    assert_eq!(engine.run_status, RunStatus::Running);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1009)
    );
    assert!(!engine.is_auto_watch_active());

    drop(engine);
    let _ = responder.join();
}

#[test]
fn manual_pause_and_guard_pause_suppress_auto_watch_until_manual_start() {
    let (mut engine, _tx, responder) = build_test_engine("pause-isolation", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Completed;
    let now = Instant::now();
    engine.last_course_check_at = Some(now);
    assert!(engine.is_auto_watch_active());

    // Manual pause from Completed watching state moves to Paused and disables auto-watch.
    engine.pause_learning_run("已手动暂停自动轮换", true, PauseReason::Manual);
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Manual));
    assert!(!engine.is_auto_watch_active());
    assert!(engine.compute_course_check_deadline(now).is_none());

    // Wake probe must not auto-start while manually paused.
    engine.last_course_check_at = None;
    engine.handle_wake_probe();
    assert_eq!(engine.run_status, RunStatus::Paused);

    // Guard pause also suppresses auto-watch.
    engine.run_status = RunStatus::Running;
    engine.pause_learning_run("遇到未完成考试", false, PauseReason::Guard);
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Guard));
    assert!(!engine.is_auto_watch_active());
    assert!(engine.compute_course_check_deadline(now).is_none());

    // Manual start clears pause_reason and resumes running.
    engine.start_learning_run();
    assert_eq!(engine.run_status, RunStatus::Running);
    assert_eq!(engine.pause_reason, None);

    drop(engine);
    let _ = responder.join();
}

#[test]
fn pause_during_in_flight_auto_check_aborts_auto_start() {
    let paths = test_paths("pause-inflight");
    let logs = LogStore::new(paths.log_dir.clone());
    let (ui_tx, ui_rx) = async_channel::unbounded();
    let (engine_tx, engine_rx) = unbounded();
    let shared = SharedState::new(UiSnapshot::default());
    let pause_tx = engine_tx;
    let paused_once = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let paused_flag = Arc::clone(&paused_once);
    let shared_cb = shared.clone();
    let responder = std::thread::spawn(move || {
        while let Ok(msg) = ui_rx.recv_blocking() {
            if let UiWakeup::WebViewCmd(WebViewCmd::ApiRequest { id, url }) = msg {
                if !paused_flag.swap(true, std::sync::atomic::Ordering::AcqRel) {
                    let _ = pause_tx.send(EngineMsg::UiAction(UiAction::PauseRun));
                }
                let _ = shared_cb.deliver_api_reply(id, api_reply_for(&url));
            }
        }
    });
    let mut engine = StudyEngine::new(
        paths,
        demo_config(),
        logs,
        shared,
        ui_tx,
        engine_rx,
        "http://127.0.0.1:17864".to_string(),
        17864,
    );
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Completed;

    engine.check_for_new_courses("定时巡检");
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Manual));
    assert!(engine.current_target.is_none());

    drop(engine);
    let _ = responder.join();
}

#[test]
fn auth_loss_and_relogin_restores_auto_watch() {
    let (mut engine, _tx, responder) = build_test_engine("auth-reset-restore", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;

    engine.confirm_auth_lost("expired");
    assert_eq!(engine.login, LoginState::NeedLogin);
    assert_eq!(engine.pause_reason, Some(PauseReason::SessionReset));
    assert!(!engine.is_auto_watch_active());

    assert!(engine.probe_login());
    assert_eq!(engine.login, LoginState::LoggedIn);
    assert_eq!(engine.pause_reason, None);
    assert_eq!(engine.run_status, RunStatus::Running);

    drop(engine);
    let _ = responder.join();
}

#[test]
fn wake_probe_triggers_course_check_with_cooldown() {
    let (mut engine, _tx, responder) = build_test_engine("wake-cooldown", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Completed;
    engine.last_course_check_at = Some(Instant::now());

    // Inside cooldown: wake probe refreshes online status only and does not start playback.
    engine.handle_wake_probe();
    assert_eq!(engine.run_status, RunStatus::Completed);

    // Past cooldown: wake probe runs full_sync and starts the available course.
    engine.last_course_check_at =
        Instant::now().checked_sub(WAKE_COURSE_CHECK_COOLDOWN + Duration::from_secs(1));
    engine.handle_wake_probe();
    assert_eq!(engine.run_status, RunStatus::Running);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1002)
    );

    drop(engine);
    let _ = responder.join();
}

#[test]
fn unplayable_catalog_course_is_skipped_and_retried_when_sections_change() {
    let sections = Arc::new(std::sync::atomic::AtomicI64::new(1));
    let sections_cb = Arc::clone(&sections);
    let (mut engine, _tx, responder) = build_custom_test_engine(
        "skip-unplayable",
        demo_config(),
        move |url| {
            let path = url::Url::parse(url)
                .map_or_else(|_| String::new(), |parsed| parsed.path().to_string());
            let sec_count = sections_cb.load(std::sync::atomic::Ordering::Acquire);
            let body = match path.as_str() {
                "/microinstitute/study_plan/my_lately" => json!({
                    "success": true,
                    "study_record": {"user_id": 0, "user_name": "tester", "credit": 0, "total_duration": 0, "study_duration": 0}
                }),
                "/contacts/person/my-card" => json!({
                    "success": true,
                    "person": {"open_user_id": "tester", "name": "测试员", "company_name": "公司", "depart_name": "部门"}
                }),
                "/microinstitute/user-study/my_history" => json!({
                    "success": true, "total_pages": 1, "user_study_new": []
                }),
                "/microinstitute/user-study/duration_source" => json!({
                    "success": true, "total_pages": 1, "mix_details": []
                }),
                "/microinstitute/study_plan" => json!({
                    "success": true,
                    "total_pages": 1,
                    "study_plans": [
                        {"id": 1010, "course_id": 2010, "name": "纯考试课程", "period": sec_count, "credit": 20, "compulsory_num": 1, "type": 2, "cover_img_url": ""},
                        {"id": 1011, "course_id": 2011, "name": "可播视频课程", "period": 1, "credit": 5, "compulsory_num": 1, "type": 2, "cover_img_url": ""}
                    ]
                }),
                "/microinstitute/course/2010" => json!({
                    "success": true,
                    "course": {
                        "id": 2010, "plan_id": 1010, "name": "纯考试课程", "period": sec_count, "duration": 0,
                        "chapters": [{"id": 3010, "title": "考试章", "coursewares": if sec_count > 1 {
                            vec![json!({"id": 4010, "chapter_id": 3010, "title": "补充视频.mp4", "type": 3, "duration": 60, "study_duration": 0, "finish": false})]
                        } else {
                            vec![json!({"id": 4010, "chapter_id": 3010, "title": "结业考试", "type": 7, "duration": 0, "study_duration": 0, "finish": false})]
                        }}]
                    }
                }),
                "/microinstitute/course/2011" => json!({
                    "success": true,
                    "course": {
                        "id": 2011, "plan_id": 1011, "name": "可播视频课程", "period": 1, "duration": 60,
                        "chapters": [{"id": 3011, "title": "第一章", "coursewares": [
                            {"id": 4011, "chapter_id": 3011, "title": "01.mp4", "type": 3, "duration": 60, "study_duration": 0, "finish": false}
                        ]}]
                    }
                }),
                other => {
                    return ApiReply::Err {
                        kind: "network".to_string(),
                        message: format!("unexpected: {other}"),
                    };
                }
            };
            ApiReply::Ok(body)
        },
    );

    assert!(engine.probe_login());
    // Exam-only course 1010 is cached as unplayable and lower-credit 1011 starts.
    assert_eq!(engine.run_status, RunStatus::Running);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1011)
    );
    assert_eq!(engine.unplayable_plans.get(&1010).copied(), Some(1));

    // When sections count increases on 1010, it is pruned and selected again.
    sections.store(2, std::sync::atomic::Ordering::Release);
    engine.run_status = RunStatus::Completed;
    engine.check_for_new_courses("定时巡检");
    assert_eq!(engine.run_status, RunStatus::Running);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1010)
    );
    assert!(!engine.unplayable_plans.contains_key(&1010));

    drop(engine);
    let _ = responder.join();
}

#[test]
fn bridge_patch_validates_course_check_interval_min() {
    let (mut engine, _tx, responder) = build_test_engine("bridge-course-check", None);
    let bad = engine.handle_bridge_command(
        "update_settings",
        &json!({ "config": { "courseCheckIntervalMin": 7 } }),
    );
    assert_eq!(
        bad.as_ref().err().map(|(code, _)| code.as_str()),
        Some("invalid_params")
    );
    let ok = engine.handle_bridge_command(
        "update_settings",
        &json!({ "config": { "courseCheckIntervalMin": 30 } }),
    );
    assert!(ok.is_ok());
    assert_eq!(engine.config.course_check_interval_min, 30);

    let state = engine.get_state_json();
    let learning_run = state.get("learningRun");
    assert!(
        learning_run
            .and_then(|run| run.get("watchingNewCourses"))
            .is_some_and(serde_json::Value::is_boolean)
    );
    assert!(
        learning_run
            .and_then(|run| run.get("nextCourseCheckAt"))
            .is_some()
    );

    drop(engine);
    let _ = responder.join();
}

#[test]
fn launch_course_enters_review_mode_for_completed_course_without_auto_advance() {
    let (mut engine, _tx, responder) = build_test_engine("launch-review-mode", None);
    engine.login = LoginState::LoggedIn;
    assert!(engine.full_sync().is_ok());

    let res = engine.launch_course(1001, None);
    assert!(res.is_ok());
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Manual));
    assert!(engine.one_shot_play);
    assert!(engine.run_message.starts_with("复习观看："));
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1001)
    );

    let url = build_courseware_play_url(&engine.config, 2001, 1001, 3001, 4001);
    let Some(route) = parse_courseware_route(&url) else {
        panic!("expected valid review route");
    };
    engine.on_hello(&url, "手动课程");
    engine.track.active_route = Some(route.clone());
    engine.handle_agent(&crate::agent_dispatch::AgentMessage::Status(Box::new(
        crate::agent_dispatch::AgentStatusPayload {
            href: url,
            title: "手动课程".to_string(),
            route: Some(crate::agent_dispatch::AgentRoutePayload {
                route_key: route.route_key.to_string(),
            }),
            percent: Some(ils_domain::Decimal::ONE_HUNDRED),
            ..Default::default()
        },
    )));
    assert!(engine.track.pending_verify_at.is_none());
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert!(engine.one_shot_play);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1001)
    );

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(sent.iter().any(|cmd| {
        matches!(cmd, WebViewCmd::Navigate(u) if u.contains("/app/weschool/courseware/3001/4001"))
    }));
    assert!(sent.iter().any(|cmd| {
        matches!(
            cmd,
            WebViewCmd::Eval(script)
                if script.contains("\"autoPlay\":false") && script.contains("\"oneShotPlay\":true")
        )
    }));
}

#[test]
fn launch_course_enters_manual_running_mode_for_unfinished_course() {
    let (mut engine, _tx, responder) = build_test_engine("launch-unfinished", None);
    engine.login = LoginState::LoggedIn;
    assert!(engine.full_sync().is_ok());

    let res = engine.launch_course(1002, None);
    assert!(res.is_ok());
    assert_eq!(engine.run_status, RunStatus::Running);
    assert_eq!(engine.scope, RunScope::Manual { plan_id: 1002 });
    assert_eq!(engine.pause_reason, None);
    assert!(!engine.one_shot_play);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1002)
    );

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(sent.iter().any(|cmd| {
        matches!(cmd, WebViewCmd::Eval(script) if script.contains("\"autoPlay\":true"))
    }));
}

#[test]
fn navigating_away_while_running_pauses_instead_of_bouncing_back() {
    let (mut engine, _tx, responder) = build_test_engine("nav-away-pauses", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;
    engine.scope = RunScope::Global;
    let url = build_courseware_play_url(&engine.config, 2002, 1002, 3002, 4002);
    let Some(route) = parse_courseware_route(&url) else {
        panic!("expected valid route");
    };
    engine.current_target = Some(LearningRunTarget {
        course_id: 2002,
        study_plan_id: 1002,
        chapter_id: 3002,
        courseware_id: 4002,
        course_title: Arc::from("下一门课程"),
        courseware_title: Arc::from("01.mp4"),
        url: Arc::from(url.as_str()),
    });
    engine.track.active_route = Some(route);

    engine.classify_location(
        "https://qy.51vj.cn/app/home/school?appid=1001&corpid=corp-demo-001",
        false,
    );

    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Manual));
    assert!(!engine.one_shot_play);
    assert!(engine.current_target.is_none());

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(
        !sent
            .iter()
            .any(|cmd| matches!(cmd, WebViewCmd::Navigate(_)))
    );
    assert!(sent.iter().any(|cmd| {
        matches!(
            cmd,
            WebViewCmd::Eval(script) if script.contains("\"pauseVideo\":false")
        )
    }));
}

#[test]
fn reload_home_pauses_run_and_does_not_bounce_back_on_hello() {
    let (mut engine, _tx, responder) = build_test_engine("reload-home-no-bounce", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;
    let url = build_courseware_play_url(&engine.config, 2002, 1002, 3002, 4002);
    engine.current_target = Some(LearningRunTarget {
        course_id: 2002,
        study_plan_id: 1002,
        chapter_id: 3002,
        courseware_id: 4002,
        course_title: Arc::from("下一门课程"),
        courseware_title: Arc::from("01.mp4"),
        url: Arc::from(url.as_str()),
    });

    engine.handle_ui_action(UiAction::ReloadHome);
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Manual));
    assert!(!engine.one_shot_play);
    assert!(engine.current_target.is_none());

    engine.on_hello(
        "https://qy.51vj.cn/app/home/school?appid=1001&corpid=corp-demo-001",
        "学院首页",
    );
    assert_eq!(engine.run_status, RunStatus::Paused);

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    let navs: Vec<&str> = sent
        .iter()
        .filter_map(|cmd| match cmd {
            WebViewCmd::Navigate(u) => Some(u.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(navs.len(), 1);
    assert!(navs.first().is_some_and(|u| u.contains("/app/home/school")));
}

#[test]
fn deferred_ui_action_during_api_wait_executes_on_drain() {
    let (mut engine, _tx, responder) = build_test_engine("deferred-launch-course", None);
    engine.login = LoginState::LoggedIn;
    assert!(engine.full_sync().is_ok());

    engine.handle_message(
        EngineMsg::UiAction(UiAction::LaunchCourse {
            study_plan_id: 1001,
            courseware_id: None,
        }),
        true,
    );
    assert_eq!(engine.pending_ui_actions.len(), 1);
    assert!(engine.current_target.is_none());

    engine.drain_deferred();
    assert!(engine.pending_ui_actions.is_empty());
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert!(engine.one_shot_play);
    assert_eq!(
        engine.current_target.as_ref().map(|t| t.study_plan_id),
        Some(1001)
    );

    drop(engine);
    let _ = responder.join();
}

#[test]
fn access_denied_event_sets_notice_and_pauses_running() {
    let (mut engine, _tx, responder) = build_test_engine("access-denied-event", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;

    engine.handle_agent(&crate::agent_dispatch::AgentMessage::Event(
        crate::agent_dispatch::AgentEventPayload {
            event: "access_denied".to_string(),
            message: Some("页面提示「无权访问」（您的信息不在微加通讯录）".to_string()),
            ..Default::default()
        },
    ));

    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Guard));
    assert!(
        engine
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("无权访问") && n.contains("appid"))
    );

    drop(engine);
    let _ = responder.join();
}

#[test]
fn login_error_page_sets_diagnostic_notice_without_probing() {
    let (mut engine, _tx, responder) = build_test_engine("login-error-page", None);
    engine.login = LoginState::WaitingQr;

    engine.on_hello("https://qy.51vj.cn/error/login_error.html", "温馨提示");

    assert_eq!(engine.login, LoginState::NeedLogin);
    assert!(
        engine
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("登录失败") && n.contains("corpid") && n.contains("appid"))
    );
    assert!(engine.last_login_probe_at.is_none());

    drop(engine);
    let _ = responder.join();
}

#[test]
fn route_stall_guard_tracks_last_percent_progress_not_route_start() {
    let (mut engine, _tx, responder) = build_test_engine("route-stall-progress", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;
    let now = Instant::now();
    let long_ago = now
        .checked_sub(ROUTE_STALL_LIMIT + Duration::from_secs(60))
        .unwrap_or(now);
    engine.track.route_started_at = Some(long_ago);
    engine.track.last_percent_progress_at = Some(now);
    engine.track.best_percent = Decimal::from(80);

    engine.tick_running(now);
    assert_eq!(engine.run_status, RunStatus::Running);

    engine.track.last_percent_progress_at = Some(long_ago);
    engine.tick_running(now);
    assert_eq!(engine.run_status, RunStatus::Paused);
    assert_eq!(engine.pause_reason, Some(PauseReason::Guard));

    drop(engine);
    let _ = responder.join();
}

#[test]
fn startup_log_includes_version_and_masked_config() {
    let paths = test_paths("startup-log-summary");
    let config = SchoolConfig {
        corpid: "wpSecretCorpId000000000000009999".to_string(),
        appid: "1003".to_string(),
        course_appid: "35".to_string(),
        ..SchoolConfig::default()
    };
    let logs = LogStore::new(paths.log_dir.clone());
    let shared = SharedState::new(UiSnapshot::default());
    let (ui_tx, _ui_rx) = async_channel::unbounded();
    let (engine_tx, engine_rx) = unbounded();
    let engine = StudyEngine::new(
        paths.clone(),
        config,
        logs,
        shared.clone(),
        ui_tx,
        engine_rx,
        "http://127.0.0.1:17863".to_string(),
        17863,
    );
    let handle = std::thread::spawn(move || engine.run());
    let _ = engine_tx.send(EngineMsg::Shutdown);
    let _ = handle.join();

    let snap = shared.snapshot.load();
    let startup_msg = snap.logs.first().map_or("", |entry| entry.message.as_ref());
    assert!(startup_msg.contains(env!("CARGO_PKG_VERSION")));
    assert!(startup_msg.contains("wpSe••••••9999"));
    assert!(startup_msg.contains("appid=1003"));
    assert!(!startup_msg.contains("wpSecretCorpId000000000000009999"));
    let _ = std::fs::remove_dir_all(&paths.config_dir);
}

#[test]
fn webview_navigation_logs_redacted_and_deduped_and_skips_logged_in_courseware() {
    let (mut engine, _tx, responder) = build_test_engine("webview-nav-logs", None);
    engine.login = LoginState::WaitingQr;

    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::Ready {
            restored_cookies: 3,
            restore_error: None,
        }),
        false,
    );
    let callback = "https://qy.51vj.cn/wechat/login?corpid=wpSecretCorpId000000000000009999&appid=1003&auth_code=TOP_SECRET";
    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::NavigationStarting {
            url: callback.to_string(),
        }),
        false,
    );
    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::PageLoadFinished {
            url: callback.to_string(),
        }),
        false,
    );
    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::PopupRedirected {
            url: "https://qy.51vj.cn/app/home/school?appid=1003&corpid=wpSecretCorpId000000000000009999".to_string(),
        }),
        false,
    );
    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::PopupBlocked {
            url: "https://evil.example/oauth?token=abc".to_string(),
        }),
        false,
    );
    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::NavigationFailed {
            url: "https://qy.51vj.cn/app/home/school?appid=1003&corpid=wpSecretCorpId000000000000009999".to_string(),
            error: "timeout".to_string(),
        }),
        false,
    );

    let messages: Vec<String> = engine
        .logs
        .entries()
        .into_iter()
        .map(|entry| entry.message.to_string())
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("已恢复 3 条登录 Cookie"))
    );
    assert_eq!(
        messages
            .iter()
            .filter(|m| m.contains("/wechat/login?"))
            .count(),
        1
    );
    assert!(
        messages
            .iter()
            .all(|m| !m.contains("wpSecretCorpId000000000000009999")
                && !m.contains("TOP_SECRET")
                && !m.contains("token=abc"))
    );

    engine.login = LoginState::LoggedIn;
    let count_before = engine.logs.entries().len();
    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::NavigationStarting {
            url: "https://qy.51vj.cn/app/weschool/courseware/1/2?courseId=9&planId=8".to_string(),
        }),
        false,
    );
    assert_eq!(engine.logs.entries().len(), count_before);

    engine.handle_message(
        EngineMsg::WebViewEvent(WebViewLifecycleEvent::NavigationStarting {
            url: "https://qy.51vj.cn/error/pcBrowserWechatLogin.html?appid=1003".to_string(),
        }),
        false,
    );
    assert_eq!(engine.logs.entries().len(), count_before + 1);

    drop(engine);
    let _ = responder.join();
}

#[test]
fn probe_login_auth_failure_logs_reason_and_deduplicates() {
    let auth_flag = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (mut engine, _tx, responder) = build_test_engine("probe-auth-log", Some(auth_flag));
    engine.login = LoginState::Booting;
    engine.page_url = Arc::from(
        "https://qy.51vj.cn/wechat/login?corpid=wpSecretCorpId000000000000009999&auth_code=SECRET",
    );

    assert!(!engine.probe_login());
    assert!(!engine.probe_login());

    let auth_logs: Vec<String> = engine
        .logs
        .entries()
        .into_iter()
        .map(|entry| entry.message.to_string())
        .filter(|m| m.contains("登录态探测未通过"))
        .collect();
    assert_eq!(auth_logs.len(), 1);
    assert!(
        auth_logs
            .first()
            .is_some_and(|m| m.contains("unauthorized") && !m.contains("SECRET"))
    );

    drop(engine);
    let _ = responder.join();
}

#[test]
fn dom_login_error_and_qr_click_and_unexpected_host_log_diagnostics() {
    let (mut engine, _tx, responder) = build_test_engine("dom-login-error", None);
    engine.login = LoginState::WaitingQr;

    engine.handle_agent(&crate::agent_dispatch::AgentMessage::Event(
        crate::agent_dispatch::AgentEventPayload {
            event: "qr_login_click".to_string(),
            label: Some("qrcode-login".to_string()),
            href: "https://qy.51vj.cn/error/pcBrowserWechatLogin.html".to_string(),
            ..Default::default()
        },
    ));
    engine.on_route("https://untrusted.example/sso?code=HIDDEN", "SSO");
    engine.handle_agent(&crate::agent_dispatch::AgentMessage::Event(
        crate::agent_dispatch::AgentEventPayload {
            event: "login_error".to_string(),
            href: "https://qy.51vj.cn/wechat/login?corpid=wpSecretCorpId000000000000009999&auth_code=HIDDEN".to_string(),
            message: Some("登录失败，请重试或联系管理员".to_string()),
            ..Default::default()
        },
    ));
    engine.handle_agent(&crate::agent_dispatch::AgentMessage::Event(
        crate::agent_dispatch::AgentEventPayload {
            event: "login_error".to_string(),
            href: "https://qy.51vj.cn/wechat/login?corpid=wpSecretCorpId000000000000009999&auth_code=HIDDEN".to_string(),
            message: Some("登录失败，请重试或联系管理员".to_string()),
            ..Default::default()
        },
    ));

    assert_eq!(engine.login, LoginState::NeedLogin);
    assert!(
        engine
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("登录失败") && n.contains("corpid") && n.contains("appid"))
    );

    let messages: Vec<String> = engine
        .logs
        .entries()
        .into_iter()
        .map(|entry| entry.message.to_string())
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("已自动触发扫码登录入口（qrcode-login）"))
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("登录过程中跳转到非预期域名") && m.contains("code=[redacted]"))
    );
    assert_eq!(
        messages
            .iter()
            .filter(|m| m.contains("页面提示=「登录失败，请重试或联系管理员」"))
            .count(),
        1
    );
    assert!(
        messages
            .iter()
            .all(|m| !m.contains("HIDDEN") && !m.contains("wpSecretCorpId000000000000009999"))
    );

    drop(engine);
    let _ = responder.join();
}

#[test]
fn enter_completed_state_navigates_to_school_home_when_on_courseware_page() {
    let (mut engine, _tx, responder) = build_test_engine("completed-return-home", None);
    engine.login = LoginState::LoggedIn;
    engine.run_status = RunStatus::Running;
    let url = build_courseware_play_url(&engine.config, 2001, 1001, 3001, 4001);
    let Some(route) = parse_courseware_route(&url) else {
        panic!("expected valid courseware route");
    };
    engine.page_url = Arc::from(url.as_str());
    engine.track.active_route = Some(route);

    engine.enter_completed_state(
        Arc::from("所有可自动播放课件已完成"),
        Some("自动轮换完成：所有可自动播放课件已完成"),
    );

    assert_eq!(engine.run_status, RunStatus::Completed);
    assert!(engine.current_target.is_none());
    assert!(engine.track.active_route.is_none());
    assert!(!engine.one_shot_play);

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    let expected_home = build_school_home_url(&demo_config());
    assert!(
        sent.iter()
            .any(|cmd| matches!(cmd, WebViewCmd::Navigate(u) if u == &expected_home))
    );
    assert!(sent.iter().any(
        |cmd| matches!(cmd, WebViewCmd::Eval(script) if script.contains("\"autoPlay\":false"))
    ));
}

#[test]
fn enter_completed_state_navigates_to_school_home_when_page_url_is_courseware_after_route_reset() {
    let (mut engine, _tx, responder) = build_test_engine("completed-return-home-url", None);
    engine.login = LoginState::LoggedIn;
    engine.track.active_route = None;
    engine.page_url = Arc::from(build_courseware_play_url(
        &engine.config,
        2001,
        1001,
        3001,
        4001,
    ));

    engine.enter_completed_state(Arc::from("没有可自动播放的未完成课件"), None);

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    let expected_home = build_school_home_url(&demo_config());
    assert!(
        sent.iter()
            .any(|cmd| matches!(cmd, WebViewCmd::Navigate(u) if u == &expected_home))
    );
}

#[test]
fn enter_completed_state_skips_navigation_when_already_on_school_home() {
    let (mut engine, _tx, responder) = build_test_engine("completed-already-home", None);
    engine.login = LoginState::LoggedIn;
    engine.track.active_route = None;
    engine.page_url = Arc::from(build_school_home_url(&engine.config));

    engine.enter_completed_state(Arc::from("所有可自动播放课件已完成"), None);

    drop(engine);
    let Ok(sent) = responder.join() else {
        panic!("responder panicked");
    };
    assert!(
        !sent
            .iter()
            .any(|cmd| matches!(cmd, WebViewCmd::Navigate(_)))
    );
}
