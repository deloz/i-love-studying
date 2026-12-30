use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{NaiveTime, TimeZone};

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("ils-log-test-{}-{tag}-{nanos}", std::process::id()))
}

fn local_dt(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> DateTime<Local> {
    let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
        panic!("invalid test date");
    };
    let Some(time) = NaiveTime::from_hms_opt(hour, min, sec) else {
        panic!("invalid test time");
    };
    let naive = date.and_time(time);
    match Local.from_local_datetime(&naive).earliest() {
        Some(dt) => dt,
        None => panic!("invalid local datetime"),
    }
}

#[test]
fn keeps_only_the_latest_entries_and_persists_json_lines() {
    let dir = temp_dir("ring");
    let mut store = LogStore::new(dir.clone());
    for i in 0..(MAX_STUDY_LOG_ENTRIES + 25) {
        store.push(LogLevel::Info, "test", &format!("line {i}"));
    }
    store.flush();
    assert_eq!(store.entries_arc().len(), MAX_STUDY_LOG_ENTRIES);
    assert_eq!(
        store.entries_arc().first().map(|e| &*e.message),
        Some("line 25")
    );
    assert!(store.active_file().exists());
    let reloaded = LogStore::new(dir.clone());
    assert_eq!(reloaded.entries_arc().len(), MAX_STUDY_LOG_ENTRIES);
    store.clear();
    assert_eq!(store.entries_arc().len(), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rotates_daily_log_file_when_exceeding_max_bytes() {
    let dir = temp_dir("rotate");
    let Some(day) = NaiveDate::from_ymd_opt(2026, 12, 19) else {
        panic!("invalid test date");
    };
    let expected_file = dir.join("study-2026-12-19.log");
    let backup = dir.join("study-2026-12-19.log.1");
    let mut store = LogStore::with_max_bytes_at(dir.clone(), 1024, day);
    let payload = "x".repeat(200);
    let ts = local_dt(2026, 12, 19, 10, 0, 0);
    for _ in 0..12 {
        store.push_at(ts, LogLevel::Warn, "rotate", &payload);
    }
    store.flush();
    assert_eq!(store.active_file(), expected_file.as_path());
    assert!(
        backup.exists(),
        "expected rotated backup file study-2026-12-19.log.1"
    );
    assert!(expected_file.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn switches_file_when_local_date_rolls_over_and_seeds_from_latest() {
    let dir = temp_dir("rollover");
    let Some(day1) = NaiveDate::from_ymd_opt(2026, 12, 19) else {
        panic!("invalid day1");
    };
    let file1 = dir.join("study-2026-12-19.log");
    let file2 = dir.join("study-2026-12-20.log");
    let mut store = LogStore::with_max_bytes_at(dir.clone(), MAX_LOG_FILE_BYTES, day1);
    store.push_at(
        local_dt(2026, 12, 19, 23, 59, 50),
        LogLevel::Info,
        "test",
        "day one",
    );
    store.push_at(
        local_dt(2026, 12, 20, 0, 0, 5),
        LogLevel::Info,
        "test",
        "day two",
    );
    store.flush();
    drop(store);

    assert_eq!(read_tail_entries(&file1, 10).len(), 1);
    assert_eq!(read_tail_entries(&file2, 10).len(), 1);

    let Some(day3) = NaiveDate::from_ymd_opt(2026, 12, 21) else {
        panic!("invalid day3");
    };
    let next_day_store = LogStore::with_max_bytes_at(dir.clone(), MAX_LOG_FILE_BYTES, day3);
    assert_eq!(
        next_day_store.active_file(),
        dir.join("study-2026-12-21.log").as_path()
    );
    assert_eq!(
        next_day_store.entries_arc().last().map(|e| &*e.message),
        Some("day two")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn truncates_multibyte_messages_on_char_boundaries() {
    let msg = "学习进度正常".repeat(10);
    let truncated = truncate_chars(&msg, 5);
    assert_eq!(truncated, "学习进度正");
}

#[test]
fn flushes_info_entries_immediately_to_disk() {
    let dir = temp_dir("flush-info");
    let mut store = LogStore::new(dir.clone());
    store.push(LogLevel::Info, "login", "immediate info line");
    let on_disk = read_tail_entries(store.active_file(), 10);
    assert_eq!(
        on_disk.back().map(|entry| &*entry.message),
        Some("immediate info line")
    );
    drop(store);
    let _ = fs::remove_dir_all(&dir);
}
