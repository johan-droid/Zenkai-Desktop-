//! Offline update-signing key generation (release ceremony tool).
//!
//! Generates an Ed25519 keypair, writes the SECRET key to the given path
//! (created with 0600 permissions, never inside the repository) and prints
//! the public verifying key (base64) on stdout. The public key is the value
//! embedded into release builds via `ZENKAI_UPDATE_PUBLIC_KEY_B64`.
//!
//! Usage: update_keygen <secret-key-output-file>
use ed25519_dalek::SigningKey;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("usage: update_keygen <secret-key-output-file>"))?,
    );
    if out.exists() {
        anyhow::bail!(
            "refusing to overwrite existing secret key at {}",
            out.display()
        );
    }
    let mut seed = [0u8; 32];
    // OS-provided cryptographic randomness.
    getrandom(&mut seed)?;
    let signing = SigningKey::from_bytes(&seed);
    seed.fill(0);

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&out)?;
        f.write_all(signing.to_bytes().as_slice())?;
        f.sync_all()?;
    }
    #[cfg(not(unix))]
    std::fs::write(&out, signing.to_bytes())?;

    use base64::Engine as _;
    let pk_b64 = base64::engine::general_purpose::STANDARD.encode(signing.verifying_key());
    println!("{pk_b64}");
    Ok(())
}

fn getrandom(buf: &mut [u8]) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut f = std::fs::File::open("/dev/urandom")?;
        f.read_exact(buf)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        anyhow::bail!("update_keygen requires a Unix /dev/urandom source")
    }
}
