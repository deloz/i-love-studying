//! Canonical 51vj URL builders and route parser.

use url::Url;

use crate::config::SchoolConfig;
use crate::model::CoursewareRoute;

pub const SCHOOL_ORIGIN: &str = "https://qy.51vj.cn";
const IMAGE_ORIGIN: &str = "https://img2.51vj.cn";

fn school_url(path: &str, params: &[(&str, &str)]) -> String {
    let mut url = Url::parse(SCHOOL_ORIGIN).unwrap_or_else(|_| {
        // Unreachable for the valid compile-time constant `SCHOOL_ORIGIN`.
        Url::parse("https://localhost").unwrap_or_else(|_| {
            // Fallback only exists to satisfy forbid(unwrap_used/expect_used).
            panic!("static fallback URL must be valid")
        })
    });
    url.set_path(path);
    url.query_pairs_mut().extend_pairs(params.iter().copied());
    url.to_string()
}

#[must_use]
pub fn build_school_home_url(config: &SchoolConfig) -> String {
    school_url(
        "/app/home/school",
        &[("appid", &config.appid), ("corpid", &config.corpid)],
    )
}

#[must_use]
pub fn build_my_lately_api_url(config: &SchoolConfig) -> String {
    school_url(
        "/microinstitute/study_plan/my_lately",
        &[("corpid", &config.corpid), ("appid", &config.appid)],
    )
}

#[must_use]
pub fn build_my_card_api_url(config: &SchoolConfig) -> String {
    school_url(
        "/contacts/person/my-card",
        &[("corpid", &config.corpid), ("appid", &config.appid)],
    )
}

#[must_use]
pub fn build_history_api_url(config: &SchoolConfig, page: usize, size: usize) -> String {
    let page_s = page.to_string();
    let size_s = size.to_string();
    school_url(
        "/microinstitute/user-study/my_history",
        &[
            ("corpid", &config.corpid),
            ("appid", &config.appid),
            ("page", &page_s),
            ("size", &size_s),
        ],
    )
}

#[must_use]
pub fn build_duration_source_api_url(config: &SchoolConfig, page: usize, size: usize) -> String {
    let page_s = page.to_string();
    let size_s = size.to_string();
    school_url(
        "/microinstitute/user-study/duration_source",
        &[
            ("corpid", &config.corpid),
            ("appid", &config.appid),
            ("page", &page_s),
            ("size", &size_s),
        ],
    )
}

#[must_use]
pub fn build_integration_details_api_url(
    config: &SchoolConfig,
    user_id: i64,
    page: usize,
    size: usize,
) -> String {
    let page_s = page.to_string();
    let size_s = size.to_string();
    let user_id_s = user_id.to_string();
    school_url(
        "/integration/my-details",
        &[
            ("corpid", &config.corpid),
            ("appid", &config.appid),
            ("type", &config.appid),
            ("page", &page_s),
            ("size", &size_s),
            ("user_id", &user_id_s),
        ],
    )
}

#[must_use]
pub fn build_catalog_api_url(
    config: &SchoolConfig,
    page: usize,
    size: usize,
    sort: i64,
    keyword: &str,
) -> String {
    let page_s = page.to_string();
    let size_s = size.to_string();
    let sort_s = sort.to_string();
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        school_url(
            "/microinstitute/study_plan",
            &[
                ("corpid", &config.corpid),
                ("appid", &config.course_appid),
                ("parentid", &config.appid),
                ("page", &page_s),
                ("size", &size_s),
                ("sort", &sort_s),
            ],
        )
    } else {
        school_url(
            "/microinstitute/study_plan",
            &[
                ("corpid", &config.corpid),
                ("appid", &config.course_appid),
                ("parentid", &config.appid),
                ("page", &page_s),
                ("size", &size_s),
                ("sort", &sort_s),
                ("name", trimmed),
            ],
        )
    }
}

#[must_use]
pub fn build_course_detail_api_url(config: &SchoolConfig, course_id: i64, plan_id: i64) -> String {
    let plan_s = plan_id.to_string();
    school_url(
        &format!("/microinstitute/course/{course_id}"),
        &[
            ("corpid", &config.corpid),
            ("appid", &config.course_appid),
            ("parentid", &config.appid),
            ("plan_id", &plan_s),
            ("view", "false"),
        ],
    )
}

#[must_use]
pub fn build_study_plan_detail_api_url(
    config: &SchoolConfig,
    course_id: i64,
    plan_id: i64,
) -> String {
    school_url(
        &format!("/microinstitute/study_plan/{course_id}/{plan_id}"),
        &[
            ("corpid", &config.corpid),
            ("appid", &config.course_appid),
            ("parentid", &config.appid),
            ("reminder", "false"),
        ],
    )
}

#[must_use]
pub fn build_course_detail_page_url(config: &SchoolConfig, course_id: i64, plan_id: i64) -> String {
    let course_s = course_id.to_string();
    let plan_s = plan_id.to_string();
    school_url(
        "/app/weschool/courseDetails/menu",
        &[
            ("appid", &config.course_appid),
            ("corpid", &config.corpid),
            ("courseId", &course_s),
            ("parentid", &config.appid),
            ("planId", &plan_s),
        ],
    )
}

#[must_use]
pub fn build_courseware_play_url(
    config: &SchoolConfig,
    course_id: i64,
    plan_id: i64,
    chapter_id: i64,
    courseware_id: i64,
) -> String {
    let course_s = course_id.to_string();
    let plan_s = plan_id.to_string();
    school_url(
        &format!("/app/weschool/courseware/{chapter_id}/{courseware_id}"),
        &[
            ("appid", &config.course_appid),
            ("corpid", &config.corpid),
            ("courseId", &course_s),
            ("parentid", &config.appid),
            ("planId", &plan_s),
            ("view", "false"),
        ],
    )
}

#[must_use]
pub fn resolve_cover_image_url(raw_path: &str) -> String {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return trimmed.to_string();
    }
    if trimmed.starts_with('/') {
        format!("{IMAGE_ORIGIN}{trimmed}")
    } else {
        format!("{IMAGE_ORIGIN}/{trimmed}")
    }
}

fn query_i64(url: &Url, key: &str) -> Option<i64> {
    let (_, value) = url.query_pairs().find(|(name, _)| name == key)?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<i64>().ok()
}

/// Parse a 51vj playback route and validate required course/plan query IDs.
#[must_use]
pub fn parse_courseware_route(href: &str) -> Option<CoursewareRoute> {
    let url = Url::parse(href).ok()?;
    let origin = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default());
    if url.port().is_some() || origin != SCHOOL_ORIGIN {
        return None;
    }
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let ["app", "weschool", "courseware", chapter_s, cw_s] = segments.as_slice() else {
        return None;
    };
    let chapter_id = chapter_s.parse::<i64>().ok()?;
    let courseware_id = cw_s.parse::<i64>().ok()?;
    let course_id = query_i64(&url, "courseId")?;
    let study_plan_id = query_i64(&url, "planId")?;
    CoursewareRoute::new(course_id, study_plan_id, chapter_id, courseware_id)
}

/// Returns `true` when `url` belongs to an allowed in-app `http(s)` navigation host.
#[must_use]
pub fn is_allowed_in_app_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "qy.51vj.cn"
        || host.ends_with(".51vj.cn")
        || host == "work.weixin.qq.com"
        || host.ends_with(".work.weixin.qq.com")
}

/// School identifiers extracted from a pasted 51vj home or course URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSchoolUrlIds {
    pub corpid: Option<String>,
    pub appid: Option<String>,
    pub course_appid: Option<String>,
}

/// Extract `corpid`, school `appid`, and optional `course_appid` from a 51vj URL.
///
/// On course pages (`/app/weschool/...` or URLs carrying `parentid`), `parentid`
/// holds the school portal `appid` and the query `appid` holds the course module ID.
#[must_use]
pub fn parse_school_url_ids(raw: &str) -> Option<ParsedSchoolUrlIds> {
    let parsed = Url::parse(raw.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "qy.51vj.cn" && !host.ends_with(".51vj.cn") {
        return None;
    }

    let query_param = |key: &str| -> Option<String> {
        parsed.query_pairs().find_map(|(k, v)| {
            if k == key {
                let trimmed = v.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            } else {
                None
            }
        })
    };

    let corpid = query_param("corpid");
    let raw_appid = query_param("appid");
    let parentid = query_param("parentid");
    let is_course_page = parentid.is_some() || parsed.path().starts_with("/app/weschool/");

    let (appid, course_appid) = if is_course_page {
        let course = raw_appid.filter(|val| parentid.as_deref() != Some(val.as_str()));
        (parentid, course)
    } else {
        (raw_appid, None)
    };

    if corpid.is_none() && appid.is_none() {
        return None;
    }
    Some(ParsedSchoolUrlIds {
        corpid,
        appid,
        course_appid,
    })
}

#[must_use]
pub fn host_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .unwrap_or_default()
}

#[must_use]
pub fn path_of(url: &str) -> String {
    Url::parse(url)
        .ok()
        .map_or_else(String::new, |parsed| parsed.path().to_string())
}

#[cfg(test)]
mod tests;
