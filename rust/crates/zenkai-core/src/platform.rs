use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeepLinkAction {
    AuthCallback { token: String },
    OpenAnime { id: u64, episode: Option<u32> },
}

/// Validates and parses incoming `zenkai://` deep links without executing arbitrary payloads.
pub fn parse_deep_link(raw: &str) -> Option<DeepLinkAction> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "zenkai" {
        return None;
    }
    match url.host_str()? {
        "auth" => {
            let token = url
                .query_pairs()
                .find(|(k, _)| k == "token")
                .map(|(_, v)| v.into_owned())?;
            if token.is_empty() || token.len() > 4096 {
                return None;
            }
            Some(DeepLinkAction::AuthCallback { token })
        }
        "anime" => {
            let id = url.path_segments()?.next()?.parse::<u64>().ok()?;
            let episode = url
                .query_pairs()
                .find(|(k, _)| k == "ep")
                .and_then(|(_, v)| v.parse::<u32>().ok());
            Some(DeepLinkAction::OpenAnime { id, episode })
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformCapabilities {
    pub os: String,
    pub arch: String,
    pub discord_ipc_socket_present: bool,
    pub desktop_tray_indicator_present: bool,
}

pub fn probe_platform_capabilities() -> PlatformCapabilities {
    let discord_ipc_socket_present = {
        #[cfg(unix)]
        {
            let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
            std::path::Path::new(&runtime_dir)
                .join("discord-ipc-0")
                .exists()
        }
        #[cfg(not(unix))]
        {
            false
        }
    };

    let desktop_tray_indicator_present = std::env::var("XDG_CURRENT_DESKTOP").is_ok()
        || cfg!(target_os = "windows")
        || cfg!(target_os = "macos");

    PlatformCapabilities {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        discord_ipc_socket_present,
        desktop_tray_indicator_present,
    }
}
