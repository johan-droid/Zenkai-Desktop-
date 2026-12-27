//! Cross-platform desktop notification abstraction with sanitization, redaction,
//! capability reporting, non-blocking dispatch, and headless mock support.

use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use zenkai_core::redact_secrets;

pub const MAX_NOTIFICATION_TITLE_CHARS: usize = 120;
pub const MAX_NOTIFICATION_BODY_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationPermission {
    Granted,
    Denied,
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationStatus {
    pub supported: bool,
    pub permission: NotificationPermission,
    pub backend: String,
    pub detail: String,
}

/// Desktop notification payload matching Electron's `notify.ts` semantics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationSpec {
    pub id: String,
    pub title: String,
    pub body: Option<String>,
}

/// Strips control chars, redacts secrets/tokens, and bounds length so sensitive
/// or malformed data can never leak into OS notification popups or logs.
pub fn sanitize_notification_text(raw: &str, max_chars: usize) -> String {
    let redacted = redact_secrets(raw);
    let cleaned: String = redacted
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(max_chars)
        .collect();
    cleaned.trim().to_string()
}

/// Headless-testable notification sink abstraction.
pub trait NotificationSink: Send + Sync {
    fn capability(&self) -> NotificationStatus;
    fn show(&self, notification: &NotificationSpec) -> anyhow::Result<()>;
}

/// No-op notification sink used in headless environments and automated tests.
#[derive(Default)]
pub struct NoopNotificationSink {
    pub recorded: Arc<Mutex<Vec<NotificationSpec>>>,
}

impl NotificationSink for NoopNotificationSink {
    fn capability(&self) -> NotificationStatus {
        NotificationStatus {
            supported: false,
            permission: NotificationPermission::Unsupported,
            backend: "noop".into(),
            detail: "Headless no-op notification sink".into(),
        }
    }

    fn show(&self, notification: &NotificationSpec) -> anyhow::Result<()> {
        let safe = NotificationSpec {
            id: sanitize_notification_text(&notification.id, 128),
            title: sanitize_notification_text(&notification.title, MAX_NOTIFICATION_TITLE_CHARS),
            body: notification
                .body
                .as_deref()
                .map(|b| sanitize_notification_text(b, MAX_NOTIFICATION_BODY_CHARS)),
        };
        if safe.title.is_empty() {
            anyhow::bail!("notification title cannot be empty after sanitization");
        }
        if let Ok(mut guard) = self.recorded.lock() {
            guard.push(safe);
        }
        Ok(())
    }
}

/// Real OS notification emitter dispatching strictly off the UI event loop.
/// Never instantiated or invoked during automated headless tests.
#[derive(Default)]
pub struct NativeNotificationSink;

impl NotificationSink for NativeNotificationSink {
    fn capability(&self) -> NotificationStatus {
        #[cfg(target_os = "linux")]
        {
            let has_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
            NotificationStatus {
                supported: has_bus,
                permission: if has_bus {
                    NotificationPermission::Unknown
                } else {
                    NotificationPermission::Unsupported
                },
                backend: "freedesktop-dbus".into(),
                detail: if has_bus {
                    "Session D-Bus detected; daemon availability verified on send.".into()
                } else {
                    "DBUS_SESSION_BUS_ADDRESS not set; notifications unavailable.".into()
                },
            }
        }
        #[cfg(target_os = "windows")]
        {
            NotificationStatus {
                supported: true,
                permission: NotificationPermission::Unknown,
                backend: "winrt-toast-powershell".into(),
                detail: "Uses escaped WinRT toast script off the UI thread; OS Focus Assist / settings control delivery.".into(),
            }
        }
        #[cfg(target_os = "macos")]
        {
            NotificationStatus {
                supported: true,
                permission: NotificationPermission::Unknown,
                backend: "osascript".into(),
                detail: "Uses escaped AppleScript display notification; macOS Notification Center controls permission.".into(),
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            NotificationStatus {
                supported: false,
                permission: NotificationPermission::Unsupported,
                backend: "unsupported".into(),
                detail: "Platform has no native notification emitter.".into(),
            }
        }
    }

    fn show(&self, notification: &NotificationSpec) -> anyhow::Result<()> {
        let title = sanitize_notification_text(&notification.title, MAX_NOTIFICATION_TITLE_CHARS);
        let body = notification
            .body
            .as_deref()
            .map(|b| sanitize_notification_text(b, MAX_NOTIFICATION_BODY_CHARS))
            .unwrap_or_default();
        if title.is_empty() {
            anyhow::bail!("notification title cannot be empty");
        }
        let status = self.capability();
        if !status.supported {
            anyhow::bail!("notifications unsupported: {}", status.detail);
        }

        #[cfg(target_os = "linux")]
        {
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    if let Err(e) =
                        rt.block_on(zenkai_core::os_hooks::send_linux_notification_dbus(
                            "Zenkai Desktop",
                            &title,
                            &body,
                        ))
                    {
                        tracing::debug!("Linux notification send failed: {e}");
                    }
                }
            });
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let script = zenkai_core::os_hooks::build_windows_toast_script(&title, &body);
            std::thread::spawn(move || {
                if let Ok(mut child) = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                    .spawn()
                {
                    let _ = child.wait();
                }
            });
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            let script = zenkai_core::os_hooks::build_macos_notification_script(&title, &body);
            std::thread::spawn(move || {
                if let Ok(mut child) = std::process::Command::new("osascript")
                    .args(["-e", &script])
                    .spawn()
                {
                    let _ = child.wait();
                }
            });
            Ok(())
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            let _ = (title, body);
            anyhow::bail!("unsupported platform")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_redacts_and_bounds_notification_content() {
        let dirty = "Ready\n\tBearer secret_tok_999 token=abc123";
        let clean = sanitize_notification_text(dirty, 120);
        assert!(!clean.contains("secret_tok_999"));
        assert!(!clean.contains("abc123"));
        assert!(!clean.contains('\n'));
        assert!(!clean.contains('\t'));
        assert!(clean.contains("[REDACTED]"));

        let long = "a".repeat(500);
        assert_eq!(sanitize_notification_text(&long, 120).len(), 120);
    }

    #[test]
    fn noop_sink_records_sanitized_and_rejects_empty_title() {
        let sink = NoopNotificationSink::default();
        assert!(!sink.capability().supported);
        assert!(sink
            .show(&NotificationSpec {
                id: "1".into(),
                title: "\n\t  ".into(),
                body: None,
            })
            .is_err());

        sink.show(&NotificationSpec {
            id: "dl-1".into(),
            title: "Download Complete".into(),
            body: Some("Episode 1 token=leak".into()),
        })
        .unwrap();
        let rec = sink.recorded.lock().unwrap();
        assert_eq!(rec.len(), 1);
        assert!(!rec[0].body.as_deref().unwrap().contains("leak"));
    }

    #[test]
    fn platform_notification_script_escaping_blocks_injection() {
        let ps =
            zenkai_core::os_hooks::build_windows_toast_script("Hi';calc.exe;'", "<script>&\"x");
        assert!(ps.contains("Hi&apos;;calc.exe;&apos;"));
        assert!(ps.contains("&lt;script&gt;&amp;&quot;x"));
        assert!(!ps.contains("Hi';calc.exe;'"));

        let mac = zenkai_core::os_hooks::build_macos_notification_script(
            "Title \"quoted\"",
            "Body \\ \"x\"",
        );
        assert!(mac.contains("\\\"quoted\\\""));
        assert!(mac.contains("\\\\ \\\"x\\\""));
    }
}
