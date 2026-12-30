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

#[test]
fn masks_secrets_and_non_numeric_appids() {
    assert_eq!(mask_secret(""), "••••••");
    assert_eq!(mask_secret("short12345"), "••••••");
    assert_eq!(
        mask_secret("wpDemoCorpId00000000000000000001"),
        "wpDe••••••0001"
    );
    assert_eq!(format_appid_for_log(""), "");
    assert_eq!(format_appid_for_log(" 1003 "), "1003");
    assert_eq!(
        format_appid_for_log("wpDemoCorpId00000000000000000001"),
        "wpDe••••••0001"
    );
}

#[test]
fn redacts_school_and_oauth_urls_with_allowlist() {
    let secret_corp = "wpSecretCorpId000000000000009999";
    let secret_provider = "wxd1165b872e863a03";

    let home =
        format!("https://qy.51vj.cn/app/home/school?appid=1003&corpid={secret_corp}#section-top");
    let home_redacted = redact_url_for_log(&home);
    assert_eq!(
        home_redacted,
        "https://qy.51vj.cn/app/home/school?appid=1003&corpid=wpSe••••••9999"
    );
    assert!(!home_redacted.contains(secret_corp));
    assert!(!home_redacted.contains("section-top"));

    let login_entry = format!(
        "https://qy.51vj.cn/error/pcBrowserWechatLogin.html?providercorpid={secret_provider}&corpid={secret_corp}&appid=1003&goto=https%3A%2F%2Fqy.51vj.cn%2Fapp%2Fhome%2Fschool%3Fappid%3D1003%26corpid%3D{secret_corp}&loginmode=qrcode"
    );
    let login_entry_redacted = redact_url_for_log(&login_entry);
    assert_eq!(
        login_entry_redacted,
        "https://qy.51vj.cn/error/pcBrowserWechatLogin.html?providercorpid=wxd1••••••3a03&corpid=wpSe••••••9999&appid=1003&goto=https://qy.51vj.cn/app/home/school&loginmode=qrcode"
    );
    assert!(!login_entry_redacted.contains(secret_corp));
    assert!(!login_entry_redacted.contains(secret_provider));

    let qr = format!(
        "https://open.work.weixin.qq.com/wwopen/sso/3rd_qrConnect?appid={secret_provider}&redirect_uri=https%3A%2F%2Fqy.51vj.cn%2Fwechat%2Flogin%3Fcorpid%3D{secret_corp}%26appid%3D1003&state=pcBrowserWechatLogin&usertype=member"
    );
    let qr_redacted = redact_url_for_log(&qr);
    assert_eq!(
        qr_redacted,
        "https://open.work.weixin.qq.com/wwopen/sso/3rd_qrConnect?appid=wxd1••••••3a03&redirect_uri=https://qy.51vj.cn/wechat/login&state=pcBrowserWechatLogin&usertype=member"
    );
    assert!(!qr_redacted.contains(secret_provider));
    assert!(!qr_redacted.contains(secret_corp));

    let callback = format!(
        "https://qy.51vj.cn/wechat/login?goto=https%3A%2F%2Fqy.51vj.cn%2Fapp%2Fhome%2Fschool%3Fcorpid%3D{secret_corp}&corpid={secret_corp}&memberid=mem-123&appid=1003&auth_code=SUPER_SECRET_AUTH&state=pcBrowserWechatLogin#frag"
    );
    let callback_redacted = redact_url_for_log(&callback);
    assert_eq!(
        callback_redacted,
        "https://qy.51vj.cn/wechat/login?goto=https://qy.51vj.cn/app/home/school&corpid=wpSe••••••9999&memberid=[redacted]&appid=1003&auth_code=[redacted]&state=pcBrowserWechatLogin"
    );
    assert!(!callback_redacted.contains("SUPER_SECRET_AUTH"));
    assert!(!callback_redacted.contains("mem-123"));
    assert!(!callback_redacted.contains("frag"));

    let swapped = format!("https://qy.51vj.cn/app/home/school?appid={secret_corp}&corpid=1003");
    let swapped_redacted = redact_url_for_log(&swapped);
    assert_eq!(
        swapped_redacted,
        "https://qy.51vj.cn/app/home/school?appid=wpSe••••••9999&corpid=••••••"
    );
    assert!(!swapped_redacted.contains(secret_corp));
}

#[test]
fn redacts_special_schemes_invalid_urls_and_truncates_long_urls() {
    assert_eq!(redact_url_for_log(""), "");
    assert_eq!(redact_url_for_log("about:blank"), "about:blank");
    assert_eq!(redact_url_for_log("ABOUT:BLANK"), "about:blank");
    assert_eq!(
        redact_url_for_log("data:text/html;base64,SGVsbG8="),
        "data:[redacted]"
    );
    assert_eq!(
        redact_url_for_log("javascript:alert(1)"),
        "javascript:[redacted]"
    );
    assert_eq!(redact_url_for_log("not a url"), "[invalid-url]");

    let long_path = "a".repeat(300);
    let truncated = redact_url_for_log(&format!("https://qy.51vj.cn/{long_path}"));
    assert!(truncated.ends_with('…'));
    assert_eq!(truncated.chars().count(), LOG_URL_MAX_CHARS + 1);
}
