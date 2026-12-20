//! HTTP bridge server binding, worker thread lifecycle, and graceful shutdown.

use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::Sender;
use ils_engine::{EngineMsg, SharedState};
use tiny_http::Server;

use crate::error::BridgeError;
use crate::routes::handle_request;

const PREFERRED_PORTS: [u16; 3] = [17863, 17864, 17865];

/// Handle owning the running HTTP bridge thread and allowing clean shutdown.
pub struct BridgeHandle {
    server: Arc<Server>,
    port: u16,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for BridgeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgeHandle")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl BridgeHandle {
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// Unblock the accept loop and join the worker thread.
    pub fn shutdown(&mut self) {
        self.server.unblock();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BridgeHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Bind the local control bridge, preferring `17863..=17865` and falling back
/// to an ephemeral loopback port when all preferred ports are occupied.
pub fn bind_server() -> Result<(Arc<Server>, u16), BridgeError> {
    for port in PREFERRED_PORTS {
        if let Ok(server) = Server::http(("127.0.0.1", port)) {
            let actual = server
                .server_addr()
                .to_ip()
                .map_or(port, |addr| addr.port());
            return Ok((Arc::new(server), actual));
        }
    }
    let server =
        Server::http(("127.0.0.1", 0)).map_err(|err| BridgeError::BindFailed(err.to_string()))?;
    let actual = server.server_addr().to_ip().map_or(0, |addr| addr.port());
    Ok((Arc::new(server), actual))
}

/// Spawn the bridge worker thread serving incoming loopback requests.
pub fn spawn_bridge(
    server: Arc<Server>,
    port: u16,
    engine_tx: Sender<EngineMsg>,
    shared: SharedState,
) -> Result<BridgeHandle, BridgeError> {
    let accept_server = Arc::clone(&server);
    let thread = std::thread::Builder::new()
        .name("ils-http-bridge".into())
        .spawn(move || {
            for request in accept_server.incoming_requests() {
                handle_request(request, &engine_tx, &shared);
            }
        })?;
    Ok(BridgeHandle {
        server,
        port,
        thread: Some(thread),
    })
}
