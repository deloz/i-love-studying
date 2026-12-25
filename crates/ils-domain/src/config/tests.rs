use super::*;

#[test]
fn defaults_are_unconfigured_with_default_course_appid() {
    let config = SchoolConfig::default();
    assert_eq!(config.appid, "");
    assert_eq!(config.corpid, "");
    assert_eq!(config.course_appid, DEFAULT_COURSE_APPID);
    assert_eq!(config.auto_refresh_sec, 5);
    assert_eq!(config.course_check_interval_min, DEFAULT_COURSE_CHECK_MIN);
    assert!(config.auto_watch_enabled());
    assert!(config.auto_advance);
    assert!(config.muted_autoplay);
    assert!(!config.is_configured());
}

#[test]
fn normalizes_unknown_refresh_interval_and_preserves_empty_ids() {
    let config = SchoolConfig {
        appid: "   ".to_string(),
        corpid: "  corp-demo  ".to_string(),
        course_appid: String::new(),
        auto_refresh_sec: 17,
        course_check_interval_min: 12,
        auto_advance: false,
        muted_autoplay: false,
    };
    let normalized = config.normalized();
    assert_eq!(normalized.auto_refresh_sec, 5);
    assert_eq!(
        normalized.course_check_interval_min,
        DEFAULT_COURSE_CHECK_MIN
    );
    assert!(normalized.auto_watch_enabled());
    assert_eq!(normalized.appid, "");
    assert_eq!(normalized.corpid, "corp-demo");
    assert_eq!(normalized.course_appid, DEFAULT_COURSE_APPID);
    assert!(!normalized.auto_advance);
    assert!(!normalized.muted_autoplay);
    assert_eq!(
        normalized.validate_school_ids(),
        Err(ConfigError::MissingAppId)
    );

    let valid = SchoolConfig {
        appid: "1001".to_string(),
        auto_refresh_sec: 30,
        course_check_interval_min: 0,
        ..normalized
    };
    assert!(valid.is_configured());
    let valid_norm = valid.normalized();
    assert_eq!(valid_norm.auto_refresh_sec, 30);
    assert_eq!(valid_norm.course_check_interval_min, 0);
    assert!(!valid_norm.auto_watch_enabled());
}

#[test]
fn legacy_json_without_course_check_interval_defaults_to_15() {
    let raw = r#"{"appid":"1001","corpid":"corp-demo","courseAppid":"35","autoRefreshSec":15,"autoAdvance":true,"mutedAutoplay":true}"#;
    let Ok(parsed) = serde_json::from_str::<SchoolConfig>(raw) else {
        panic!("expected legacy config JSON to deserialize");
    };
    assert_eq!(parsed.course_check_interval_min, DEFAULT_COURSE_CHECK_MIN);
    assert!(parsed.auto_watch_enabled());
}

#[test]
fn validates_whitespace_and_missing_school_ids() {
    let missing_corp = SchoolConfig {
        appid: "1001".to_string(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        missing_corp.validate_school_ids(),
        Err(ConfigError::MissingCorpId)
    );

    let bad_corp = SchoolConfig {
        corpid: "corp with space".to_string(),
        appid: "1001".to_string(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        bad_corp.validate_school_ids(),
        Err(ConfigError::InvalidCorpId)
    );

    let bad_app = SchoolConfig {
        corpid: "corp-demo".to_string(),
        appid: "10 01".to_string(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        bad_app.validate_school_ids(),
        Err(ConfigError::InvalidAppId)
    );

    let bad_course = SchoolConfig {
        corpid: "corp-demo".to_string(),
        appid: "1001".to_string(),
        course_appid: "3 5".to_string(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        bad_course.validate_school_ids(),
        Err(ConfigError::InvalidCourseAppId)
    );

    let same_default_course = SchoolConfig {
        corpid: "corp-demo".to_string(),
        appid: "35".to_string(),
        course_appid: "35".to_string(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        same_default_course.validate_school_ids(),
        Err(ConfigError::AppIdMatchesCourseAppId)
    );

    let same_empty_course = SchoolConfig {
        corpid: "corp-demo".to_string(),
        appid: "35".to_string(),
        course_appid: String::new(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        same_empty_course.validate_school_ids(),
        Err(ConfigError::AppIdMatchesCourseAppId)
    );

    let same_custom_course = SchoolConfig {
        corpid: "corp-demo".to_string(),
        appid: "99".to_string(),
        course_appid: "99".to_string(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        same_custom_course.validate_school_ids(),
        Err(ConfigError::AppIdMatchesCourseAppId)
    );

    let swapped = SchoolConfig {
        corpid: "1003".to_string(),
        appid: "wpDemoCorpId00000000000000000001".to_string(),
        ..SchoolConfig::default()
    };
    assert_eq!(
        swapped.validate_school_ids(),
        Err(ConfigError::SwappedSchoolIds)
    );
    assert!(!swapped.is_configured());
}

#[test]
fn reset_preferences_keeps_configured_corp_and_app_ids() {
    let config = SchoolConfig {
        appid: "1001".to_string(),
        corpid: "corp-demo".to_string(),
        course_appid: "99".to_string(),
        auto_refresh_sec: 60,
        course_check_interval_min: 60,
        auto_advance: false,
        muted_autoplay: false,
    };
    let reset = config.with_reset_preferences();
    assert_eq!(reset.appid, "1001");
    assert_eq!(reset.corpid, "corp-demo");
    assert_eq!(reset.course_appid, DEFAULT_COURSE_APPID);
    assert_eq!(reset.auto_refresh_sec, 5);
    assert_eq!(reset.course_check_interval_min, DEFAULT_COURSE_CHECK_MIN);
    assert!(reset.auto_advance);
    assert!(reset.muted_autoplay);
}
