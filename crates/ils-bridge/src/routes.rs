//! HTTP request routing and JSON protocol handlers for the local control bridge.

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use ils_engine::{BridgeReply, EngineMsg, SharedState, UiAction};
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response};

const MAX_BODY_BYTES: usize = 64 * 1024;
static COMMAND_SEQ: AtomicU64 = AtomicU64::new(1);

fn header(name: &'static str, value: &str) -> Option<Header> {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).ok()
}

fn with_opt_header(
    response: Response<std::io::Cursor<Vec<u8>>>,
    name: &'static str,
    value: &str,
) -> Response<std::io::Cursor<Vec<u8>>> {
    match header(name, value) {
        Some(h) => response.with_header(h),
        None => response,
    }
}

fn respond_json(request: Request, status: u16, payload: &Value, cors_origin: Option<&str>) {
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let mut response = Response::from_string(body).with_status_code(status);
    response = with_opt_header(response, "Content-Type", "application/json; charset=utf-8");
    response = with_opt_header(response, "Cache-Control", "no-store");
    if let Some(origin) = cors_origin {
        response = with_opt_header(response, "Access-Control-Allow-Origin", origin);
        response = with_opt_header(response, "Access-Control-Allow-Headers", "content-type");
    }
    let _ = request.respond(response);
}

pub(crate) fn is_allowed_control_origin(origin: &str) -> bool {
    origin.starts_with("chrome-extension://")
        || origin.starts_with("http://127.0.0.1")
        || origin.starts_with("http://localhost")
}

fn read_body(request: &mut Request) -> Result<String, ()> {
    let mut body = String::new();
    let mut limited = request.as_reader().take(MAX_BODY_BYTES as u64 + 1);
    if limited.read_to_string(&mut body).is_err() {
        return Err(());
    }
    if body.len() > MAX_BODY_BYTES {
        return Err(());
    }
    Ok(body)
}

pub(crate) fn handle_request(
    mut request: Request,
    engine_tx: &Sender<EngineMsg>,
    shared: &SharedState,
) {
    let method = request.method().clone();
    let raw_url = request.url().to_string();
    let parsed = url::Url::parse(&format!("http://127.0.0.1{raw_url}")).ok();
    let path = parsed
        .as_ref()
        .map_or_else(|| "/".to_string(), |u| u.path().to_string());
    let query_limit = parsed
        .as_ref()
        .and_then(|u| {
            u.query_pairs()
                .find(|(k, _)| k == "limit")
                .and_then(|(_, v)| v.parse::<usize>().ok())
        })
        .unwrap_or(100)
        .clamp(1, 200);

    let mut origin: Option<String> = None;
    let mut content_type = String::new();
    for h in request.headers() {
        if h.field.equiv("Origin") {
            origin = Some(h.value.as_str().to_string());
        } else if h.field.equiv("Content-Type") {
            content_type = h.value.as_str().to_string();
        }
    }

    if method == Method::Options {
        if let Some(origin) = origin.as_deref() {
            if !is_allowed_control_origin(origin) {
                respond_json(
                    request,
                    403,
                    &json!({"ok": false, "error": "forbidden_origin"}),
                    None,
                );
                return;
            }
            let mut response = Response::empty(204);
            if let Some(h) = header("Access-Control-Allow-Origin", origin) {
                response = response.with_header(h);
            }
            if let Some(h) = header("Access-Control-Allow-Headers", "content-type") {
                response = response.with_header(h);
            }
            if let Some(h) = header("Access-Control-Allow-Methods", "GET, POST, OPTIONS") {
                response = response.with_header(h);
            }
            let _ = request.respond(response);
        } else {
            let _ = request.respond(Response::empty(204));
        }
        return;
    }

    match (&method, path.as_str()) {
        (Method::Get, "/health") => {
            let state = shared.snapshot.load();
            respond_json(
                request,
                200,
                &json!({
                    "ok": true,
                    "app": "i-love-studying-desktop",
                    "version": env!("CARGO_PKG_VERSION"),
                    "pages": [{"clientId": "desktop", "connectedAt": state.synced_at.unwrap_or(0)}],
                    "pendingCommands": 0,
                    "port": state.bridge_port,
                }),
                Some("*"),
            );
        }
        (Method::Get, "/logs") => {
            let state = shared.snapshot.load();
            let total = state.logs.len();
            let logs: Vec<_> = state
                .logs
                .iter()
                .skip(total.saturating_sub(query_limit))
                .cloned()
                .collect();
            respond_json(
                request,
                200,
                &json!({"ok": true, "count": logs.len(), "logs": logs}),
                Some("*"),
            );
        }
        (Method::Post, "/log") => {
            let Ok(body) = read_body(&mut request) else {
                respond_json(
                    request,
                    400,
                    &json!({"ok": false, "error": "invalid_body"}),
                    Some("*"),
                );
                return;
            };
            let Ok(value) = serde_json::from_str::<Value>(&body) else {
                respond_json(
                    request,
                    400,
                    &json!({"ok": false, "error": "invalid_json"}),
                    Some("*"),
                );
                return;
            };
            let Some(message) = value.get("message").and_then(Value::as_str) else {
                respond_json(
                    request,
                    400,
                    &json!({"ok": false, "error": "invalid log entry"}),
                    Some("*"),
                );
                return;
            };
            let level = value
                .get("level")
                .and_then(Value::as_str)
                .unwrap_or("info")
                .to_string();
            let source = value
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("external")
                .to_string();
            let _ = engine_tx.send(EngineMsg::ExternalLog {
                level,
                source,
                message: message.to_string(),
            });
            respond_json(request, 200, &json!({"ok": true}), Some("*"));
        }
        (Method::Post, "/clear") => {
            let _ = engine_tx.send(EngineMsg::UiAction(UiAction::ClearLogs));
            respond_json(request, 200, &json!({"ok": true}), Some("*"));
        }
        (Method::Post, "/command") => {
            handle_command(request, origin.as_deref(), &content_type, engine_tx);
        }
        _ => {
            respond_json(
                request,
                404,
                &json!({"ok": false, "error": "not_found"}),
                None,
            );
        }
    }
}

fn handle_command(
    mut request: Request,
    origin: Option<&str>,
    content_type: &str,
    engine_tx: &Sender<EngineMsg>,
) {
    let cors_origin: Option<&str> = match origin {
        Some(value) if is_allowed_control_origin(value) => Some(value),
        Some(_) => {
            respond_json(
                request,
                403,
                &json!({"ok": false, "error": "forbidden_origin"}),
                None,
            );
            return;
        }
        None => None,
    };
    if !content_type.is_empty()
        && !content_type
            .to_ascii_lowercase()
            .contains("application/json")
    {
        respond_json(
            request,
            415,
            &json!({"ok": false, "id": "", "error": {"code": "invalid_content_type", "message": "Content-Type 必须为 application/json"}}),
            cors_origin,
        );
        return;
    }
    let Ok(body) = read_body(&mut request) else {
        respond_json(
            request,
            413,
            &json!({"ok": false, "id": "", "error": {"code": "payload_too_large", "message": "请求体过大"}}),
            cors_origin,
        );
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(body.trim()) else {
        respond_json(
            request,
            400,
            &json!({"ok": false, "id": "", "error": {"code": "invalid_json", "message": "请求体不是合法 JSON"}}),
            cors_origin,
        );
        return;
    };
    let Some(action) = value.get("action").and_then(Value::as_str) else {
        respond_json(
            request,
            400,
            &json!({"ok": false, "id": "", "error": {"code": "invalid_request", "message": "action 为必填字段"}}),
            cors_origin,
        );
        return;
    };
    let id = format!("desktop-{}", COMMAND_SEQ.fetch_add(1, Ordering::Relaxed));
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    let timeout_ms = value
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .unwrap_or(20_000)
        .clamp(1_000, 120_000);

    let (reply_tx, reply_rx) = bounded::<BridgeReply>(1);
    if engine_tx
        .send(EngineMsg::BridgeCommand {
            action: action.to_string(),
            params,
            reply: reply_tx,
        })
        .is_err()
    {
        respond_json(
            request,
            503,
            &json!({"ok": false, "id": id, "error": {"code": "unavailable", "message": "桌面端调度器不可用"}}),
            cors_origin,
        );
        return;
    }
    match reply_rx.recv_timeout(Duration::from_millis(timeout_ms)) {
        Ok(BridgeReply::Ok(result)) => respond_json(
            request,
            200,
            &json!({"ok": true, "id": id, "result": result}),
            cors_origin,
        ),
        Ok(BridgeReply::Err { code, message }) => respond_json(
            request,
            200,
            &json!({"ok": false, "id": id, "error": {"code": code, "message": message}}),
            cors_origin,
        ),
        Err(_) => respond_json(
            request,
            504,
            &json!({"ok": false, "id": id, "error": {"code": "timeout", "message": "等待桌面端执行结果超时"}}),
            cors_origin,
        ),
    }
}

#[cfg(test)]
mod tests;
