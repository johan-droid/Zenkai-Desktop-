use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use thiserror::Error;
use zenkai_core::{
    generate_oauth_state, sha256_hex, validate_oauth_authorize_url, DEFAULT_SUPABASE_ORIGIN,
    DESKTOP_OAUTH_REDIRECT_URI,
};

pub const DEFAULT_OAUTH_TIMEOUT_SECS: u64 = 300;
const MAX_REPLAY_CACHE: usize = 128;
const MAX_BUFFERED_CALLBACKS: usize = 8;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OAuthError {
    #[error("an OAuth sign-in attempt is already in progress")]
    AlreadyInProgress,
    #[error("no active desktop OAuth sign-in attempt")]
    NoActiveAttempt,
    #[error("desktop OAuth sign-in attempt expired")]
    AttemptExpired,
    #[error("invalid OAuth redirect URI: {0}")]
    InvalidRedirectUri(String),
    #[error("OAuth state mismatch")]
    StateMismatch,
    #[error("OAuth authorization code already used (replay rejected)")]
    ReplayDetected,
    #[error("invalid OAuth parameter: {0}")]
    InvalidParam(String),
    #[error("OAuth security policy rejected URL: {0}")]
    SecurityRejected(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingOAuthInfo {
    #[serde(rename = "redirectUri")]
    pub redirect_uri: String,
    pub state: String,
    #[serde(rename = "expiresInSecs")]
    pub expires_in_secs: u64,
}

#[derive(Debug, Clone)]
struct ActiveAttempt {
    redirect_uri: String,
    state: String,
    expires_at: Instant,
}

#[derive(Default)]
struct OAuthInner {
    active: Option<ActiveAttempt>,
    consumed_code_hashes: HashSet<String>,
    consumed_order: VecDeque<String>,
    buffered_callbacks: VecDeque<Value>,
}

/// Manages the lifecycle of a single desktop-initiated Supabase PKCE OAuth attempt.
///
/// Binding model (verified against `@supabase/auth-js` v2.119.0 `GoTrueClient.js`):
/// - Supabase manages its own internal `state` JWT and does NOT echo an app-level `state`
///   parameter to exact-match `redirect_to=zenkai://auth/callback` (adding extra query
///   parameters can break exact allow-list matching).
/// - Cryptographic code-to-client binding is provided by **PKCE** (`code_challenge` /
///   `code_verifier`, S256).
/// - This manager enforces **active desktop attempt correlation**: single in-flight attempt,
///   TTL expiration, explicit cancellation (including on shutdown/logout), rejection of
///   unsolicited callbacks (`NoActiveAttempt`), constant-time `state` verification whenever
///   a callback does carry `state` / `zk_state`, bounded SHA-256 replay rejection (raw codes
///   are never retained), and bounded early-callback buffering.
///
/// Cold-start limitation: if the initiating desktop process exits before the callback arrives,
/// the callback fails closed with `NoActiveAttempt`.
pub struct OAuthAttemptManager {
    inner: Mutex<OAuthInner>,
}

impl Default for OAuthAttemptManager {
    fn default() -> Self {
        Self::new()
    }
}

fn ct_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn validate_client_state(s: &str) -> Result<String, OAuthError> {
    let t = s.trim();
    if t.len() < 16 || t.len() > 256 {
        return Err(OAuthError::InvalidParam(
            "state must be 16..=256 characters".into(),
        ));
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(OAuthError::InvalidParam(
            "state must contain only URL-safe characters".into(),
        ));
    }
    Ok(t.to_string())
}

/// Resolves the allowed Supabase project origin from `ZENKAI_SUPABASE_URL` / `VITE_SUPABASE_URL`,
/// falling back to the repository's default Supabase project URL.
pub fn configured_supabase_origin() -> String {
    std::env::var("ZENKAI_SUPABASE_URL")
        .or_else(|_| std::env::var("VITE_SUPABASE_URL"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.contains("placeholder"))
        .unwrap_or_else(|| DEFAULT_SUPABASE_ORIGIN.to_string())
}

/// Restricts OS keyring IPC access for Supabase auth strictly to `sb-*` auth keys so the
/// renderer can never read or overwrite unrelated secrets (e.g. TMDB credentials).
pub fn is_allowed_auth_storage_key(key: &str) -> bool {
    if key.is_empty() || key.len() > 128 {
        return false;
    }
    if !key.starts_with("sb-") && !key.starts_with("zenkai-auth-") {
        return false;
    }
    key.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

impl OAuthAttemptManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(OAuthInner::default()),
        }
    }

    /// Starts a new pending desktop OAuth attempt. Rejects duplicate concurrent attempts.
    pub fn begin(
        &self,
        redirect_uri: Option<&str>,
        client_state: Option<&str>,
        timeout_secs: Option<u64>,
    ) -> Result<PendingOAuthInfo, OAuthError> {
        let now = Instant::now();
        self.begin_at(redirect_uri, client_state, timeout_secs, now)
    }

    pub fn begin_at(
        &self,
        redirect_uri: Option<&str>,
        client_state: Option<&str>,
        timeout_secs: Option<u64>,
        now: Instant,
    ) -> Result<PendingOAuthInfo, OAuthError> {
        let uri = redirect_uri.unwrap_or(DESKTOP_OAUTH_REDIRECT_URI).trim();
        if uri != DESKTOP_OAUTH_REDIRECT_URI {
            return Err(OAuthError::InvalidRedirectUri(format!(
                "only {DESKTOP_OAUTH_REDIRECT_URI} is permitted"
            )));
        }
        let state = match generate_oauth_state() {
            Ok(s) => s,
            Err(_) => {
                if let Some(cs) = client_state {
                    validate_client_state(cs)?
                } else {
                    return Err(OAuthError::InvalidParam(
                        "OS CSPRNG unavailable and no client state provided".into(),
                    ));
                }
            }
        };
        let ttl = timeout_secs
            .unwrap_or(DEFAULT_OAUTH_TIMEOUT_SECS)
            .clamp(10, 600);
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| OAuthError::InvalidParam("OAuth lock poisoned".into()))?;
        if let Some(ref existing) = inner.active {
            if now < existing.expires_at {
                return Err(OAuthError::AlreadyInProgress);
            }
        }
        inner.active = Some(ActiveAttempt {
            redirect_uri: uri.to_string(),
            state: state.clone(),
            expires_at: now + Duration::from_secs(ttl),
        });
        Ok(PendingOAuthInfo {
            redirect_uri: uri.to_string(),
            state,
            expires_in_secs: ttl,
        })
    }

    /// Cancels any active OAuth attempt and discards buffered auth callbacks.
    pub fn cancel(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.active = None;
            inner.buffered_callbacks.clear();
        }
    }

    pub fn has_active_attempt(&self) -> bool {
        self.has_active_attempt_at(Instant::now())
    }

    pub fn has_active_attempt_at(&self, now: Instant) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.active.as_ref().map(|a| now < a.expires_at))
            .unwrap_or(false)
    }

    /// Validates an authorize URL against the active attempt and Supabase PKCE security policy.
    pub fn validate_authorize_url(
        &self,
        raw_url: &str,
        allowed_supabase_origin: &str,
    ) -> Result<String, OAuthError> {
        if !self.has_active_attempt() {
            return Err(OAuthError::NoActiveAttempt);
        }
        validate_oauth_authorize_url(raw_url, allowed_supabase_origin)
            .map_err(|e| OAuthError::SecurityRejected(e.to_string()))
    }

    /// Consumes a PKCE authorization code callback for the active attempt.
    /// Returns a JSON event payload safe to forward to the renderer's `auth:callback` listener.
    pub fn consume_auth_code(
        &self,
        code: &str,
        callback_state: Option<&str>,
    ) -> Result<Value, OAuthError> {
        self.consume_auth_code_at(code, callback_state, Instant::now())
    }

    pub fn consume_auth_code_at(
        &self,
        code: &str,
        callback_state: Option<&str>,
        now: Instant,
    ) -> Result<Value, OAuthError> {
        if code.is_empty()
            || code.len() > 2048
            || code.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(OAuthError::InvalidParam(
                "invalid authorization code".into(),
            ));
        }
        let code_hash = sha256_hex(code.as_bytes());
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| OAuthError::InvalidParam("OAuth lock poisoned".into()))?;
        if inner.consumed_code_hashes.contains(&code_hash) {
            return Err(OAuthError::ReplayDetected);
        }
        let Some(ref attempt) = inner.active else {
            return Err(OAuthError::NoActiveAttempt);
        };
        if now >= attempt.expires_at {
            inner.active = None;
            return Err(OAuthError::AttemptExpired);
        }
        if let Some(cb_state) = callback_state {
            if !ct_eq(&attempt.state, cb_state) {
                return Err(OAuthError::StateMismatch);
            }
        }
        let redirect_uri = attempt.redirect_uri.clone();
        // Single-use: clear active attempt and remember SHA-256 hash of code only.
        inner.active = None;
        if inner.consumed_order.len() >= MAX_REPLAY_CACHE {
            if let Some(oldest) = inner.consumed_order.pop_front() {
                inner.consumed_code_hashes.remove(&oldest);
            }
        }
        inner.consumed_order.push_back(code_hash.clone());
        inner.consumed_code_hashes.insert(code_hash);
        Ok(json!({
            "code": code,
            "state": callback_state,
            "redirectUri": redirect_uri,
        }))
    }

    /// Consumes an OAuth error / user-cancellation callback for the active attempt.
    pub fn consume_auth_error(
        &self,
        error: &str,
        description: Option<&str>,
        callback_state: Option<&str>,
    ) -> Result<Value, OAuthError> {
        self.consume_auth_error_at(error, description, callback_state, Instant::now())
    }

    pub fn consume_auth_error_at(
        &self,
        error: &str,
        description: Option<&str>,
        callback_state: Option<&str>,
        now: Instant,
    ) -> Result<Value, OAuthError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| OAuthError::InvalidParam("OAuth lock poisoned".into()))?;
        let Some(ref attempt) = inner.active else {
            return Err(OAuthError::NoActiveAttempt);
        };
        if now >= attempt.expires_at {
            inner.active = None;
            return Err(OAuthError::AttemptExpired);
        }
        if let Some(cb_state) = callback_state {
            if !ct_eq(&attempt.state, cb_state) {
                return Err(OAuthError::StateMismatch);
            }
        }
        inner.active = None;
        Ok(json!({
            "error": error,
            "errorDescription": description,
            "state": callback_state,
        }))
    }

    /// Buffers an auth callback payload arriving before the renderer registers `onAuthCallback`.
    pub fn buffer_callback(&self, payload: Value) {
        if let Ok(mut inner) = self.inner.lock() {
            if inner.buffered_callbacks.len() >= MAX_BUFFERED_CALLBACKS {
                inner.buffered_callbacks.pop_front();
            }
            inner.buffered_callbacks.push_back(payload);
        }
    }

    /// Drains any buffered auth callback payloads in arrival order (single delivery).
    pub fn drain_buffered_callbacks(&self) -> Vec<Value> {
        self.inner
            .lock()
            .map(|mut inner| inner.buffered_callbacks.drain(..).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_attempt_prevents_duplicates_validates_state_and_blocks_replay() {
        let mgr = OAuthAttemptManager::new();
        let t0 = Instant::now();

        // Wrong redirect URI rejected
        assert_eq!(
            mgr.begin_at(Some("https://evil.example/cb"), None, None, t0)
                .unwrap_err(),
            OAuthError::InvalidRedirectUri("only zenkai://auth/callback is permitted".to_string())
        );

        // Start succeeds
        let info = mgr
            .begin_at(Some(DESKTOP_OAUTH_REDIRECT_URI), None, Some(60), t0)
            .unwrap();
        assert_eq!(info.redirect_uri, DESKTOP_OAUTH_REDIRECT_URI);
        assert!(info.state.len() >= 16);

        // Duplicate attempt rejected while unexpired
        assert_eq!(
            mgr.begin_at(Some(DESKTOP_OAUTH_REDIRECT_URI), None, Some(60), t0)
                .unwrap_err(),
            OAuthError::AlreadyInProgress
        );

        // Invalid state rejected without consuming the active attempt
        assert_eq!(
            mgr.consume_auth_code_at("code_1", Some("wrong_state"), t0)
                .unwrap_err(),
            OAuthError::StateMismatch
        );
        assert!(mgr.has_active_attempt_at(t0));

        // Valid code consumed once
        let payload = mgr
            .consume_auth_code_at("code_1", Some(&info.state), t0)
            .unwrap();
        assert_eq!(payload["code"], "code_1");
        assert!(!mgr.has_active_attempt_at(t0));

        // Replay of same code rejected even after starting a new attempt
        let info2 = mgr
            .begin_at(Some(DESKTOP_OAUTH_REDIRECT_URI), None, Some(60), t0)
            .unwrap();
        assert_eq!(
            mgr.consume_auth_code_at("code_1", Some(&info2.state), t0)
                .unwrap_err(),
            OAuthError::ReplayDetected
        );

        // Cancellation clears active attempt and buffered callbacks
        mgr.buffer_callback(json!({ "code": "early_code" }));
        mgr.cancel();
        assert!(!mgr.has_active_attempt_at(t0));
        assert!(mgr.drain_buffered_callbacks().is_empty());

        // Expiration enforced deterministically without sleep
        let _info3 = mgr
            .begin_at(Some(DESKTOP_OAUTH_REDIRECT_URI), None, Some(10), t0)
            .unwrap();
        assert_eq!(
            mgr.consume_auth_code_at("code_exp", None, t0 + Duration::from_secs(11))
                .unwrap_err(),
            OAuthError::AttemptExpired
        );
        // After expiry, a new attempt can begin
        assert!(mgr
            .begin_at(
                Some(DESKTOP_OAUTH_REDIRECT_URI),
                None,
                Some(10),
                t0 + Duration::from_secs(12)
            )
            .is_ok());
    }

    #[test]
    fn oauth_buffers_early_callbacks_and_restricts_storage_keys() {
        let mgr = OAuthAttemptManager::new();
        mgr.buffer_callback(json!({ "code": "c1" }));
        let first = mgr.drain_buffered_callbacks();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0]["code"], "c1");
        // Second drain is empty (single delivery)
        assert!(mgr.drain_buffered_callbacks().is_empty());

        assert!(is_allowed_auth_storage_key(
            "sb-wcvazatblggnbnrguopj-auth-token"
        ));
        assert!(is_allowed_auth_storage_key(
            "sb-wcvazatblggnbnrguopj-auth-token-code-verifier"
        ));
        assert!(!is_allowed_auth_storage_key("tmdb_api_key"));
        assert!(!is_allowed_auth_storage_key("../sb-evil"));
        assert!(!is_allowed_auth_storage_key(""));
    }

    #[test]
    fn oauth_error_callback_clears_attempt() {
        let mgr = OAuthAttemptManager::new();
        let t0 = Instant::now();
        let info = mgr
            .begin_at(Some(DESKTOP_OAUTH_REDIRECT_URI), None, Some(60), t0)
            .unwrap();
        assert_eq!(
            mgr.consume_auth_error_at("access_denied", Some("User declined"), Some("bad"), t0)
                .unwrap_err(),
            OAuthError::StateMismatch
        );
        let ev = mgr
            .consume_auth_error_at(
                "access_denied",
                Some("User declined"),
                Some(&info.state),
                t0,
            )
            .unwrap();
        assert_eq!(ev["error"], "access_denied");
        assert!(!mgr.has_active_attempt_at(t0));
    }

    #[test]
    fn oauth_authorize_url_requires_active_attempt() {
        let mgr = OAuthAttemptManager::new();
        let url = "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/authorize?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback&code_challenge=abc123def456ghi789&code_challenge_method=S256";
        assert_eq!(
            mgr.validate_authorize_url(url, DEFAULT_SUPABASE_ORIGIN)
                .unwrap_err(),
            OAuthError::NoActiveAttempt
        );
        mgr.begin(Some(DESKTOP_OAUTH_REDIRECT_URI), None, Some(60))
            .unwrap();
        assert!(mgr
            .validate_authorize_url(url, DEFAULT_SUPABASE_ORIGIN)
            .is_ok());
    }
}
