use crate::security::{
    build_ssrf_safe_client, read_response_bytes_bounded, send_ssrf_safe_get, validate_external_url,
    verify_file_sha256_hex, verify_sha512_base64, MAX_UPDATE_BYTES,
};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
#[cfg(test)]
use ed25519_dalek::SigningKey;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Development fallback Ed25519 verifying key (public half only).
///
/// Release builds MUST embed the release-ceremony public key at compile time
/// via `ZENKAI_UPDATE_PUBLIC_KEY_B64=<base64 verifying key>`; the ceremony
/// procedure and key-rotation policy are documented in
/// `docs/reports/PHASE_8_3_UPDATER_SECURITY.md`. No private signing key is
/// ever stored in this repository or shipped in a binary.
pub const DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64: &str = "YIo9ZMIlvqw3XRU0gcPVUSaxEv+FfmO/bhllUHljSYc=";

/// Embedded Ed25519 public verifying key for release manifests: the
/// release-ceremony key when compiled with `ZENKAI_UPDATE_PUBLIC_KEY_B64`,
/// otherwise the development fallback above.
///
/// Trust-anchor policy (Phase 8.4): this library constant never panics (the
/// library itself must build for examples, tools and tests). The STRICT
/// guard lives in the shipping binary (`zenkai-ui`), whose
/// `UPDATE_TRUST_PRIMARY_KEY` fails to compile in a release build without
/// the ceremony key or an explicit `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` opt-in —
/// so a dev/test key can never silently anchor a production artifact.
pub const EMBEDDED_UPDATE_PUBLIC_KEY_B64: &str = match option_env!("ZENKAI_UPDATE_PUBLIC_KEY_B64") {
    Some(k) if !k.is_empty() => k,
    _ => DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64,
};

/// Optional previous-generation public key (key rotation): set
/// `ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64` at compile time while a rotation
/// is in flight so manifests signed with the retiring key still verify.
/// Emergency revocation = ship the next release with the compromised key
/// removed from the embedded keyring (offline revocation; there is no remote
/// trust infrastructure in this updater design).
pub const EMBEDDED_PREVIOUS_UPDATE_PUBLIC_KEY_B64: Option<&str> =
    option_env!("ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64");

/// The complete embedded trust keyring: the primary release key first, then
/// the optional previous-generation key during a rotation window.
pub fn embedded_update_public_keys() -> Vec<&'static str> {
    let mut keys = vec![EMBEDDED_UPDATE_PUBLIC_KEY_B64];
    if let Some(prev) = EMBEDDED_PREVIOUS_UPDATE_PUBLIC_KEY_B64 {
        if !prev.trim().is_empty() {
            keys.push(prev);
        }
    }
    keys
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignedReleaseManifest {
    pub version: String,
    pub target_os: String,
    pub target_arch: String,
    pub asset_name: String,
    pub asset_url: String,
    pub sha256: String,
    pub issued_at_unix: i64,
    pub expires_at_unix: i64,
    pub manifest_seq: u64,
}

/// Core manifest validation shared by all keyring entries: signature over the
/// raw manifest bytes, then platform/arch, expiry, anti-downgrade,
/// anti-replay, digest-format and SSRF-safe asset URL checks.
#[allow(clippy::too_many_arguments)]
fn validate_signed_manifest_with_parsed_key(
    manifest_json: &[u8],
    signature_b64: &str,
    vk: &VerifyingKey,
    current_version: &str,
    expected_os: &str,
    expected_arch: &str,
    now_unix: i64,
    last_seen_seq: u64,
) -> Result<SignedReleaseManifest> {
    let sig_trimmed = signature_b64.trim();
    if sig_trimmed.is_empty() {
        anyhow::bail!("Unsigned update rejected: detached Ed25519 signature is required");
    }
    let sig_bytes = B64
        .decode(sig_trimmed)
        .context("decoding Ed25519 signature")?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid Ed25519 signature length"))?;
    let sig = Signature::from_bytes(&sig_arr);

    vk.verify_strict(manifest_json, &sig)
        .map_err(|_| anyhow::anyhow!("Ed25519 manifest signature verification failed"))?;

    let manifest: SignedReleaseManifest =
        serde_json::from_slice(manifest_json).context("parsing signed release manifest JSON")?;

    if manifest.target_os != expected_os || manifest.target_arch != expected_arch {
        anyhow::bail!(
            "Target platform mismatch: manifest for {}/{}, host is {}/{}",
            manifest.target_os,
            manifest.target_arch,
            expected_os,
            expected_arch
        );
    }
    if manifest.expires_at_unix <= manifest.issued_at_unix || now_unix > manifest.expires_at_unix {
        anyhow::bail!("Signed release manifest is expired or has invalid timestamps");
    }
    if !is_newer_version(&manifest.version, current_version) {
        anyhow::bail!(
            "Unauthorized downgrade or non-newer version rejected: {} <= {}",
            manifest.version,
            current_version
        );
    }
    if manifest.manifest_seq <= last_seen_seq {
        anyhow::bail!(
            "Replayed or stale manifest sequence rejected: {} <= {}",
            manifest.manifest_seq,
            last_seen_seq
        );
    }
    if manifest.sha256.len() != 64 || !manifest.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        anyhow::bail!("Invalid manifest SHA-256 digest format");
    }
    validate_external_url(&manifest.asset_url)?;
    Ok(manifest)
}

/// Verifies a detached Ed25519 signature over raw `manifest_json` bytes and validates version,
/// platform/arch, expiration, monotonic anti-replay sequence, HTTPS/SSRF asset URL, and SHA-256 format.
#[allow(clippy::too_many_arguments)]
pub fn verify_signed_manifest_with_key(
    manifest_json: &[u8],
    signature_b64: &str,
    verifying_key_b64: &str,
    current_version: &str,
    expected_os: &str,
    expected_arch: &str,
    now_unix: i64,
    last_seen_seq: u64,
) -> Result<SignedReleaseManifest> {
    let pk_bytes = B64
        .decode(verifying_key_b64.trim())
        .context("decoding Ed25519 verifying key")?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid Ed25519 public key length"))?;
    let vk = VerifyingKey::from_bytes(&pk_arr).context("invalid Ed25519 public key")?;

    validate_signed_manifest_with_parsed_key(
        manifest_json,
        signature_b64,
        &vk,
        current_version,
        expected_os,
        expected_arch,
        now_unix,
        last_seen_seq,
    )
}

/// Verifies a signed release manifest against an entire embedded trust
/// keyring (primary key first, then the previous-generation key during a
/// rotation window). The manifest must verify against at least one keyring
/// entry; an empty keyring rejects every manifest.
#[allow(clippy::too_many_arguments)]
pub fn verify_signed_manifest_with_keys(
    manifest_json: &[u8],
    signature_b64: &str,
    verifying_keys_b64: &[&str],
    current_version: &str,
    expected_os: &str,
    expected_arch: &str,
    now_unix: i64,
    last_seen_seq: u64,
) -> Result<SignedReleaseManifest> {
    if verifying_keys_b64.is_empty() {
        anyhow::bail!("empty updater trust keyring: refusing to verify any manifest");
    }
    let mut last_err: Option<anyhow::Error> = None;
    for key_b64 in verifying_keys_b64 {
        let pk_bytes = match B64.decode(key_b64.trim()) {
            Ok(b) => b,
            Err(e) => {
                last_err = Some(anyhow::anyhow!("decoding Ed25519 verifying key: {e}"));
                continue;
            }
        };
        let pk_arr: [u8; 32] = match pk_bytes.clone().try_into() {
            Ok(a) => a,
            Err(_) => {
                last_err = Some(anyhow::anyhow!("invalid Ed25519 public key length"));
                continue;
            }
        };
        let vk = match VerifyingKey::from_bytes(&pk_arr) {
            Ok(v) => v,
            Err(e) => {
                last_err = Some(anyhow::anyhow!("invalid Ed25519 public key: {e}"));
                continue;
            }
        };
        match validate_signed_manifest_with_parsed_key(
            manifest_json,
            signature_b64,
            &vk,
            current_version,
            expected_os,
            expected_arch,
            now_unix,
            last_seen_seq,
        ) {
            Ok(manifest) => return Ok(manifest),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("manifest rejected by all keyring entries")))
}

/// Verifies a signed release manifest using the embedded Ed25519 public key and host OS/arch.
pub fn verify_signed_manifest(
    manifest_json: &[u8],
    signature_b64: &str,
    current_version: &str,
    now_unix: i64,
    last_seen_seq: u64,
) -> Result<SignedReleaseManifest> {
    verify_signed_manifest_with_keys(
        manifest_json,
        signature_b64,
        &embedded_update_public_keys(),
        current_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        now_unix,
        last_seen_seq,
    )
}

/// Verifies a staged binary file on disk against the signed manifest's SHA-256
/// before activation. The file is hashed in a streaming fashion so memory use
/// stays bounded regardless of artifact size.
pub fn verify_staged_binary_sha256(staged_file: &Path, expected_sha256: &str) -> Result<()> {
    verify_file_sha256_hex(staged_file, expected_sha256)
        .with_context(|| format!("verifying staged artifact {}", staged_file.display()))?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub available_version: Option<String>,
    pub update_available: bool,
    pub release_url: Option<String>,
    pub notes: Option<String>,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub expected_sha256: Option<String>,
    pub expected_sha512: Option<String>,
    pub deferred_reason: Option<String>,
    #[serde(default)]
    pub manifest_url: Option<String>,
    #[serde(default)]
    pub signature_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PrereleaseId {
    Numeric(u64),
    AlphaNum(String),
}

impl Ord for PrereleaseId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            // SemVer 2.0.0: numeric identifiers always have lower precedence than non-numeric.
            (Self::Numeric(_), Self::AlphaNum(_)) => std::cmp::Ordering::Less,
            (Self::AlphaNum(_), Self::Numeric(_)) => std::cmp::Ordering::Greater,
            (Self::AlphaNum(a), Self::AlphaNum(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PrereleaseId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    prerelease: Vec<PrereleaseId>,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(
                || match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
                    (true, true) => std::cmp::Ordering::Equal,
                    (true, false) => std::cmp::Ordering::Greater,
                    (false, true) => std::cmp::Ordering::Less,
                    (false, false) => self.prerelease.cmp(&other.prerelease),
                },
            )
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub fn parse_semver_full(v: &str) -> Option<SemVer> {
    let clean = v.trim().trim_start_matches('v');
    let without_build = clean.split('+').next()?;
    let (core, pre_str) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let prerelease = match pre_str {
        Some(p) if !p.is_empty() => p
            .split('.')
            .map(|id| match id.parse::<u64>() {
                Ok(n) if id.chars().all(|c| c.is_ascii_digit()) => PrereleaseId::Numeric(n),
                _ => PrereleaseId::AlphaNum(id.to_string()),
            })
            .collect(),
        _ => Vec::new(),
    };
    Some(SemVer {
        major,
        minor,
        patch,
        prerelease,
    })
}

pub fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let s = parse_semver_full(v)?;
    Some((s.major, s.minor, s.patch))
}

pub fn compare_semver(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    Some(parse_semver_full(a)?.cmp(&parse_semver_full(b)?))
}

pub fn is_prerelease_tag(v: &str) -> bool {
    let lower = v.to_ascii_lowercase();
    lower.contains("-beta")
        || lower.contains("-alpha")
        || lower.contains("-rc")
        || lower.contains("-internal")
        || parse_semver_full(v)
            .map(|s| !s.prerelease.is_empty())
            .unwrap_or(false)
}

pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    matches!(
        (parse_semver_full(candidate), parse_semver_full(current)),
        (Some(c), Some(cur)) if c > cur
    )
}

pub fn parse_sha256sums(body: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        if let (Some(hash), Some(file)) = (parts.next(), parts.next()) {
            if hash.len() == 64 {
                map.insert(file.to_string(), hash.to_ascii_lowercase());
            }
        }
    }
    map
}

pub fn can_install_update_now(is_playing_media: bool) -> Result<(), &'static str> {
    if is_playing_media {
        return Err("Deferred: active media playback in progress");
    }
    Ok(())
}

/// SSRF-safe bounded GET returning the raw response bytes. Used by the signed
/// update flow for manifests, detached signatures and artifacts; enforces the
/// private/loopback host filter and a hard response-size bound.
pub async fn fetch_url_bounded(url: &str, max_bytes: usize) -> Result<Vec<u8>> {
    let client = build_ssrf_safe_client(60)?;
    let resp = send_ssrf_safe_get(&client, url, None)
        .await?
        .error_for_status()?;
    Ok(read_response_bytes_bounded(resp, max_bytes).await?)
}

pub async fn download_and_verify_update(
    asset_url: &str,
    dest_file: &Path,
    expected_sha256: Option<&str>,
    expected_sha512_b64: Option<&str>,
) -> Result<()> {
    if expected_sha256.is_none() && expected_sha512_b64.is_none() {
        anyhow::bail!(
            "Refusing unverified update download: expected SHA-256 or SHA-512 digest is required"
        );
    }

    let part = dest_file.with_extension("part");
    if let Some(parent) = part.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let existing_len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let client = build_ssrf_safe_client(60)?;
    let range_hdr = (existing_len > 0).then(|| format!("bytes={existing_len}-"));
    let mut resp = send_ssrf_safe_get(&client, asset_url, range_hdr.as_deref()).await?;
    if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && existing_len > 0 {
        let _ = std::fs::remove_file(&part);
        resp = send_ssrf_safe_get(&client, asset_url, None).await?;
    }
    let resp = resp.error_for_status()?;
    let is_partial = existing_len > 0
        && resp.status() == reqwest::StatusCode::PARTIAL_CONTENT
        && resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|cr| cr.starts_with(&format!("bytes {existing_len}-")));
    let bytes = read_response_bytes_bounded(resp, MAX_UPDATE_BYTES).await?;

    if is_partial {
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new().append(true).open(&part)?;
        f.write_all(&bytes)?;
        f.flush()?;
    } else {
        std::fs::write(&part, &bytes)?;
    }

    if let Some(h) = expected_sha256 {
        if let Err(e) = verify_file_sha256_hex(&part, h) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
    }
    if let Some(h) = expected_sha512_b64 {
        let full = std::fs::read(&part)?;
        if let Err(e) = verify_sha512_base64(&full, h) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
    }

    std::fs::rename(&part, dest_file).context("atomic rename of verified update")?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StagedUpdateReceipt {
    pub version: String,
    pub active_path: PathBuf,
    pub backup_path: PathBuf,
    pub staged_path: PathBuf,
}

/// Exclusive install lock: concurrent update attempts must not corrupt the
/// installation. The lock is an `O_EXCL` lockfile next to `target_bin`; a
/// stale lock (older than [`INSTALL_LOCK_STALE_SECS`], e.g. left behind by a
/// crashed installer) is stolen so updates cannot be permanently blocked.
pub const INSTALL_LOCK_STALE_SECS: u64 = 600;

pub struct UpdateInstallLock {
    lock_path: PathBuf,
}

impl UpdateInstallLock {
    /// Acquires the exclusive install lock for `target_bin` or fails if
    /// another installation is already in progress.
    pub fn acquire(target_bin: &Path) -> Result<Self> {
        let lock_path = target_bin.with_extension("update.lock");
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(_) => Ok(Self { lock_path }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // Steal a stale lock left behind by a crashed installer.
                let stale = std::fs::metadata(&lock_path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .map(|age| age.as_secs() > INSTALL_LOCK_STALE_SECS)
                    .unwrap_or(false);
                if stale {
                    std::fs::remove_file(&lock_path).with_context(|| {
                        format!("stealing stale install lock {}", lock_path.display())
                    })?;
                    return Self::acquire(target_bin);
                }
                anyhow::bail!(
                    "another update installation is in progress (lock: {})",
                    lock_path.display()
                )
            }
            Err(e) => Err(anyhow::Error::from(e)
                .context(format!("creating install lock {}", lock_path.display()))),
        }
    }
}

impl Drop for UpdateInstallLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

/// Atomically replaces `target` with `source` via rename. On Windows, a
/// rename over the *running* executable image fails with a sharing violation,
/// so the running binary is first renamed aside (which is permitted) before
/// the new binary is moved into place; the displaced image is deleted on
/// success. On POSIX, rename over an executing binary is already atomic.
fn replace_binary(source: &Path, target: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let displaced = target.with_extension("running.old");
        let _ = std::fs::remove_file(&displaced);
        if target.exists() {
            std::fs::rename(target, &displaced).with_context(|| {
                format!(
                    "moving running binary aside to {} (Windows cannot rename over a running image)",
                    displaced.display()
                )
            })?;
        }
        std::fs::rename(source, target)
            .with_context(|| format!("activating update at {}", target.display()))?;
        let _ = std::fs::remove_file(&displaced);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(source, target)
            .with_context(|| format!("activating update at {}", target.display()))
    }
}

/// Per-attempt rollback backup name. A unique suffix prevents a concurrent
/// second installation from clobbering the first attempt's rollback point.
fn unique_backup_path(target_bin: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static BACKUP_SEQ: AtomicU64 = AtomicU64::new(0);
    let token = BACKUP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = target_bin
        .file_name()
        .map(|n| {
            format!(
                "{}.prev-{}-{}.bak",
                n.to_string_lossy(),
                std::process::id(),
                token
            )
        })
        .unwrap_or_else(|| format!("zenkai-update-prev-{}-{token}.bak", std::process::id()));
    target_bin
        .parent()
        .map(|p| p.join(&file_name))
        .unwrap_or_else(|| PathBuf::from(file_name))
}

/// Lock-free implementation of [`stage_and_activate_update`]; callers must
/// hold the [`UpdateInstallLock`] for `target_bin`.
fn stage_and_activate_update_locked(
    staged_file: &Path,
    target_bin: &Path,
    version: &str,
) -> Result<StagedUpdateReceipt> {
    let meta = std::fs::metadata(staged_file)
        .with_context(|| format!("missing staged update at {}", staged_file.display()))?;
    if !meta.is_file() || meta.len() == 0 {
        anyhow::bail!("staged update is empty or not a regular file");
    }

    if let Some(parent) = target_bin.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let backup_path = unique_backup_path(target_bin);
    if target_bin.exists() {
        std::fs::copy(target_bin, &backup_path)
            .with_context(|| format!("creating rollback backup at {}", backup_path.display()))?;
    }

    let tmp_staging = target_bin.with_extension("staging.tmp");
    std::fs::copy(staged_file, &tmp_staging)
        .with_context(|| format!("copying staged update to {}", tmp_staging.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&tmp_staging)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&tmp_staging, perms)?;
    }
    replace_binary(&tmp_staging, target_bin)?;

    Ok(StagedUpdateReceipt {
        version: version.to_string(),
        active_path: target_bin.to_path_buf(),
        backup_path,
        staged_path: staged_file.to_path_buf(),
    })
}

/// Stages a verified update artifact next to `target_bin`, backs up the prior
/// binary to a unique per-attempt path, and atomically swaps the new binary
/// into place. Concurrent invocations are serialized by [`UpdateInstallLock`];
/// the second attempt fails cleanly without touching the installation.
///
/// Prefer [`run_staged_update_with_health_check`], which holds the same lock
/// across activation, health check and rollback so a concurrent installation
/// cannot interleave with (and destroy) an in-flight rollback chain.
pub fn stage_and_activate_update(
    staged_file: &Path,
    target_bin: &Path,
    version: &str,
) -> Result<StagedUpdateReceipt> {
    let _lock = UpdateInstallLock::acquire(target_bin)?;
    stage_and_activate_update_locked(staged_file, target_bin, version)
}

/// Restores the previously active binary from `backup_path` into `target_bin`.
pub fn rollback_update(target_bin: &Path, backup_path: &Path) -> Result<()> {
    if !backup_path.exists() {
        anyhow::bail!("rollback backup not found at {}", backup_path.display());
    }
    let tmp_restore = target_bin.with_extension("rollback.tmp");
    std::fs::copy(backup_path, &tmp_restore)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&tmp_restore)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&tmp_restore, perms)?;
    }
    replace_binary(&tmp_restore, target_bin)
        .with_context(|| format!("restoring backup binary to {}", target_bin.display()))
}

/// Activates a staged update and runs `health_check`; rolls back automatically
/// if the health check returns false.
///
/// The exclusive install lock is held across the ENTIRE sequence — activation,
/// health check, rollback and backup deletion — so a concurrent update attempt
/// can neither corrupt the installation nor overwrite the rollback backup
/// while the first attempt may still need to restore it.
pub fn run_staged_update_with_health_check<F>(
    staged_file: &Path,
    target_bin: &Path,
    version: &str,
    health_check: F,
) -> Result<bool>
where
    F: FnOnce(&Path) -> bool,
{
    let _lock = UpdateInstallLock::acquire(target_bin)?;
    let receipt = stage_and_activate_update_locked(staged_file, target_bin, version)?;
    if health_check(&receipt.active_path) {
        let _ = std::fs::remove_file(&receipt.backup_path);
        Ok(true)
    } else {
        rollback_update(&receipt.active_path, &receipt.backup_path)?;
        Ok(false)
    }
}

#[cfg(test)]
mod embedded_key_tests {
    use super::*;

    #[test]
    fn embedded_public_key_is_a_valid_ed25519_verifying_key() {
        let bytes = B64
            .decode(EMBEDDED_UPDATE_PUBLIC_KEY_B64.trim())
            .expect("embedded update public key must be valid base64");
        let arr: [u8; 32] = bytes
            .try_into()
            .expect("embedded update public key must be 32 bytes");
        VerifyingKey::from_bytes(&arr)
            .expect("embedded update public key must be a valid Ed25519 point");
    }

    #[test]
    fn embedded_key_is_never_a_private_key() {
        // Public Ed25519 keys are exactly 32 bytes; private keys are 64.
        let bytes = B64
            .decode(EMBEDDED_UPDATE_PUBLIC_KEY_B64.trim())
            .expect("embedded key must be base64");
        assert_eq!(bytes.len(), 32, "embedded updater key must be a PUBLIC key");
        for prev in embedded_update_public_keys() {
            let b = B64
                .decode(prev.trim())
                .expect("keyring entry must be base64");
            assert_eq!(b.len(), 32, "keyring entries must be PUBLIC keys");
        }
    }

    #[test]
    fn keyring_always_contains_the_primary_key() {
        let keys = embedded_update_public_keys();
        assert!(!keys.is_empty());
        assert_eq!(keys[0], EMBEDDED_UPDATE_PUBLIC_KEY_B64);
    }

    #[test]
    fn empty_keyring_rejects_any_manifest() {
        let err =
            verify_signed_manifest_with_keys(b"{}", "c2ln", &[], "1.0.0", "linux", "x86_64", 0, 0)
                .expect_err("empty keyring must reject");
        assert!(err.to_string().contains("empty updater trust keyring"));
    }

    #[test]
    fn rotation_manifest_signed_with_previous_key_verifies_on_keyring() {
        // Simulated rotation: primary = key A, previous = key B; a manifest
        // signed with the retiring key B must verify against the keyring.
        use ed25519_dalek::Signer;
        let key_a = SigningKey::from_bytes(&[1u8; 32]);
        let key_b = SigningKey::from_bytes(&[2u8; 32]);
        let manifest = serde_json::json!({
            "version": "2.0.0", "target_os": "linux", "target_arch": "x86_64",
            "asset_name": "a.bin", "asset_url": "https://releases.example.com/a.bin",
            "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "issued_at_unix": 1_000, "expires_at_unix": 2_000, "manifest_seq": 7,
        });
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        let sig_b64 = B64.encode(key_b.sign(&manifest_bytes).to_bytes());
        let keyring = [
            B64.encode(key_a.verifying_key().as_bytes()),
            B64.encode(key_b.verifying_key().as_bytes()),
        ];
        let refs: Vec<&str> = keyring.iter().map(String::as_str).collect();
        let verified = verify_signed_manifest_with_keys(
            &manifest_bytes,
            &sig_b64,
            &refs,
            "1.0.0",
            "linux",
            "x86_64",
            1_500,
            6,
        )
        .expect("manifest signed with previous-generation key must verify during rotation");
        assert_eq!(verified.version, "2.0.0");
    }

    #[test]
    fn manifest_signed_with_outside_key_is_rejected_by_keyring() {
        use ed25519_dalek::Signer;
        let key_a = SigningKey::from_bytes(&[1u8; 32]);
        let attacker = SigningKey::from_bytes(&[9u8; 32]);
        let manifest = serde_json::json!({
            "version": "2.0.0", "target_os": "linux", "target_arch": "x86_64",
            "asset_name": "a.bin", "asset_url": "https://releases.example.com/a.bin",
            "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "issued_at_unix": 1_000, "expires_at_unix": 2_000, "manifest_seq": 7,
        });
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        let sig_b64 = B64.encode(attacker.sign(&manifest_bytes).to_bytes());
        let keyring = [B64.encode(key_a.verifying_key().as_bytes())];
        let refs: Vec<&str> = keyring.iter().map(String::as_str).collect();
        assert!(
            verify_signed_manifest_with_keys(
                &manifest_bytes,
                &sig_b64,
                &refs,
                "1.0.0",
                "linux",
                "x86_64",
                1_500,
                6,
            )
            .is_err(),
            "signature from a key outside the trust keyring must be rejected"
        );
    }

    #[test]
    fn concurrent_stage_attempts_cannot_corrupt_installation() {
        let dir = std::env::temp_dir().join(format!("zenkai_lock_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("app");
        std::fs::write(&target, b"old-binary").unwrap();
        let staged = dir.join("staged");
        std::fs::write(&staged, b"new-binary").unwrap();

        // First acquisition holds the lock: a concurrent stage must fail cleanly.
        let lock = UpdateInstallLock::acquire(&target).expect("first lock acquisition");
        let err = stage_and_activate_update(&staged, &target, "2.0.0")
            .expect_err("concurrent install must be rejected");
        assert!(
            err.to_string().contains("another update installation"),
            "unexpected error: {err}"
        );
        // Installation untouched while the lock was held.
        assert_eq!(std::fs::read(&target).unwrap(), b"old-binary");
        drop(lock);

        // After the lock is released, staging succeeds and is atomic.
        let receipt =
            stage_and_activate_update(&staged, &target, "2.0.0").expect("staging after release");
        assert_eq!(std::fs::read(&target).unwrap(), b"new-binary");
        assert!(receipt.backup_path.exists());
        // Lockfile removed by Drop after the successful stage.
        assert!(!target.with_extension("update.lock").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_install_lock_is_stolen() {
        let dir = std::env::temp_dir().join(format!("zenkai_lock_stale_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("app");
        std::fs::write(&target, b"binary").unwrap();
        let lock_path = target.with_extension("update.lock");
        std::fs::write(&lock_path, b"stale").unwrap();
        // Backdate the lock beyond the stale threshold.
        let old = std::time::SystemTime::now()
            - std::time::Duration::from_secs(INSTALL_LOCK_STALE_SECS + 60);
        let file = std::fs::File::options()
            .write(true)
            .open(&lock_path)
            .unwrap();
        file.set_modified(old).unwrap();
        drop(file);

        let lock = UpdateInstallLock::acquire(&target)
            .expect("stale lock must be stolen so updates are not permanently blocked");
        drop(lock);
        assert!(
            !lock_path.exists(),
            "stolen-then-released lock must be removed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_is_deferred_during_active_playback() {
        assert!(can_install_update_now(true).is_err());
        assert!(can_install_update_now(false).is_ok());
    }

    #[test]
    fn health_check_runs_under_the_install_lock() {
        // Phase 8.5: the install lock must span activation → health check →
        // rollback. A concurrent stage attempted from INSIDE the health check
        // therefore has to be rejected instead of interleaving.
        let dir = std::env::temp_dir().join(format!("zenkai_lock_hc_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("app");
        std::fs::write(&target, b"old-binary").unwrap();
        let staged = dir.join("staged");
        std::fs::write(&staged, b"new-binary").unwrap();

        let ok = run_staged_update_with_health_check(&staged, &target, "2.0.0", |active| {
            let rejected = stage_and_activate_update(&staged, active, "9.9.9").is_err();
            // The lock prevents a nested stage even though nothing else holds it.
            assert!(
                rejected,
                "nested stage during health check must be lock-rejected"
            );
            true
        })
        .expect("install with passing health check");
        assert!(ok);
        assert_eq!(std::fs::read(&target).unwrap(), b"new-binary");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_backup_names_are_unique_per_attempt() {
        let dir = std::env::temp_dir().join(format!("zenkai_bak_uniq_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("app");
        std::fs::write(&target, b"v1").unwrap();
        let staged = dir.join("staged");
        std::fs::write(&staged, b"v2").unwrap();

        let r1 = stage_and_activate_update(&staged, &target, "2.0.0").unwrap();
        let r2 = stage_and_activate_update(&staged, &target, "3.0.0").unwrap();
        assert_ne!(
            r1.backup_path, r2.backup_path,
            "a second install must never clobber the first attempt's rollback backup"
        );
        // Legacy fixed-name backup is no longer used.
        assert!(!target.with_extension("prev.bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_health_check_rolls_back_under_lock_and_restores_binary() {
        let dir = std::env::temp_dir().join(format!("zenkai_rollback_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("app");
        std::fs::write(&target, b"good-binary").unwrap();
        let staged = dir.join("staged");
        std::fs::write(&staged, b"bad-binary").unwrap();

        let ok = run_staged_update_with_health_check(&staged, &target, "2.0.0", |_| false)
            .expect("rollback path must not error");
        assert!(!ok, "unhealthy update must report rollback");
        assert_eq!(
            std::fs::read(&target).unwrap(),
            b"good-binary",
            "previous binary must be restored after failed health check"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn staged_artifact_verification_is_streaming_and_size_bounded_in_memory() {
        use crate::security::verify_file_sha256_hex;
        let dir = std::env::temp_dir().join(format!("zenkai_stream_sha_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("artifact.bin");
        let payload = vec![0xABu8; 200_000]; // > streaming chunk size (64 KiB)
        std::fs::write(&file, &payload).unwrap();
        use sha2::Digest as _;
        let expected = format!("{:x}", sha2::Sha256::digest(&payload));
        assert!(verify_file_sha256_hex(&file, &expected).is_ok());
        assert!(verify_file_sha256_hex(&file, &"0".repeat(64)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn semver_prerelease_precedence_and_promotions_work_correctly() {
        assert!(is_newer_version("v1.2.0-beta.4", "1.1.1"));
        assert!(is_newer_version("1.2.0-beta.4", "1.2.0-beta.3"));
        assert!(is_newer_version("1.2.0-beta.10", "1.2.0-beta.4"));
        assert!(is_newer_version("1.2.0-rc.1", "1.2.0-beta.4"));
        assert!(is_newer_version("1.2.0", "1.2.0-beta.4"));
        assert!(!is_newer_version("1.2.0-beta.4", "1.2.0"));
        assert!(!is_newer_version("1.1.1", "1.2.0-beta.4"));
        assert!(!is_newer_version("1.2.0-beta.4", "1.2.0-beta.4"));
        assert!(is_prerelease_tag("v1.2.0-beta.4"));
        assert!(is_prerelease_tag("1.2.0-rc.1"));
        assert!(!is_prerelease_tag("v1.2.0"));
    }
}
