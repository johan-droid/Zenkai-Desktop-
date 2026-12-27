//! Global shortcut parsing, validation, lifecycle management, conflict detection,
//! and honest platform capability abstraction.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Modifier {
    Alt,
    Ctrl,
    Shift,
    Super,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedShortcut {
    pub modifiers: BTreeSet<Modifier>,
    pub key: String,
    pub normalized: String,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ShortcutError {
    #[error("invalid shortcut format: {0}")]
    InvalidFormat(String),
    #[error("global shortcuts unsupported in current session: {0}")]
    UnsupportedSession(String),
    #[error("shortcut conflict: {0} is already registered")]
    Conflict(String),
    #[error("shortcut id already registered: {0}")]
    AlreadyRegistered(String),
    #[error("shortcut id not found: {0}")]
    NotFound(String),
    #[error("platform error: {0}")]
    PlatformError(String),
}

/// Platform-independent specification for the global quick-summon hotkey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalShortcutSpec {
    pub id: &'static str,
    pub accelerator: &'static str,
}

pub const QUICK_SUMMON_SHORTCUT: GlobalShortcutSpec = GlobalShortcutSpec {
    id: "quick-summon",
    accelerator: "CommandOrControl+Shift+Z",
};

/// Parses an accelerator string (e.g., `"CommandOrControl+Shift+Z"`) into a canonical form.
pub fn parse_shortcut(raw: &str) -> Result<ParsedShortcut, ShortcutError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ShortcutError::InvalidFormat("empty shortcut".into()));
    }
    let mut modifiers = BTreeSet::new();
    let mut key: Option<String> = None;

    for token in trimmed.split('+') {
        let part = token.trim();
        if part.is_empty() {
            return Err(ShortcutError::InvalidFormat(format!(
                "empty token in '{raw}'"
            )));
        }
        let lower = part.to_ascii_lowercase();
        let maybe_mod = match lower.as_str() {
            "commandorcontrol" | "cmdorctrl" | "ctrl" | "control" => {
                if cfg!(target_os = "macos")
                    && (lower == "commandorcontrol" || lower == "cmdorctrl")
                {
                    Some(Modifier::Super)
                } else {
                    Some(Modifier::Ctrl)
                }
            }
            "cmd" | "command" | "super" | "meta" => Some(Modifier::Super),
            "alt" | "option" => Some(Modifier::Alt),
            "shift" => Some(Modifier::Shift),
            _ => None,
        };
        if let Some(m) = maybe_mod {
            if !modifiers.insert(m) {
                return Err(ShortcutError::InvalidFormat(format!(
                    "duplicate modifier '{part}' in '{raw}'"
                )));
            }
        } else if key.is_some() {
            return Err(ShortcutError::InvalidFormat(format!(
                "multiple primary keys in '{raw}'"
            )));
        } else if part.len() > 16 || !part.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(ShortcutError::InvalidFormat(format!(
                "unsupported key '{part}' in '{raw}'"
            )));
        } else {
            key = Some(part.to_ascii_uppercase());
        }
    }

    let Some(primary_key) = key else {
        return Err(ShortcutError::InvalidFormat(format!(
            "missing primary key in '{raw}'"
        )));
    };
    if modifiers.is_empty() {
        return Err(ShortcutError::InvalidFormat(format!(
            "global shortcut '{raw}' must include at least one modifier"
        )));
    }

    let mut norm_parts: Vec<String> = modifiers
        .iter()
        .map(|m| match m {
            Modifier::Alt => "Alt".into(),
            Modifier::Ctrl => "Ctrl".into(),
            Modifier::Shift => "Shift".into(),
            Modifier::Super => "Super".into(),
        })
        .collect();
    norm_parts.push(primary_key.clone());

    Ok(ParsedShortcut {
        modifiers,
        key: primary_key,
        normalized: norm_parts.join("+"),
    })
}

/// Describes whether global shortcuts are natively supported on the current session.
pub fn global_shortcut_supported() -> (bool, &'static str) {
    #[cfg(target_os = "linux")]
    {
        if std::env::var("WAYLAND_DISPLAY").is_ok() && std::env::var("DISPLAY").is_err() {
            return (
                false,
                "Pure Wayland sessions restrict arbitrary global hotkey grabbing; org.freedesktop.portal.GlobalShortcuts portal required.",
            );
        }
        (
            false,
            "X11/XWayland detected, but native libX11 XGrabKey backend is not linked (Wayland compositors require org.freedesktop.portal.GlobalShortcuts).",
        )
    }
    #[cfg(target_os = "macos")]
    {
        (
            false,
            "macOS Carbon RegisterEventHotKey/CGEventTap backend is not yet linked and requires Accessibility permission.",
        )
    }
    #[cfg(target_os = "windows")]
    {
        (
            false,
            "Win32 RegisterHotKey disabled: dedicated WM_HOTKEY message-pump thread, callback dispatch, and thread-pinned unregistration are not yet wired.",
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        (false, "Unsupported platform")
    }
}

/// Maps a parsed shortcut into Win32 `RegisterHotKey` `(fsModifiers, vk)` values.
/// Sets `MOD_NOREPEAT` (0x4000) so holding the hotkey does not spam events.
pub fn shortcut_to_win32_vk_mods(shortcut: &ParsedShortcut) -> Result<(u32, u32), ShortcutError> {
    const MOD_ALT: u32 = 0x0001;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_WIN: u32 = 0x0008;
    const MOD_NOREPEAT: u32 = 0x4000;

    let mut mods = MOD_NOREPEAT;
    for m in &shortcut.modifiers {
        match m {
            Modifier::Alt => mods |= MOD_ALT,
            Modifier::Ctrl => mods |= MOD_CONTROL,
            Modifier::Shift => mods |= MOD_SHIFT,
            Modifier::Super => mods |= MOD_WIN,
        }
    }

    let key = shortcut.key.as_str();
    let vk = if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            b as u32
        } else {
            return Err(ShortcutError::InvalidFormat(format!(
                "unsupported Win32 virtual key '{key}'"
            )));
        }
    } else if let Some(rest) = key.strip_prefix('F') {
        let n: u32 = rest.parse().map_err(|_| {
            ShortcutError::InvalidFormat(format!("unsupported Win32 virtual key '{key}'"))
        })?;
        if (1..=12).contains(&n) {
            0x70 + (n - 1) // VK_F1..=VK_F12
        } else {
            return Err(ShortcutError::InvalidFormat(format!(
                "unsupported Win32 function key '{key}'"
            )));
        }
    } else {
        match key {
            "SPACE" => 0x20,
            "ENTER" | "RETURN" => 0x0D,
            "ESCAPE" | "ESC" => 0x1B,
            "TAB" => 0x09,
            "BACKSPACE" => 0x08,
            "DELETE" | "DEL" => 0x2E,
            "UP" => 0x26,
            "DOWN" => 0x28,
            "LEFT" => 0x25,
            "RIGHT" => 0x27,
            _ => {
                return Err(ShortcutError::InvalidFormat(format!(
                    "unsupported Win32 virtual key '{key}'"
                )));
            }
        }
    };

    Ok((mods, vk))
}

/// Maps a parsed shortcut into an X11 keysym name (for XGrabKey / desktop portal metadata).
pub fn shortcut_to_x11_keysym_name(shortcut: &ParsedShortcut) -> Result<String, ShortcutError> {
    let key = shortcut.key.as_str();
    if key.len() == 1 {
        let ch = key.as_bytes()[0];
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Ok(key.to_ascii_lowercase());
        }
    } else if let Some(rest) = key.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=12).contains(&n) {
                return Ok(format!("F{n}"));
            }
        }
    }
    match key {
        "SPACE" => Ok("space".into()),
        "ENTER" | "RETURN" => Ok("Return".into()),
        "ESCAPE" | "ESC" => Ok("Escape".into()),
        "TAB" => Ok("Tab".into()),
        "BACKSPACE" => Ok("BackSpace".into()),
        "DELETE" | "DEL" => Ok("Delete".into()),
        "UP" => Ok("Up".into()),
        "DOWN" => Ok("Down".into()),
        "LEFT" => Ok("Left".into()),
        "RIGHT" => Ok("Right".into()),
        _ => Err(ShortcutError::InvalidFormat(format!(
            "unsupported X11 keysym '{key}'"
        ))),
    }
}

pub trait ShortcutBackend: Send + Sync {
    fn register(&self, id: &str, shortcut: &ParsedShortcut) -> Result<(), ShortcutError>;
    fn unregister(&self, id: &str) -> Result<(), ShortcutError>;
}

/// Honest production shortcut backend.
/// Fails explicitly with `UnsupportedSession` on all platforms until a complete
/// registration + owning message-loop dispatch + application callback +
/// thread-safe unregistration/shutdown lifecycle exists.
#[derive(Default)]
pub struct PlatformShortcutBackend;

impl ShortcutBackend for PlatformShortcutBackend {
    fn register(&self, _id: &str, _shortcut: &ParsedShortcut) -> Result<(), ShortcutError> {
        let (_, reason) = global_shortcut_supported();
        Err(ShortcutError::UnsupportedSession(reason.into()))
    }

    fn unregister(&self, _id: &str) -> Result<(), ShortcutError> {
        Ok(())
    }
}

/// Deterministic in-memory backend for headless lifecycle and conflict tests.
#[derive(Default)]
pub struct MockShortcutBackend {
    active: Arc<Mutex<HashMap<String, String>>>,
    pub fail_next_register: Arc<Mutex<Option<ShortcutError>>>,
}

impl MockShortcutBackend {
    pub fn registered_count(&self) -> usize {
        self.active.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn registered_accelerator(&self, id: &str) -> Option<String> {
        self.active.lock().ok()?.get(id).cloned()
    }
}

impl ShortcutBackend for MockShortcutBackend {
    fn register(&self, id: &str, shortcut: &ParsedShortcut) -> Result<(), ShortcutError> {
        if let Ok(mut f) = self.fail_next_register.lock() {
            if let Some(err) = f.take() {
                return Err(err);
            }
        }
        let mut map = self
            .active
            .lock()
            .map_err(|_| ShortcutError::PlatformError("lock poisoned".into()))?;
        if map.contains_key(id) {
            return Err(ShortcutError::AlreadyRegistered(id.into()));
        }
        if map.values().any(|v| v == &shortcut.normalized) {
            return Err(ShortcutError::Conflict(shortcut.normalized.clone()));
        }
        map.insert(id.into(), shortcut.normalized.clone());
        Ok(())
    }

    fn unregister(&self, id: &str) -> Result<(), ShortcutError> {
        let mut map = self
            .active
            .lock()
            .map_err(|_| ShortcutError::PlatformError("lock poisoned".into()))?;
        if map.remove(id).is_none() {
            return Err(ShortcutError::NotFound(id.into()));
        }
        Ok(())
    }
}

/// Manages registered global shortcuts with conflict detection, failure recovery,
/// and automatic unregistration on drop.
pub struct ShortcutManager {
    backend: Arc<dyn ShortcutBackend>,
    entries: Mutex<HashMap<String, ParsedShortcut>>,
}

impl ShortcutManager {
    pub fn new(backend: Arc<dyn ShortcutBackend>) -> Self {
        Self {
            backend,
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn register(&self, id: &str, accelerator: &str) -> Result<ParsedShortcut, ShortcutError> {
        let parsed = parse_shortcut(accelerator)?;
        {
            let entries = self
                .entries
                .lock()
                .map_err(|_| ShortcutError::PlatformError("lock poisoned".into()))?;
            if entries.contains_key(id) {
                return Err(ShortcutError::AlreadyRegistered(id.into()));
            }
            if entries.values().any(|v| v.normalized == parsed.normalized) {
                return Err(ShortcutError::Conflict(parsed.normalized.clone()));
            }
        }
        self.backend.register(id, &parsed)?;
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(id.into(), parsed.clone());
        }
        Ok(parsed)
    }

    pub fn unregister(&self, id: &str) -> Result<(), ShortcutError> {
        let removed = self
            .entries
            .lock()
            .map_err(|_| ShortcutError::PlatformError("lock poisoned".into()))?
            .remove(id);
        if removed.is_none() {
            return Err(ShortcutError::NotFound(id.into()));
        }
        self.backend.unregister(id)
    }

    pub fn unregister_all(&self) {
        let ids: Vec<String> = self
            .entries
            .lock()
            .map(|mut m| m.drain().map(|(k, _)| k).collect())
            .unwrap_or_default();
        for id in ids {
            let _ = self.backend.unregister(&id);
        }
    }

    pub fn count(&self) -> usize {
        self.entries.lock().map(|m| m.len()).unwrap_or(0)
    }
}

impl Drop for ShortcutManager {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates_shortcut_accelerators() {
        let s = parse_shortcut("CommandOrControl+Shift+z").unwrap();
        assert_eq!(s.key, "Z");
        assert!(s.modifiers.contains(&Modifier::Shift));

        assert!(parse_shortcut("").is_err());
        assert!(parse_shortcut("Z").is_err());
        assert!(parse_shortcut("Ctrl+Ctrl+Z").is_err());
        assert!(parse_shortcut("Ctrl+Shift+").is_err());
        assert!(parse_shortcut("Ctrl+A+B").is_err());
    }

    #[test]
    fn manager_handles_conflicts_recovery_and_drop_cleanup() {
        let mock = Arc::new(MockShortcutBackend::default());
        {
            let mgr = ShortcutManager::new(mock.clone());
            let parsed = mgr
                .register(QUICK_SUMMON_SHORTCUT.id, QUICK_SUMMON_SHORTCUT.accelerator)
                .unwrap();
            assert_eq!(mock.registered_count(), 1);
            assert_eq!(
                mock.registered_accelerator("quick-summon"),
                Some(parsed.normalized)
            );

            // Conflict rejected cleanly.
            assert!(matches!(
                mgr.register("dup", QUICK_SUMMON_SHORTCUT.accelerator),
                Err(ShortcutError::Conflict(_))
            ));
            // Backend failure leaves manager state consistent for retry/recovery.
            *mock.fail_next_register.lock().unwrap() =
                Some(ShortcutError::PlatformError("busy".into()));
            assert!(mgr.register("alt-summon", "Alt+Shift+K").is_err());
            assert_eq!(mgr.count(), 1);
            mgr.register("alt-summon", "Alt+Shift+K").unwrap();
            assert_eq!(mgr.count(), 2);

            mgr.unregister("alt-summon").unwrap();
            assert_eq!(mgr.count(), 1);
        }
        // Dropping manager unregisters all remaining shortcuts cleanly.
        assert_eq!(mock.registered_count(), 0);
    }

    #[test]
    fn platform_backend_fails_honestly_without_fake_ok() {
        let backend = PlatformShortcutBackend;
        let parsed = parse_shortcut("Ctrl+Shift+Z").unwrap();
        let (supported, reason) = global_shortcut_supported();
        assert!(!supported);
        assert!(!reason.is_empty());
        assert!(matches!(
            backend.register("quick-summon", &parsed),
            Err(ShortcutError::UnsupportedSession(_))
        ));
    }

    #[test]
    fn maps_shortcuts_to_win32_and_x11_codes() {
        let parsed = parse_shortcut("Ctrl+Shift+Z").unwrap();
        let (mods, vk) = shortcut_to_win32_vk_mods(&parsed).unwrap();
        assert_eq!(mods, 0x4000 | 0x0002 | 0x0004); // MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT
        assert_eq!(vk, b'Z' as u32);
        assert_eq!(shortcut_to_x11_keysym_name(&parsed).unwrap(), "z");

        let f12 = parse_shortcut("Alt+F12").unwrap();
        let (fmods, fvk) = shortcut_to_win32_vk_mods(&f12).unwrap();
        assert_eq!(fmods, 0x4000 | 0x0001);
        assert_eq!(fvk, 0x70 + 11);
        assert_eq!(shortcut_to_x11_keysym_name(&f12).unwrap(), "F12");

        let unsupported = parse_shortcut("Ctrl+F13").unwrap();
        assert!(shortcut_to_win32_vk_mods(&unsupported).is_err());
        assert!(shortcut_to_x11_keysym_name(&unsupported).is_err());
    }
}
