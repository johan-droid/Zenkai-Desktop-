# Zenkai Desktop — Phase 9.0 Release & Cross-Platform Readiness Report

**Date:** `2026-12-08` | **Branch:** `feat/rust-poc` | **Protected Electron Baseline:** `ce68f2a` (`v1.1.1`)

## 1. Platform & Packaging Verification Status

| Platform / Target | Implementation State | Local Verification | CI Workflow (`.github/workflows/rust-poc.yml`) | Readiness Classification |
|---|---|---|---|---|
| **Linux (`x86_64`)** | Complete (`rust/` 5 crates, `.deb`/`.tar.gz`/AppImage script, CLI & GUI updater, `libmpv` + Vulkan) | `71/71` Rust tests, `35/35` updater E2E, `24/24` packaging (`-devtrust`, pinned `appimagetool 1.9.0`), Wayland RADV render, Xvfb E2E | Validated YAML; execution requires push | **Dev Preview: GO** / **Public Preview: CONDITIONAL GO** / **Prod: NO-GO** |
| **Windows (`x64`)** | Structural (`mpv-2.dll`, `keyring`, `replace_binary` rename-aside implemented) | **BLOCKED** (`x86_64-w64-mingw32-gcc` absent; zero Windows runtime execution) | `windows-latest` matrix job configured, `.zip` + `SHA256SUMS.txt` | **BLOCKED** |
| **macOS (`arm64` / `x64`)** | Structural (`libmpv.2.dylib`, Keychain, `.app` bundle layout) | **BLOCKED** (no macOS SDK / hardware; signing & notarization untested) | `macos-latest` (`arm64`) + `macos-13` (`allow_failure: true`) | **BLOCKED** |
| **Electron Fallback (`v1.1.1`)** | Byte-identical to `ce68f2a` (`src/`, `tests/`, `package.json`, `pnpm-lock.yaml`) | `pnpm release:check` (`509` files) PASS; `pnpm test` `42/43` (`293/294`) | Protected canonical production baseline | **Production Retained (Full Replacement: NO-GO)** |

## 2. Outstanding Release Blockers (Human / Infrastructure)
1. **Air-gapped Ed25519 Signing Ceremony**: `ZENKAI_UPDATE_PUBLIC_KEY_B64` must be provisioned via `update_keygen` outside the repo before public/production binaries ship.
2. **Live Signed HTTPS Update Server Round-Trip**: GUI updater SSRF policy blocks loopback/private HTTP; requires live HTTPS ceremony-signed endpoint.
3. **Authorized GitHub Actions Run**: Pushing to `feat/rust-poc` / `main` to execute Windows x64 and macOS runners.
4. **Privileged `sudo dpkg -i` Install Smoke**: Verified locally via rootless `dpkg-deb -x`; system `dpkg -i` awaits release owner.
