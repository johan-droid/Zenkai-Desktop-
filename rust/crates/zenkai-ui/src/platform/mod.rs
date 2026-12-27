pub mod lifecycle;
pub mod notifications;
pub mod oauth;
pub mod shortcuts;

pub use lifecycle::{
    map_tray_event, should_pause_on_power_event, IsolatedSingleInstance, MockTrayBackend,
    PowerEventDeduper, SingleInstanceBackend, TrayAction, TrayBackend, TrayState,
};
pub use notifications::{
    sanitize_notification_text, NativeNotificationSink, NoopNotificationSink,
    NotificationPermission, NotificationSink, NotificationSpec, NotificationStatus,
};
pub use oauth::{
    configured_supabase_origin, is_allowed_auth_storage_key, OAuthAttemptManager, OAuthError,
    PendingOAuthInfo, DEFAULT_OAUTH_TIMEOUT_SECS,
};
pub use shortcuts::{
    global_shortcut_supported, parse_shortcut, shortcut_to_win32_vk_mods,
    shortcut_to_x11_keysym_name, GlobalShortcutSpec, MockShortcutBackend, Modifier, ParsedShortcut,
    PlatformShortcutBackend, ShortcutBackend, ShortcutError, ShortcutManager,
    QUICK_SUMMON_SHORTCUT,
};

use std::path::Path;
use zenkai_core::WindowState;

/// Parses POSIX `df -Pk` output and returns available bytes.
#[cfg(any(unix, test))]
pub fn parse_posix_df_avail_bytes(stdout: &str) -> u64 {
    let Some(line) = stdout.lines().rfind(|l| !l.trim().is_empty()) else {
        return 0;
    };
    let cols: Vec<&str> = line.split_whitespace().collect();
    if let Some(pct_idx) = cols.iter().position(|c| c.ends_with('%')) {
        if pct_idx >= 1 {
            if let Ok(kb) = cols[pct_idx - 1].parse::<u64>() {
                return kb.saturating_mul(1024);
            }
        }
    }
    0
}

/// Queries free disk bytes on the volume hosting `dir`.
pub fn fs_free_bytes(dir: &Path) -> u64 {
    #[cfg(unix)]
    {
        if let Ok(out) = std::process::Command::new("df")
            .arg("-Pk")
            .arg(dir)
            .output()
        {
            if out.status.success() {
                return parse_posix_df_avail_bytes(&String::from_utf8_lossy(&out.stdout));
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(out) = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "$p = (Resolve-Path -LiteralPath $env:ZENKAI_DISK_PATH).Path; [System.IO.DriveInfo]::new([System.IO.Path]::GetPathRoot($p)).AvailableFreeSpace",
            ])
            .env("ZENKAI_DISK_PATH", dir)
            .output()
        {
            if out.status.success() {
                if let Ok(n) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                    return n;
                }
            }
        }
    }
    0
}

/// Launches a validated local file path or safe external URI via the OS handler.
/// Unix child processes are reaped on a detached waiter thread to prevent zombies.
pub fn open_with_os_launcher(target: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let mut child = std::process::Command::new("xdg-open").arg(target).spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let mut child = std::process::Command::new("open").arg(target).spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let op: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file: Vec<u16> = std::ffi::OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if rc <= 32 {
            anyhow::bail!("ShellExecuteW failed with code {rc}");
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = target;
        anyhow::bail!("unsupported OS launcher");
    }
}

/// Sanitizes persisted window bounds before applying them to Tao so corrupt or
/// off-screen values can never produce an unusable or zero-sized window.
pub fn clamp_window_state(
    state: &WindowState,
    min_width: u32,
    min_height: u32,
    max_width: u32,
    max_height: u32,
) -> WindowState {
    let width = state.width.clamp(min_width, max_width);
    let height = state.height.clamp(min_height, max_height);
    let x = if (-10_000..=20_000).contains(&state.x) {
        state.x
    } else {
        0
    };
    let y = if (-10_000..=20_000).contains(&state.y) {
        state.y
    } else {
        0
    };
    WindowState {
        x,
        y,
        width,
        height,
        maximized: state.maximized,
    }
}

/// Canonical URL for the external web portal fallback (`window:loadWebPortal`).
pub fn resolve_web_portal_url() -> String {
    let raw = std::env::var("ZENKAI_WEB_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://zenkai-web.pages.dev/".to_string());
    zenkai_core::validate_external_launch_uri(&raw)
        .unwrap_or_else(|_| "https://zenkai-web.pages.dev/".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_corrupt_window_state_bounds() {
        let clamped = clamp_window_state(
            &WindowState {
                x: 999_999,
                y: -50_000,
                width: 100,
                height: 99_999,
                maximized: true,
            },
            960,
            640,
            3840,
            2160,
        );
        assert_eq!(clamped.x, 0);
        assert_eq!(clamped.y, 0);
        assert_eq!(clamped.width, 960);
        assert_eq!(clamped.height, 2160);
        assert!(clamped.maximized);
    }
}
