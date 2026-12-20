use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("ils-cfg-test-{}-{tag}-{nanos}", std::process::id()))
}

fn demo_config() -> SchoolConfig {
    SchoolConfig {
        appid: "1001".to_string(),
        corpid: "corp-demo-001".to_string(),
        course_appid: "35".to_string(),
        auto_refresh_sec: 30,
        course_check_interval_min: 30,
        auto_advance: false,
        muted_autoplay: true,
    }
}

#[test]
fn atomic_save_and_load_roundtrip() {
    let dir = temp_dir("roundtrip");
    let path = dir.join("config.json");
    let cfg = demo_config();

    assert!(save_config_atomic(&path, &cfg).is_ok());
    assert_eq!(load_config(&path), cfg);

    let updated = SchoolConfig {
        auto_refresh_sec: 60,
        course_check_interval_min: 0,
        ..cfg
    };
    assert!(save_config_atomic(&path, &updated).is_ok());
    assert_eq!(load_config(&path), updated);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_config_without_course_check_interval_defaults_to_15() {
    let dir = temp_dir("legacy-check");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("config.json");
    let _ = fs::write(
        &path,
        r#"{"appid":"1001","corpid":"corp-demo-001","courseAppid":"35","autoRefreshSec":5,"autoAdvance":true,"mutedAutoplay":true}"#,
    );
    let loaded = load_config(&path);
    assert_eq!(loaded.course_check_interval_min, 15);
    assert!(loaded.auto_watch_enabled());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_or_missing_config_falls_back_to_unconfigured_default() {
    let dir = temp_dir("corrupt");
    let _ = fs::create_dir_all(&dir);
    let missing = dir.join("missing.json");
    let missing_cfg = load_config(&missing);
    assert_eq!(missing_cfg, SchoolConfig::default());
    assert!(!missing_cfg.is_configured());

    let path = dir.join("config.json");
    let _ = fs::write(&path, "{ not valid json");
    let loaded = load_config(&path);
    assert_eq!(loaded, SchoolConfig::default());
    assert!(!loaded.is_configured());
    let _ = fs::remove_dir_all(&dir);
}
