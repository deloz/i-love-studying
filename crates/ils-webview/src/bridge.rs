//! Callback-free API dispatch queue using explicit `apiAck` IPC handshakes.
//!
//! Avoids `evaluate_script_with_callback`, which silently drops callbacks on
//! macOS/Linux when queued in `wry`'s `pending_scripts` before first commit.

use std::collections::HashMap;
use std::time::{Duration, Instant};

const RETRY_UNACKED_AFTER: Duration = Duration::from_millis(1000);

#[derive(Debug)]
struct PendingCall {
    url: String,
    acked: bool,
    last_sent: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct ApiDispatchQueue {
    agent_ready: bool,
    calls: HashMap<u64, PendingCall>,
}

impl ApiDispatchQueue {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_agent_ready(&mut self, ready: bool) {
        self.agent_ready = ready;
    }

    pub fn enqueue(&mut self, id: u64, url: String) {
        self.calls.entry(id).or_insert(PendingCall {
            url,
            acked: false,
            last_sent: None,
        });
    }

    pub fn mark_acked(&mut self, id: u64) {
        if let Some(call) = self.calls.get_mut(&id) {
            call.acked = true;
        }
    }

    pub fn mark_completed(&mut self, id: u64) {
        self.calls.remove(&id);
    }

    /// Return JS eval scripts for calls needing initial dispatch or unacked retry.
    pub fn collect_dispatch_scripts(&mut self, now: Instant) -> Vec<String> {
        if !self.agent_ready {
            return Vec::new();
        }
        let mut scripts = Vec::new();
        for (&id, call) in &mut self.calls {
            if call.acked {
                continue;
            }
            let due = call
                .last_sent
                .is_none_or(|sent| now.duration_since(sent) >= RETRY_UNACKED_AFTER);
            if due {
                call.last_sent = Some(now);
                let url_json =
                    serde_json::to_string(&call.url).unwrap_or_else(|_| "\"\"".to_string());
                scripts.push(format!(
                    "window.__ILS_AGENT__&&window.__ILS_AGENT__.api({id},{url_json})"
                ));
            }
        }
        scripts
    }

    /// Earliest instant when an unacked call should be retried.
    #[must_use]
    pub fn next_retry_deadline(&self) -> Option<Instant> {
        if !self.agent_ready {
            return None;
        }
        self.calls
            .values()
            .filter(|call| !call.acked)
            .filter_map(|call| call.last_sent.map(|t| t + RETRY_UNACKED_AFTER))
            .min()
    }
}

#[cfg(test)]
mod tests;
