# Zenkai Desktop — Native Rust Build, Packaging & Release Guide (Phase 7)

**Scope:** Native Rust PoC (`feat/rust-poc`). Protected Electron `v1.1.1` baseline (`main`) remains untouched (`git diff main -- src tests` = `0`).

---

## 1. Toolchain & System Dependencies

- **Rust Toolchain**: `rustc 1.98.1` / `cargo 1.98.1`
- **Linux System Packages**:
  `pkg-config libxkbcommon-dev libwayland-dev libx11-dev libfontconfig1-dev libdbus-1-dev libmpv-dev libmpv2`
- **Windows / macOS Cross-Compile Note**:
  `x86_64-pc-windows-gnu` target is installed in `rustup`, **but cross-linking from Linux is BLOCKED** because `x86_64-w64-mingw32-gcc` is absent on host (`cc-rs` fails building C crates). Native Windows x64 & macOS builds execute via `.github/workflows/rust-poc.yml` once pushed.

---

## 2. Build, Audit & Verification Commands

```bash
# Formatting, strict Clippy, and all 29 workspace unit/integration tests
cargo fmt --manifest-path rust/Cargo.toml --all --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace

# Dependency vulnerability scan (0 vulns, rusqlite 0.43.0 / libsqlite3-sys 0.40.0)
cargo audit --file rust/Cargo.lock

# Release binary + probes + real-time playback matrix + 1,800s endurance soak
cargo build --manifest-path rust/Cargo.toml --release -p zenkai-ui -p zenkai-gpu --example validate_preset
./rust/target/release/zenkai-ui --probe
./rust/target/release/zenkai-ui --playback-matrix 10
./rust/target/release/zenkai-ui --soak-720p 1800

# Untouched Electron zero-mock baseline gate
pnpm release:check
```

---

## 3. Linux Packaging, Upgrade & Rollback Verification (`2026-12-07`, Phase 7.1)

| Artifact | Size | SHA-256 | Notes |
|---|---:|---|---|
| Release ELF (`rust/target/release/zenkai-ui`) | `38,284,680` B (`36.5 MiB`) | `3408f795f1f24b8c2768e5dc7fee0d4dfd3d42af804cb90fee3d3356926546a0` | Linked clean against `libdbus-1.so.3` and `libmpv.so.2` (`dlopen`) |
| Debian `.deb` (`zenkai-desktop_1.1.1_amd64.deb`) | `9,566,398` B (`9.1 MiB`) | `328ff4def09dc610a0fe2a199f681f133ba67406bc15c4358921f8a233a952db` | Verified `dpkg-deb -I/-c/-x`, `ldd`, `--probe`, SQLite userData preservation |
| Portable Tarball (`zenkai-desktop-1.1.1-linux-x86_64.tar.gz`) | `12,567,672` B (`12.0 MiB`) | `f9131a6b7509cc3fcb69b60d65866fd111dc3817a468438e873583758ee0c94e` | Generated cleanly; AppImage remains blocked (`appimagetool` absent on host) |

---

## 4. Updater & Multi-Platform CI Status

- **Updater Lifecycle (`zenkai-core::updater` & `tests/updater_acceptance.rs`)**: Enforces detached Ed25519 manifest signature verification (`EMBEDDED_UPDATE_PUBLIC_KEY_B64`; private signing key never bundled), platform/arch/expiry/anti-replay/downgrade validation, SemVer comparison, active-playback deferral, SHA-256/512 verification, SSRF-redirect-safe bounded download, atomic `.prev.bak` staging, and automatic rollback when `--probe` health checks fail.
- **Linux Packaging Re-check (Phase 8.2)**: `.deb` (`9.2M`, `zenkai-desktop.desktop`, `0755` binary permissions, `0` missing `ldd` deps, `--probe` pass) and `.tar.gz` (`13M`) pass; `AppImage` remains **BLOCKED** (`appimagetool` missing on host).
- **CI Workflow (`.github/workflows/rust-poc.yml`)**: YAML-validated 4-target matrix (`ubuntu-22.04`, `windows-latest`, `macos-latest` `arm64`, and optional `macos-13` Intel `x64` with `allow_failure: true`), installing `pkg-config`, `libmpv`/`mpv`, `ffmpeg`, `mesa-vulkan-drivers`, packaging `.deb`/`.tar.gz`/`.zip`/`.app`, computing `SHA256SUMS`, and running `verify-zero-mock.mjs`. **NOT RUN** on GitHub Actions yet because `feat/rust-poc` has not been pushed.
- **Platform Release Constraints**:
  - **Windows x64**: **NOT VALIDATED** locally or in CI (`mpv-2.dll`, DX12/WARP, Credential Manager, NSIS untested; runtime expects `mpv-2.dll` beside `.exe` or on `PATH`).
  - **macOS (`arm64` / Intel)**: **NOT VALIDATED** locally or in CI (Metal, Keychain, `.app`/DMG, code signing/notarization untested).
