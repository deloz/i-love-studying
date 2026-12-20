use std::io::{Read, Write};
use std::net::TcpStream;

use crossbeam_channel::unbounded;
use ils_domain::model::UiSnapshot;
use ils_engine::{BridgeReply, EngineMsg, SharedState};
use serde_json::json;

use super::is_allowed_control_origin;
use crate::server::{bind_server, spawn_bridge};

fn http_request(port: u16, raw: &str) -> String {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        panic!("connect failed");
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    let _ = stream.write_all(raw.as_bytes());
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response
}

#[test]
fn validates_control_origins() {
    assert!(is_allowed_control_origin("http://127.0.0.1:8080"));
    assert!(is_allowed_control_origin("http://localhost:3000"));
    assert!(is_allowed_control_origin("chrome-extension://abcdef"));
    assert!(!is_allowed_control_origin("https://evil.example"));
}

#[test]
fn serves_health_and_command_and_shuts_down_cleanly() {
    let Ok((server, _)) = tiny_http::Server::http(("127.0.0.1", 0)).map(|s| {
        let p = s.server_addr().to_ip().map_or(0, |a| a.port());
        (std::sync::Arc::new(s), p)
    }) else {
        panic!("bind ephemeral server");
    };
    let port = server.server_addr().to_ip().map_or(0, |a| a.port());
    let (engine_tx, engine_rx) = unbounded();
    let snapshot = UiSnapshot {
        bridge_port: port,
        ..UiSnapshot::default()
    };
    let shared = SharedState::new(snapshot);

    let worker = std::thread::spawn(move || {
        while let Ok(msg) = engine_rx.recv() {
            if let EngineMsg::BridgeCommand { action, reply, .. } = msg {
                let _ = reply.send(BridgeReply::Ok(json!({"echo": action})));
            }
        }
    });

    let Ok(mut handle) = spawn_bridge(server, port, engine_tx.clone(), shared) else {
        panic!("spawn bridge failed");
    };

    let health = http_request(
        port,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(health.contains("200 OK"));
    assert!(health.contains("i-love-studying-desktop"));

    let body = r#"{"action":"get_state"}"#;
    let cmd = format!(
        "POST /command HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let resp = http_request(port, &cmd);
    assert!(resp.contains("\"echo\":\"get_state\""));

    handle.shutdown();
    drop(engine_tx);
    let _ = worker.join();

    // Ensure preferred port binding API is reachable and valid.
    let _ = bind_server;
}
