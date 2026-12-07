//! Offline update-manifest signing (release ceremony tool).
//!
//! Signs the raw bytes of a release manifest JSON with the Ed25519 secret key
//! produced by `update_keygen` and prints the detached signature (base64) on
//! stdout. Run on the air-gapped signing host; the secret key never leaves it.
//!
//! Usage: update_sign <secret-key-file> <manifest-json-file>
use base64::Engine as _;
use ed25519_dalek::{Signer, SigningKey};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let key_path =
        PathBuf::from(args.next().ok_or_else(|| {
            anyhow::anyhow!("usage: update_sign <secret-key-file> <manifest-json>")
        })?);
    let manifest_path =
        PathBuf::from(args.next().ok_or_else(|| {
            anyhow::anyhow!("usage: update_sign <secret-key-file> <manifest-json>")
        })?);
    let seed: [u8; 32] = std::fs::read(&key_path)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("secret key file must contain exactly 32 bytes"))?;
    let signing = SigningKey::from_bytes(&seed);
    let manifest = std::fs::read(&manifest_path)?;
    let sig = signing.sign(&manifest);
    println!(
        "{}",
        base64::engine::general_purpose::STANDARD.encode(sig.to_bytes())
    );
    Ok(())
}
