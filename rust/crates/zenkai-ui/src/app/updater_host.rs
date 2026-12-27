use anyhow::Context;
use std::path::{Path, PathBuf};

pub const APP_VERSION: &str = match option_env!("ZENKAI_BUILD_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

/// Primary update-trust anchor for THIS binary (Phase 8.4 strict policy).
///
/// A release build (debug assertions off) without the ceremony key
/// (`ZENKAI_UPDATE_PUBLIC_KEY_B64`) FAILS TO COMPILE. The development
/// fallback key can only anchor a build that is a debug build or explicitly
/// opted in via `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` at compile time, so a
/// dev/test key can never silently become a production trust anchor.
pub const UPDATE_TRUST_PRIMARY_KEY: &str = match option_env!("ZENKAI_UPDATE_PUBLIC_KEY_B64") {
    Some(k) if !k.is_empty() => k,
    _ => {
        if cfg!(debug_assertions) {
            zenkai_core::updater::DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64
        } else {
            match option_env!("ZENKAI_UPDATE_ALLOW_DEV_KEY") {
                Some(v) if !v.is_empty() => match v.as_bytes() {
                    b"1" | b"true" => zenkai_core::updater::DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64,
                    _ => panic!(
                        "zenkai updater: no release signing key embedded. Set \
                         ZENKAI_UPDATE_PUBLIC_KEY_B64=<ceremony public key> for release builds, or \
                         ZENKAI_UPDATE_ALLOW_DEV_KEY=1 to accept the development fallback key."
                    ),
                },
                _ => panic!(
                    "zenkai updater: no release signing key embedded. Set \
                     ZENKAI_UPDATE_PUBLIC_KEY_B64=<ceremony public key> for release builds, or \
                     ZENKAI_UPDATE_ALLOW_DEV_KEY=1 to accept the development fallback key."
                ),
            }
        }
    }
};

/// Optional previous-generation key for rotation windows (compile-time).
const UPDATE_TRUST_PREVIOUS_KEY: Option<&str> =
    option_env!("ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64");

/// The trust keyring this binary verifies update manifests against.
pub fn update_trust_keyring() -> Vec<&'static str> {
    let mut keys = vec![UPDATE_TRUST_PRIMARY_KEY];
    if let Some(prev) = UPDATE_TRUST_PREVIOUS_KEY {
        if !prev.trim().is_empty() {
            keys.push(prev);
        }
    }
    keys
}

/// Anti-replay state file, shared by the CLI `--apply-update` flow and the GUI updater.
pub fn update_state_path(db_dir: &Path) -> PathBuf {
    db_dir.join("update-state.json")
}

/// Reads the last consumed anti-replay manifest sequence. Fail-closed on corruption.
pub fn read_update_state_seq(db_dir: &Path) -> anyhow::Result<u64> {
    let path = update_state_path(db_dir);
    match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str::<serde_json::Value>(&s)
            .ok()
            .and_then(|v| v.get("last_seq").and_then(|x| x.as_u64()))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "corrupt update state file {}; delete it only if no update was ever installed",
                    path.display()
                )
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(anyhow::Error::from(e).context(format!("reading {}", path.display()))),
    }
}

/// Persists the anti-replay sequence durably and atomically (write + flush + sync + rename),
/// cleaning up the temp file if any step fails so corrupt or partial state is never left behind.
pub fn persist_update_state_seq(db_dir: &Path, seq: u64, version: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(db_dir)?;
    let path = update_state_path(db_dir);
    let tmp = path.with_extension("json.tmp");
    let write_res = (|| -> anyhow::Result<()> {
        use std::io::Write as _;
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        serde_json::to_writer(
            &mut f,
            &serde_json::json!({ "last_seq": seq, "version": version }),
        )?;
        f.flush()?;
        f.get_ref()
            .sync_all()
            .with_context(|| format!("syncing {}", tmp.display()))?;
        drop(f);
        std::fs::rename(&tmp, &path)
            .with_context(|| format!("atomically persisting {}", path.display()))?;
        #[cfg(unix)]
        if let Ok(dir) = std::fs::File::open(db_dir) {
            dir.sync_all()
                .with_context(|| format!("syncing directory {}", db_dir.display()))?;
        }
        Ok(())
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignedUpdateInstallOutcome {
    Installed { version: String },
    RolledBack { version: String },
}

pub fn install_verified_update_to_target(
    manifest: &zenkai_core::updater::SignedReleaseManifest,
    staged_file: &Path,
    db_dir: &Path,
    target: &Path,
) -> anyhow::Result<SignedUpdateInstallOutcome> {
    use zenkai_core::updater::{
        resolve_manifest_package_format, run_staged_archive_update_with_health_check,
        run_staged_update_with_health_check, verify_staged_binary_sha256, UpdatePackageFormat,
    };

    let format = resolve_manifest_package_format(manifest)?;
    verify_staged_binary_sha256(staged_file, &manifest.sha256)?;

    let health_db = db_dir.to_path_buf();
    let health_check = move |active: &Path| -> bool {
        if matches!(
            format,
            UpdatePackageFormat::TarGz | UpdatePackageFormat::Zip
        ) {
            let Some(dir) = active.parent() else {
                return false;
            };
            if !dir.join("renderer").join("index.html").is_file() {
                return false;
            }
        }
        std::process::Command::new(active)
            .arg("--self-check")
            .arg("--data-dir")
            .arg(&health_db)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    let healthy = match format {
        UpdatePackageFormat::TarGz | UpdatePackageFormat::Zip => {
            run_staged_archive_update_with_health_check(
                staged_file,
                manifest,
                target,
                health_check,
            )?
        }
        UpdatePackageFormat::RawBinary => run_staged_update_with_health_check(
            staged_file,
            target,
            &manifest.version,
            health_check,
        )?,
    };
    if !healthy {
        return Ok(SignedUpdateInstallOutcome::RolledBack {
            version: manifest.version.clone(),
        });
    }
    persist_update_state_seq(db_dir, manifest.manifest_seq, &manifest.version)?;
    Ok(SignedUpdateInstallOutcome::Installed {
        version: manifest.version.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persist_update_state_seq_roundtrip_and_cleans_tmp() {
        let dir = std::env::temp_dir().join(format!("zenkai_m711_upd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        persist_update_state_seq(&dir, 7, "1.3.0").expect("persist seq 7");
        assert_eq!(read_update_state_seq(&dir).unwrap(), 7);
        assert!(!update_state_path(&dir).with_extension("json.tmp").exists());
        persist_update_state_seq(&dir, 8, "1.3.1").expect("overwrite seq 8");
        assert_eq!(read_update_state_seq(&dir).unwrap(), 8);
        assert!(!update_state_path(&dir).with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_update_state_seq_cleans_tmp_on_rename_failure() {
        let dir = std::env::temp_dir().join(format!("zenkai_m711_updfail_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(update_state_path(&dir)).unwrap(); // directory blocks rename
        let res = persist_update_state_seq(&dir, 9, "1.3.2");
        assert!(res.is_err(), "rename onto directory must fail explicitly");
        assert!(
            !update_state_path(&dir).with_extension("json.tmp").exists(),
            "temp file must be removed on failure"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_update_state_seq_fails_closed_on_corrupt_json() {
        let dir = std::env::temp_dir().join(format!("zenkai_m711_corrupt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(update_state_path(&dir), "{bad json").unwrap();
        assert!(read_update_state_seq(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
