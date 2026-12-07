# Zenkai Desktop — Phase 7.1 Independent Release Audit & Final Acceptance

**Branch:** `feat/rust-poc` | **HEAD / Protected Electron Baseline:** `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` (`main`, Electron `v1.1.1`)  
**Electron Baseline Diff (`git diff main -- src tests`):** `0` lines touched | **Unauthorized Git Publications:** `0` (no commit, push, merge, tag, or release)  
**Host Under Test:** Pop!_OS `24.04` Linux x64, `AMD Ryzen 5 5500U` (`AMD Radeon Graphics (RADV RENOIR)`, Vulkan Mesa `26.1.6`), `16 GB` RAM, `rustc 1.98.1`, `libmpv 2.2.0`  
**Audit Date:** `2026-12-07` (`15:35–21:45+05:30`)

---

## 1. Independent vs Inherited Evidence & Phase 7 Audit Findings

Phase 7 claimed `73/100` (`CONDITIONAL GO` Linux preview). Independent re-verification in Phase 7.1 **reproduced all core security, Anime4K accuracy, storage, and Linux build gates**, while uncovering three material Phase 7 discrepancies requiring honest correction:

1. **Discrepancy — `1080p→4K CNNx2M` Real-Time Viability (`FAIL` on RADV RENOIR)**:
   - Phase 7 reported `25.51 FPS` (`7` drops) on a short cool run (`58°C`). Under sustained warm APU clocks (`77–78°C` `amdgpu`) with separated GPU stage timing (`--playback-matrix 10`), `1080p→4K CNNx2M` measured **`17.14 FPS`** (`avg_decode = 8.72 ms` + `upload = 2.84 ms` + `shader = 32.20 ms` + `readback = 14.02 ms` = **`58.29 ms/frame`**), dropping **`172 / 172` (`100%`)** frames relative to the `41.67 ms` (`24 fps`) budget (`min 5.59 FPS`, `1% low 10.93 FPS`).
   - **Action / Engineering Finding**: Integrated GPUs cannot run `1080p→4K` CPU-readback `CNNx2M` in real time (`14.02 ms` PCIe/staging copy of `33.2 MB/frame` + `32.20 ms` shader). Adaptive upscaling (auto-bypass/cap above `720p` on iGPUs) or direct `wgpu` zero-copy video texture presentation is mandatory before recommending 1080p AI upscaling.
2. **Discrepancy — Phase 7 Updater Test Was Only Raw File Swapping (`Fixed & Re-Verified`)**:
   - `verify_linux_pkg.sh` previously ran `cp .prev.bak` / `dpkg-deb -x` / `mv .prev.bak` instead of exercising `zenkai-core::updater`. Phase 7.1 added `rust/crates/zenkai-core/tests/updater_acceptance.rs` exercising `can_install_update_now`, SSRF/missing-digest rejection, incomplete `.part` recovery, real `--probe` subprocess health checks, broken binary exit-`134` auto-rollback to `.prev.bak`, and post-rollback SQLite `v5` `PRAGMA quick_check`.
3. **Discrepancy — Broken Hardcoded Fallback Path (`Fixed in Phase 7.1`)**:
   - `Message::LaunchIsolatedWebFallback` in `rust/crates/zenkai-ui/src/main.rs` hardcoded `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop-1.0.0-x86_64.AppImage`, failing even on the host machine (whose actual binary is `~/Applications/Zenkai/Zenkai-Desktop.AppImage`, `148 MiB`). Updated to resolve `ZENKAI_FALLBACK_BIN` and `$HOME/Applications/Zenkai/` / system paths dynamically.
4. **Additional Pre-Existing Observation on Untouched `main`**:
   - Running untouched Electron `pnpm test` (`vitest run`) passed `42/43` files (`293/294` tests); `tests/unit/upstream-parity-sync.test.ts:719` (`weekly_watch_10` = `0` vs `6`) failed in untouched `ce68f2a` on `2026-12-07` (ISO week rollover). Left untouched to preserve `ELECTRON_DIFF=0`.

---

## 2. Requirement-by-Requirement Acceptance Ledger (Sections A–H)

| Req | Check / Scope | Outcome | Independently Observed Command & Evidence (`2026-12-07`) | Source |
|---|---|---|---|---|
| **A. Repo Safety** | Git status, branch `feat/rust-poc`, untouched `main` (`v1.1.1`) | **PASS** | `git diff main -- src tests \| wc -l` = `0`; `HEAD = ce68f2a`; zero commits/pushes/tags | Reproduced |
| **B.1 Format** | `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** | Exit `0`, zero diffs | Reproduced |
| **B.2 Clippy** | `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** | Exit `0`, zero warnings across all 5 crates | Reproduced |
| **B.3 Crate Tests** | `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS** | **`29 / 29`** passed: `zenkai-api` `3/3`, `zenkai-core` `12/12` + `1/1` (`updater_acceptance`), `zenkai-gpu` `3/3`, `zenkai-media` `5/5`, `zenkai-ui` `5/5` | Reproduced |
| **B.4 Security Audit** | `cargo audit --file rust/Cargo.lock` | **PASS** | Exit `0` (**`0` vulnerabilities**, `588` crates, `1627` advisories; `12` allowed upstream unmaintained/unsound `lru` glyph notices) | Reproduced |
| **B.5 Release Build** | `cargo build --release -p zenkai-ui -p zenkai-gpu --example validate_preset` | **PASS** | Exit `0`; ELF size `38,284,680` B (`36.5 MiB`), SHA-256 `3408f795...` | Reproduced |
| **B.6 Linux `.deb`** | `dpkg-deb --build`, `dpkg-deb -I/-c/-x`, `--probe` | **PASS** | Exit `0`; `.deb` `9,566,398` B (`SHA-256 328ff4de...`), clean extract & `--probe` | Reproduced |
| **B.7 Portable Archive / AppImage** | Tarball `.tar.gz` + SHA-256 / AppImage | **PARTIAL / BLOCKED (AppImage)** | `.tar.gz` (`12,567,672` B, `SHA-256 f9131a6b...`) **PASS**; AppImage **BLOCKED** (`appimagetool` absent) | Reproduced |
| **B.8 Dynamic Libs** | `ldd /tmp/zenkai_pkg_verify/sysroot/usr/bin/zenkai-desktop` | **PASS** | `libdbus-1.so.3` resolved cleanly; `0` missing libs; `libmpv.so.2` (`0x20002`) loads via `libloading` | Reproduced |
| **B.9 Electron Migration** | Idempotent import, `.pre-migration.bak`, SHA-256 skip, corrupt JSON guard | **PASS** | Verified in `zenkai-core` (`migrates_electron_userdata...`, `migration_creates_backup_and_is_idempotent...`) + Xvfb E2E | Reproduced |
| **B.10 SQLite Recovery** | `PRAGMA quick_check` fail → `.db.corrupt.bak` quarantine → v5 init | **PASS** | Verified in `recovers_corrupt_sqlite_and_tracks_ascension`, Xvfb E2E (`p7_e2e_15`), & `verify_electron_isolation.sh` | Reproduced |
| **B.11 Updater & Rollback** | Incomplete `.part`, digest check, real subprocess health fail → rollback | **PASS** | `updater_acceptance` (`cargo test`) + `verify_linux_pkg.sh` (`userPreserved:true`, SQLite v5 quick_check OK) | Reproduced (New in 7.1) |
| **B.12 SSRF Redirects** | Async DNS + private IP + redirect hop guard (`<=5`) | **PASS** | `blocks_ssrf_and_unsafe_schemes`, `blocks_ssrf_redirect_hops`, `rejects_ssrf_media_urls`, Downloads UI block (`p7_e2e_08`) | Reproduced |
| **B.13 Download Limits** | `MAX_MEDIA_BYTES`, `MAX_UPDATE_BYTES`, `MAX_PLAYLIST_BYTES`, HTTP 206 resume | **PASS** | Verified in `downloads_hls_and_resumes_partial_over_real_local_http` & HTTP bounds | Reproduced |
| **B.14 GUI E2E (Xvfb)** | Isolated `Xvfb :99` automated XTest release binary runs | **PASS** | Phase 7 `p7_e2e_01..15` (`run_p7_gui_e2e.py`) + Phase 8 `p8_e2e_01..06` (`run_p8_gui_e2e.py`, schema v5) exit `0` | Reproduced |
| **C. Anime4K (6 Presets)** | Chrome WebGPU `anime4k-webgpu` vs Rust `zenkai-gpu` (21 jobs, 4 scenes) | **PASS** | `SSIM 0.9907–0.9999`, `PSNR 45.11–62.40 dB`, `MAE 0.0121–0.1139`; upload (`1.38–1.57ms`), shader (`11.28–150.96ms`), readback (`6.75–7.69ms`) separated; zero Sobel/CPU fallback in `Anime4kPresetPipeline`; `bright_lineart` `MaxDiff` confirmed isolated to 1px outer border clamp | Reproduced |
| **D.1–3 No-Upscale (720/1080/4K)** | Real `libmpv` decoding (`720p`, `1080p`, `4K` @ 1080p render cap) | **PASS** | `720p` `33.18 FPS` (`0` drops), `1080p` `31.61 FPS` (`0` drops), `4K` `35.36 FPS` (`1` drop max `43.55ms`) | Reproduced |
| **D.4 `720p→1440p CNNx2M`** | `10s` check + **complete `1,800s` (30-min) endurance soak** | **PASS** | `1800.03s` / **`54,614` frames**; **`30.34 FPS`** avg (`p1_low = 27.90 FPS`, `78 / 54,614` = `0.143%` drops >41.67ms); `decode 16.49ms`, `upload 1.28ms`, `shader 11.63ms`, `readback 3.47ms`; `amdgpu 60→64°C` (peak `72°C`, no throttle); RSS stabilized `213.3 → 214.9 MiB` (+`1.58 MiB` over 27 min) | Reproduced (New in 7.1) |
| **D.5 `1080p→4K CNNx2M`** | Real-time 24fps target on AMD RADV RENOIR iGPU | **FAIL** | **`17.14 FPS`**, `172/172` (100%) drops >41.67ms (`shader 32.20ms + readback 14.02ms = 58.29ms/frame`) under sustained warm clocks | Reproduced (Corrected in 7.1) |
| **D.6–7 `hwdec` / `swdec` Fallback** | `vaapi-copy` (`30.01 FPS`) vs `hwdec=no` (`29.82 FPS`, `14/299` drops) + error recovery | **PASS** | Verified in `--playback-matrix 10` & `live_libmpv_plays_mp4_hls_subtitles_controls_and_recovers` | Reproduced |
| **E. Physical Linux GUI** | Native Wayland (`wayland-1`) & Xwayland (`:1`) launch on AMD RADV RENOIR | **PASS (Render) / PARTIAL (Input Synth)** | Both compositors selected **`AMD Radeon Graphics (RADV RENOIR)` Vulkan `0x1002:0x164c`** (`0` llvmpipe), captured live window (`p71_physical_wayland_window.png`), persisted `window_state`; synthetic XTest clicks blocked by Wayland security model (interactive flows covered via Xvfb) | Reproduced (New in 7.1) |
| **F. Updater & Rollback** | Isolated end-to-end staged upgrade, interrupted `.part`, health fail rollback | **PASS** | `updater_acceptance` + `verify_linux_pkg.sh` passed | Reproduced (New in 7.1) |
| **G. Windows & macOS CI** | `.github/workflows/rust-poc.yml` YAML + 4-target matrix (`linux-x64`, `windows-x64`, `macos-arm64`, `macos-intel`) | **READY (UNEXECUTED / BLOCKED LOCALLY)** | Workflow YAML validated; **NOT PUSHED / NOT EXECUTED** (no `mingw32`/`macOS` SDK; awaiting authorization to push). Note: Windows runtime needs `mpv-2.dll` beside `.exe` (`choco install mpv` does not always expose DLL without `mpv-dev`). | Hardened in 7.1 |
| **H. Electron Fallback** | Data isolation, idempotency, fixed fallback resolver, untouched `v1.1.1` | **PASS (Isolation) / NOTE (`pnpm test` `42/43`)** | `verify_electron_isolation.sh` passed (`0` corruption on native DB crash); `pnpm release:check` (`509` files) **PASS**; untouched `pnpm test` had 1 pre-existing weekly-quest assertion failure on Dec 7 rollover | Reproduced |

---

## 3. Separate Final Decisions (No Optimistic Rounding)

1. **Linux Development Preview**: **GO** — All 29 Rust workspace checks, `0` `cargo-audit` vulnerabilities, full 30-minute (`1,800s`) 720p→1440p CNNx2M soak (`54,614` frames, zero leaks/throttling), native Wayland RADV RENOIR rendering, and `.deb`/`.tar.gz` packaging pass.
2. **Linux Public Preview**: **CONDITIONAL GO** — Ship `.deb` / `.tar.gz` preview explicitly scoped to `720p` (`CNNx2M`) upscaling or `1080p`/`4K` standard playback; surface clear warning or adaptive guard on `1080p→4K` CNNx2M on integrated GPUs; keep Electron fallback documented.
3. **Linux Production Release**: **NO-GO** — Blocked on three remaining items:
   - Missing AppImage build/verification (`appimagetool` absent on host),
   - Detached Ed25519/minisign release manifest signatures in `zenkai-core::updater`,
   - Adaptive `1080p+` CNNx2M bypass/scale guard (or direct zero-copy `wgpu` video presentation eliminating `14 ms` 4K readback).
4. **Windows Release**: **NO-GO / BLOCKED** — Workflow `.github/workflows/rust-poc.yml` is prepared for `windows-latest`, but ZERO Windows binary compilation, DX12/WARP validation, Credential Manager test, or `mpv-2.dll` bundling has executed.
5. **macOS Release**: **NO-GO / BLOCKED** — Workflow prepared for `macos-latest` (`arm64`) and `macos-13` (`x64`), but ZERO macOS binary compilation, Metal validation, Keychain test, code signing, or notarization has executed.
6. **Full Electron Replacement**: **NO-GO** — `WatchPartyPage`, `CallPage` (WebRTC), third-party `<iframe>` embeds, and browser OAuth callbacks remain intentionally delegated to the untouched Electron `v1.1.1` (`main`) fallback.
