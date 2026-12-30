use std::sync::Arc;

use ils_domain::SchoolConfig;
use ils_domain::model::{LogEntry, LogLevel, LoginState, UiSnapshot};

use super::format_diagnostic_logs;

#[test]
fn formats_diagnostic_logs_with_redacted_header_and_entries() {
    let secret_corp = "wpSecretCorpId000000000000009999";
    let snapshot = UiSnapshot {
        login: LoginState::NeedLogin,
        page_url: Arc::from(format!(
            "https://qy.51vj.cn/wechat/login?corpid={secret_corp}&appid=1003&auth_code=SECRET_AUTH"
        )),
        page_title: Arc::from("温馨提示"),
        config: SchoolConfig {
            corpid: secret_corp.to_string(),
            appid: "1003".to_string(),
            course_appid: "35".to_string(),
            ..SchoolConfig::default()
        },
        logs: Arc::from([
            LogEntry {
                id: Arc::from("1"),
                at: 1_798_500_000_000,
                level: LogLevel::Info,
                source: Arc::from("webview"),
                message: Arc::from("WebView 已就绪（已恢复 2 条登录 Cookie）"),
            },
            LogEntry {
                id: Arc::from("2"),
                at: 1_798_500_005_000,
                level: LogLevel::Warn,
                source: Arc::from("login"),
                message: Arc::from("登录失败"),
            },
        ]),
        ..UiSnapshot::default()
    };

    let report = format_diagnostic_logs(&snapshot, "C:\\Users\\demo\\logs");

    assert!(report.contains(env!("CARGO_PKG_VERSION")));
    assert!(report.contains("等待扫码登录 (need_login)"));
    assert!(report.contains("corpid=wpSe••••••9999"));
    assert!(report.contains("appid=1003"));
    assert!(report.contains("courseAppid=35"));
    assert!(report.contains("auth_code=[redacted]"));
    assert!(report.contains("日志目录: C:\\Users\\demo\\logs"));
    assert!(report.contains("[INFO] [webview] WebView 已就绪（已恢复 2 条登录 Cookie）"));
    assert!(report.contains("[WARN] [login] 登录失败"));
    assert!(!report.contains(secret_corp));
    assert!(!report.contains("SECRET_AUTH"));
}
