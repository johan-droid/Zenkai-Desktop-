//! Platform lifecycle abstractions for single-instance handoff, system power
//! events, and system tray controls — keeping tests isolated in temp dirs.

use std::path::PathBuf;
use std::sync::mpsc;
use zenkai_core::os_hooks::{InstanceEvent, PowerEvent, TrayEvent};

pub trait SingleInstanceBackend: Send + Sync {
    fn try_forward(&self, args: &[String]) -> bool;
    fn start_listener(&self) -> Option<mpsc::Receiver<InstanceEvent>>;
}

/// Unix-socket single-instance backend parameterized by an explicit socket path
/// so headless tests never collide with the user's running desktop instance.
pub struct IsolatedSingleInstance {
    pub socket_path: PathBuf,
}

impl IsolatedSingleInstance {
    pub fn new(socket_path: PathBuf) -> Self {
        Self { socket_path }
    }
}

impl SingleInstanceBackend for IsolatedSingleInstance {
    fn try_forward(&self, args: &[String]) -> bool {
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::net::UnixStream;
            let payload = zenkai_core::os_hooks::find_deep_link_in_args(args)
                .unwrap_or_else(|| "FOCUS".to_string());
            if let Ok(mut stream) = UnixStream::connect(&self.socket_path) {
                let _ = stream.write_all(payload.as_bytes());
                let _ = stream.flush();
                return true;
            }
            false
        }
        #[cfg(not(unix))]
        {
            let _ = args;
            false
        }
    }

    fn start_listener(&self) -> Option<mpsc::Receiver<InstanceEvent>> {
        zenkai_core::os_hooks::start_single_instance_listener(self.socket_path.clone())
    }
}

impl Drop for IsolatedSingleInstance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

/// Maps power events into playback-pause intent uniformly across all OS backends.
pub fn should_pause_on_power_event(ev: PowerEvent) -> bool {
    matches!(ev, PowerEvent::Sleep)
}

/// Deduplicates consecutive identical power signals (e.g., duplicate PrepareForSleep
/// events from logind/systemd) and tracks whether playback should resume on wake.
#[derive(Debug, Default)]
pub struct PowerEventDeduper {
    last: Option<PowerEvent>,
    paused_for_sleep: bool,
}

impl PowerEventDeduper {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `Some(event)` when `event` is a state transition, `None` if duplicate.
    pub fn record(&mut self, ev: PowerEvent) -> Option<PowerEvent> {
        if self.last == Some(ev) {
            return None;
        }
        self.last = Some(ev);
        match ev {
            PowerEvent::Sleep => self.paused_for_sleep = true,
            PowerEvent::Wake => self.paused_for_sleep = false,
        }
        Some(ev)
    }

    pub fn is_paused_for_sleep(&self) -> bool {
        self.paused_for_sleep
    }
}

/// Maps tray events into high-level lifecycle commands uniformly across all OS backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    FocusWindow,
    TogglePlayback,
    QuitApp,
}

pub fn map_tray_event(ev: TrayEvent) -> TrayAction {
    match ev {
        TrayEvent::ShowWindow => TrayAction::FocusWindow,
        TrayEvent::TogglePlayPause => TrayAction::TogglePlayback,
        TrayEvent::Quit => TrayAction::QuitApp,
    }
}

/// Platform-neutral state for system tray controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub tooltip: String,
    pub is_playing: bool,
    pub visible: bool,
}

impl Default for TrayState {
    fn default() -> Self {
        Self {
            tooltip: "Zenkai Desktop".to_string(),
            is_playing: false,
            visible: true,
        }
    }
}

/// Platform-neutral system tray backend abstraction.
/// Linux uses DBus StatusNotifierItem (`zenkai_core::os_hooks::start_linux_tray_guarded`).
/// Windows (`Shell_NotifyIconW`) and macOS (`NSStatusItem`) backends are tracked as
/// remaining native gaps in `docs/migration/RUST_NATIVE_BACKEND_COMPLETION_AUDIT.md`.
pub trait TrayBackend: Send + Sync {
    fn update_state(&self, state: &TrayState) -> Result<(), String>;
    fn poll_event(&self) -> Option<TrayAction>;
    fn shutdown(&self);
    fn is_supported(&self) -> (bool, &'static str);
}

/// Deterministic in-memory tray backend for headless lifecycle testing.
#[derive(Default)]
pub struct MockTrayBackend {
    state: std::sync::Mutex<TrayState>,
    events: std::sync::Mutex<std::collections::VecDeque<TrayEvent>>,
    shutdown_called: std::sync::atomic::AtomicBool,
}

impl MockTrayBackend {
    pub fn push_event(&self, ev: TrayEvent) {
        if let Ok(mut q) = self.events.lock() {
            q.push_back(ev);
        }
    }

    pub fn current_state(&self) -> TrayState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn was_shutdown(&self) -> bool {
        self.shutdown_called
            .load(std::sync::atomic::Ordering::Acquire)
    }
}

impl TrayBackend for MockTrayBackend {
    fn update_state(&self, state: &TrayState) -> Result<(), String> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| "tray state lock poisoned".to_string())?;
        *s = state.clone();
        Ok(())
    }

    fn poll_event(&self) -> Option<TrayAction> {
        self.events.lock().ok()?.pop_front().map(map_tray_event)
    }

    fn shutdown(&self) {
        self.shutdown_called
            .store(true, std::sync::atomic::Ordering::Release);
    }

    fn is_supported(&self) -> (bool, &'static str) {
        (true, "Mock tray backend for headless unit tests")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenkai_core::platform::DeepLinkAction;

    #[test]
    fn isolated_single_instance_forwards_focus_and_deeplink_in_temp_dir() {
        let sock =
            std::env::temp_dir().join(format!("zenkai_m76_inst_{}.sock", std::process::id()));
        let inst = IsolatedSingleInstance::new(sock.clone());

        #[cfg(unix)]
        {
            let rx = inst.start_listener().expect("unix listener");
            assert!(inst.try_forward(&["zenkai".into(), "zenkai://anime/21?ep=3".into()]));
            assert_eq!(
                rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
                InstanceEvent::DeepLink(DeepLinkAction::OpenAnime {
                    id: 21,
                    episode: Some(3)
                })
            );
            assert!(inst.try_forward(&["zenkai".into()]));
            assert_eq!(
                rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),
                InstanceEvent::Focus
            );
        }

        drop(inst);
        assert!(!sock.exists(), "socket must be cleaned up on drop");
    }

    #[test]
    fn maps_power_and_tray_events_consistently() {
        assert!(should_pause_on_power_event(PowerEvent::Sleep));
        assert!(!should_pause_on_power_event(PowerEvent::Wake));
        assert_eq!(
            map_tray_event(TrayEvent::ShowWindow),
            TrayAction::FocusWindow
        );
        assert_eq!(
            map_tray_event(TrayEvent::TogglePlayPause),
            TrayAction::TogglePlayback
        );
        assert_eq!(map_tray_event(TrayEvent::Quit), TrayAction::QuitApp);
    }

    #[test]
    fn default_menu_spec_hides_devtools_in_packaged_builds() {
        let mac_prod = zenkai_core::os_hooks::build_default_menu_spec(true, true);
        assert!(mac_prod.iter().any(|s| s.label == "Zenkai"));
        let view = mac_prod.iter().find(|s| s.label == "View").unwrap();
        let devtools = view.items.iter().find(|i| i.id == "devtools").unwrap();
        assert!(!devtools.visible);

        let linux_dev = zenkai_core::os_hooks::build_default_menu_spec(false, false);
        assert!(!linux_dev.iter().any(|s| s.label == "Zenkai"));
        let view_dev = linux_dev.iter().find(|s| s.label == "View").unwrap();
        assert!(
            view_dev
                .items
                .iter()
                .find(|i| i.id == "devtools")
                .unwrap()
                .visible
        );
    }

    #[test]
    fn power_event_deduper_suppresses_duplicates_and_tracks_sleep_state() {
        let mut deduper = PowerEventDeduper::new();
        assert_eq!(deduper.record(PowerEvent::Sleep), Some(PowerEvent::Sleep));
        assert!(deduper.is_paused_for_sleep());
        // Duplicate sleep is suppressed.
        assert_eq!(deduper.record(PowerEvent::Sleep), None);
        assert!(deduper.is_paused_for_sleep());
        // Wake clears paused_for_sleep and transitions cleanly.
        assert_eq!(deduper.record(PowerEvent::Wake), Some(PowerEvent::Wake));
        assert!(!deduper.is_paused_for_sleep());
        // Duplicate wake is suppressed.
        assert_eq!(deduper.record(PowerEvent::Wake), None);
    }

    #[test]
    fn mock_tray_backend_tracks_state_events_and_shutdown() {
        let tray = MockTrayBackend::default();
        assert!(tray.is_supported().0);
        tray.update_state(&TrayState {
            tooltip: "Zenkai — Playing Ep 4".into(),
            is_playing: true,
            visible: true,
        })
        .unwrap();
        assert_eq!(tray.current_state().tooltip, "Zenkai — Playing Ep 4");
        assert!(tray.current_state().is_playing);
        tray.push_event(TrayEvent::TogglePlayPause);
        tray.push_event(TrayEvent::Quit);
        assert_eq!(tray.poll_event(), Some(TrayAction::TogglePlayback));
        assert_eq!(tray.poll_event(), Some(TrayAction::QuitApp));
        assert_eq!(tray.poll_event(), None);
        assert!(!tray.was_shutdown());
        tray.shutdown();
        assert!(tray.was_shutdown());
    }
}
