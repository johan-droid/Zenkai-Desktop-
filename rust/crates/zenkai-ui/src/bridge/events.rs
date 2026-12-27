use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Mutex;
use tokio::sync::mpsc;

/// Typed host -> renderer events matching Electron and native Rust contracts.
#[derive(Debug, Clone, Serialize)]
pub enum BridgeEvent {
    UpdaterStatus(Value),
    PlaybackPause,
    NotifyClick {
        id: String,
    },
    AuthCallback {
        token: String,
    },
    PlayerState(Value),
    DownloadsProgress {
        id: String,
        status: String,
        bytes: u64,
        total: u64,
        segments_done: u32,
        segments_total: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    InternalSetFullscreen {
        fullscreen: bool,
    },
    InternalRestartApp {
        exe: String,
    },
}

impl BridgeEvent {
    pub fn name(&self) -> &'static str {
        match self {
            Self::UpdaterStatus(_) => "updater:status",
            Self::PlaybackPause => "playback:pause",
            Self::NotifyClick { .. } => "notify:click",
            Self::AuthCallback { .. } => "auth:callback",
            Self::PlayerState(_) => "player:state",
            Self::DownloadsProgress { .. } => "downloads:progress",
            Self::InternalSetFullscreen { .. } => "__internal:setFullscreen",
            Self::InternalRestartApp { .. } => "__internal:restartApp",
        }
    }

    pub fn into_payload(self) -> Value {
        match self {
            Self::UpdaterStatus(v) | Self::PlayerState(v) => v,
            Self::PlaybackPause => Value::Null,
            Self::NotifyClick { id } => json!({ "id": id }),
            Self::AuthCallback { token } => json!({ "token": token }),
            Self::DownloadsProgress {
                id,
                status,
                bytes,
                total,
                segments_done,
                segments_total,
                error,
            } => json!({
                "id": id,
                "status": status,
                "bytes": bytes,
                "total": total,
                "segmentsDone": segments_done,
                "segmentsTotal": segments_total,
                "error": error,
            }),
            Self::InternalSetFullscreen { fullscreen } => json!({ "fullscreen": fullscreen }),
            Self::InternalRestartApp { exe } => json!({ "exe": exe }),
        }
    }
}

/// Thread-safe event bus forwarding host events to the active WebView or test listener.
#[derive(Default)]
pub struct EventBus {
    tx: Mutex<Option<mpsc::UnboundedSender<(String, Value)>>>,
}

impl EventBus {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_sender(&self, tx: mpsc::UnboundedSender<(String, Value)>) {
        if let Ok(mut guard) = self.tx.lock() {
            *guard = Some(tx);
        }
    }

    pub fn emit_raw(&self, name: &str, payload: Value) {
        if let Ok(guard) = self.tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send((name.to_string(), payload));
            }
        }
    }

    pub fn emit(&self, event: BridgeEvent) {
        let name = event.name();
        let payload = event.into_payload();
        self.emit_raw(name, payload);
    }
}
