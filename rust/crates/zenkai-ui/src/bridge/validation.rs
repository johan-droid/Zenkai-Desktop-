use std::path::{Component, Path, PathBuf};
use zenkai_core::{redact_secrets, validate_api_path, validate_external_launch_uri};

pub const MAX_LOG_MSG_CHARS: usize = 2048;
pub const MAX_DOWNLOAD_ID_CHARS: usize = 128;
pub const MAX_SERVER_CHARS: usize = 32;

pub fn resolve_canonical_dir(path: &Path) -> anyhow::Result<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path)
            .map_err(|e| anyhow::anyhow!("Cannot resolve downloadDir {}: {e}", path.display()));
    }
    let mut existing = path;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            anyhow::bail!("downloadDir has no existing root ancestor");
        };
        tail.push(name.to_os_string());
        existing = existing
            .parent()
            .ok_or_else(|| anyhow::anyhow!("downloadDir has no existing parent directory"))?;
    }
    let mut out = std::fs::canonicalize(existing)
        .map_err(|e| anyhow::anyhow!("Cannot resolve downloadDir ancestor: {e}"))?;
    for part in tail.into_iter().rev() {
        out.push(part);
    }
    Ok(out)
}

pub fn validate_download_dir(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("downloadDir cannot be empty");
    }
    if trimmed.contains('\0') || trimmed.starts_with("\\\\") {
        anyhow::bail!("downloadDir contains invalid characters or UNC prefix");
    }
    let pb = PathBuf::from(trimmed);
    if !pb.is_absolute() {
        anyhow::bail!("downloadDir must be an absolute path");
    }
    for comp in pb.components() {
        if matches!(comp, Component::ParentDir) {
            anyhow::bail!("downloadDir must not contain '..' path traversal segments");
        }
    }
    let resolved = resolve_canonical_dir(&pb)?;
    if resolved.parent().is_none() {
        anyhow::bail!("downloadDir cannot be a filesystem root");
    }

    #[cfg(unix)]
    {
        for blocked in [
            "/bin",
            "/sbin",
            "/usr",
            "/etc",
            "/private/etc",
            "/lib",
            "/lib64",
            "/boot",
            "/dev",
            "/proc",
            "/sys",
            "/run",
            "/root",
            "/System",
            "/Library",
            "/Applications",
        ] {
            let bp = Path::new(blocked);
            if resolved == bp || resolved.starts_with(bp) {
                anyhow::bail!(
                    "downloadDir cannot target system directory {}",
                    bp.display()
                );
            }
        }
        // Reject /var and macOS /private/var except /var/folders, /private/var/folders, /var/tmp, /private/var/tmp
        if ((resolved == Path::new("/var") || resolved.starts_with("/var"))
            && !resolved.starts_with("/var/folders")
            && !resolved.starts_with("/var/tmp"))
            || ((resolved == Path::new("/private/var") || resolved.starts_with("/private/var"))
                && !resolved.starts_with("/private/var/folders")
                && !resolved.starts_with("/private/var/tmp"))
        {
            anyhow::bail!("downloadDir cannot target system /var directory");
        }
        if let Ok(home) = std::env::var("HOME") {
            let home_p = PathBuf::from(home);
            for sens in [".ssh", ".gnupg", ".aws", ".kube"] {
                let sp = home_p.join(sens);
                if resolved == sp || resolved.starts_with(&sp) {
                    anyhow::bail!(
                        "downloadDir cannot target sensitive directory {}",
                        sp.display()
                    );
                }
            }
        }
    }

    #[cfg(windows)]
    {
        let lower = resolved
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_ascii_lowercase();
        for blocked in [
            "c:\\windows",
            "c:\\program files",
            "c:\\program files (x86)",
            "c:\\programdata",
        ] {
            if lower == blocked || lower.starts_with(&format!("{blocked}\\")) {
                anyhow::bail!("downloadDir cannot target Windows system directory");
            }
        }
    }

    #[cfg(windows)]
    {
        let clean = resolved
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        return Ok(clean);
    }

    #[cfg(not(windows))]
    Ok(resolved.to_string_lossy().to_string())
}

pub fn validate_api_fetch_path(raw: &str) -> anyhow::Result<String> {
    validate_api_path(raw).map_err(|e| anyhow::anyhow!("disallowed api path: {e}"))
}

pub fn validate_external_uri(raw: &str) -> anyhow::Result<String> {
    validate_external_launch_uri(raw).map_err(|e| anyhow::anyhow!("disallowed external url: {e}"))
}

pub fn sanitize_debug_log_msg(raw: &str) -> String {
    let bounded: String = raw.chars().take(MAX_LOG_MSG_CHARS).collect();
    redact_secrets(&bounded)
}

pub fn validate_download_id(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_DOWNLOAD_ID_CHARS {
        anyhow::bail!("invalid download id");
    }
    if trimmed.contains('\0') || trimmed.contains('/') || trimmed.contains('\\') {
        anyhow::bail!("invalid characters in download id");
    }
    Ok(trimmed.to_string())
}

pub fn validate_server_name(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_SERVER_CHARS {
        anyhow::bail!("invalid server name");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        anyhow::bail!("invalid characters in server name");
    }
    Ok(trimmed.to_string())
}
