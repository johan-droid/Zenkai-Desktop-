pub mod updater_host;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::bridge::BridgeState;
use crate::platform::{
    NativeNotificationSink, NoopNotificationSink, NotificationSink, NotificationStatus,
};
use crate::runtime::TaskSupervisor;

/// Typed configuration for the Rust desktop application core.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub version: String,
    pub data_dir: PathBuf,
    pub initial_route: Option<String>,
    pub disable_startup_update_check: bool,
    /// Explicit opt-in required to activate OS notification emitters; defaults to `false`
    /// so headless runs and automated tests always use `NoopNotificationSink`.
    pub enable_native_notifications: bool,
    pub window_default_width: u32,
    pub window_default_height: u32,
    pub window_min_width: u32,
    pub window_min_height: u32,
    pub request_timeout: Duration,
    pub shutdown_timeout: Duration,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: updater_host::APP_VERSION.to_string(),
            data_dir: zenkai_core::Storage::default_db_path()
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(".")),
            initial_route: None,
            disable_startup_update_check: false,
            enable_native_notifications: false,
            window_default_width: 1280,
            window_default_height: 800,
            window_min_width: 960,
            window_min_height: 640,
            request_timeout: Duration::from_secs(60),
            shutdown_timeout: Duration::from_secs(5),
        }
    }
}

/// Centralized application authority owning configuration, backend bridge state,
/// background task supervision, and single-initialization / graceful-shutdown guards.
pub struct AppCore {
    pub config: AppConfig,
    pub bridge: Arc<BridgeState>,
    pub supervisor: Arc<TaskSupervisor>,
    pub notifications: Arc<dyn NotificationSink>,
    initialized: AtomicBool,
    shutting_down: AtomicBool,
}

impl AppCore {
    /// Constructs an `AppCore` backed by an isolated or default SQLite database.
    pub fn new(config: AppConfig) -> anyhow::Result<Arc<Self>> {
        let supervisor = Arc::new(TaskSupervisor::new());
        let notifications: Arc<dyn NotificationSink> = if config.enable_native_notifications {
            Arc::new(NativeNotificationSink)
        } else {
            Arc::new(NoopNotificationSink::default())
        };
        let bridge = BridgeState::new_with_data_dir_and_supervisor(
            Some(config.data_dir.clone()),
            Arc::clone(&supervisor),
        )?;
        bridge.set_notification_status(notifications.capability());
        bridge.set_request_timeout(config.request_timeout);
        Ok(Arc::new(Self {
            config,
            bridge,
            supervisor,
            notifications,
            initialized: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
        }))
    }

    #[cfg(test)]
    pub fn new_in_memory() -> anyhow::Result<Arc<Self>> {
        let supervisor = Arc::new(TaskSupervisor::new());
        let notifications: Arc<dyn NotificationSink> = Arc::new(NoopNotificationSink::default());
        let bridge = BridgeState::new_in_memory_with_supervisor(Arc::clone(&supervisor))?;
        let config = AppConfig {
            data_dir: bridge.data_dir.clone(),
            ..Default::default()
        };
        bridge.set_request_timeout(config.request_timeout);
        Ok(Arc::new(Self {
            config,
            bridge,
            supervisor,
            notifications,
            initialized: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
        }))
    }

    /// Reports the capability of the currently active notification backend.
    pub fn notification_status(&self) -> NotificationStatus {
        self.notifications.capability()
    }

    /// Marks the core as initialized exactly once; returns `false` if already initialized.
    pub fn mark_initialized(&self) -> bool {
        self.initialized
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub fn is_initialized(&self) -> bool {
        self.initialized.load(Ordering::Acquire)
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Acquire)
    }

    /// Coordinates graceful shutdown: pauses active playback, releases GPU/mpv handles,
    /// cancels active downloads, signals supervisor shutdown, and drains tracked tasks.
    pub async fn shutdown(&self) {
        if self.shutting_down.swap(true, Ordering::AcqRel) {
            return;
        }
        self.bridge.begin_shutdown();
        self.supervisor.shutdown(self.config.shutdown_timeout).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_app_core_reports_inactive_noop_notification_backend() {
        let core = AppCore::new_in_memory().unwrap();
        let status = core.notification_status();
        assert!(!status.supported);
        assert_eq!(status.backend, "noop");
        let caps = zenkai_core::os_hooks::detect_native_platform_capabilities();
        assert!(!caps.notifications_implemented);
    }
}
