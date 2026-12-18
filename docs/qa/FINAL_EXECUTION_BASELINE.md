# Zenkai Desktop — Final Execution Baseline (Phase 0)

**Date:** 2026-12-18  
**Repository Path:** `/home/ashutoshsahoo/Downloads/Zenkai Desktop`  
**Remote `origin`:** `https://github.com/johan-droid/Zenkai-Desktop-.git`  
**Working Branch:** `integration/web-upstream-202612`  
**HEAD SHA:** `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`  
**Production `origin/main` SHA:** `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`  
**Production `v1.3.0` Tag:** `5759a8ace651839365fbf978a5991f1214678961` → `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`  
**Upstream Web Revision:** `ddd772682061a7ff6a618b185a25f22ca9b294dd` (documented in `docs/roadmap/DESKTOP_BASELINE.md`)  
**Installed Production AppImage:** `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage`  
**Installed AppImage SHA-256:** `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152` *(preserved untouched)*

---

## 1. Baseline Working-Tree State

- **Modified (24 files):**
  - Docs/Registry: `docs/releases/INSTALLATION_GUIDE.md`, `docs/releases/PLATFORM_PACKAGING.md`, `docs/releases/RELEASE_CHECKLIST.md`, `docs/releases/UPDATE_ARCHITECTURE.md`, `qa/registry/components.json`
  - Rust: `rust/Cargo.lock`, `rust/crates/zenkai-api/Cargo.toml`, `rust/crates/zenkai-api/src/anime_stream.rs`, `rust/crates/zenkai-api/src/lib.rs`, `rust/crates/zenkai-core/src/updater.rs`, `rust/crates/zenkai-gpu/src/lib.rs`, `rust/crates/zenkai-media/examples/endurance.rs`, `rust/crates/zenkai-ui/src/bridge.rs`, `rust/crates/zenkai-ui/src/main.rs`, `rust/crates/zenkai-ui/src/webview.rs`
  - Electron/Preload/Renderer/Tests: `src/preload/index.ts`, `src/shared/ipc-contract.ts`, `src/renderer/src/components/DesktopSettingsCard.tsx`, `src/renderer/src/components/DesktopSidebar.tsx`, `src/renderer/src/components/NativePlayerView.tsx`, `src/renderer/src/components/UpdatePrompt.tsx`, `src/renderer/src/env.d.ts`, `src/renderer/src/lib/nativePlayer.ts`, `tests/unit/native-player.test.ts`
- **Untracked (`??`) Entries:**
  - `docs/audit/UPSTREAM_INTEGRATION_SECURITY.md`, `docs/releases/MACOS_RELEASE_READINESS.md`, `docs/releases/V1.3.1_FINAL_QUALIFICATION.md`, `docs/roadmap/`
  - `rust/crates/zenkai-api/src/auth.rs`, `home.rs`, `library.rs`, `progress.rs`, `schedule.rs`

---

## 2. Baseline CI & Verification Results

- **GitHub Actions (on `fea47ba` / `v1.3.0`):**
  - `50115333522` (`Rust Native Release Pipeline`, `v1.3.0`): `success`
  - `50115316859` (`Release`, `v1.3.0`): `success`
  - `50108876778` (`Rust Native CI (Simplified Stages 1-4)`, `main`): `success`
  - `50108876526` (`QA — Main Branch Integration`, `main`): `success`
  - `50108876286` (`CI`, `main`): `success`
- **Local Baseline Commands on `integration/web-upstream-202612` (`2026-12-18`):**
  - `pnpm typecheck`: **FAIL** — 3 TS errors in `src/renderer/src/components/UpdatePrompt.tsx` (lines 78, 122, 255) involving `selfUpdateReason`.
  - `pnpm lint`: **PASS** (`0` errors/warnings).
  - `pnpm test`: **PASS** (`46/46` files, `336/336` tests).
  - `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets`: **PASS**.
  - `cargo test --manifest-path rust/Cargo.toml --workspace -- --test-threads=2`: **PASS** (`99/99` tests).

---

## 3. Preservation Rules Confirmed
- `main` and `v1.3.0` (`fea47ba`) are untouched.
- `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage` (`c832baca...`) is untouched.
- All runtime/packaging tests will run in isolated directories under `/tmp/`.
