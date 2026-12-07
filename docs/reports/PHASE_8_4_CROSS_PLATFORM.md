# Phase 8.4 — Cross-Platform Acceptance (Windows & macOS)

**Branch:** `feat/rust-poc` · **Date:** 2026-12-07

**Bottom line: Windows and macOS remain BLOCKED.** No Windows or macOS runtime evidence exists. Nothing in this report claims otherwise.

---

## 1. What was done (locally, without pushing)

### 1.1 Workflow inspection and validation

`.github/workflows/rust-poc.yml` (179 → 190 lines after Phase 8.4 changes):

- **YAML validity:** parsed with `yaml.safe_load` (PyYAML) — exit 0. Jobs: `electron-integrity-gate`, `rust-ci`. Triggers: `push`/`pull_request` (branch `feat/rust-poc`) + `workflow_dispatch`.
- **Matrix:** `linux-x64` (ubuntu-22.04), `windows-x64` (windows-latest, MSVC, allow_failure=false), `macos-arm64` (macos-latest), `macos-intel` (macos-13, allow_failure=true — upstream GitHub runner-pool sunset caveat documented in the workflow).
- **Referenced scripts exist:** `scripts/verify-zero-mock.mjs` ✅; Linux dependency list covers libmpv/Vulkan/Wayland/X11 ✅; Windows uses `choco install ffmpeg mpv`; macOS uses `brew install pkg-config ffmpeg mpv` + `DYLD_FALLBACK_LIBRARY_PATH`.
- **Per-platform steps:** fmt/clippy/test → release build (`-p zenkai-ui -p zenkai-gpu --example validate_preset`) → `--probe` → packaging (.deb/tar.gz, .zip, .app) → `cargo audit` → artifact upload with `if-no-files-found: error`.

### 1.2 Phase 8.4 workflow remediation (D-04)

- **Trust-key wiring:** the release build step now passes `ZENKAI_UPDATE_PUBLIC_KEY_B64: ${{ vars.ZENKAI_UPDATE_PUBLIC_KEY_B64 }}`; when unset, it explicitly sets `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` so CI builds compile (and are unambiguously **development artifacts**). Without this, the Phase 8.4 strict trust-anchor guard (D-01) would have failed every CI release build — a real integration bug found and fixed locally.
- **Updater E2E added** as a Linux CI step (`bash rust/scripts/updater_e2e.sh`), so the next CI run exercises the full signed-update lifecycle on a clean machine.
- Workflow re-validated after edits (YAML parse + step/env assertions, exit 0).

### 1.3 Why the matrix should compile on Windows/macOS (source-level evidence only)

- The workspace is plain `std` + cross-platform crates (iced/winit, wgpu, serde, tokio, rusqlite bundled). No Linux-only imports in `zenkai-ui`/`zenkai-core` outside `#[cfg(unix)]`-guarded permission handling in the updater.
- The updater's health-check/rollback path uses `std::process::Command` — platform-neutral.
- **This is inspection, not acceptance.** It does not substitute for executed CI.

## 2. What remains BLOCKED and why

| Item | Status | Blocker |
|---|---|---|
| Windows compile/startup/persistence/playback/updater/rollback | **BLOCKED** | CI requires pushing `feat/rust-poc`; no push authorization (§0 rule 3). No local Windows toolchain (no MSVC/MinGW). |
| macOS compile/startup/persistence/playback/updater/rollback | **BLOCKED** | Same push blocker; no macOS SDK/hardware. |
| Package metadata verification (win .zip / mac .app) | **BLOCKED** | Requires executed CI artifacts. |
| Windows/macOS updater acceptance | **BLOCKED** | `updater_e2e.sh` is POSIX; Windows/macOS updater acceptance needs platform-specific scripts executed in CI. |

## 3. Path to unblock (for the release owner)

1. Authorize pushing `feat/rust-poc` (the workflow triggers on push to that branch — nothing else is needed).
2. Let `rust-ci` execute on windows-latest / macos-latest / macos-13.
3. Optionally set repo variable `ZENKAI_UPDATE_PUBLIC_KEY_B64` (after the signing ceremony) so CI artifacts anchor to the release key instead of the dev key.
4. Download CI artifacts; verify SHA256SUMS; run platform smoke checks from the runbook.

## 4. Honest statement for the decision matrix

Windows and macOS **cannot receive GO** in this phase: executed platform-specific acceptance is a hard prerequisite and it has never run. Linux-only compilation proves nothing about Windows/macOS support, and this report does not treat it as such.
