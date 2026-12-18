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
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_v4(v4);
    }
    let seg = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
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

/// Builds an HTTP client with automatic redirects disabled so every hop can be SSRF-validated.
pub fn build_ssrf_safe_client(timeout_secs: u64) -> Result<reqwest::Client, SecurityError> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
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
}
