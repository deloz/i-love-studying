//! Buffered daily JSON Lines study log store with size rotation and zero-copy snapshots.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Local, NaiveDate};
use ils_domain::model::{LogEntry, LogLevel, MAX_STUDY_LOG_ENTRIES};

/// Rotate a daily `study-YYYY-MM-DD.log` file to `.log.1` once it exceeds 2 MiB.
pub const MAX_LOG_FILE_BYTES: u64 = 2 * 1024 * 1024;
const TAIL_READ_BYTES: u64 = 256 * 1024;
const LOG_PREFIX: &str = "study-";
const LOG_SUFFIX: &str = ".log";

/// Return the daily log filename for `date`, formatted as `study-YYYY-MM-DD.log`.
#[must_use]
pub fn daily_log_filename(date: NaiveDate) -> String {
    format!("{LOG_PREFIX}{}{LOG_SUFFIX}", date.format("%Y-%m-%d"))
}

/// Return the full path of the daily log file inside `log_dir`.
#[must_use]
pub fn daily_log_path(log_dir: &Path, date: NaiveDate) -> PathBuf {
    log_dir.join(daily_log_filename(date))
}

pub struct LogStore {
    log_dir: PathBuf,
    current_date: NaiveDate,
    entries: VecDeque<LogEntry>,
    cached_arc: Arc<[LogEntry]>,
    counter: u64,
    file: PathBuf,
    writer: Option<BufWriter<File>>,
    file_len: u64,
    max_file_bytes: u64,
}

impl std::fmt::Debug for LogStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LogStore")
            .field("log_dir", &self.log_dir)
            .field("file", &self.file)
            .field("current_date", &self.current_date)
            .field("entries_len", &self.entries.len())
            .field("file_len", &self.file_len)
            .finish_non_exhaustive()
    }
}

impl LogStore {
    /// Open or create today's daily log file inside `log_dir`.
    #[must_use]
    pub fn new(log_dir: PathBuf) -> Self {
        Self::with_max_bytes(log_dir, MAX_LOG_FILE_BYTES)
    }

    /// Open or create today's daily log file inside `log_dir` with a custom size rotation threshold.
    #[must_use]
    pub fn with_max_bytes(log_dir: PathBuf, max_file_bytes: u64) -> Self {
        Self::with_max_bytes_at(log_dir, max_file_bytes, Local::now().date_naive())
    }

    pub(crate) fn with_max_bytes_at(
        log_dir: PathBuf,
        max_file_bytes: u64,
        date: NaiveDate,
    ) -> Self {
        let file = daily_log_path(&log_dir, date);
        let seed_file = if file.exists() {
            Some(file.clone())
        } else {
            find_latest_daily_log(&log_dir)
        };
        let mut entries = seed_file.map_or_else(VecDeque::new, |path| {
            read_tail_entries(&path, MAX_STUDY_LOG_ENTRIES)
        });
        while entries.len() > MAX_STUDY_LOG_ENTRIES {
            entries.pop_front();
        }
        let cached_arc: Arc<[LogEntry]> = entries.iter().cloned().collect::<Vec<_>>().into();
        let file_len = fs::metadata(&file).map_or(0, |m| m.len());
        let writer = open_append_writer(&file);
        Self {
            log_dir,
            current_date: date,
            entries,
            cached_arc,
            counter: 0,
            file,
            writer,
            file_len,
            max_file_bytes: max_file_bytes.max(1024),
        }
    }

    /// Return the path of the currently active daily log file.
    #[must_use]
    pub fn active_file(&self) -> &Path {
        &self.file
    }

    pub fn push(&mut self, level: LogLevel, source: &str, message: &str) -> LogEntry {
        self.push_at(Local::now(), level, source, message)
    }

    pub(crate) fn push_at(
        &mut self,
        now: DateTime<Local>,
        level: LogLevel,
        source: &str,
        message: &str,
    ) -> LogEntry {
        let date = now.date_naive();
        if date != self.current_date {
            self.switch_date(date);
        }
        self.counter = self.counter.saturating_add(1);
        let entry = LogEntry {
            id: Arc::from(format!(
                "desktop-{}-{}",
                now.timestamp_millis(),
                self.counter
            )),
            at: now.timestamp_millis(),
            level,
            source: Arc::from(truncate_chars(source, 40)),
            message: Arc::from(truncate_chars(message, 1000)),
        };
        self.entries.push_back(entry.clone());
        while self.entries.len() > MAX_STUDY_LOG_ENTRIES {
            self.entries.pop_front();
        }
        self.cached_arc = self.entries.iter().cloned().collect::<Vec<_>>().into();
        self.append_entry(&entry);
        entry
    }

    pub fn push_str(&mut self, level: &str, source: &str, message: &str) -> LogEntry {
        self.push(LogLevel::from_str_lossy(level), source, message)
    }

    fn switch_date(&mut self, next_date: NaiveDate) {
        self.flush();
        self.writer = None;
        self.current_date = next_date;
        self.file = daily_log_path(&self.log_dir, next_date);
        self.file_len = fs::metadata(&self.file).map_or(0, |m| m.len());
        self.writer = open_append_writer(&self.file);
    }

    fn append_entry(&mut self, entry: &LogEntry) {
        if self.file_len >= self.max_file_bytes {
            self.rotate();
        }
        if self.writer.is_none() {
            self.writer = open_append_writer(&self.file);
        }
        let Ok(mut line) = serde_json::to_vec(entry) else {
            return;
        };
        line.push(b'\n');
        let line_len = line.len() as u64;
        if let Some(writer) = self.writer.as_mut()
            && writer.write_all(&line).is_ok()
        {
            self.file_len = self.file_len.saturating_add(line_len);
            if matches!(entry.level, LogLevel::Warn | LogLevel::Error) {
                let _ = writer.flush();
            }
        }
    }

    fn rotate(&mut self) {
        self.flush();
        self.writer = None;
        let backup = rotated_path(&self.file);
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(&self.file, &backup);
        self.file_len = 0;
        self.writer = open_append_writer(&self.file);
    }

    pub fn flush(&mut self) {
        if let Some(writer) = self.writer.as_mut() {
            let _ = writer.flush();
        }
    }

    pub fn clear(&mut self) {
        self.flush();
        self.writer = None;
        self.entries.clear();
        self.cached_arc = Arc::from([]);
        if let Some(parent) = self.file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&self.file, "");
        self.file_len = 0;
        self.writer = open_append_writer(&self.file);
    }

    /// Returns an O(1) reference-counted snapshot of the current log ring buffer.
    #[must_use]
    pub fn entries_arc(&self) -> Arc<[LogEntry]> {
        Arc::clone(&self.cached_arc)
    }

    #[must_use]
    pub fn entries(&self) -> Vec<LogEntry> {
        self.entries.iter().cloned().collect()
    }

    #[must_use]
    pub fn recent(&self, limit: usize) -> Vec<LogEntry> {
        let skip = self.entries.len().saturating_sub(limit);
        self.entries.iter().skip(skip).cloned().collect()
    }
}

impl Drop for LogStore {
    fn drop(&mut self) {
        self.flush();
    }
}

fn find_latest_daily_log(log_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(log_dir).ok()?;
    let mut best: Option<(String, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(std::ffi::OsStr::to_str) else {
            continue;
        };
        if !is_daily_log_name(name) {
            continue;
        }
        let is_newer = best.as_ref().is_none_or(|(prev, _)| name > prev.as_str());
        if is_newer {
            best = Some((name.to_string(), path));
        }
    }
    best.map(|(_, path)| path)
}

fn is_daily_log_name(name: &str) -> bool {
    let Some(middle) = name
        .strip_prefix(LOG_PREFIX)
        .and_then(|s| s.strip_suffix(LOG_SUFFIX))
    else {
        return false;
    };
    NaiveDate::parse_from_str(middle, "%Y-%m-%d").is_ok()
}

fn open_append_writer(file: &Path) -> Option<BufWriter<File>> {
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .ok()
        .map(BufWriter::new)
}

fn rotated_path(file: &Path) -> PathBuf {
    let mut name = file.file_name().map_or_else(
        || daily_log_filename(Local::now().date_naive()),
        |s| s.to_string_lossy().into_owned(),
    );
    name.push_str(".1");
    file.with_file_name(name)
}

fn read_tail_entries(file: &Path, limit: usize) -> VecDeque<LogEntry> {
    let mut entries = VecDeque::new();
    let Ok(mut f) = File::open(file) else {
        return entries;
    };
    let len = f.metadata().map_or(0, |m| m.len());
    let mut truncated_head = false;
    if len > TAIL_READ_BYTES {
        let offset = len - TAIL_READ_BYTES;
        if f.seek(SeekFrom::Start(offset)).is_ok() {
            truncated_head = true;
        }
    }
    let mut buf = String::new();
    if f.read_to_string(&mut buf).is_err() {
        return entries;
    }
    let mut lines = buf.lines();
    if truncated_head {
        // Drop the potentially partial first line when seeking mid-file.
        let _ = lines.next();
    }
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<LogEntry>(trimmed) {
            entries.push_back(entry);
            while entries.len() > limit {
                entries.pop_front();
            }
        }
    }
    entries
}

fn truncate_chars(value: &str, max_chars: usize) -> &str {
    match value.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => value.get(..byte_idx).unwrap_or(value),
        None => value,
    }
}

#[cfg(test)]
mod tests;
