use super::*;

#[test]
fn courseware_route_validates_and_derives_key() {
    let Some(route) = CoursewareRoute::new(101, 201, 0, 401) else {
        panic!("expected valid route");
    };
    assert_eq!(&*route.route_key, "101:201:0:401");

    assert!(CoursewareRoute::new(0, 201, 1, 401).is_none());
    assert!(CoursewareRoute::new(101, 0, 1, 401).is_none());
    assert!(CoursewareRoute::new(101, 201, -1, 401).is_none());
    assert!(CoursewareRoute::new(101, 201, 1, 0).is_none());
}

#[test]
fn courseware_route_deserializes_with_derived_key() {
    let json =
        r#"{"courseId":10,"studyPlanId":20,"chapterId":30,"coursewareId":40,"routeKey":"wrong"}"#;
    let parsed: Result<CoursewareRoute, _> = serde_json::from_str(json);
    let Ok(route) = parsed else {
        panic!("expected route to deserialize");
    };
    assert_eq!(&*route.route_key, "10:20:30:40");
}

#[test]
fn log_level_parses_lossily_and_serializes_lowercase() {
    assert_eq!(LogLevel::from_str_lossy("WARN"), LogLevel::Warn);
    assert_eq!(LogLevel::from_str_lossy("error"), LogLevel::Error);
    assert_eq!(LogLevel::from_str_lossy("debug"), LogLevel::Info);
    assert_eq!(
        serde_json::to_string(&LogLevel::Warn).ok().as_deref(),
        Some("\"warn\"")
    );
}

#[test]
fn cookie_domain_filter_allows_only_51vj() {
    assert!(is_school_cookie_domain("qy.51vj.cn"));
    assert!(is_school_cookie_domain(".51vj.cn"));
    assert!(is_school_cookie_domain("51vj.cn"));
    assert!(is_school_cookie_domain("SUB.51VJ.CN"));
    assert!(!is_school_cookie_domain("evil51vj.cn"));
    assert!(!is_school_cookie_domain("example.com"));
}

#[test]
fn arc_str_serializes_as_plain_json_string() {
    let entry = LogEntry {
        id: "desktop-1".into(),
        at: 123,
        level: LogLevel::Info,
        source: "core".into(),
        message: "hello".into(),
    };
    let json = serde_json::to_value(&entry);
    let Ok(val) = json else {
        panic!("serialize failed");
    };
    assert_eq!(val.get("message").and_then(|v| v.as_str()), Some("hello"));
    assert_eq!(val.get("level").and_then(|v| v.as_str()), Some("info"));
}
