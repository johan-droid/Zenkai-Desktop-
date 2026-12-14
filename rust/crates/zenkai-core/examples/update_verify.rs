//! Verifies a detached Ed25519 signature over a release manifest JSON against
//! an expected base64 verifying key (release pipeline self-check).
//!
//! Usage:
//!   update_verify <public-key-b64> <manifest-json> <signature-sig> <current-ver> <os> <arch> [min-seq]
use anyhow::{Context, Result};
use std::path::PathBuf;
use zenkai_core::updater::verify_signed_manifest_with_key;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let pk_b64 = args.next().context(
        "usage: update_verify <pk-b64> <manifest> <sig> <current-ver> <os> <arch> [min-seq]",
    )?;
    let manifest_path = PathBuf::from(args.next().context("missing manifest path")?);
    let sig_path = PathBuf::from(args.next().context("missing signature path")?);
    let current_ver = args.next().context("missing current version")?;
    let expected_os = args.next().context("missing target os")?;
    let expected_arch = args.next().context("missing target arch")?;
    let last_seq: u64 = args
        .next()
        .map(|s| s.parse())
        .transpose()
        .context("invalid min-seq")?
        .unwrap_or(0);

    let manifest_bytes = std::fs::read(&manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let sig_b64 = std::fs::read_to_string(&sig_path)
        .with_context(|| format!("reading {}", sig_path.display()))?;
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let verified = verify_signed_manifest_with_key(
        &manifest_bytes,
        sig_b64.trim(),
        &pk_b64,
        &current_ver,
        &expected_os,
        &expected_arch,
        now_unix,
        last_seq,
    )?;
    println!(
        "VERIFIED: version={} target={}/{} asset={} seq={}",
        verified.version,
        verified.target_os,
        verified.target_arch,
        verified.asset_name,
        verified.manifest_seq
    );
    Ok(())
}
