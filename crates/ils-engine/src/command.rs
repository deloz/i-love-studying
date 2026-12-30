//! Typed channels and shared lock-free state connecting engine, bridge, `WebView`, and UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwap;
use crossbeam_channel::Sender;
use ils_domain::SchoolConfig;
use ils_domain::model::UiSnapshot;
use serde_json::Value;

use crate::agent_dispatch::AgentMessage;

#[derive(Debug)]
pub enum EngineMsg {
    UiAction(UiAction),
    BridgeCommand {
        action: String,
        params: Value,
        reply: crossbeam_channel::Sender<BridgeReply>,
    },
    ExternalLog {
        level: String,
        source: String,
        message: String,
    },
    Agent(AgentMessage),
    WebViewEvent(WebViewLifecycleEvent),
    SystemSleep,
    SystemWake,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebViewLifecycleEvent {
    Ready {
        restored_cookies: usize,
        restore_error: Option<String>,
    },
    NavigationStarting {
        url: String,
    },
    PageLoadFinished {
        url: String,
    },
    PopupRedirected {
        url: String,
    },
    PopupBlocked {
        url: String,
    },
    NavigationFailed {
        url: String,
        error: String,
    },
    ProcessTerminated,
    InitFailed(String),
}

#[derive(Debug)]
pub enum UiAction {
    StartRun,
    PauseRun,
    LaunchCourse {
        study_plan_id: i64,
        courseware_id: Option<i64>,
    },
    SyncNow {
        silent: bool,
    },
    UpdateConfig(SchoolConfig),
    ResetConfig,
    ClearLogs,
    ReloadHome,
}

#[derive(Debug)]
pub enum BridgeReply {
    Ok(Value),
    Err { code: String, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebViewCmd {
    ApiRequest { id: u64, url: String },
    Eval(String),
    Navigate(String),
    Reload,
    SnapshotCookies,
    ClearCookiesVault,
    SetMemoryLow(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEffect {
    SetLogsExpanded(bool),
    OpenSettings,
    CloseDialog,
}

#[derive(Debug)]
pub enum UiWakeup {
    SnapshotUpdated,
    WebViewCmd(WebViewCmd),
    UiEffect(UiEffect),
    TrayEvent,
    HideMainWindow,
    ShowMainWindow,
    QuitRequested,
    LinuxGtkPending,
    SyncWebView,
}

#[derive(Debug, Clone)]
pub enum ApiReply {
    Ok(Value),
    Err { kind: String, message: String },
}

#[derive(Clone, Debug)]
pub struct SharedState {
    pub snapshot: Arc<ArcSwap<UiSnapshot>>,
    pub pending_api: Arc<Mutex<HashMap<u64, Sender<ApiReply>>>>,
    pub ui_logs_expanded: Arc<AtomicBool>,
    pub ui_settings_open: Arc<AtomicBool>,
    snapshot_notified: Arc<AtomicBool>,
}

impl SharedState {
    #[must_use]
    pub fn new(initial: UiSnapshot) -> Self {
        Self {
            snapshot: Arc::new(ArcSwap::from_pointee(initial)),
            pending_api: Arc::new(Mutex::new(HashMap::new())),
            ui_logs_expanded: Arc::new(AtomicBool::new(false)),
            ui_settings_open: Arc::new(AtomicBool::new(false)),
            snapshot_notified: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Store a new snapshot atomically and coalesce redundant UI wakeup signals.
    pub fn publish_snapshot(&self, snapshot: UiSnapshot, ui_tx: &async_channel::Sender<UiWakeup>) {
        self.snapshot.store(Arc::new(snapshot));
        if !self.snapshot_notified.swap(true, Ordering::AcqRel) {
            let _ = ui_tx.try_send(UiWakeup::SnapshotUpdated);
        }
    }

    /// Clear the coalescing latch before reading the latest snapshot on the UI thread.
    #[must_use]
    pub fn take_snapshot(&self) -> Arc<UiSnapshot> {
        self.snapshot_notified.store(false, Ordering::Release);
        self.snapshot.load_full()
    }

    /// Deliver an API reply to a waiting engine call if it has not timed out.
    #[must_use]
    pub fn deliver_api_reply(&self, id: u64, reply: ApiReply) -> bool {
        let sender = self
            .pending_api
            .lock()
            .ok()
            .and_then(|pending| pending.get(&id).cloned());
        if let Some(sender) = sender {
            let _ = sender.send(reply);
            true
        } else {
            false
        }
    }
}
