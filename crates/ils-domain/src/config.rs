//! Application configuration schema and normalization rules.

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;

/// Allowed incremental progress refresh intervals in seconds (`0` disables it).
pub const ALLOWED_REFRESH_SECS: [u64; 5] = [0, 5, 15, 30, 60];

/// Allowed automatic new-course check intervals in minutes (`0` disables auto-watch).
pub const ALLOWED_COURSE_CHECK_MINS: [u64; 5] = [0, 5, 15, 30, 60];

/// Default automatic new-course check interval in minutes.
pub const DEFAULT_COURSE_CHECK_MIN: u64 = 15;

/// Default 51vj micro-institute course module application identifier.
pub const DEFAULT_COURSE_APPID: &str = "35";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SchoolConfig {
    pub appid: String,
    pub corpid: String,
    pub course_appid: String,
    pub auto_refresh_sec: u64,
    pub course_check_interval_min: u64,
    pub auto_advance: bool,
    pub muted_autoplay: bool,
}

impl Default for SchoolConfig {
    fn default() -> Self {
        Self {
            appid: String::new(),
            corpid: String::new(),
            course_appid: DEFAULT_COURSE_APPID.to_string(),
            auto_refresh_sec: 5,
            course_check_interval_min: DEFAULT_COURSE_CHECK_MIN,
            auto_advance: true,
            muted_autoplay: true,
        }
    }
}

impl SchoolConfig {
    /// Keep numeric and identifier fields within valid dashboard bounds.
    ///
    /// Preserves empty `appid` and `corpid` values so unconfigured state stays explicit.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        if !ALLOWED_REFRESH_SECS.contains(&self.auto_refresh_sec) {
            self.auto_refresh_sec = 5;
        }
        if !ALLOWED_COURSE_CHECK_MINS.contains(&self.course_check_interval_min) {
            self.course_check_interval_min = DEFAULT_COURSE_CHECK_MIN;
        }
        self.appid = self.appid.trim().to_string();
        self.corpid = self.corpid.trim().to_string();
        self.course_appid = self.course_appid.trim().to_string();
        if self.course_appid.is_empty() {
            self.course_appid = DEFAULT_COURSE_APPID.to_string();
        }
        self
    }

    /// Returns `true` when periodic new-course checking and auto-start are enabled.
    #[must_use]
    pub const fn auto_watch_enabled(&self) -> bool {
        self.course_check_interval_min > 0
    }

    /// Validate that required enterprise and application identifiers are present without whitespace.
    pub fn validate_school_ids(&self) -> Result<(), ConfigError> {
        let corpid = self.corpid.trim();
        if corpid.is_empty() {
            return Err(ConfigError::MissingCorpId);
        }
        if corpid.chars().any(char::is_whitespace) {
            return Err(ConfigError::InvalidCorpId);
        }
        let appid = self.appid.trim();
        if appid.is_empty() {
            return Err(ConfigError::MissingAppId);
        }
        if appid.chars().any(char::is_whitespace) {
            return Err(ConfigError::InvalidAppId);
        }
        if corpid.bytes().all(|b| b.is_ascii_digit()) && !appid.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(ConfigError::SwappedSchoolIds);
        }
        let course_appid = self.course_appid.trim();
        if !course_appid.is_empty() && course_appid.chars().any(char::is_whitespace) {
            return Err(ConfigError::InvalidCourseAppId);
        }
        let effective_course_appid = if course_appid.is_empty() {
            DEFAULT_COURSE_APPID
        } else {
            course_appid
        };
        if appid == effective_course_appid {
            return Err(ConfigError::AppIdMatchesCourseAppId);
        }
        Ok(())
    }

    /// Returns `true` when `corpid`, `appid`, and `course_appid` satisfy validation rules.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.validate_school_ids().is_ok()
    }

    /// Reset playback and refresh preferences while keeping the configured `appid` and `corpid`.
    #[must_use]
    pub fn with_reset_preferences(&self) -> Self {
        Self {
            appid: self.appid.clone(),
            corpid: self.corpid.clone(),
            ..Self::default()
        }
        .normalized()
    }
}

#[cfg(test)]
mod tests;
