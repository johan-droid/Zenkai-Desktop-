use sha2::{Digest, Sha256, Sha512};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use thiserror::Error;
use tokio::net::lookup_host;
use url::Url;

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("disallowed URL scheme: {0}")]
    DisallowedScheme(String),
    #[error("blocked private or loopback host: {0}")]
    BlockedHost(String),
    #[error("DNS resolution failed or returned blocked IP: {0}")]
    DnsBlocked(String),
    #[error("path escapes allowed root: {0}")]
    PathEscape(String),
    #[error("blocked executable file: {0}")]
    BlockedExecutable(String),
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("redirect blocked: {0}")]
    RedirectBlocked(String),
    #[error("response exceeds maximum size limit ({max_bytes} bytes)")]
    SizeLimitExceeded { max_bytes: u64 },
    #[error("disallowed API path: {0}")]
    InvalidApiPath(String),
    #[error("io error: {0}")]
    Io(String),
}

/// 512 MiB upper bound for downloaded update packages.
pub const MAX_UPDATE_BYTES: usize = 512 * 1024 * 1024;
/// 4 GiB upper bound for a single media file or HLS stream.
pub const MAX_MEDIA_BYTES: u64 = 4 * 1024 * 1024 * 1024;

pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments (192.0.0.0/24)
        || (o[0] == 192 && o[1] == 0 && o[2] == 2) // TEST-NET-1 (192.0.2.0/24)
        || (o[0] == 192 && o[1] == 88 && o[2] == 99) // Deprecated 6to4 relay (192.88.99.0/24)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // Benchmarking (198.18.0.0/15)
        || (o[0] == 198 && o[1] == 51 && o[2] == 100) // TEST-NET-2 (198.51.100.0/24)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113) // TEST-NET-3 (203.0.113.0/24)
        || o[0] >= 240 // Reserved (240.0.0.0/4)
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_v4(v4);
    }
    let seg = ip.segments();
    // Block deprecated IPv4-compatible (::a.b.c.d) and RFC 2765 IPv4-translated (::ffff:0:a.b.c.d).
    let is_v4_compat =
        seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0;
    let is_v4_translated =
        seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0xffff && seg[5] == 0;
    if is_v4_compat || is_v4_translated {
        let v4 = Ipv4Addr::from([
            (seg[6] >> 8) as u8,
            (seg[6] & 0xff) as u8,
            (seg[7] >> 8) as u8,
            (seg[7] & 0xff) as u8,
        ]);
        if is_private_v4(v4) {
            return true;
        }
    }
    // Block NAT64 well-known prefix (64:ff9b::/96) embedding private IPv4.
    if seg[0] == 0x0064
        && seg[1] == 0xff9b
        && seg[2] == 0
        && seg[3] == 0
        && seg[4] == 0
        && seg[5] == 0
    {
        return true;
    }
    // Block 6to4 (2002::/16), documentation (2001:db8::/32), benchmarking (2001:2::/48),
    // deprecated site-local (fec0::/10), and discard-only (100::/64).
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
        || (seg[0] & 0xffc0) == 0xfec0
        || seg[0] == 0x2002
        || (seg[0] == 0x2001 && seg[1] == 0x0db8)
        || (seg[0] == 0x2001 && seg[1] == 0x0002 && seg[2] == 0)
        || (seg[0] == 0x0100 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0)
}

/// Acceptance-test-only loopback allowance. Compiled solely with the default-off
/// `test-local-fixtures` feature; production builds always enforce these checks.
#[cfg(feature = "test-local-fixtures")]
pub mod test_hooks {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ALLOW_LOCAL: AtomicBool = AtomicBool::new(false);

    pub fn allow_local(allowed: bool) {
        ALLOW_LOCAL.store(allowed, Ordering::SeqCst);
    }

    pub(crate) fn local_allowed() -> bool {
        ALLOW_LOCAL.load(Ordering::SeqCst)
    }
}

pub fn validate_external_url(raw: &str) -> Result<Url, SecurityError> {
    let url = Url::parse(raw).map_err(|e| SecurityError::InvalidUrl(e.to_string()))?;
    #[cfg(feature = "test-local-fixtures")]
    if test_hooks::local_allowed() && matches!(url.scheme(), "http" | "https") {
        return Ok(url);
    }
    match url.scheme() {
        "https" | "zenkai" => {}
        other => return Err(SecurityError::DisallowedScheme(other.to_string())),
    }
    if url.scheme() == "https" {
        if let Some(host) = url.host_str() {
            let lower = host.to_ascii_lowercase();
            if lower == "localhost"
                || lower.ends_with(".localhost")
                || lower == "metadata.google.internal"
                || lower == "instance-data"
            {
                return Err(SecurityError::BlockedHost(lower));
            }
            if let Ok(ip) = lower.trim_matches(['[', ']']).parse::<IpAddr>() {
                if is_private_ip(ip) {
                    return Err(SecurityError::BlockedHost(lower));
                }
            }
        } else {
            return Err(SecurityError::InvalidUrl("missing host".to_string()));
        }
    }
    Ok(url)
}

/// Resolves DNS prior to outbound fetch and rejects any host returning a private/loopback IP.
pub async fn assert_safe_url(raw: &str) -> Result<Url, SecurityError> {
    let url = validate_external_url(raw)?;
    if url.scheme() != "https" {
        return Ok(url);
    }
    let host = url
        .host_str()
        .ok_or_else(|| SecurityError::InvalidUrl("missing host".to_string()))?;
    let port = url.port_or_known_default().unwrap_or(443);
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_private_ip(ip) {
            return Err(SecurityError::BlockedHost(host.to_string()));
        }
        return Ok(url);
    }
    let addrs = lookup_host((host, port))
        .await
        .map_err(|e| SecurityError::DnsBlocked(e.to_string()))?;
    let mut resolved = 0usize;
    for addr in addrs {
        resolved += 1;
        if is_private_ip(addr.ip()) {
            return Err(SecurityError::DnsBlocked(format!(
                "{host} resolved to private IP {}",
                addr.ip()
            )));
        }
    }
    if resolved == 0 {
        return Err(SecurityError::DnsBlocked(format!("{host}: no addresses")));
    }
    Ok(url)
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "download".to_string()
    } else {
        trimmed.chars().take(180).collect()
    }
}

const BLOCKED_EXECUTABLE_EXTS: &[&str] = &[
    "exe", "sh", "bat", "cmd", "msi", "appimage", "com", "scr", "pif", "vbs", "vbe", "js", "jse",
    "wsf", "wsh", "ps1", "psm1", "psd1", "msp", "msu", "cpl", "hta", "inf", "reg", "lnk", "url",
    "bash", "zsh", "fish", "csh", "ksh", "run", "bin", "deb", "rpm", "apk", "app", "command",
    "pkg", "dmg", "workflow", "action", "jar", "py", "rb", "pl", "php", "elf", "so", "dll",
    "dylib", "desktop",
];

fn has_blocked_executable_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            BLOCKED_EXECUTABLE_EXTS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

fn is_app_bundle(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("app"))
}

pub fn validate_open_path(
    target: &Path,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, SecurityError> {
    let raw_lossy = target.as_os_str().to_string_lossy();
    if raw_lossy.contains('\0') || raw_lossy.starts_with("\\\\") || raw_lossy.starts_with("//") {
        return Err(SecurityError::PathEscape(
            "UNC or unsafe path rejected".to_string(),
        ));
    }
    let canonical = target
        .canonicalize()
        .map_err(|e| SecurityError::PathEscape(e.to_string()))?;
    let in_root = allowed_roots.iter().any(|root| {
        root.canonicalize()
            .map(|r| canonical.starts_with(&r))
            .unwrap_or(false)
    });
    if !in_root {
        return Err(SecurityError::PathEscape(canonical.display().to_string()));
    }
    // macOS .app bundles are directories that launch executables via OS openers.
    if is_app_bundle(target) || is_app_bundle(&canonical) {
        return Err(SecurityError::BlockedExecutable(
            canonical.display().to_string(),
        ));
    }
    let meta = std::fs::metadata(&canonical).map_err(|e| SecurityError::Io(e.to_string()))?;
    if !meta.is_dir() {
        if has_blocked_executable_ext(target) || has_blocked_executable_ext(&canonical) {
            return Err(SecurityError::BlockedExecutable(
                canonical.display().to_string(),
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.is_file() && (meta.permissions().mode() & 0o111) != 0 {
                return Err(SecurityError::BlockedExecutable(
                    canonical.display().to_string(),
                ));
            }
        }
    }
    Ok(canonical)
}

pub fn verify_sha256_hex(bytes: &[u8], expected_hex: &str) -> Result<(), SecurityError> {
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != expected_hex.trim().to_ascii_lowercase() {
        return Err(SecurityError::ChecksumMismatch {
            expected: expected_hex.to_string(),
            actual,
        });
    }
    Ok(())
}

/// Streams `file` in fixed-size chunks through SHA-256 and compares the hex
/// digest to `expected_hex`. Unlike reading the whole artifact into memory,
/// this bounds memory use regardless of file size (updater artifacts can be
/// hundreds of MB).
pub fn verify_file_sha256_hex(
    file: &std::path::Path,
    expected_hex: &str,
) -> Result<(), SecurityError> {
    use std::io::Read;
    let mut reader = std::fs::File::open(file).map_err(|e| SecurityError::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| SecurityError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != expected_hex.trim().to_ascii_lowercase() {
        return Err(SecurityError::ChecksumMismatch {
            expected: expected_hex.to_string(),
            actual,
        });
    }
    Ok(())
}

pub fn verify_sha512_base64(bytes: &[u8], expected_b64: &str) -> Result<(), SecurityError> {
    use base64::Engine;
    let actual = base64::engine::general_purpose::STANDARD.encode(Sha512::digest(bytes));
    if actual != expected_b64.trim() {
        return Err(SecurityError::ChecksumMismatch {
            expected: expected_b64.to_string(),
            actual,
        });
    }
    Ok(())
}

/// Streams `file` in fixed-size chunks through SHA-512 and compares the Base64
/// digest to `expected_b64`, bounding memory use for large updater artifacts.
pub fn verify_file_sha512_base64(
    file: &std::path::Path,
    expected_b64: &str,
) -> Result<(), SecurityError> {
    use base64::Engine;
    use std::io::Read;
    let mut reader = std::fs::File::open(file).map_err(|e| SecurityError::Io(e.to_string()))?;
    let mut hasher = Sha512::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| SecurityError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = base64::engine::general_purpose::STANDARD.encode(hasher.finalize());
    if actual != expected_b64.trim() {
        return Err(SecurityError::ChecksumMismatch {
            expected: expected_b64.to_string(),
            actual,
        });
    }
    Ok(())
}

/// Validates a list of resolved socket addresses for SSRF safety, rejecting empty
/// results or any private/loopback/link-local/ULA/CGNAT/metadata address.
pub fn filter_safe_resolved_addrs(
    host: &str,
    addrs: Vec<std::net::SocketAddr>,
) -> Result<Vec<std::net::SocketAddr>, SecurityError> {
    if addrs.is_empty() {
        return Err(SecurityError::DnsBlocked(format!("{host}: no addresses")));
    }
    for addr in &addrs {
        if is_private_ip(addr.ip()) {
            return Err(SecurityError::DnsBlocked(format!(
                "{host} resolved to private IP {}",
                addr.ip()
            )));
        }
    }
    Ok(addrs)
}

/// DNS resolver that validates every resolved IP against `is_private_ip` before
/// handing the pinned `SocketAddr` list directly to `reqwest`/`hyper`.
/// Eliminates DNS-rebinding TOCTOU between SSRF checks and TCP connect across
/// both initial requests and redirect hops.
#[derive(Debug, Default, Clone, Copy)]
pub struct SsrfSafeDnsResolver;

impl reqwest::dns::Resolve for SsrfSafeDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let clean = host.trim_matches(['[', ']']);
            if let Ok(ip) = clean.parse::<IpAddr>() {
                if is_private_ip(ip) {
                    return Err(Box::new(SecurityError::BlockedHost(host))
                        as Box<dyn std::error::Error + Send + Sync>);
                }
                return Ok(Box::new(std::iter::once(std::net::SocketAddr::new(ip, 0)))
                    as reqwest::dns::Addrs);
            }
            let addrs: Vec<std::net::SocketAddr> = lookup_host((clean, 0))
                .await
                .map_err(|e| {
                    Box::new(SecurityError::DnsBlocked(e.to_string()))
                        as Box<dyn std::error::Error + Send + Sync>
                })?
                .collect();
            let safe = filter_safe_resolved_addrs(&host, addrs)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            Ok(Box::new(safe.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Builds an HTTP client with automatic redirects disabled and DNS-rebinding-safe
/// address resolution so every hop is SSRF-validated and pinned at connect time.
pub fn build_ssrf_safe_client(timeout_secs: u64) -> Result<reqwest::Client, SecurityError> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .dns_resolver(std::sync::Arc::new(SsrfSafeDnsResolver))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| SecurityError::InvalidUrl(e.to_string()))
}

/// Performs an outbound HTTPS GET validating initial URL and every redirect target via `assert_safe_url`.
pub async fn send_ssrf_safe_get(
    client: &reqwest::Client,
    url: &str,
    range_header: Option<&str>,
) -> Result<reqwest::Response, SecurityError> {
    send_ssrf_safe_get_with_headers(client, url, range_header, None).await
}

/// Performs an outbound HTTPS GET with optional `Range` and `If-Range` headers,
/// validating the initial URL and every redirect target via `assert_safe_url`.
pub async fn send_ssrf_safe_get_with_headers(
    client: &reqwest::Client,
    url: &str,
    range_header: Option<&str>,
    if_range_header: Option<&str>,
) -> Result<reqwest::Response, SecurityError> {
    let mut current = assert_safe_url(url).await?;
    if current.scheme() != "https" {
        return Err(SecurityError::DisallowedScheme(
            current.scheme().to_string(),
        ));
    }

    for _hop in 0..=5 {
        let mut req = client.get(current.as_str());
        if let Some(r) = range_header {
            req = req.header(reqwest::header::RANGE, r);
        }
        if let Some(ir) = if_range_header {
            req = req.header(reqwest::header::IF_RANGE, ir);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| SecurityError::InvalidUrl(e.to_string()))?;

        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    SecurityError::RedirectBlocked(
                        "redirect response missing Location header".into(),
                    )
                })?;
            let next = current
                .join(loc)
                .map_err(|e| SecurityError::RedirectBlocked(e.to_string()))?;
            let validated = assert_safe_url(next.as_str()).await?;
            if validated.scheme() != "https" {
                return Err(SecurityError::RedirectBlocked(format!(
                    "disallowed redirect scheme: {}",
                    validated.scheme()
                )));
            }
            current = validated;
            continue;
        }
        return Ok(resp);
    }

    Err(SecurityError::RedirectBlocked(
        "too many redirects (>5)".into(),
    ))
}

/// Streams a `reqwest::Response` into memory while enforcing a hard byte limit.
pub async fn read_response_bytes_bounded(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, SecurityError> {
    if let Some(len) = resp.content_length() {
        if len > max_bytes as u64 {
            return Err(SecurityError::SizeLimitExceeded {
                max_bytes: max_bytes as u64,
            });
        }
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| SecurityError::InvalidUrl(e.to_string()))?
    {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(SecurityError::SizeLimitExceeded {
                max_bytes: max_bytes as u64,
            });
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Canonical desktop OAuth callback URI registered by `zenkai://` protocol handlers.
pub const DESKTOP_OAUTH_REDIRECT_URI: &str = "zenkai://auth/callback";

/// Default Supabase project origin used by Zenkai Desktop.
pub const DEFAULT_SUPABASE_ORIGIN: &str = "https://wcvazatblggnbnrguopj.supabase.co";

/// Computes lowercase hex SHA-256 digest without retaining the raw input.
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Validates a Supabase PKCE OAuth authorization URL before handing it to the OS browser.
/// Unlike `validate_external_launch_uri`, permits `&` strictly as a standard query separator
/// while enforcing exact Supabase origin, `/auth/v1/authorize` path, PKCE S256 challenge,
/// safe desktop `redirect_to`, and zero leaked secrets or shell metacharacters.
pub fn validate_oauth_authorize_url(
    raw: &str,
    allowed_supabase_origin: &str,
) -> Result<String, SecurityError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err(SecurityError::InvalidUrl(
            "empty or oversized OAuth URL".to_string(),
        ));
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '`' | '|' | ';' | '$' | '>' | '<' | '^' | '!' | '(' | ')'
            )
    }) {
        return Err(SecurityError::InvalidUrl(
            "unsafe characters in OAuth URL".to_string(),
        ));
    }
    let allowed = Url::parse(allowed_supabase_origin.trim())
        .map_err(|e| SecurityError::InvalidUrl(format!("invalid allowed origin: {e}")))?;
    if allowed.scheme() != "https" || allowed.host_str().is_none() {
        return Err(SecurityError::DisallowedScheme(
            allowed.scheme().to_string(),
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|e| SecurityError::InvalidUrl(e.to_string()))?;
    if parsed.scheme() != "https" {
        return Err(SecurityError::DisallowedScheme(parsed.scheme().to_string()));
    }
    if parsed.origin() != allowed.origin() {
        return Err(SecurityError::InvalidUrl(
            "OAuth URL origin does not match configured Supabase project".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SecurityError::InvalidUrl(
            "userinfo not allowed in OAuth URL".to_string(),
        ));
    }
    validate_external_url(trimmed)?;
    if parsed.path() != "/auth/v1/authorize" {
        return Err(SecurityError::InvalidUrl(
            "OAuth URL path must be /auth/v1/authorize".to_string(),
        ));
    }
    let mut provider_ok = false;
    let mut challenge_ok = false;
    let mut challenge_method_s256 = false;
    let mut redirect_seen = false;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "provider" => provider_ok = !v.trim().is_empty(),
            "code_challenge" => challenge_ok = v.len() >= 16,
            "code_challenge_method" => challenge_method_s256 = v.eq_ignore_ascii_case("S256"),
            "redirect_to" => {
                redirect_seen = true;
                let redir = Url::parse(v.as_ref()).map_err(|_| {
                    SecurityError::InvalidUrl("invalid OAuth redirect_to URI".to_string())
                })?;
                if redir.scheme() != "zenkai"
                    || redir.host_str() != Some("auth")
                    || redir.path() != "/callback"
                    || !redir.username().is_empty()
                    || redir.password().is_some()
                    || redir.fragment().is_some()
                {
                    return Err(SecurityError::InvalidUrl(
                        "OAuth redirect_to must be zenkai://auth/callback".to_string(),
                    ));
                }
            }
            "code_verifier" | "access_token" | "refresh_token" => {
                return Err(SecurityError::InvalidUrl(
                    "sensitive token or verifier must never appear in OAuth URL".to_string(),
                ));
            }
            _ => {}
        }
    }
    if !provider_ok {
        return Err(SecurityError::InvalidUrl(
            "missing OAuth provider parameter".to_string(),
        ));
    }
    if !challenge_ok || !challenge_method_s256 {
        return Err(SecurityError::InvalidUrl(
            "OAuth flow must use PKCE with code_challenge_method=S256".to_string(),
        ));
    }
    if !redirect_seen {
        return Err(SecurityError::InvalidUrl(
            "missing desktop redirect_to parameter".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Generates a 256-bit OS CSPRNG attempt token encoded as 64 lowercase hex chars.
/// Uses `getrandom` backed by the OS CSPRNG on Linux, Windows, and macOS — never falls
/// back to timestamps, counters, PIDs, or non-cryptographic randomness.
pub fn generate_oauth_state() -> Result<String, SecurityError> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf)
        .map_err(|e| SecurityError::InvalidUrl(format!("OS CSPRNG failed: {e}")))?;
    let mut out = String::with_capacity(64);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

/// Canonical validator for URIs handed off to an OS external launcher.
/// Permits only public `https://` (SSRF-checked) and non-empty `mailto:` URIs,
/// rejecting whitespace, control chars, and shell metacharacters.
pub fn validate_external_launch_uri(raw: &str) -> Result<String, SecurityError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err(SecurityError::InvalidUrl(
            "empty or oversized external URI".to_string(),
        ));
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '`' | '&' | '|' | ';' | '$' | '>' | '<' | '^' | '!' | '(' | ')'
            )
    }) {
        return Err(SecurityError::InvalidUrl(
            "unsafe characters in external URI".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|e| SecurityError::InvalidUrl(e.to_string()))?;
    match parsed.scheme() {
        "https" => {
            validate_external_url(trimmed)?;
            Ok(trimmed.to_string())
        }
        "mailto" => {
            if parsed.path().is_empty() {
                return Err(SecurityError::InvalidUrl(
                    "empty mailto recipient".to_string(),
                ));
            }
            Ok(trimmed.to_string())
        }
        other => Err(SecurityError::DisallowedScheme(other.to_string())),
    }
}

/// Validates a relative `/api/...` route passed over the renderer IPC bridge.
/// Rejects path traversal (literal or percent-encoded), backslashes, NUL bytes,
/// control characters, `@` userinfo injection, and embedded URI schemes.
pub fn validate_api_path(raw: &str) -> Result<String, SecurityError> {
    if raw.len() > 4096 {
        return Err(SecurityError::InvalidApiPath(
            "API path exceeds max length".into(),
        ));
    }
    if !raw.starts_with("/api/") {
        return Err(SecurityError::InvalidApiPath(
            "API path must start with /api/".into(),
        ));
    }
    if raw.chars().any(|c| c.is_control() || c == '\\' || c == '@') {
        return Err(SecurityError::InvalidApiPath(
            "disallowed character in API path".into(),
        ));
    }
    let path_only = raw.split(['?', '#']).next().unwrap_or(raw);
    let lower_path = path_only.to_ascii_lowercase();
    if path_only.contains("..")
        || path_only.contains("//")
        || path_only.contains("://")
        || lower_path.contains("%2e")
        || lower_path.contains("%2f")
        || lower_path.contains("%5c")
        || lower_path.contains("%00")
    {
        return Err(SecurityError::InvalidApiPath(
            "path traversal or smuggling rejected".into(),
        ));
    }
    let lower_full = raw.to_ascii_lowercase();
    if lower_full.contains("%00") || lower_full.contains("%0d") || lower_full.contains("%0a") {
        return Err(SecurityError::InvalidApiPath(
            "encoded control character rejected".into(),
        ));
    }
    Ok(raw.to_string())
}

/// Redacts credentials, bearer tokens, and secret query/key-value pairs before logging.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();
    // Redact every "Bearer <token>" occurrence case-insensitively
    let mut search_from = 0usize;
    while search_from < out.len() {
        let lower = out[search_from..].to_ascii_lowercase();
        let Some(rel_pos) = lower.find("bearer ") else {
            break;
        };
        let start = search_from + rel_pos + "bearer ".len();
        let end = out[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | '}'))
            .map(|rel| start + rel)
            .unwrap_or(out.len());
        if end > start && !out[start..].starts_with("[REDACTED]") {
            out.replace_range(start..end, "[REDACTED]");
            search_from = start + "[REDACTED]".len();
        } else {
            search_from = start.max(end);
        }
    }
    for key in [
        "access_token=",
        "refresh_token=",
        "code_verifier=",
        "authorization_code=",
        "api_key=",
        "apikey=",
        "token=",
        "password=",
        "secret=",
        "authorization=",
        "client_secret=",
    ] {
        let mut search_from = 0usize;
        while search_from < out.len() {
            let Some(rel) = out[search_from..].to_ascii_lowercase().find(key) else {
                break;
            };
            let pos = search_from + rel;
            let start = pos + key.len();
            if out[start..].starts_with("[REDACTED]") {
                search_from = start + "[REDACTED]".len();
                continue;
            }
            let end = out[start..]
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '&' | '#' | '"' | '\'' | ',' | ';')
                })
                .map(|rel| start + rel)
                .unwrap_or(out.len());
            if end == start {
                search_from = start;
                continue;
            }
            out.replace_range(start..end, "[REDACTED]");
            search_from = start + "[REDACTED]".len();
        }
    }
    // Redact delimiter-bounded `code=` (OAuth authorization code) without touching `errorCode=` / `exitCode=`.
    let mut scan = 0;
    while scan < out.len() {
        let lower = out[scan..].to_ascii_lowercase();
        let Some(rel) = lower.find("code=") else {
            break;
        };
        let pos = scan + rel;
        let boundary_ok = if pos == 0 {
            true
        } else {
            matches!(
                out[..pos].chars().last(),
                Some('?' | '&' | '#' | ' ' | '\t' | '\n' | '\r' | '"' | '\'' | ',')
            )
        };
        let start = pos + "code=".len();
        if boundary_ok && !out[start..].starts_with("[REDACTED]") {
            let end = out[start..]
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '&' | '#' | '"' | '\'' | ',' | ';')
                })
                .map(|r| start + r)
                .unwrap_or(out.len());
            if end > start {
                out.replace_range(start..end, "[REDACTED]");
                scan = start + "[REDACTED]".len();
                continue;
            }
        }
        scan = start;
    }
    out
}

/// Joins a sanitized filename safely inside `base_dir`, creating `base_dir` if absent and verifying containment.
pub fn safe_join_within(base_dir: &Path, raw_filename: &str) -> Result<PathBuf, SecurityError> {
    if base_dir.as_os_str().to_string_lossy().starts_with("\\\\") {
        return Err(SecurityError::PathEscape("UNC base path rejected".into()));
    }
    std::fs::create_dir_all(base_dir).map_err(|e| SecurityError::PathEscape(e.to_string()))?;
    let canon_base = base_dir
        .canonicalize()
        .map_err(|e| SecurityError::PathEscape(e.to_string()))?;
    let clean = sanitize_filename(raw_filename);
    let candidate = canon_base.join(&clean);
    if !candidate.starts_with(&canon_base) {
        return Err(SecurityError::PathEscape(candidate.display().to_string()));
    }
    if let Ok(meta) = std::fs::symlink_metadata(&candidate) {
        if meta.file_type().is_symlink() {
            return Err(SecurityError::PathEscape(format!(
                "symlink destination rejected: {}",
                candidate.display()
            )));
        }
        let canon_cand = candidate
            .canonicalize()
            .map_err(|e| SecurityError::PathEscape(e.to_string()))?;
        if !canon_cand.starts_with(&canon_base) {
            return Err(SecurityError::PathEscape(canon_cand.display().to_string()));
        }
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_open_path_blocks_all_dangerous_extensions_and_app_bundles() {
        let base = std::env::temp_dir().join(format!("zenkai_sec_ext_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let safe = base.join("episode_01.mp4");
        std::fs::write(&safe, b"mp4").unwrap();
        assert!(validate_open_path(&safe, std::slice::from_ref(&base)).is_ok());

        // Safe directory inside allowed root is permitted
        let sub_dir = base.join("Season 1");
        std::fs::create_dir_all(&sub_dir).unwrap();
        assert!(validate_open_path(&sub_dir, std::slice::from_ref(&base)).is_ok());

        // .app bundle directory must be blocked
        let app_dir = base.join("Evil.app");
        std::fs::create_dir_all(&app_dir).unwrap();
        assert!(matches!(
            validate_open_path(&app_dir, std::slice::from_ref(&base)),
            Err(SecurityError::BlockedExecutable(_))
        ));

        for ext in BLOCKED_EXECUTABLE_EXTS {
            let candidate = base.join(format!("payload.{ext}"));
            std::fs::write(&candidate, b"x").unwrap();
            let res = validate_open_path(&candidate, std::slice::from_ref(&base));
            assert!(
                matches!(res, Err(SecurityError::BlockedExecutable(_))),
                "extension .{ext} must be blocked, got {res:?}"
            );
        }

        // UNC / network paths rejected
        assert!(matches!(
            validate_open_path(
                Path::new("\\\\server\\share\\file.mp4"),
                std::slice::from_ref(&base)
            ),
            Err(SecurityError::PathEscape(_))
        ));
        assert!(matches!(
            validate_open_path(
                Path::new("//server/share/file.mp4"),
                std::slice::from_ref(&base)
            ),
            Err(SecurityError::PathEscape(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn validate_open_path_blocks_unix_executable_files_and_symlink_escapes() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let base = std::env::temp_dir().join(format!("zenkai_sec_unix_{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("zenkai_sec_out_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        // Extensionless +x binary must be blocked
        let bin = base.join("downloaded_runner");
        std::fs::write(&bin, b"#!/bin/sh\necho pwn\n").unwrap();
        let mut perms = std::fs::metadata(&bin).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&bin, perms).unwrap();
        assert!(matches!(
            validate_open_path(&bin, std::slice::from_ref(&base)),
            Err(SecurityError::BlockedExecutable(_))
        ));

        // +x disguised as .mp4 must also be blocked on Unix
        let disguised = base.join("movie.mp4");
        std::fs::write(&disguised, b"#!/bin/sh\n").unwrap();
        let mut perms2 = std::fs::metadata(&disguised).unwrap().permissions();
        perms2.set_mode(0o700);
        std::fs::set_permissions(&disguised, perms2).unwrap();
        assert!(matches!(
            validate_open_path(&disguised, std::slice::from_ref(&base)),
            Err(SecurityError::BlockedExecutable(_))
        ));

        // Symlink inside allowed root pointing outside allowed root must be blocked
        let outside_file = outside.join("secret.txt");
        std::fs::write(&outside_file, b"secret").unwrap();
        let escape_link = base.join("escape.txt");
        symlink(&outside_file, &escape_link).unwrap();
        assert!(matches!(
            validate_open_path(&escape_link, std::slice::from_ref(&base)),
            Err(SecurityError::PathEscape(_))
        ));

        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn validate_external_launch_uri_and_api_path_and_redaction() {
        assert!(validate_external_launch_uri("https://anilist.co/anime/21").is_ok());
        assert!(validate_external_launch_uri("mailto:support@zenkai.cfd").is_ok());
        assert!(validate_external_launch_uri("zenkai://auth?token=abc").is_err());
        assert!(validate_external_launch_uri("https://example.com/?a=1&cmd").is_err());
        assert!(validate_external_launch_uri("https://127.0.0.1/").is_err());
        assert!(validate_external_launch_uri("https://example.com/\nfoo").is_err());

        assert!(validate_api_path("/api/movies/home?page=1").is_ok());
        assert!(validate_api_path("/api/../etc/passwd").is_err());
        assert!(validate_api_path("/api/%2e%2e/etc/passwd").is_err());
        assert!(validate_api_path("/api/movies\\..\\secret").is_err());
        assert!(validate_api_path("/api/foo@evil.com").is_err());
        assert!(validate_api_path("/api/foo?a=1%0d%0aSet-Cookie:x").is_err());
        assert!(validate_api_path("/not-api/foo").is_err());

        let redacted = redact_secrets(
            "GET /auth?access_token=sk_live_123&refresh_token=rf_456&code_verifier=ver_999&code=auth_777&exitCode=0 Authorization: Bearer eyJhbGciOiJIUzI1NiJ9",
        );
        assert!(!redacted.contains("sk_live_123"));
        assert!(!redacted.contains("rf_456"));
        assert!(!redacted.contains("ver_999"));
        assert!(!redacted.contains("auth_777"));
        assert!(!redacted.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(redacted.contains("exitCode=0"));
        assert!(redacted.contains("[REDACTED]"));
    }

    #[test]
    fn validate_oauth_authorize_url_enforces_pkce_origin_and_redirect() {
        let valid = "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/authorize?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback&code_challenge=abc123def456ghi789&code_challenge_method=S256";
        assert!(validate_oauth_authorize_url(valid, DEFAULT_SUPABASE_ORIGIN).is_ok());

        // Wrong origin rejected
        assert!(validate_oauth_authorize_url(
            "https://evil.example/auth/v1/authorize?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback&code_challenge=abc123def456ghi789&code_challenge_method=S256",
            DEFAULT_SUPABASE_ORIGIN,
        )
        .is_err());

        // Wrong path rejected
        assert!(validate_oauth_authorize_url(
            "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/token?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback&code_challenge=abc123def456ghi789&code_challenge_method=S256",
            DEFAULT_SUPABASE_ORIGIN,
        )
        .is_err());

        // Non-PKCE / plain challenge rejected
        assert!(validate_oauth_authorize_url(
            "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/authorize?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback&code_challenge=abc123def456ghi789&code_challenge_method=plain",
            DEFAULT_SUPABASE_ORIGIN,
        )
        .is_err());

        // Unregistered redirect_to rejected
        assert!(validate_oauth_authorize_url(
            "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/authorize?provider=google&redirect_to=https%3A%2F%2Fattacker.example%2Fcb&code_challenge=abc123def456ghi789&code_challenge_method=S256",
            DEFAULT_SUPABASE_ORIGIN,
        )
        .is_err());

        // Verifier or tokens must never appear in OAuth URL
        assert!(validate_oauth_authorize_url(
            "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/authorize?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback&code_challenge=abc123def456ghi789&code_challenge_method=S256&code_verifier=leaked",
            DEFAULT_SUPABASE_ORIGIN,
        )
        .is_err());

        // Shell metacharacters rejected
        assert!(validate_oauth_authorize_url(
            "https://wcvazatblggnbnrguopj.supabase.co/auth/v1/authorize?provider=google&redirect_to=zenkai%3A%2F%2Fauth%2Fcallback&code_challenge=abc123def456ghi789&code_challenge_method=S256|whoami",
            DEFAULT_SUPABASE_ORIGIN,
        )
        .is_err());

        // Cross-platform OS CSPRNG produces distinct 256-bit hex tokens
        let s1 = generate_oauth_state().expect("CSPRNG must succeed");
        let s2 = generate_oauth_state().expect("CSPRNG must succeed");
        assert_eq!(s1.len(), 64);
        assert_eq!(s2.len(), 64);
        assert!(s1.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(s1, s2);
    }

    #[test]
    fn redact_secrets_continues_after_already_redacted_occurrence() {
        let input = "token=[REDACTED]&token=SUPER_SECRET_123&password=[REDACTED]&password=PW_456";
        let out = redact_secrets(input);
        assert!(!out.contains("SUPER_SECRET_123"), "leaked token: {out}");
        assert!(!out.contains("PW_456"), "leaked password: {out}");
        assert_eq!(
            out,
            "token=[REDACTED]&token=[REDACTED]&password=[REDACTED]&password=[REDACTED]"
        );
    }

    #[test]
    fn filter_safe_resolved_addrs_and_ipv4_compat_ipv6_block_rebinding_targets() {
        use std::net::SocketAddr;
        // IPv4-compatible IPv6 loopback / metadata / RFC1918
        for bad in [
            "::127.0.0.1",
            "::10.0.0.1",
            "::169.254.169.254",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "fe80::1",
            "fec0::1",
            "fc00::1",
            "64:ff9b::127.0.0.1",
            "::ffff:0:127.0.0.1",
            "2002:7f00:1::1",
            "2001:db8::1",
            "2001:2::1",
            "100::1",
            "192.0.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "198.51.100.1",
            "203.0.113.1",
            "240.0.0.1",
            "::1",
            "::",
        ] {
            let ip: IpAddr = bad.parse().unwrap();
            assert!(is_private_ip(ip), "expected private IPv6 block for {bad}");
        }
        // Empty resolution rejected
        assert!(filter_safe_resolved_addrs("empty.example", vec![]).is_err());
        // Mixed public + private resolution rejected (rebinding defense)
        let mixed = vec![
            "93.184.216.34:443".parse::<SocketAddr>().unwrap(),
            "127.0.0.1:443".parse::<SocketAddr>().unwrap(),
        ];
        assert!(filter_safe_resolved_addrs("rebind.example", mixed).is_err());
        // Pure public resolution allowed and preserved verbatim
        let public = vec!["93.184.216.34:443".parse::<SocketAddr>().unwrap()];
        let out = filter_safe_resolved_addrs("public.example", public.clone()).unwrap();
        assert_eq!(out, public);
        // DNS resolver rejects literal private IPs directly
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let name: reqwest::dns::Name = "127.0.0.1".parse().unwrap();
            let res = reqwest::dns::Resolve::resolve(&SsrfSafeDnsResolver, name).await;
            assert!(res.is_err());
        });
    }

    #[cfg(unix)]
    #[test]
    fn safe_join_within_rejects_existing_symlink_escape() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("zenkai_safejoin_{}", std::process::id()));
        let outside =
            std::env::temp_dir().join(format!("zenkai_safejoin_out_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let target = outside.join("secret.txt");
        std::fs::write(&target, b"secret").unwrap();
        symlink(&target, base.join("escape.mp4")).unwrap();
        assert!(matches!(
            safe_join_within(&base, "escape.mp4"),
            Err(SecurityError::PathEscape(_))
        ));
        assert!(safe_join_within(&base, "clean.mp4").is_ok());
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
