//! Typed error definitions for domain parsing and URL validation.

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    #[error("invalid URL origin `{origin}`: {reason}")]
    InvalidOrigin {
        origin: &'static str,
        reason: String,
    },
    #[error("invalid courseware route")]
    InvalidCoursewareRoute,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{context}: {message}")]
pub struct ParseError {
    pub context: &'static str,
    pub message: String,
}

impl ParseError {
    #[must_use]
    pub fn new(context: &'static str, message: impl Into<String>) -> Self {
        Self {
            context,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ConfigError {
    #[error("请填写企业 ID（corpid）")]
    MissingCorpId,
    #[error("企业 ID（corpid）不能包含空白字符")]
    InvalidCorpId,
    #[error("请填写应用 ID（appid）")]
    MissingAppId,
    #[error("应用 ID（appid）不能包含空白字符")]
    InvalidAppId,
    #[error(
        "企业 ID（corpid）与应用 ID（appid）似乎填反了：corpid 通常以 wp/ww 开头，appid 为纯数字"
    )]
    SwappedSchoolIds,
    #[error("课程 AppID（courseAppid）不能包含空白字符")]
    InvalidCourseAppId,
    #[error(
        "应用 ID（appid）不能与课程模块 ID（courseAppid）相同，请填写学院首页链接中的 appid（课程页链接中为 parentid）"
    )]
    AppIdMatchesCourseAppId,
}
