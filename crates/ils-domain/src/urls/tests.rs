use super::*;

fn config() -> SchoolConfig {
    SchoolConfig {
        appid: "1001".to_string(),
        corpid: "corp-demo-001".to_string(),
        course_appid: "35".to_string(),
        ..SchoolConfig::default()
    }
}

#[test]
fn builds_school_home_url() {
    let url = build_school_home_url(&config());
    assert!(url.starts_with("https://qy.51vj.cn/app/home/school?"));
    assert!(url.contains("appid=1001"));
    assert!(url.contains("corpid=corp-demo-001"));
}

#[test]
fn builds_courseware_play_url_and_parses_it_back() {
    let url = build_courseware_play_url(&config(), 101, 201, 301, 401);
    let Some(route) = parse_courseware_route(&url) else {
        panic!("expected valid route");
    };
    assert_eq!(route.course_id, 101);
    assert_eq!(route.study_plan_id, 201);
    assert_eq!(route.chapter_id, 301);
    assert_eq!(route.courseware_id, 401);
    assert_eq!(&*route.route_key, "101:201:301:401");
}

#[test]
fn rejects_foreign_or_incomplete_courseware_routes() {
    assert!(
        parse_courseware_route(
            "https://evil.example/app/weschool/courseware/1/2?courseId=1&planId=2"
        )
        .is_none()
    );
    assert!(parse_courseware_route("https://qy.51vj.cn/app/weschool/courseware/1/2").is_none());
    assert!(
        parse_courseware_route(
            "https://qy.51vj.cn/app/weschool/courseware/1/0?courseId=5&planId=6"
        )
        .is_none()
    );
    assert!(
        parse_courseware_route(
            "https://qy.51vj.cn/app/weschool/courseware/1/2?courseId=5&planId=6"
        )
        .is_some()
    );
}

#[test]
fn resolves_cover_paths_and_allowed_hosts() {
    assert_eq!(
        resolve_cover_image_url("default_file/a.jpg"),
        "https://img2.51vj.cn/default_file/a.jpg"
    );
    assert_eq!(
        resolve_cover_image_url("/default_file/a.jpg"),
        "https://img2.51vj.cn/default_file/a.jpg"
    );
    assert_eq!(resolve_cover_image_url(""), "");
    assert!(is_allowed_in_app_url("https://qy.51vj.cn/app/home/school"));
    assert!(is_allowed_in_app_url("https://sub.51vj.cn/page"));
    assert!(is_allowed_in_app_url(
        "https://open.work.weixin.qq.com/wwopen/sso/qrConnect"
    ));
    assert!(is_allowed_in_app_url("https://work.weixin.qq.com/wework"));
    assert!(is_allowed_in_app_url("https://sub.work.weixin.qq.com/app"));
    assert!(!is_allowed_in_app_url("https://evil.example/phish"));
    assert!(!is_allowed_in_app_url(
        "javascript://qy.51vj.cn/%0aalert(1)"
    ));
    assert!(!is_allowed_in_app_url("about:blank"));
}

#[test]
fn parses_school_ids_from_home_and_course_urls() {
    let home =
        parse_school_url_ids("https://qy.51vj.cn/app/home/school?appid=1001&corpid=corp-demo");
    assert_eq!(
        home,
        Some(ParsedSchoolUrlIds {
            corpid: Some("corp-demo".to_string()),
            appid: Some("1001".to_string()),
            course_appid: None,
        })
    );

    let course = parse_school_url_ids(
        "https://qy.51vj.cn/app/weschool/courseware/1/2?appid=35&corpid=corp-demo&parentid=1001&courseId=9&planId=8",
    );
    assert_eq!(
        course,
        Some(ParsedSchoolUrlIds {
            corpid: Some("corp-demo".to_string()),
            appid: Some("1001".to_string()),
            course_appid: Some("35".to_string()),
        })
    );

    let course_without_parent = parse_school_url_ids(
        "https://qy.51vj.cn/app/weschool/courseware/1/2?appid=35&corpid=corp-demo",
    );
    assert_eq!(
        course_without_parent,
        Some(ParsedSchoolUrlIds {
            corpid: Some("corp-demo".to_string()),
            appid: None,
            course_appid: Some("35".to_string()),
        })
    );

    assert!(
        parse_school_url_ids("https://evil.example/app/home/school?appid=1&corpid=c").is_none()
    );
    assert!(parse_school_url_ids("corp-demo").is_none());
    assert!(parse_school_url_ids("1001").is_none());
}
