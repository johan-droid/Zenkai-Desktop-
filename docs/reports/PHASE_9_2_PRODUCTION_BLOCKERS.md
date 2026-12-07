# Phase 9.2 — Production Blockers & Closure Report

- **Branch**: `main`
- **Electron Baseline Diff**: `0` lines changed under `src/`, `tests/`, `package.json`, `pnpm-lock.yaml` vs `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`.

---

## 1. Closed Locally in Phase 9.2

### 1.1 CI Workflow Branch Trigger (`.github/workflows/rust-poc.yml`)
- **Defect**: `on.push.branches` and `on.pull_request.branches` targeted `feat/rust-poc`, which was merged and deleted in Phase 9.1.
- **Fix**: Updated `on.push.branches` and `on.pull_request.branches` in `.github/workflows/rust-poc.yml` to `[main]`.
- **Verification**: `python3 -c "import yaml; yaml.safe_load(open('.github/workflows/rust-poc.yml')); print('YAML_OK')"` -> `YAML_OK`.

### 1.2 Live HTTPS GUI Updater Round-Trip, Deferral, Rollback & SQLite Preservation (`zenkai-ui`)
- **Fix**:
  - Extracted `install_verified_update_to_target(manifest, staged_file, db_dir, target)` in `rust/crates/zenkai-ui/src/main.rs` so production (`std::env::current_exe()`) and test targets execute the identical lock, backup, atomic replace, `--self-check`, and rollback code path.
  - Added `#[cfg(unix)] #[test] fn gui_updater_live_https_server_roundtrip_and_rollback()` in `rust/crates/zenkai-ui/src/main.rs` and added existing workspace dependencies (`ed25519-dalek = "3.0"`, `reqwest.workspace = true`, `sha2.workspace = true`) to `[dev-dependencies]` in `rust/crates/zenkai-ui/Cargo.toml`.
  - Test exercises:
    1. Ephemeral local TLS certificate (`openssl req -x509` with `basicConstraints=critical,CA:FALSE` and `subjectAltName=IP:127.0.0.1`) + local Python `ThreadingHTTPServer`.
    2. Real `reqwest::Client` HTTPS manifest and binary artifact fetches using `Certificate::from_pem`.
    3. Real Ed25519 manifest & SHA-256 verification.
    4. Active-playback deferral (`playing = true` -> `SignedUpdateUiState::Deferred`).
    5. Healthy v1.2.4 installation + `--self-check` pass (`SignedUpdateUiState::Updated`).
    6. Failing v1.2.5 installation (`--self-check` exit `134`) -> automatic rollback (`SignedUpdateUiState::RolledBack`) restoring v1.2.4 binary.
    7. SQLite integrity (`PRAGMA quick_check == ok`) and `watchlist` item preservation.
- **Verification**: `cargo test --manifest-path rust/Cargo.toml -p zenkai-ui gui_updater_live_https_server_roundtrip_and_rollback` -> `1 passed; 0 failed`.

### 1.3 Linux Packaging & Artifact Integrity (`rust/scripts/package_linux.sh`)
- **Verification**: `bash rust/scripts/package_linux.sh` -> **24 passed, 0 failed**.
- **Produced Artifacts** in `rust/target/dist/`:
  - `zenkai-desktop_1.1.1_amd64-devtrust.deb` (SHA-256: `5a6bf74570e3df19d705880d9e1598fad8304a3dbb837214d7f3746a6ab62de8`)
  - `zenkai-desktop-1.1.1-linux-x86_64-devtrust.tar.gz` (SHA-256: `8d4d1fffdc8cda5f60fa90d80963b888c42a47ff45c4210ee61f5c405de91318`)
  - `Zenkai-Desktop-1.1.1-x86_64-devtrust.AppImage` (SHA-256: `45674767b92bacc6b678663e118e91bc0e2e47dd8dbe3d12954307d9313f5e80`)
- Verified `.deb` metadata (`amd64`, `1.1.1`, `libmpv2` dependency), `dpkg-deb -x` isolated install, `--version` (`zenkai-ui 1.1.1`), `--probe`, `--self-check`, upgrade user-data preservation, clean uninstall, `.tar.gz` `SHA256SUMS`, and `--appimage-extract-and-run` runtime execution.

### 1.4 Electron `upstream-parity-sync.test.ts:719` Root Cause
- **Root Cause**: `tests/unit/upstream-parity-sync.test.ts:692` hardcodes `period_key: "2026-W49"` without mocking/freezing `Date`. When executed on `2026-12-07` / `2026-12-08` (ISO week `2026-W50`), `syncAscensionWithCloud` in `src/renderer/src/lib/ascension/ascensionStore.ts` performs weekly-quest rollover and resets `weekly_watch_10` progress from `6` to `0`.
- **Disposition**: Not a Rust regression and not network-dependent. Left untouched to keep `0` diff on the protected Electron `v1.1.1` baseline.

---

## 2. External Blockers (Require Human / Authorized CI Execution)

| Blocker | Owner | Reason Blocked Locally | Exact Unblock / Verification Command |
|---|---|---|---|
| **Production Ed25519 Key Ceremony & Secret Provisioning** | Maintainer / Release Owner | Private release signing keys must never be generated or committed by an agent in the repository. | Generate an offline Ed25519 keypair, set `ZENKAI_UPDATE_PUBLIC_KEY` (and release signing secret) in GitHub repository settings, and build release artifacts without `ZENKAI_ALLOW_DEV_TRUST_KEY`. |
| **Root `.deb` System Install Smoke (`dpkg -i`)** | Linux Host Operator (`sudo`) | `sudo -n true` is unavailable (`SUDO=UNAVAILABLE`) in this unprivileged environment. | `sudo dpkg -i "rust/target/dist/zenkai-desktop_1.1.1_amd64-devtrust.deb" && zenkai-desktop --version && zenkai-desktop --self-check` |
| **Windows & macOS CI Matrix Execution** | Maintainer (Push / CI Trigger) | Pushing to `origin/main` is withheld pending explicit user authorization. | Authorize push to `main` so `.github/workflows/rust-poc.yml` executes `linux-x64`, `windows-x64`, `macos-arm64`, and `macos-intel` jobs. |
