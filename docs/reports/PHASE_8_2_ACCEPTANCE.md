# Zenkai Desktop — Phase 8.2 Master Remediation & Acceptance Report

**Branch:** `feat/rust-poc` | **HEAD:** `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` (`main`, Electron `v1.1.1`)  
**Electron Baseline Diff (`git diff main -- src tests`):** `0` lines | **Unauthorized Git Publications:** `0`  
**Host:** Pop!_OS `24.04` Linux x64, AMD Ryzen 5 5500U (`AMD Radeon Graphics (RADV RENOIR)` Vulkan Mesa `26.1.6`), `libmpv 2.2.0`  
**Date:** `2026-12-07`

---

## 1. Initial Git State & Protected Baseline
- `git branch --show-current` -> `feat/rust-poc`
- `git rev-parse HEAD` -> `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`
- `git diff main -- src tests | wc -l` -> `0` (Electron `v1.1.1` completely untouched)
- Backlog recovered into [CONSOLIDATED_REMEDIATION_REGISTER.md](./CONSOLIDATED_REMEDIATION_REGISTER.md).

## 2. Actual Implementation Changes (Phase 8.2)
1. **Electron-to-Rust Migration (`zenkai-core::migration`, `storage.rs`)**: Added `MigrationOptions { dry_run }`, full `localStorage.json` (`zk:list`, `zk:history`, `zk:reading:v1`, `zk:last:<id>`) + `settings.json`/`downloads.json`/`watchlist.json`/`history.json` import, duplicate/malformed counting, `IndexedDB`/`Local Storage/leveldb`/unsupported-key reporting, `.db.pre-migration.bak`, and `Storage::quick_check()`.
2. **Dynamic `libmpv` `track-list` Discovery (`zenkai-media/src/lib.rs`, `mpv.rs`, `zenkai-ui/src/main.rs`)**: Replaced fixed track choices with live `track-list` querying (`audio`/`sub`/`video`, `lang`, `title`, `codec`, `selected`, `external`), `"Off"` subtitle disable, external `.srt`/`.ass` loading (`ExtSubInputChanged`/`LoadExtSub`), missing-metadata fallback, and `select_compatible_track_preference()` that restores saved preferences only when a compatible track exists.
3. **Novel Reader Security (`zenkai-ui/src/novel.rs`)**: Extended bidi filtering (`\u{202A}..=\u{202E}`, `\u{2066}..=\u{2069}`, `\u{200E}`, `\u{200F}`) and added 500-case deterministic fuzz, 500-level deep nesting, malformed entity, unterminated comment/style, and `../` path canonicalization tests.
4. **Detached Ed25519 Signed Updater (`zenkai-core/Cargo.toml`, `updater.rs`, `tests/updater_acceptance.rs`)**: Added `ed25519-dalek 3.0.0` (`curve25519-dalek 5.1.0`), `EMBEDDED_UPDATE_PUBLIC_KEY_B64` (private signing key never bundled), `SignedReleaseManifest`, `verify_signed_manifest` (rejecting unsigned, digest-only, modified, invalid-sig, wrong-platform/arch, expired, replayed, and downgrade manifests), and `verify_staged_binary_sha256`.
5. **Anime4K Adaptive iGPU Guard (`zenkai-ui/src/main.rs`)**: Added `select_effective_upscale_kind(vw, vh)` + `ToggleUpscaleOverride(bool)` ("Force >720p AI"): preserves `720p→1440p CNNx2M` (~30 FPS) while deterministically bypassing `>720p` (`1080p→4K`) AI upscaling on iGPU unless overridden, surfacing `adaptive_upscale_fallback` in Player status.

## 3. Electron-to-Rust Data Mapping & Migration Results
- Full mapping specification documented in [PHASE_8_2_DATA_MIGRATION.md](./PHASE_8_2_DATA_MIGRATION.md).
- `cargo test --manifest-path rust/Cargo.toml -p zenkai-core` -> **16/16 passed** (`13` unit + `sqlite_v5_migration` `1/1` + `updater_acceptance` `2/2`).

## 4. Dynamic Audio/Subtitle Discovery Results
- `cargo test --manifest-path rust/Cargo.toml -p zenkai-media` -> **6/6 passed**, including `live_libmpv_discovers_dynamic_multitrack_audio_subtitles_and_no_audio` against `ffmpeg`-generated multi-audio (`eng`, `jpn`) + multi-sub (`eng`, `spa`) MKV, external `.srt`, `Off` disable, compatible preference restore, and silent video-only MP4.

## 5. Novel Parser Security Results
- `novel::tests::parses_markdown_and_adversarial_html_novels_safely` & `novel::tests::fuzz_and_deep_nesting_and_entity_and_bidi_stress` -> **PASS**.
- Scope note: Custom state-machine text-only extractor (not a browser DOM sanitizer); converts accepted `.txt`/`.md`/`.html` strictly into plain text + chapters and never executes or renders HTML/JS.

## 6. Physical Desktop & Xvfb Acceptance Results
- **Physical Wayland (`WAYLAND_DISPLAY=wayland-1`)**: **PASS** for release launch, `AMD Radeon Graphics (RADV RENOIR)` Vulkan adapter (`0` llvmpipe), cold restart, `schema=v5`, `PRAGMA quick_check = ok`, and `window_state` (`1024x628`).
- **Wayland Synthetic Input**: **BLOCKED** by COSMIC Wayland compositor security model (`XTest` cross-client injection blocked). Interactive flows verified under `Xvfb :99` (`run_p81_gui_e2e.py` -> `PHASE_8_1_GUI_E2E_PASSED`).
- **Manual Reproducible COSMIC Wayland Procedure**: Launch `./rust/target/release/zenkai-ui`; verify Discover -> Details -> Player (`Load Sample 720p`, `Mini PiP` -> `Full Window`, `Fullscreen` -> `Esc`), switch `Novels`, open `.html` file, toggle Bookmark, switch `Settings` Accent (`Crimson`) + `Light`, close window, relaunch and verify persisted state & Continue Watching/Reading cards.

## 7. Updater Cryptographic Verification Results
- `updater_acceptance::ed25519_signed_manifest_rejects_tamper_downgrade_wrong_platform_replay_and_substitution` -> **PASS** (9/9 adversarial assertions + existing `--probe` exit-`134` `.prev.bak` rollback & SQLite v5 preservation).

## 8. Anime4K Performance Measurements
- Chrome WebGPU reference (`21` pairs across 4 scenes, 6 presets): `SSIM = 0.9907–0.9999`, `PSNR = 45.11–62.40 dB` (unchanged).
- Phase 8.2 release binary (`./rust/target/release/zenkai-ui --playback-matrix 10`):
  - `720p SW No-Upscale`: `33.76 FPS` (`0` drops)
  - `720p->1440p CNNx2M`: `30.18 FPS` (`3/302` drops, `decode 14.70ms + upload 1.34ms + shader 12.53ms + readback 4.50ms = 33.09ms`)
  - `1080p SW No-Upscale`: `31.83 FPS` (`0` drops)
  - `1080p->4K CNNx2M`: `22.92 FPS` (`124/230` drops >41.7ms, `43.58ms/frame`) -> **guarded by default adaptive bypass** (`phase82_adaptive_upscale_guard_and_track_parsing` PASS)
  - `4K SW No-Upscale (1080p Cap)`: `34.31 FPS` (`1/344` drops)

## 9. Full Regression Results
- `cargo fmt --manifest-path rust/Cargo.toml --all --check` -> **PASS**
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` -> **PASS** (`0` warnings)
- `cargo test --manifest-path rust/Cargo.toml --workspace` -> **PASS** (`37/37` tests across all 5 crates)
- `cargo build --manifest-path rust/Cargo.toml --release -p zenkai-ui` -> **PASS**
- `cargo audit --file rust/Cargo.lock` -> **PASS** (`0` vulnerabilities, `599` crates)
- `pnpm release:check` -> **PASS** (`509` files, zero mocks)
- `pnpm test` (untouched Electron baseline) -> `42/43` files (`293/294` tests) passed; 1 pre-existing Dec-7 failure in `tests/unit/upstream-parity-sync.test.ts:719`
- Linux packaging (`/tmp/zenkai_p82_pkg/`): `.deb` (`9.2M`) + `.tar.gz` (`13M`) + `ldd` + `--probe` -> **PASS**; `AppImage` -> **BLOCKED** (`appimagetool` absent)

## 10. Known Limitations
1. `AppImage` bundling blocked (`appimagetool` absent on host).
2. Windows x64 and macOS `arm64`/`x64` builds & runtimes blocked locally (no cross-toolchains/SDKs; CI workflow unpushed).
3. Offline release signing ceremony key not provisioned in GitHub Secrets yet.
4. `WatchPartyPage`, `CallPage` (WebRTC), third-party embeds, and browser OAuth remain delegated to untouched Electron `v1.1.1`.
5. `1080p->4K CNNx2M` is not real-time on RADV RENOIR iGPU without zero-copy Vulkan video composition; adaptive fallback bypasses it by default.

## 11. Final Release Decisions

| Target | Decision | Rationale |
|---|---|---|
| **Linux Development Preview (`x86_64`)** | **GO** | `37/37` Rust tests, `0` `cargo-audit` vulns, physical Wayland RADV RENOIR render, Xvfb E2E, `.deb`/`.tar.gz`, Ed25519 + rollback verified. |
| **Linux Public Preview (`x86_64`)** | **CONDITIONAL GO** | Adaptive `>720p` AI bypass keeps playback smooth on iGPUs; distribute `.deb`/`.tar.gz` with Electron `v1.1.1` fallback for WebRTC/Embeds/OAuth until AppImage & offline signing key are provisioned. |
| **Linux Production Release** | **NO-GO** | Pending `appimagetool` AppImage verification and provisioned offline Ed25519 release signing key ceremony. |
| **Windows (`x64`)** | **BLOCKED** | No local Windows cross-linker (`mingw32` absent); CI workflow prepared but unpushed/unexecuted. |
| **macOS (`arm64` / Intel)** | **BLOCKED** | No macOS SDK/hardware; CI workflow prepared but unpushed/unexecuted. |
| **Full Electron Replacement** | **NO-GO** | WebRTC WatchParty/Calls, third-party embeds, and browser OAuth remain served by Electron `v1.1.1`. |
