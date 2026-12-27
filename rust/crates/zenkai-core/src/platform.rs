use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeepLinkAction {
    /// Legacy implicit/token deep link kept for Electron compatibility.
    AuthCallback {
        token: String,
    },
    /// PKCE authorization code callback (preferred desktop flow; no persistent tokens in URI).
    AuthCodeCallback {
        code: String,
        state: Option<String>,
    },
    /// OAuth provider error or user cancellation callback.
    AuthError {
        error: String,
        description: Option<String>,
        state: Option<String>,
    },
    OpenAnime {
        id: u64,
        episode: Option<u32>,
    },
}

fn has_control_or_ws(s: &str) -> bool {
    s.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Extracts a query or fragment parameter value from a `zenkai://` URL without logging sensitive data.
fn extract_auth_param(url: &Url, key: &str) -> Option<String> {
    if let Some((_, val)) = url.query_pairs().find(|(k, _)| k == key) {
        let s = val.into_owned();
        if !s.is_empty() {
            return Some(s);
        }
    }
    if let Some(frag) = url.fragment() {
        let clean = frag.trim_start_matches('#').trim_start_matches('?');
        if !clean.is_empty() {
            if let Ok(parsed) = Url::parse(&format!("https://zenkai.local/?{clean}")) {
                if let Some((_, val)) = parsed.query_pairs().find(|(k, _)| k == key) {
                    let s = val.into_owned();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
    }
    None
}

/// Validates and parses incoming `zenkai://` deep links without executing arbitrary payloads.
pub fn parse_deep_link(raw: &str) -> Option<DeepLinkAction> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "zenkai" {
        return None;
    }
    match url.host_str()? {
        "auth" => {
            // Priority 1: explicit OAuth error / cancellation callback.
            if let Some(error) = extract_auth_param(&url, "error") {
                if error.len() > 128 || error.chars().any(|c| c.is_control()) {
                    return None;
                }
                let description = extract_auth_param(&url, "error_description")
                    .filter(|d| d.len() <= 512 && !d.chars().any(|c| c.is_control()));
                let state = extract_auth_param(&url, "state")
                    .or_else(|| extract_auth_param(&url, "zk_state"))
                    .filter(|s| s.len() <= 256 && !has_control_or_ws(s));
                return Some(DeepLinkAction::AuthError {
                    error,
                    description,
                    state,
                });
            }
            // Priority 2: PKCE authorization code (single-use; never transfers persistent tokens).
            if let Some(code) = extract_auth_param(&url, "code") {
                if code.len() > 2048 || has_control_or_ws(&code) {
                    return None;
                }
                let state = extract_auth_param(&url, "state")
                    .or_else(|| extract_auth_param(&url, "zk_state"))
                    .filter(|s| s.len() <= 256 && !has_control_or_ws(s));
                return Some(DeepLinkAction::AuthCodeCallback { code, state });
            }
            // Priority 3: legacy token / implicit grant compatibility.
            if let Some(token) = extract_auth_param(&url, "token") {
                if token.len() > 8192 {
                    return None;
                }
                return Some(DeepLinkAction::AuthCallback { token });
            }
            if let Some(access) = extract_auth_param(&url, "access_token") {
                if access.len() > 4096 {
                    return None;
                }
                let refresh = extract_auth_param(&url, "refresh_token");
                let token = if let Some(ref rt) = refresh {
                    if rt.len() > 4096 {
                        return None;
                    }
                    let mut builder = Url::parse("https://zenkai.local").ok()?;
                    builder
                        .query_pairs_mut()
                        .append_pair("access_token", &access)
                        .append_pair("refresh_token", rt);
                    builder.query()?.to_string()
                } else {
                    access
                };
                if token.is_empty() || token.len() > 8192 {
                    return None;
                }
                return Some(DeepLinkAction::AuthCallback { token });
            }
            None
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_token_and_oauth_access_token_deep_links() {
        assert_eq!(
            parse_deep_link("zenkai://auth?token=tok_123"),
            Some(DeepLinkAction::AuthCallback {
                token: "tok_123".into()
            })
        );
        assert_eq!(
            parse_deep_link("zenkai://auth/callback?access_token=jwt_abc&refresh_token=ref_xyz&token_type=bearer"),
            Some(DeepLinkAction::AuthCallback {
                token: "access_token=jwt_abc&refresh_token=ref_xyz".into()
            })
        );
        assert_eq!(
            parse_deep_link("zenkai://auth/callback#access_token=frag_jwt&refresh_token=frag_ref"),
            Some(DeepLinkAction::AuthCallback {
                token: "access_token=frag_jwt&refresh_token=frag_ref".into()
            })
        );
        assert_eq!(
            parse_deep_link("zenkai://auth/callback?access_token=only_access"),
            Some(DeepLinkAction::AuthCallback {
                token: "only_access".into()
            })
        );
        assert_eq!(parse_deep_link("zenkai://auth/callback"), None);
        assert_eq!(
            parse_deep_link("zenkai://anime/21?token=should_ignore"),
            Some(DeepLinkAction::OpenAnime {
                id: 21,
                episode: None
            })
        );
    }

    #[test]
    fn parses_pkce_auth_code_and_error_deep_links() {
        assert_eq!(
            parse_deep_link("zenkai://auth/callback?code=pkce_code_123&state=st_abc"),
            Some(DeepLinkAction::AuthCodeCallback {
                code: "pkce_code_123".into(),
                state: Some("st_abc".into()),
            })
        );
        assert_eq!(
            parse_deep_link("zenkai://auth/callback?code=pkce_no_state"),
            Some(DeepLinkAction::AuthCodeCallback {
                code: "pkce_no_state".into(),
                state: None,
            })
        );
        assert_eq!(
            parse_deep_link("zenkai://auth/callback?code=pkce_zk&zk_state=nonce_42"),
            Some(DeepLinkAction::AuthCodeCallback {
                code: "pkce_zk".into(),
                state: Some("nonce_42".into()),
            })
        );
        assert_eq!(
            parse_deep_link(
                "zenkai://auth/callback?error=access_denied&error_description=User+cancelled&state=st_1"
            ),
            Some(DeepLinkAction::AuthError {
                error: "access_denied".into(),
                description: Some("User cancelled".into()),
                state: Some("st_1".into()),
            })
        );
        // Oversized code rejected
        let huge = format!("zenkai://auth/callback?code={}", "a".repeat(2049));
        assert_eq!(parse_deep_link(&huge), None);
        // Code with embedded whitespace rejected
        assert_eq!(
            parse_deep_link("zenkai://auth/callback?code=bad%20code"),
            None
        );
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
