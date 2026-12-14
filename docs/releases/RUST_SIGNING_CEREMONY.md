# Rust Update Signing Ceremony & Key Management

Zenkai Desktop's native Rust updater (`zenkai-core::updater`) uses detached **Ed25519** signatures to verify every update manifest before downloading or staging any binary.

Production releases fail closed:
- Release binaries (`zenkai-ui`) refuse to compile in release mode unless `ZENKAI_UPDATE_PUBLIC_KEY_B64` is provided (or `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` is explicitly opted in for `-devtrust` preview builds).
- Non-prerelease tags in `.github/workflows/rust-release.yml` refuse to build or publish unless **both** `vars.ZENKAI_UPDATE_PUBLIC_KEY_B64` and `secrets.ZENKAI_UPDATE_SIGNING_KEY_B64` are configured.
- The updater client rejects unsigned updates, mismatched OS/architecture manifests, expired manifests, downgrade versions, replayed `manifest_seq` numbers, and non-HTTPS/SSRF asset URLs.

---

## 1. Initial Offline Key Generation Ceremony

Run on a trusted local or air-gapped machine (never inside the repository working tree):

```bash
KEY_DIR="$HOME/.config/zenkai-signing"
mkdir -p "$KEY_DIR" && chmod 700 "$KEY_DIR"

cargo run --manifest-path rust/Cargo.toml --release -p zenkai-core \
  --example update_keygen "$KEY_DIR/zenkai-prod-ed25519.key"
```

Outputs:
- **Private key (keep secret, mode `0600`):** `$KEY_DIR/zenkai-prod-ed25519.key` (raw 32-byte Ed25519 seed).
- **Public key (stdout):** Base64-encoded 32-byte verifying key.

Convert the private 32-byte key file to base64 **locally in memory only** when provisioning GitHub Secrets (never commit it or paste it into issues/logs):

```bash
base64 -w0 "$KEY_DIR/zenkai-prod-ed25519.key" | gh secret set ZENKAI_UPDATE_SIGNING_KEY_B64 --repo johan-droid/Zenkai-Desktop-
```

Set the public verifying key as a GitHub Actions Repository Variable:

```bash
gh variable set ZENKAI_UPDATE_PUBLIC_KEY_B64 --repo johan-droid/Zenkai-Desktop- --body "<PUBLIC_KEY_B64>"
```

Back up `$KEY_DIR/zenkai-prod-ed25519.key` in encrypted offline cold storage.

---

## 2. Automated Signing in `.github/workflows/rust-release.yml`

During `stage-release`:
1. `scripts/generate-rust-manifests.mjs` emits one `SignedReleaseManifest` JSON per target (`linux-x86_64`, `windows-x86_64`, `macos-aarch64`) using monotonic `manifest_seq`, 90-day expiry (`expires_at_unix`), and streaming SHA-256 of the verified archive.
2. `secrets.ZENKAI_UPDATE_SIGNING_KEY_B64` is decoded into an ephemeral `0600` temporary file (shredded on exit via shell `trap`).
3. `cargo run --example update_sign` produces `<manifest>.json.sig`.
4. `cargo run --example update_verify` verifies every `<manifest>.json.sig` against `vars.ZENKAI_UPDATE_PUBLIC_KEY_B64` **before** publishing to GitHub Releases.

---

## 3. Key Rotation & Emergency Revocation

### Planned Key Rotation
1. Generate a new keypair offline (`update_keygen`).
2. Move the retiring public key into GitHub Actions Variable `ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64` (compiled into `EMBEDDED_PREVIOUS_UPDATE_PUBLIC_KEY_B64`).
3. Set `ZENKAI_UPDATE_PUBLIC_KEY_B64` to the new primary public key and update `ZENKAI_UPDATE_SIGNING_KEY_B64` to the new private key.
4. Once all supported installs have upgraded past the rotation release, clear `ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64`.

### Emergency Compromise Revocation
1. Immediately delete or overwrite `ZENKAI_UPDATE_SIGNING_KEY_B64` and `ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64`.
2. Generate a fresh keypair offline and ship an emergency release compiled with only the new `ZENKAI_UPDATE_PUBLIC_KEY_B64`.
