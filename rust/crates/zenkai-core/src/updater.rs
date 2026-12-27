use crate::security::{
    build_ssrf_safe_client, read_response_bytes_bounded, send_ssrf_safe_get, validate_external_url,
    verify_file_sha256_hex, verify_file_sha512_base64, MAX_UPDATE_BYTES,
};
use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
#[cfg(test)]
use ed25519_dalek::SigningKey;
use ed25519_dalek::{Signature, VerifyingKey};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Read};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePackageFormat {
    TarGz,
    Zip,
    RawBinary,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignedReleaseManifest {
    pub version: String,
    pub target_os: String,
    pub target_arch: String,
    pub asset_name: String,
    pub asset_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_format: Option<String>,
    pub sha256: String,
    pub issued_at_unix: i64,
    pub expires_at_unix: i64,
    pub manifest_seq: u64,
}

fn extract_url_basename(raw_url: &str) -> Result<&str> {
    let without_query = raw_url.split(['?', '#']).next().unwrap_or(raw_url);
    let base = without_query
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Manifest asset_url missing asset filename segment"))?;
    Ok(base)
}

fn asset_extension_format(name: &str) -> Result<Option<UpdatePackageFormat>> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") {
        Ok(Some(UpdatePackageFormat::TarGz))
    } else if lower.ends_with(".zip") {
        Ok(Some(UpdatePackageFormat::Zip))
    } else if lower.ends_with(".tgz")
        || lower.ends_with(".tar")
        || lower.ends_with(".tar.xz")
        || lower.ends_with(".tar.bz2")
        || lower.ends_with(".7z")
        || lower.ends_with(".rar")
    {
        anyhow::bail!("Unsupported archive format in manifest asset name: {name}");
    } else {
        Ok(None)
    }
}

/// Resolves the required update package format strictly from cryptographically
/// verified manifest metadata (`package_format`, `target_os`, `asset_name`,
/// and `asset_url`) — never from an untrusted local staging filename.
pub fn resolve_manifest_package_format(
    manifest: &SignedReleaseManifest,
) -> Result<UpdatePackageFormat> {
    if manifest.asset_name.is_empty()
        || manifest.asset_name == "."
        || manifest.asset_name == ".."
        || manifest.asset_name.contains(['/', '\\', ':', '\0'])
    {
        anyhow::bail!("Invalid manifest asset_name: {:?}", manifest.asset_name);
    }

    let url_base = extract_url_basename(&manifest.asset_url)?;
    let name_ext = asset_extension_format(&manifest.asset_name)?;
    let url_ext = asset_extension_format(url_base)?;

    let resolved = if let Some(raw_fmt) = &manifest.package_format {
        let declared = match raw_fmt.trim().to_ascii_lowercase().as_str() {
            "tar.gz" => UpdatePackageFormat::TarGz,
            "zip" => UpdatePackageFormat::Zip,
            "raw" => UpdatePackageFormat::RawBinary,
            other => anyhow::bail!("Unsupported manifest package_format: {other}"),
        };
        match declared {
            UpdatePackageFormat::TarGz => {
                if name_ext != Some(UpdatePackageFormat::TarGz)
                    || url_ext != Some(UpdatePackageFormat::TarGz)
                {
                    anyhow::bail!(
                        "Manifest package_format=tar.gz mismatches asset metadata ({} / {})",
                        manifest.asset_name,
                        url_base
                    );
                }
            }
            UpdatePackageFormat::Zip => {
                if name_ext != Some(UpdatePackageFormat::Zip)
                    || url_ext != Some(UpdatePackageFormat::Zip)
                {
                    anyhow::bail!(
                        "Manifest package_format=zip mismatches asset metadata ({} / {})",
                        manifest.asset_name,
                        url_base
                    );
                }
            }
            UpdatePackageFormat::RawBinary => {
                if name_ext.is_some() || url_ext.is_some() {
                    anyhow::bail!(
                        "Manifest package_format=raw cannot reference an archive asset ({} / {})",
                        manifest.asset_name,
                        url_base
                    );
                }
            }
        }
        declared
    } else {
        if name_ext != url_ext {
            anyhow::bail!(
                "Manifest asset_name ({}) and asset_url ({}) specify conflicting formats",
                manifest.asset_name,
                url_base
            );
        }
        name_ext.unwrap_or(UpdatePackageFormat::RawBinary)
    };

    match (resolved, manifest.target_os.as_str()) {
        (UpdatePackageFormat::TarGz, "windows") => {
            anyhow::bail!("tar.gz archive format is not valid for target_os=windows")
        }
        (UpdatePackageFormat::Zip, os) if os != "windows" => {
            anyhow::bail!("zip archive format is only valid for target_os=windows (got {os})")
        }
        _ => {}
    }

    Ok(resolved)
}

/// Checks whether a candidate release version is permitted on the active update channel.
///
/// The `"stable"` channel strictly rejects prerelease tags (`-beta`, `-alpha`,
/// `-rc`, `-internal`, or any SemVer prerelease suffix), preventing beta leak into
/// stable installations even when a signed manifest URL is supplied directly.
pub fn is_version_allowed_for_channel(version: &str, channel: &str) -> bool {
    if matches!(channel, "beta" | "internal") {
        true
    } else {
        !is_prerelease_tag(version)
    }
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
    resolve_manifest_package_format(&manifest)?;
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
    let trimmed = v.trim();
    let clean = trimmed
        .strip_prefix("rust-v")
        .or_else(|| trimmed.strip_prefix('v'))
        .unwrap_or(trimmed);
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

/// Returns true only for Rust native release tags (`rust-v<semver>`), keeping
/// Electron `v<semver>` releases strictly isolated in the shared GitHub Releases feed.
/// Rejects malformed double-prefixed tags such as `rust-vv1.0.0` or `rust-vrust-v1.0.0`.
pub fn is_rust_release_tag(tag: &str) -> bool {
    let Some(rest) = tag.trim().strip_prefix("rust-v") else {
        return false;
    };
    if !rest.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
        return false;
    }
    parse_semver_full(rest).is_some()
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallPackageKind {
    Portable,
    Deb,
    AppImage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfUpdateCapability {
    pub supported: bool,
    pub install_kind: InstallPackageKind,
    pub reason: Option<String>,
    pub manual_upgrade_hint: Option<String>,
}

/// Authoritative Linux Rust package identity and archive layout constants.
/// Shared by the updater validator, capability detector, and WebView renderer
/// lookup so installation paths cannot drift from `package_linux.sh` or
/// `.github/workflows/rust-release.yml`.
pub const LINUX_EXE_NAME: &str = "zenkai-desktop-rust";
pub const LINUX_PORTABLE_DIR_NAME: &str = "zenkai-desktop-rust-linux-x64";
pub const LINUX_SHARE_RENDERER_DIR: &str = "share/zenkai-desktop-rust/renderer";
/// Legacy Electron Linux identity (NEVER upgraded in place by Rust OTA).
pub const LEGACY_LINUX_EXE_NAME: &str = "zenkai-desktop";
pub const LEGACY_LINUX_SHARE_RENDERER_DIR: &str = "share/zenkai-desktop/renderer";
pub const WINDOWS_EXE_NAME: &str = "zenkai-desktop.exe";
pub const MACOS_EXE_NAME: &str = "zenkai-desktop";

fn has_system_share_renderer(exe_dir: &Path) -> bool {
    exe_dir.parent().is_some_and(|p| {
        p.join(LINUX_SHARE_RENDERER_DIR)
            .join("index.html")
            .is_file()
    })
}

fn has_legacy_system_share_renderer(exe_dir: &Path) -> bool {
    exe_dir.parent().is_some_and(|p| {
        p.join(LEGACY_LINUX_SHARE_RENDERER_DIR)
            .join("index.html")
            .is_file()
    })
}

fn is_system_managed_bin_dir(exe_dir: &Path) -> bool {
    let s = exe_dir.to_string_lossy();
    s == "/usr/bin" || s == "/usr/local/bin" || s == "/bin"
}

/// Detects whether the current installation layout supports in-place signed
/// archive OTA self-update (`portable` binary + sibling `renderer/`).
///
/// `.deb` installations (`/usr/bin/zenkai-desktop-rust` +
/// `/usr/share/zenkai-desktop-rust/renderer`), legacy Electron installations
/// (`/usr/share/zenkai-desktop/renderer` or `/usr/bin/zenkai-desktop`), and
/// AppImage mounts (`$APPIMAGE` / `/tmp/.mount_*`) fail closed with an explicit
/// manual upgrade path.
pub fn detect_self_update_capability(
    exe_path: &Path,
    appimage_env: Option<&str>,
) -> SelfUpdateCapability {
    let appimage = appimage_env.map(str::trim).filter(|s| !s.is_empty());
    let exe_str = exe_path.to_string_lossy();
    if appimage.is_some() || exe_str.contains("/.mount_") {
        return SelfUpdateCapability {
            supported: false,
            install_kind: InstallPackageKind::AppImage,
            reason: Some(
                "AppImage builds run from a read-only mounted bundle and cannot self-update via archive OTA."
                    .into(),
            ),
            manual_upgrade_hint: Some(
                "Download the latest Zenkai-Desktop-*.AppImage from GitHub Releases and replace your AppImage file."
                    .into(),
            ),
        };
    }

    let exe_dir = exe_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let has_sibling_renderer = exe_dir.join("renderer").join("index.html").is_file();
    let is_legacy_linux_exe = cfg!(target_os = "linux")
        && exe_path.file_name().and_then(|n| n.to_str()) == Some(LEGACY_LINUX_EXE_NAME);
    if is_legacy_linux_exe || (!has_sibling_renderer && has_legacy_system_share_renderer(exe_dir)) {
        return SelfUpdateCapability {
            supported: false,
            install_kind: InstallPackageKind::Deb,
            reason: Some(
                "Legacy zenkai-desktop installation detected; in-place Rust archive OTA is refused to avoid overwriting Electron-owned paths."
                    .into(),
            ),
            manual_upgrade_hint: Some(
                "Install zenkai-desktop-rust separately alongside Electron from GitHub Releases."
                    .into(),
            ),
        };
    }
    if !has_sibling_renderer
        && (has_system_share_renderer(exe_dir) || is_system_managed_bin_dir(exe_dir))
    {
        return SelfUpdateCapability {
            supported: false,
            install_kind: InstallPackageKind::Deb,
            reason: Some(
                "System package (.deb) installations cannot self-update via portable archive OTA because binaries and renderer assets are managed under /usr/."
                    .into(),
            ),
            manual_upgrade_hint: Some(
                "Download the latest zenkai-desktop-rust_<version>_amd64.deb from GitHub Releases and upgrade with: sudo apt install ./zenkai-desktop-rust_<version>_amd64.deb"
                    .into(),
            ),
        };
    }

    SelfUpdateCapability {
        supported: true,
        install_kind: InstallPackageKind::Portable,
        reason: None,
        manual_upgrade_hint: None,
    }
}

pub fn current_self_update_capability() -> SelfUpdateCapability {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("zenkai-ui"));
    let appimage_env = std::env::var("APPIMAGE").ok();
    detect_self_update_capability(&exe, appimage_env.as_deref())
}

async fn download_and_verify_with_sender_progress<F, Fut, P>(
    dest_file: &Path,
    expected_sha256: Option<&str>,
    expected_sha512_b64: Option<&str>,
    mut send_get: F,
    mut on_progress: Option<P>,
) -> Result<()>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<reqwest::Response>>,
    P: FnMut(u64, Option<u64>),
{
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
    let range_hdr = (existing_len > 0).then(|| format!("bytes={existing_len}-"));
    let mut resp = send_get(range_hdr).await?;
    if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && existing_len > 0 {
        let _ = std::fs::remove_file(&part);
        resp = send_get(None).await?;
    }
    let mut resp = resp.error_for_status()?;
    let is_partial = existing_len > 0
        && resp.status() == reqwest::StatusCode::PARTIAL_CONTENT
        && resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|cr| cr.starts_with(&format!("bytes {existing_len}-")));
    let base_offset = if is_partial { existing_len } else { 0 };
    let total_bytes = resp
        .content_length()
        .map(|len| base_offset.saturating_add(len));
    if let Some(len) = resp.content_length() {
        if base_offset.saturating_add(len) > MAX_UPDATE_BYTES as u64 {
            anyhow::bail!("update asset exceeds max allowed size ({MAX_UPDATE_BYTES} bytes)");
        }
    }

    let mut total_written = base_offset;
    {
        use std::io::Write as _;
        let mut f = if is_partial {
            std::fs::OpenOptions::new().append(true).open(&part)?
        } else {
            std::fs::File::create(&part)?
        };
        while let Some(chunk) = resp.chunk().await? {
            let next_total = total_written.saturating_add(chunk.len() as u64);
            if next_total > MAX_UPDATE_BYTES as u64 {
                drop(f);
                let _ = std::fs::remove_file(&part);
                anyhow::bail!("update asset exceeds max allowed size ({MAX_UPDATE_BYTES} bytes)");
            }
            f.write_all(&chunk)?;
            total_written = next_total;
            if let Some(cb) = on_progress.as_mut() {
                cb(total_written, total_bytes);
            }
        }
        f.flush()?;
        f.sync_all()
            .with_context(|| format!("syncing downloaded update {}", part.display()))?;
    }

    if let Some(h) = expected_sha256 {
        if let Err(e) = verify_file_sha256_hex(&part, h) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
    }
    if let Some(h) = expected_sha512_b64 {
        if let Err(e) = verify_file_sha512_base64(&part, h) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
    }

    std::fs::rename(&part, dest_file).context("atomic rename of verified update")?;
    Ok(())
}

#[cfg(test)]
async fn download_and_verify_with_sender<F, Fut>(
    dest_file: &Path,
    expected_sha256: Option<&str>,
    expected_sha512_b64: Option<&str>,
    send_get: F,
) -> Result<()>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: std::future::Future<Output = Result<reqwest::Response>>,
{
    download_and_verify_with_sender_progress(
        dest_file,
        expected_sha256,
        expected_sha512_b64,
        send_get,
        None::<fn(u64, Option<u64>)>,
    )
    .await
}

pub async fn download_and_verify_update(
    asset_url: &str,
    dest_file: &Path,
    expected_sha256: Option<&str>,
    expected_sha512_b64: Option<&str>,
) -> Result<()> {
    download_and_verify_update_with_progress(
        asset_url,
        dest_file,
        expected_sha256,
        expected_sha512_b64,
        None::<fn(u64, Option<u64>)>,
    )
    .await
}

pub async fn download_and_verify_update_with_progress<P>(
    asset_url: &str,
    dest_file: &Path,
    expected_sha256: Option<&str>,
    expected_sha512_b64: Option<&str>,
    on_progress: Option<P>,
) -> Result<()>
where
    P: FnMut(u64, Option<u64>),
{
    let client = build_ssrf_safe_client(60)?;
    download_and_verify_with_sender_progress(
        dest_file,
        expected_sha256,
        expected_sha512_b64,
        |range_hdr| {
            let client = client.clone();
            let url = asset_url.to_string();
            async move { Ok(send_ssrf_safe_get(&client, &url, range_hdr.as_deref()).await?) }
        },
        on_progress,
    )
    .await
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

fn set_executable_if_unix(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(path, perms)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(windows)]
fn displaced_running_path(target: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static DISPLACED_SEQ: AtomicU64 = AtomicU64::new(0);
    let token = DISPLACED_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "zenkai-desktop".to_string());
    // A unique name per attempt is required: a previously displaced image can
    // still be the running executable and locked, so reusing a fixed name
    // makes rollback (or a second update) fail to rename the target.
    let displaced_name = format!("{name}.running-{}-{token}.old", std::process::id());
    target
        .parent()
        .map(|p| p.join(&displaced_name))
        .unwrap_or_else(|| PathBuf::from(displaced_name))
}

fn temp_file_alongside(target: &Path, suffix: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "zenkai-desktop".to_string());
    let tmp_name = format!("{name}.{suffix}");
    target
        .parent()
        .map(|p| p.join(&tmp_name))
        .unwrap_or_else(|| PathBuf::from(tmp_name))
}

/// Atomically replaces `target` with `source` via rename. On Windows, a
/// rename over the *running* executable image fails with a sharing violation,
/// so the running binary is first renamed aside (which is permitted) before
/// the new binary is moved into place; the displaced image is deleted on
/// success. On POSIX, rename over an executing binary is already atomic.
fn replace_binary(source: &Path, target: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let displaced = displaced_running_path(target);
        let _ = std::fs::remove_file(&displaced);
        let displaced_exists = target.exists();
        if displaced_exists {
            std::fs::rename(target, &displaced).with_context(|| {
                format!(
                    "moving running binary aside to {} (Windows cannot rename over a running image)",
                    displaced.display()
                )
            })?;
        }
        if let Err(err) = std::fs::rename(source, target) {
            if displaced_exists {
                let _ = std::fs::rename(&displaced, target);
            }
            return Err(err).with_context(|| format!("activating update at {}", target.display()));
        }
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

    let tmp_staging = temp_file_alongside(target_bin, "staging.tmp");
    std::fs::copy(staged_file, &tmp_staging)
        .with_context(|| format!("copying staged update to {}", tmp_staging.display()))?;
    set_executable_if_unix(&tmp_staging)?;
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
    let tmp_restore = temp_file_alongside(target_bin, "rollback.tmp");
    std::fs::copy(backup_path, &tmp_restore)?;
    set_executable_if_unix(&tmp_restore)?;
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
        let _ = std::fs::remove_file(&receipt.backup_path);
        Ok(false)
    }
}

pub const MAX_ARCHIVE_ENTRIES: usize = 4096;
pub const MAX_EXTRACTED_FILE_BYTES: u64 = 192 * 1024 * 1024;
pub const MAX_EXTRACTED_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
const MAX_LAYOUT_WALK_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedArchivePayload {
    pub executable: PathBuf,
    pub renderer_dir: PathBuf,
    pub companion_files: Vec<PathBuf>,
    pub info_plist: Option<PathBuf>,
}

struct ScopedTempDir {
    path: PathBuf,
}

impl ScopedTempDir {
    fn create_unique(parent: &Path, prefix: &str) -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".{prefix}-{}-{seq}", std::process::id()));
        if path.exists() {
            let _ = std::fs::remove_dir_all(&path);
        }
        std::fs::create_dir(&path)
            .with_context(|| format!("creating isolated staging directory {}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn sanitize_archive_rel_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') || raw.contains(':') {
        anyhow::bail!("Unsafe archive entry path rejected: {:?}", raw);
    }
    if raw.starts_with('/') {
        anyhow::bail!("Absolute archive entry path rejected: {:?}", raw);
    }
    let trimmed = raw.strip_suffix('/').unwrap_or(raw);
    if trimmed.is_empty() {
        anyhow::bail!("Empty or root archive entry path rejected: {:?}", raw);
    }
    let mut out = PathBuf::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            anyhow::bail!("Unsafe path component {:?} in archive entry {:?}", seg, raw);
        }
        out.push(seg);
    }
    Ok(out)
}

fn verify_archive_magic(archive_path: &Path, format: UpdatePackageFormat) -> Result<()> {
    let mut f = std::fs::File::open(archive_path)
        .with_context(|| format!("opening staged archive {}", archive_path.display()))?;
    let mut magic = [0u8; 4];
    let n = f.read(&mut magic)?;
    match format {
        UpdatePackageFormat::TarGz => {
            if n < 2 || magic[0] != 0x1f || magic[1] != 0x8b {
                anyhow::bail!("Archive payload magic bytes do not match declared tar.gz format");
            }
        }
        UpdatePackageFormat::Zip => {
            if n < 4 || &magic != b"PK\x03\x04" {
                anyhow::bail!("Archive payload magic bytes do not match declared zip format");
            }
        }
        UpdatePackageFormat::RawBinary => {
            anyhow::bail!("Raw binary format is not an archive")
        }
    }
    Ok(())
}

fn ensure_safe_dir_chain(canonical_root: &Path, rel_dir: &Path) -> Result<PathBuf> {
    let mut cur = canonical_root.to_path_buf();
    for comp in rel_dir.components() {
        cur.push(comp.as_os_str());
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    anyhow::bail!(
                        "Non-directory or symlink obstruction in archive staging path: {}",
                        cur.display()
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&cur).with_context(|| {
                    format!("creating archive staging directory {}", cur.display())
                })?;
            }
            Err(e) => return Err(anyhow::Error::from(e)),
        }
    }
    let canonical_dest = std::fs::canonicalize(&cur)?;
    if !canonical_dest.starts_with(canonical_root) {
        anyhow::bail!(
            "Staging path escaped isolated root: {}",
            canonical_dest.display()
        );
    }
    Ok(cur)
}

fn copy_bounded_new_file<R: Read>(
    reader: R,
    dest: &Path,
    total_bytes: &mut u64,
    executable: bool,
) -> Result<()> {
    let mut limited = reader.take(MAX_EXTRACTED_FILE_BYTES + 1);
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .with_context(|| format!("creating extracted archive file {}", dest.display()))?;

    let mut file_bytes: u64 = 0;
    let mut buf = [0u8; 65536];
    let res: Result<()> = loop {
        let n = match limited.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => n,
            Err(e) => break Err(anyhow::Error::from(e)),
        };
        file_bytes = file_bytes.saturating_add(n as u64);
        if file_bytes > MAX_EXTRACTED_FILE_BYTES {
            break Err(anyhow::anyhow!(
                "Archive entry exceeds per-file extraction size cap ({} bytes)",
                MAX_EXTRACTED_FILE_BYTES
            ));
        }
        *total_bytes = total_bytes.saturating_add(n as u64);
        if *total_bytes > MAX_EXTRACTED_TOTAL_BYTES {
            break Err(anyhow::anyhow!(
                "Archive total extracted payload exceeds size cap ({} bytes)",
                MAX_EXTRACTED_TOTAL_BYTES
            ));
        }
        use std::io::Write as _;
        if let Err(e) = out.write_all(&buf[..n]) {
            break Err(anyhow::Error::from(e));
        }
    };

    drop(out);
    if let Err(e) = res {
        let _ = std::fs::remove_file(dest);
        return Err(e);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(dest, std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = executable;

    Ok(())
}

fn extract_tar_gz_into(archive_path: &Path, canonical_root: &Path) -> Result<()> {
    let file = std::fs::File::open(archive_path)?;
    let gz = GzDecoder::new(BufReader::new(file));
    let mut tar = tar::Archive::new(gz);
    tar.set_preserve_permissions(false);
    tar.set_unpack_xattrs(false);

    let mut seen_paths = HashSet::<String>::new();
    let mut entry_count = 0usize;
    let mut total_bytes = 0u64;

    for entry_res in tar.entries()? {
        entry_count += 1;
        if entry_count > MAX_ARCHIVE_ENTRIES {
            anyhow::bail!("Archive exceeds maximum entry count ({MAX_ARCHIVE_ENTRIES})");
        }
        let entry = entry_res?;
        let header = entry.header();
        let entry_type = header.entry_type();
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            anyhow::bail!("Symlinks and hardlinks are forbidden in update archives");
        }
        if header.link_name()?.is_some() {
            anyhow::bail!("Link target entry is forbidden in update archives");
        }
        if !(entry_type.is_file() || entry_type.is_dir()) {
            anyhow::bail!("Unsupported tar entry type rejected: {:?}", entry_type);
        }

        let raw_path = entry
            .path()?
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Non-UTF-8 tar entry path rejected"))?
            .to_string();
        let rel = sanitize_archive_rel_path(&raw_path)?;

        if entry_type.is_dir() {
            ensure_safe_dir_chain(canonical_root, &rel)?;
            continue;
        }

        let dedup_key = rel.to_string_lossy().to_ascii_lowercase();
        if !seen_paths.insert(dedup_key) {
            anyhow::bail!("Duplicate archive entry path rejected: {}", rel.display());
        }
        let declared_size = header.size()?;
        if declared_size > MAX_EXTRACTED_FILE_BYTES {
            anyhow::bail!(
                "Archive entry {} declares size {} exceeding limit",
                rel.display(),
                declared_size
            );
        }
        let parent_rel = rel.parent().unwrap_or_else(|| Path::new(""));
        let parent_abs = ensure_safe_dir_chain(canonical_root, parent_rel)?;
        let file_name = rel
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Archive entry missing file name"))?;
        let dest = parent_abs.join(file_name);
        let executable = (header.mode()? & 0o111) != 0;
        copy_bounded_new_file(entry, &dest, &mut total_bytes, executable)?;
    }

    Ok(())
}

fn extract_zip_into(archive_path: &Path, canonical_root: &Path) -> Result<()> {
    let file = std::fs::File::open(archive_path)?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file))?;
    if zip.len() > MAX_ARCHIVE_ENTRIES {
        anyhow::bail!("Zip archive exceeds maximum entry count ({MAX_ARCHIVE_ENTRIES})");
    }

    let mut seen_paths = HashSet::<String>::new();
    let mut total_bytes = 0u64;

    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        if entry.is_symlink() {
            anyhow::bail!("Symlink entries are forbidden in update zip archives");
        }
        if let Some(mode) = entry.unix_mode() {
            let file_type = mode & 0o170000;
            if file_type == 0o120000
                || (file_type != 0 && file_type != 0o100000 && file_type != 0o040000)
            {
                anyhow::bail!("Unsafe zip Unix file mode rejected ({mode:#o})");
            }
        }
        let raw_name = entry.name().context("reading zip entry name")?.into_owned();
        if entry.enclosed_name().is_none() {
            anyhow::bail!("Unsafe zip path rejected: {:?}", raw_name);
        }
        let rel = sanitize_archive_rel_path(&raw_name)?;

        if entry.is_dir() {
            ensure_safe_dir_chain(canonical_root, &rel)?;
            continue;
        }

        let dedup_key = rel.to_string_lossy().to_ascii_lowercase();
        if !seen_paths.insert(dedup_key) {
            anyhow::bail!("Duplicate archive entry path rejected: {}", rel.display());
        }
        if entry.size() > MAX_EXTRACTED_FILE_BYTES {
            anyhow::bail!(
                "Archive entry {} declares size {} exceeding limit",
                rel.display(),
                entry.size()
            );
        }
        let parent_rel = rel.parent().unwrap_or_else(|| Path::new(""));
        let parent_abs = ensure_safe_dir_chain(canonical_root, parent_rel)?;
        let file_name = rel
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Archive entry missing file name"))?;
        let dest = parent_abs.join(file_name);
        let executable = entry.unix_mode().is_some_and(|m| (m & 0o111) != 0);
        copy_bounded_new_file(entry, &dest, &mut total_bytes, executable)?;
    }

    Ok(())
}

fn ensure_tree_no_symlinks(dir: &Path, depth: usize) -> Result<usize> {
    if depth > MAX_LAYOUT_WALK_DEPTH {
        anyhow::bail!(
            "Archive directory tree exceeds maximum depth ({})",
            MAX_LAYOUT_WALK_DEPTH
        );
    }
    let meta = std::fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        anyhow::bail!("Invalid directory entry inside payload: {}", dir.display());
    }
    let mut regular_files = 0usize;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let m = std::fs::symlink_metadata(&path)?;
        if m.file_type().is_symlink() {
            anyhow::bail!("Unexpected symlink in staged payload: {}", path.display());
        }
        if m.file_type().is_dir() {
            regular_files += ensure_tree_no_symlinks(&path, depth + 1)?;
        } else if m.file_type().is_file() {
            regular_files += 1;
        } else {
            anyhow::bail!(
                "Unexpected special file in staged payload: {}",
                path.display()
            );
        }
    }
    Ok(regular_files)
}

fn validate_standard_payload_dir(
    payload_root: &Path,
    expected_exe: &str,
    allow_dll_companions: bool,
    info_plist: Option<PathBuf>,
) -> Result<ValidatedArchivePayload> {
    let mut executable: Option<PathBuf> = None;
    let mut renderer_dir: Option<PathBuf> = None;
    let mut companion_files = Vec::new();

    for entry in std::fs::read_dir(payload_root)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            anyhow::bail!("Unexpected symlink at payload root: {}", path.display());
        }
        if name == expected_exe {
            if !meta.file_type().is_file() || meta.len() == 0 {
                anyhow::bail!("Staged executable {expected_exe} is empty or not a regular file");
            }
            executable = Some(path);
        } else if name == "renderer" {
            if !meta.file_type().is_dir() {
                anyhow::bail!("Staged renderer entry is not a directory");
            }
            renderer_dir = Some(path);
        } else if allow_dll_companions && name.to_ascii_lowercase().ends_with(".dll") {
            if !meta.file_type().is_file() || meta.len() == 0 {
                anyhow::bail!("Staged DLL companion {name} is empty or not a regular file");
            }
            companion_files.push(path);
        } else {
            anyhow::bail!(
                "Unexpected entry {:?} in staged application layout at {}",
                name,
                payload_root.display()
            );
        }
    }

    let exe_path = executable.ok_or_else(|| {
        anyhow::anyhow!("Archive payload missing required executable {expected_exe}")
    })?;
    let renderer_path = renderer_dir
        .ok_or_else(|| anyhow::anyhow!("Archive payload missing required renderer directory"))?;

    let index_html = renderer_path.join("index.html");
    let index_meta = std::fs::symlink_metadata(&index_html).with_context(|| {
        format!(
            "Archive payload missing required renderer entry {}",
            index_html.display()
        )
    })?;
    if index_meta.file_type().is_symlink()
        || !index_meta.file_type().is_file()
        || index_meta.len() == 0
    {
        anyhow::bail!("Archive renderer/index.html is missing, empty, or invalid");
    }
    let count = ensure_tree_no_symlinks(&renderer_path, 0)?;
    if count == 0 {
        anyhow::bail!("Archive renderer directory contains no files");
    }

    companion_files.sort();
    set_executable_if_unix(&exe_path)?;

    Ok(ValidatedArchivePayload {
        executable: exe_path,
        renderer_dir: renderer_path,
        companion_files,
        info_plist,
    })
}

fn validate_staged_archive_layout(
    canonical_root: &Path,
    target_os: &str,
) -> Result<ValidatedArchivePayload> {
    let mut top_dirs = Vec::new();
    let mut top_files = Vec::new();
    for entry in std::fs::read_dir(canonical_root)? {
        let entry = entry?;
        let path = entry.path();
        let m = std::fs::symlink_metadata(&path)?;
        if m.file_type().is_symlink() {
            anyhow::bail!("Unexpected symlink at archive root: {}", path.display());
        }
        if m.file_type().is_dir() {
            top_dirs.push(path);
        } else if m.file_type().is_file() {
            top_files.push(path);
        } else {
            anyhow::bail!(
                "Unexpected special file at archive root: {}",
                path.display()
            );
        }
    }

    if target_os == "macos" {
        if !top_files.is_empty() || top_dirs.len() != 1 {
            anyhow::bail!("macOS archive layout must contain a single .app bundle directory");
        }
        let app_dir = &top_dirs[0];
        let app_name = app_dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !app_name.ends_with(".app") {
            anyhow::bail!("macOS archive root directory must end with .app (got {app_name})");
        }
        let mut contents_dirs = Vec::new();
        let mut contents_files = Vec::new();
        for entry in std::fs::read_dir(app_dir)? {
            let entry = entry?;
            let p = entry.path();
            let n = entry.file_name().to_string_lossy().to_string();
            if n != "Contents" {
                anyhow::bail!("Unexpected entry {:?} inside macOS .app bundle", n);
            }
            let m = std::fs::symlink_metadata(&p)?;
            if m.file_type().is_symlink() || !m.file_type().is_dir() {
                anyhow::bail!("Invalid Contents directory inside macOS .app bundle");
            }
            contents_dirs.push(p);
        }
        let contents_dir = contents_dirs
            .pop()
            .ok_or_else(|| anyhow::anyhow!("macOS .app bundle missing Contents directory"))?;
        let mut info_plist = None;
        let mut macos_dir = None;
        for entry in std::fs::read_dir(&contents_dir)? {
            let entry = entry?;
            let p = entry.path();
            let n = entry.file_name().to_string_lossy().to_string();
            let m = std::fs::symlink_metadata(&p)?;
            if m.file_type().is_symlink() {
                anyhow::bail!("Symlink inside macOS Contents rejected: {}", p.display());
            }
            if n == "Info.plist" && m.file_type().is_file() && m.len() > 0 {
                info_plist = Some(p);
            } else if n == "MacOS" && m.file_type().is_dir() {
                macos_dir = Some(p);
            } else {
                contents_files.push(n);
            }
        }
        if !contents_files.is_empty() {
            anyhow::bail!(
                "Unexpected entries in macOS Contents directory: {:?}",
                contents_files
            );
        }
        let plist = info_plist
            .ok_or_else(|| anyhow::anyhow!("macOS .app bundle missing Contents/Info.plist"))?;
        let macos =
            macos_dir.ok_or_else(|| anyhow::anyhow!("macOS .app bundle missing Contents/MacOS"))?;
        return validate_standard_payload_dir(&macos, MACOS_EXE_NAME, false, Some(plist));
    }

    if target_os == "linux" {
        if !top_files.is_empty() || top_dirs.len() != 1 {
            anyhow::bail!(
                "Unexpected Linux update archive layout: expected single top-level directory {LINUX_PORTABLE_DIR_NAME}/ containing {LINUX_EXE_NAME} + renderer/"
            );
        }
        let root_name = top_dirs[0]
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if root_name != LINUX_PORTABLE_DIR_NAME {
            anyhow::bail!(
                "Unexpected Linux update archive root directory {:?}: expected {LINUX_PORTABLE_DIR_NAME} (legacy zenkai-desktop archives are not supported for in-place Rust OTA)",
                root_name
            );
        }
        return validate_standard_payload_dir(&top_dirs[0], LINUX_EXE_NAME, false, None);
    }

    let (expected_exe, allow_dlls) = match target_os {
        "windows" => (WINDOWS_EXE_NAME, true),
        other => anyhow::bail!("Unsupported update target_os: {other}"),
    };

    if top_files
        .iter()
        .any(|p| p.file_name().and_then(|n| n.to_str()) == Some(expected_exe))
    {
        return validate_standard_payload_dir(canonical_root, expected_exe, allow_dlls, None);
    }

    if top_files.is_empty() && top_dirs.len() == 1 {
        return validate_standard_payload_dir(&top_dirs[0], expected_exe, allow_dlls, None);
    }

    anyhow::bail!(
        "Unexpected update archive layout: expected {expected_exe} + renderer/ or single bundle directory"
    )
}

/// Extracts an archive payload into an isolated staging directory after format
/// and magic-byte verification, rejecting traversal/absolute/symlink escapes
/// and validating the expected application + renderer layout.
pub fn extract_and_validate_archive(
    archive_path: &Path,
    staging_dir: &Path,
    format: UpdatePackageFormat,
    target_os: &str,
) -> Result<ValidatedArchivePayload> {
    verify_archive_magic(archive_path, format)?;
    std::fs::create_dir_all(staging_dir)?;
    let canonical_root = std::fs::canonicalize(staging_dir)?;
    match format {
        UpdatePackageFormat::TarGz => extract_tar_gz_into(archive_path, &canonical_root)?,
        UpdatePackageFormat::Zip => extract_zip_into(archive_path, &canonical_root)?,
        UpdatePackageFormat::RawBinary => {
            anyhow::bail!("Raw binary format cannot be extracted as an archive")
        }
    }
    validate_staged_archive_layout(&canonical_root, target_os)
}

struct ArchiveRollbackState {
    target_bin: PathBuf,
    exe_existed: bool,
    backup_exe: PathBuf,
    target_renderer: PathBuf,
    renderer_existed: bool,
    backup_renderer: PathBuf,
    companion_backups: Vec<(PathBuf, bool, PathBuf)>,
    plist_backup: Option<(PathBuf, bool, PathBuf)>,
}

fn restore_archive_backup(state: &ArchiveRollbackState) -> Result<()> {
    let mut first_err: Option<anyhow::Error> = None;

    for (target_comp, existed, backup_comp) in &state.companion_backups {
        let res = if *existed {
            let tmp = temp_file_alongside(target_comp, "rollback.tmp");
            std::fs::copy(backup_comp, &tmp)
                .map_err(anyhow::Error::from)
                .and_then(|_| replace_binary(&tmp, target_comp))
        } else if target_comp.exists() {
            std::fs::remove_file(target_comp).map_err(anyhow::Error::from)
        } else {
            Ok(())
        };
        if let Err(e) = res {
            first_err.get_or_insert(e);
        }
    }

    if state.target_renderer.exists() {
        if let Err(e) = std::fs::remove_dir_all(&state.target_renderer) {
            first_err.get_or_insert(anyhow::Error::from(e));
        }
    }
    if state.renderer_existed && state.backup_renderer.exists() {
        if let Err(e) = std::fs::rename(&state.backup_renderer, &state.target_renderer) {
            first_err.get_or_insert(anyhow::Error::from(e));
        }
    }

    let exe_res = if state.exe_existed {
        let tmp = temp_file_alongside(&state.target_bin, "rollback.tmp");
        std::fs::copy(&state.backup_exe, &tmp)
            .map_err(anyhow::Error::from)
            .and_then(|_| set_executable_if_unix(&tmp))
            .and_then(|_| replace_binary(&tmp, &state.target_bin))
    } else if state.target_bin.exists() {
        std::fs::remove_file(&state.target_bin).map_err(anyhow::Error::from)
    } else {
        Ok(())
    };
    if let Err(e) = exe_res {
        first_err.get_or_insert(e);
    }

    if let Some((target_plist, existed, backup_plist)) = &state.plist_backup {
        let res = if *existed {
            let tmp = temp_file_alongside(target_plist, "rollback.tmp");
            std::fs::copy(backup_plist, &tmp)
                .map_err(anyhow::Error::from)
                .and_then(|_| std::fs::rename(&tmp, target_plist).map_err(anyhow::Error::from))
        } else if target_plist.exists() {
            std::fs::remove_file(target_plist).map_err(anyhow::Error::from)
        } else {
            Ok(())
        };
        if let Err(e) = res {
            first_err.get_or_insert(e);
        }
    }

    if let Some(e) = first_err {
        return Err(e.context("restoring archive rollback backup"));
    }
    Ok(())
}

/// Verifies digest, extracts, validates, atomically activates an archive update
/// (`tar.gz` or `zip`), runs `health_check`, and rolls back the complete
/// installation (executable, `renderer/`, and any bundled companions) on failure.
pub fn run_staged_archive_update_with_health_check<F>(
    archive_path: &Path,
    manifest: &SignedReleaseManifest,
    target_bin: &Path,
    health_check: F,
) -> Result<bool>
where
    F: FnOnce(&Path) -> bool,
{
    let format = resolve_manifest_package_format(manifest)?;
    if matches!(format, UpdatePackageFormat::RawBinary) {
        anyhow::bail!("Manifest does not specify an archive package format");
    }

    if manifest.target_os == "linux"
        && target_bin.file_name().and_then(|n| n.to_str()) == Some(LEGACY_LINUX_EXE_NAME)
    {
        anyhow::bail!(
            "Refusing to overwrite legacy executable {:?} with a Rust Linux update archive. \
             Install {LINUX_EXE_NAME} separately alongside Electron.",
            target_bin.display()
        );
    }

    let cap = detect_self_update_capability(target_bin, None);
    if !cap.supported {
        let reason = cap
            .reason
            .unwrap_or_else(|| "This installation layout does not support archive OTA".into());
        let hint = cap.manual_upgrade_hint.unwrap_or_default();
        if hint.is_empty() {
            anyhow::bail!("{reason}");
        }
        anyhow::bail!("{reason} {hint}");
    }

    let target_dir = target_bin
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(target_dir)?;

    let _lock = UpdateInstallLock::acquire(target_bin)?;
    verify_staged_binary_sha256(archive_path, &manifest.sha256)?;

    let staging = ScopedTempDir::create_unique(target_dir, "zenkai-update-staging")?;
    let payload =
        extract_and_validate_archive(archive_path, staging.path(), format, &manifest.target_os)?;

    let backup = ScopedTempDir::create_unique(target_dir, "zenkai-update-backup")?;
    let backup_exe = backup.path().join("exe.prev");
    let backup_renderer = backup.path().join("renderer.prev");
    let backup_comps_dir = backup.path().join("companions");
    std::fs::create_dir_all(&backup_comps_dir)?;

    let exe_existed = target_bin.exists();
    if exe_existed {
        std::fs::copy(target_bin, &backup_exe)
            .with_context(|| format!("backing up executable {}", target_bin.display()))?;
    }

    let mut companion_backups = Vec::with_capacity(payload.companion_files.len());
    for comp in &payload.companion_files {
        let name = comp
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("Invalid staged companion filename"))?;
        let target_comp = target_dir.join(name);
        let bak_comp = backup_comps_dir.join(name);
        let existed = target_comp.exists();
        if existed {
            std::fs::copy(&target_comp, &bak_comp)
                .with_context(|| format!("backing up companion {}", target_comp.display()))?;
        }
        companion_backups.push((target_comp, existed, bak_comp));
    }

    let plist_backup = if let Some(ref staged_plist) = payload.info_plist {
        let is_app_macos = target_dir.file_name().and_then(|n| n.to_str()) == Some("MacOS")
            && target_dir
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                == Some("Contents");
        if is_app_macos {
            let target_plist = target_dir
                .parent()
                .expect("checked parent")
                .join("Info.plist");
            let bak_plist = backup.path().join("Info.plist.prev");
            let existed = target_plist.exists();
            if existed {
                std::fs::copy(&target_plist, &bak_plist)?;
            }
            Some((staged_plist.clone(), target_plist, existed, bak_plist))
        } else {
            None
        }
    } else {
        None
    };

    let target_renderer = target_dir.join("renderer");
    let renderer_existed = target_renderer.exists();
    if renderer_existed {
        std::fs::rename(&target_renderer, &backup_renderer).with_context(|| {
            format!(
                "backing up renderer directory {}",
                target_renderer.display()
            )
        })?;
    }

    let rb_state = ArchiveRollbackState {
        target_bin: target_bin.to_path_buf(),
        exe_existed,
        backup_exe,
        target_renderer: target_renderer.clone(),
        renderer_existed,
        backup_renderer,
        companion_backups: companion_backups.clone(),
        plist_backup: plist_backup
            .as_ref()
            .map(|(_, t, e, b)| (t.clone(), *e, b.clone())),
    };

    let activate = (|| -> Result<()> {
        let tmp_exe = temp_file_alongside(target_bin, "staging.tmp");
        std::fs::copy(&payload.executable, &tmp_exe)?;
        set_executable_if_unix(&tmp_exe)?;
        replace_binary(&tmp_exe, target_bin)?;

        std::fs::rename(&payload.renderer_dir, &target_renderer).with_context(|| {
            format!(
                "activating staged renderer at {}",
                target_renderer.display()
            )
        })?;

        for (i, comp) in payload.companion_files.iter().enumerate() {
            let (ref target_comp, _, _) = companion_backups[i];
            let tmp_comp = temp_file_alongside(target_comp, "staging.tmp");
            std::fs::copy(comp, &tmp_comp)?;
            replace_binary(&tmp_comp, target_comp)?;
        }

        if let Some((ref staged_plist, ref target_plist, _, _)) = plist_backup {
            let tmp_plist = temp_file_alongside(target_plist, "staging.tmp");
            std::fs::copy(staged_plist, &tmp_plist)?;
            std::fs::rename(&tmp_plist, target_plist)?;
        }
        Ok(())
    })();

    if let Err(err) = activate {
        let _ = restore_archive_backup(&rb_state);
        return Err(err);
    }

    let renderer_ready = target_renderer.join("index.html").is_file();
    if renderer_ready && health_check(target_bin) {
        Ok(true)
    } else {
        restore_archive_backup(&rb_state)?;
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
    #[cfg(windows)]
    fn displaced_running_paths_are_unique_per_attempt() {
        let target = std::env::temp_dir().join("zenkai-desktop.exe");
        let a = displaced_running_path(&target);
        let b = displaced_running_path(&target);
        assert_ne!(
            a, b,
            "a locked displaced image must never collide with a later rollback attempt"
        );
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
        assert!(!is_version_allowed_for_channel("1.2.0-beta.4", "stable"));
        assert!(!is_version_allowed_for_channel("1.2.0-rc.1", "stable"));
        assert!(is_version_allowed_for_channel("1.2.0", "stable"));
        assert!(is_version_allowed_for_channel("1.2.0-beta.4", "beta"));
        assert!(is_version_allowed_for_channel("1.2.0", "beta"));
    }

    #[test]
    fn manifest_package_format_resolves_only_from_signed_metadata() {
        let linux_tar = SignedReleaseManifest {
            version: "1.2.1".into(),
            target_os: "linux".into(),
            target_arch: "x86_64".into(),
            asset_name: "zenkai-desktop-1.2.1-linux-x86_64.tar.gz".into(),
            asset_url:
                "https://releases.example.com/v1.2.1/zenkai-desktop-1.2.1-linux-x86_64.tar.gz"
                    .into(),
            package_format: Some("tar.gz".into()),
            sha256: "0".repeat(64),
            issued_at_unix: 100,
            expires_at_unix: 200,
            manifest_seq: 1,
        };
        assert_eq!(
            resolve_manifest_package_format(&linux_tar).unwrap(),
            UpdatePackageFormat::TarGz
        );

        let win_zip = SignedReleaseManifest {
            target_os: "windows".into(),
            asset_name: "zenkai-desktop-1.2.1-windows-x64.zip".into(),
            asset_url: "https://releases.example.com/v1.2.1/zenkai-desktop-1.2.1-windows-x64.zip"
                .into(),
            package_format: Some("zip".into()),
            ..linux_tar.clone()
        };
        assert_eq!(
            resolve_manifest_package_format(&win_zip).unwrap(),
            UpdatePackageFormat::Zip
        );

        // Wrong OS/format pair rejected
        let mut bad_os = win_zip.clone();
        bad_os.target_os = "linux".into();
        assert!(resolve_manifest_package_format(&bad_os).is_err());

        // Mismatched declared format vs asset_url rejected
        let mut mismatch = linux_tar.clone();
        mismatch.package_format = Some("raw".into());
        assert!(resolve_manifest_package_format(&mismatch).is_err());

        // Conflicting asset_name vs asset_url extension rejected
        let mut url_conflict = linux_tar.clone();
        url_conflict.package_format = None;
        url_conflict.asset_url = "https://releases.example.com/v1.2.1/payload.bin".into();
        assert!(resolve_manifest_package_format(&url_conflict).is_err());
    }

    #[test]
    fn http_interrupted_download_resumes_from_part_and_recovers_416() {
        use sha2::Digest as _;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let payload: Vec<u8> = (0..4096).map(|i| ((i * 31) % 251) as u8).collect();
        let expected_sha = format!("{:x}", sha2::Sha256::digest(&payload));

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let payload_srv = payload.clone();
            let srv = tokio::spawn(async move {
                // Request 1: range bytes=1024- -> 206 Partial Content
                // Request 2: oversized range bytes=99999- -> 416
                // Request 3: full GET -> 200 OK
                for req_idx in 0..3 {
                    let (mut sock, _) = listener.accept().await.unwrap();
                    let mut buf = [0u8; 2048];
                    let n = sock.read(&mut buf).await.unwrap();
                    let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    if req_idx == 0 && req.contains("range: bytes=1024-") {
                        let tail = &payload_srv[1024..];
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1024-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            payload_srv.len() - 1,
                            payload_srv.len(),
                            tail.len()
                        );
                        sock.write_all(hdr.as_bytes()).await.unwrap();
                        sock.write_all(tail).await.unwrap();
                    } else if req_idx == 1 && req.contains("range: bytes=99999-") {
                        let hdr = format!(
                            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            payload_srv.len()
                        );
                        sock.write_all(hdr.as_bytes()).await.unwrap();
                    } else {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            payload_srv.len()
                        );
                        sock.write_all(hdr.as_bytes()).await.unwrap();
                        sock.write_all(&payload_srv).await.unwrap();
                    }
                }
            });

            let dir = std::env::temp_dir().join(format!("zenkai_http_resume_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let client = reqwest::Client::new();
            let url = format!("http://{addr}/asset.tar.gz");

            // Case 1: valid 1024-byte .part resumes via HTTP 206
            let dest1 = dir.join("resumed.tar.gz");
            std::fs::write(dest1.with_extension("part"), &payload[..1024]).unwrap();
            download_and_verify_with_sender(&dest1, Some(&expected_sha), None, |range_hdr| {
                let c = client.clone();
                let u = url.clone();
                async move {
                    let mut req = c.get(&u);
                    if let Some(r) = range_hdr {
                        req = req.header(reqwest::header::RANGE, r);
                    }
                    Ok(req.send().await?)
                }
            })
            .await
            .expect("206 range resume must succeed");
            assert_eq!(std::fs::read(&dest1).unwrap(), payload);
            assert!(!dest1.with_extension("part").exists());

            // Case 2: oversized 99999-byte corrupt .part hits 416 -> clears .part -> 200 full retry succeeds
            let dest2 = dir.join("recovered416.tar.gz");
            std::fs::write(dest2.with_extension("part"), vec![0xAA; 99999]).unwrap();
            download_and_verify_with_sender(&dest2, Some(&expected_sha), None, |range_hdr| {
                let c = client.clone();
                let u = url.clone();
                async move {
                    let mut req = c.get(&u);
                    if let Some(r) = range_hdr {
                        req = req.header(reqwest::header::RANGE, r);
                    }
                    Ok(req.send().await?)
                }
            })
            .await
            .expect("416 recovery must re-fetch full asset cleanly");
            assert_eq!(std::fs::read(&dest2).unwrap(), payload);

            srv.await.unwrap();
            let _ = std::fs::remove_dir_all(&dir);
        });
    }

    #[test]
    fn deb_and_appimage_layouts_fail_closed_for_archive_ota() {
        let dir = std::env::temp_dir().join(format!("zenkai_deb_cap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        // .deb layout: /usr/bin/zenkai-desktop-rust + /usr/share/zenkai-desktop-rust/renderer/index.html
        let deb_bin_dir = dir.join("usr/bin");
        let deb_share_renderer = dir.join("usr").join(LINUX_SHARE_RENDERER_DIR);
        std::fs::create_dir_all(&deb_bin_dir).unwrap();
        std::fs::create_dir_all(&deb_share_renderer).unwrap();
        let deb_bin = deb_bin_dir.join(LINUX_EXE_NAME);
        std::fs::write(&deb_bin, b"deb-bin").unwrap();
        std::fs::write(deb_share_renderer.join("index.html"), b"<html></html>").unwrap();

        let deb_cap = detect_self_update_capability(&deb_bin, None);
        assert!(!deb_cap.supported);
        assert_eq!(deb_cap.install_kind, InstallPackageKind::Deb);
        assert!(deb_cap
            .manual_upgrade_hint
            .as_deref()
            .unwrap_or("")
            .contains("apt install"));

        // Legacy Electron .deb layout: /usr/bin/zenkai-desktop + /usr/share/zenkai-desktop/renderer/index.html
        let legacy_dir = dir.join("legacy-sys");
        let legacy_bin_dir = legacy_dir.join("usr/bin");
        let legacy_share_renderer = legacy_dir.join("usr").join(LEGACY_LINUX_SHARE_RENDERER_DIR);
        std::fs::create_dir_all(&legacy_bin_dir).unwrap();
        std::fs::create_dir_all(&legacy_share_renderer).unwrap();
        let legacy_sys_bin = legacy_bin_dir.join(LEGACY_LINUX_EXE_NAME);
        std::fs::write(&legacy_sys_bin, b"legacy-bin").unwrap();
        std::fs::write(legacy_share_renderer.join("index.html"), b"<html></html>").unwrap();
        let legacy_cap = detect_self_update_capability(&legacy_sys_bin, None);
        assert!(!legacy_cap.supported);
        assert!(legacy_cap
            .reason
            .as_deref()
            .unwrap_or("")
            .contains("Legacy zenkai-desktop"));

        // AppImage runtime detection via $APPIMAGE or mount path
        let appimage_cap = detect_self_update_capability(
            Path::new("/tmp/.mount_Zenkai123/usr/bin/zenkai-desktop-rust"),
            Some("/home/user/Zenkai-Desktop.AppImage"),
        );
        assert!(!appimage_cap.supported);
        assert_eq!(appimage_cap.install_kind, InstallPackageKind::AppImage);

        // Portable layout: sibling renderer/index.html exists -> supported
        let port_dir = dir.join("portable");
        std::fs::create_dir_all(port_dir.join("renderer")).unwrap();
        let port_bin = port_dir.join(LINUX_EXE_NAME);
        std::fs::write(&port_bin, b"port-bin").unwrap();
        std::fs::write(port_dir.join("renderer/index.html"), b"<html></html>").unwrap();
        let port_cap = detect_self_update_capability(&port_bin, None);
        assert!(port_cap.supported);
        assert_eq!(port_cap.install_kind, InstallPackageKind::Portable);

        // Staged archive update refuses .deb layout AND legacy target exe before writing anything
        let manifest = SignedReleaseManifest {
            version: "1.3.1".into(),
            target_os: "linux".into(),
            target_arch: "x86_64".into(),
            asset_name: "zenkai-desktop-rust-1.3.1-linux-x86_64.tar.gz".into(),
            asset_url:
                "https://releases.example.com/v1.3.1/zenkai-desktop-rust-1.3.1-linux-x86_64.tar.gz"
                    .into(),
            package_format: Some("tar.gz".into()),
            sha256: "0".repeat(64),
            issued_at_unix: 100,
            expires_at_unix: 200,
            manifest_seq: 1,
        };
        let dummy_archive = dir.join("dummy.tar.gz");
        std::fs::write(&dummy_archive, b"not-even-read").unwrap();
        let err = run_staged_archive_update_with_health_check(
            &dummy_archive,
            &manifest,
            &deb_bin,
            |_| true,
        )
        .expect_err(".deb layout must fail closed before locking/extracting");
        assert!(err.to_string().contains(".deb"), "err was: {err}");
        assert!(!deb_bin_dir.join("renderer").exists());
        assert!(!deb_bin.with_extension("update.lock").exists());

        let legacy_port_dir = dir.join("legacy-portable");
        std::fs::create_dir_all(legacy_port_dir.join("renderer")).unwrap();
        let legacy_port_bin = legacy_port_dir.join(LEGACY_LINUX_EXE_NAME);
        std::fs::write(&legacy_port_bin, b"electron-bin").unwrap();
        std::fs::write(
            legacy_port_dir.join("renderer/index.html"),
            b"<html></html>",
        )
        .unwrap();
        let legacy_err = run_staged_archive_update_with_health_check(
            &dummy_archive,
            &manifest,
            &legacy_port_bin,
            |_| true,
        )
        .expect_err("legacy zenkai-desktop target must be refused for Linux Rust OTA");
        assert!(
            legacy_err.to_string().contains("legacy executable"),
            "err was: {legacy_err}"
        );
        assert_eq!(std::fs::read(&legacy_port_bin).unwrap(), b"electron-bin");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
