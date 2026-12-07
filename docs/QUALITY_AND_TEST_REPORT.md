# Zenkai Desktop — Authoritative Quality & Test Report (Phase 8.2)

**Branch:** `feat/rust-poc` | **Protected Electron Baseline:** `v1.1.1` (`ce68f2a`, `main`, `0` modified lines in `src/` or `tests/`) | **Date:** `2026-12-07`

Status vocabulary: `PASS` | `FAIL` | `BLOCKED` | `SKIPPED` | `NOT RUN`.

---

## 1. Test & Validation Execution Ledger (`2026-12-07`, Pop!_OS Linux x64)

| Suite / Check | Location | Command Executed | Result | Evidence / Notes |
|---|---|---|---|---|
| **Rust Formatting** | `rust/` | `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** (exit `0`) | Zero formatting diffs |
| **Rust Clippy Lints** | `rust/` | `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** (exit `0`) | Zero warnings across all 5 crates |
| **`zenkai-core` Tests (`16/16`)** | `rust/crates/zenkai-core/` | `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS** (`13` unit + `3` integration) | `13/13` unit tests (including `electron_dry_run_migration_handles_duplicates_malformed_and_unsupported_idempotently`), `tests/sqlite_v5_migration.rs` (`1/1`), `tests/updater_acceptance.rs` (`2/2`: `.part`/SSRF/rollback + `ed25519_signed_manifest_rejects_tamper_downgrade_wrong_platform_replay_and_substitution`) |
| **`zenkai-api` Tests (`3/3`)** | `rust/crates/zenkai-api/` | `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS** (`3/3`) | `blocks_ssrf_redirect_hops`, `loads_authentic_bundled_home_snapshot`, `parses_media_details_relations_and_next_airing` |
| **`zenkai-gpu` Tests (`3/3`)** | `rust/crates/zenkai-gpu/` | `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS** (`3/3`) | RADV RENOIR adapter probe + Sobel/CNNx2M bench + `executes_all_anime4k_presets_on_real_gpu` |
| **`zenkai-media` Tests (`6/6`)** | `rust/crates/zenkai-media/` | `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS** (`6/6`) | `libmpv 2.2.0` (`vaapi-copy` & `hwdec=no`), `live_libmpv_discovers_dynamic_multitrack_audio_subtitles_and_no_audio` (`ffmpeg`-generated multi-audio/multi-sub MKV, external `.srt`, `Off`, silent MP4), HLS `.m3u8`, SRT/ASS, SSRF media URL rejection, HTTP 206 resume |
| **`zenkai-ui` Tests (`9/9`)** | `rust/crates/zenkai-ui/` | `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS** (`9/9`) | `cap_render_size`, WCAG AA 5-accent theme contrast, `novel::tests::parses_markdown_and_adversarial_html_novels_safely` + `fuzz_and_deep_nesting_and_entity_and_bidi_stress` (500 fuzz cases + 500-depth nesting + bidi + `../`), `phase82_adaptive_upscale_guard_and_track_parsing`, `phase81_stabilization_audit_edges`, `nyyrox_inspired_features_and_persistence_work`, `ui_state_transitions...`, `ui_persists_state...` |
| **Security Dependency Audit** | `rust/Cargo.lock` | `cargo audit --file rust/Cargo.lock` | **PASS** (`0` vulns) | `599` crates scanned, `0` vulnerabilities (`ed25519-dalek 3.0.0` / `curve25519-dalek 5.1.0` eliminated `RUSTSEC-2026-0620`; `rusqlite 0.43.0` eliminated `RUSTSEC-2026-0459`), `12` allowed Iced `0.13` stack notices |
| **Playback Matrix (`--playback-matrix 10`) & 30-min Soak** | `zenkai-ui` (`release`) | `./rust/target/release/zenkai-ui --playback-matrix 10` & `--soak-720p 1800` | **720p–4K SW & 720p CNNx2M PASS** / **1080p→4K Guarded** | Phase 8.2 matrix: `720p→1440p CNNx2M` `30.18 FPS` (`3/302` drops); `1080p→4K CNNx2M` `22.92 FPS` (`124/230` drops) -> auto-bypassed by deterministic `select_effective_upscale_kind` unless overridden; `1,800.03s` soak (`54,614` frames, `30.34 FPS`) |
| **Physical Wayland (`wayland-1`) GUI** | `zenkai-ui` (`release`) | `WAYLAND_DISPLAY=wayland-1 ./rust/target/release/zenkai-ui` | **PASS (Render/Restart) / Synth Input BLOCKED** | Confirmed `AMD Radeon Graphics (RADV RENOIR)` Vulkan (`0` llvmpipe), `schema=v5`, `PRAGMA quick_check = ok`, `window_state` (`1024x628`). Automated Wayland `XTest` blocked by COSMIC security model |
| **Xvfb + XTest Automated GUI E2E** | `zenkai-ui` (`release`) | `python3 .../run_p81_gui_e2e.py` (in `Xvfb :99`) | **PASS** (`PHASE_8_1_GUI_E2E_PASSED`) | Re-verified on Phase 8.2 release ELF: Mini PiP (`720x440`) <-> `1280x800`, sanitized HTML novel, `Crimson` + `Light` cold restart, Continue strip |
| **Linux `.deb` & Tarball Verification** | `/tmp/zenkai_p82_pkg/` | `dpkg-deb --build/-x`, `tar`, `ldd`, `--probe` | **PASS** (`.deb`/`.tar.gz`) / **BLOCKED** (`AppImage`) | `.deb` (`9.2M`) & `.tar.gz` (`13M`), `.desktop` entry, `0755`, `ldd` clean, `--probe` pass; `appimagetool` missing on host |
| **Electron Baseline Integrity** | `src/`, `tests/` | `pnpm release:check`, `pnpm test` | **PASS (Zero-Mock `509` files) / 1 Pre-existing Quest Failure** | `0` diff lines against `main`; untouched `pnpm test` ran `42/43` files (`293/294`) PASS with 1 pre-existing Dec-7 weekly-quest failure (`tests/unit/upstream-parity-sync.test.ts:719`) |

---

## 2. Cross-Platform & Acceptance Summary

| Target | Build | Unit/E2E Runtime | Packaging |
|---|---|---|---|
| **Linux x64** | **PASS** (`cargo build --release -p zenkai-ui`) | **PASS** (`32/32` Rust tests, Chrome ref, Wayland RADV render, Xvfb P7+P8+P8.1 GUI E2E, `1,800s` 720p soak; `1080p→4K CNNx2M` fails 24fps target on iGPU) | **PASS** (`.deb` + `.tar.gz`; AppImage blocked by missing `appimagetool`) |
| **Windows x64** | **BLOCKED Locally** (`x86_64-w64-mingw32-gcc` absent; CI hardened) | **NOT RUN** | **NOT RUN** |
| **macOS (`arm64` / Intel)** | **BLOCKED Locally** (no macOS SDK; CI hardened) | **NOT RUN** | **NOT RUN** |
