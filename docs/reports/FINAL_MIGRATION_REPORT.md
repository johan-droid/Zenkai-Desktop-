# Zenkai Desktop — Phase 8.1 Migration & Release Acceptance Report

> [!NOTE]
> **Historical / Superseded:** Phase 8.1 report for the earlier Iced `0.13.1` PoC (`feat/rust-poc`). Preserved for audit trail. See [docs/migration/RUST_RC_BASELINE_CHECKLIST.md](../migration/RUST_RC_BASELINE_CHECKLIST.md) for current Zenkai 2 status.

**Branch:** `feat/rust-poc` | **Protected Electron Baseline:** `v1.1.1` (`ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`, `main`, `0` lines touched in `src/` or `tests/`)  
**Toolchain:** `rustc 1.98.1` / `cargo 1.98.1` | **UI Framework:** Iced `0.13.1` | **Media:** `libmpv 2.2.0` | **GPU:** `wgpu 23.0` (Vulkan `RADV RENOIR`)  
**Date:** `2026-12-07` | **Audits:** [PHASE_7_1_INDEPENDENT_ACCEPTANCE.md](./PHASE_7_1_INDEPENDENT_ACCEPTANCE.md) · [PHASE_8_1_ACCEPTANCE.md](./PHASE_8_1_ACCEPTANCE.md)

---

## 1. Final Release Decisions

1. **Linux Development Preview (`x86_64`)**: **GO** — Verified by `32/32` Rust workspace checks (including SQLite `v1–v4 -> v5` migration tests, adversarial HTML novel sanitization, WCAG AA theme contrast, and Phase 8.1 UI edge guards), `0` `cargo-audit` vulnerabilities, full **`1,800s` (30-min) `720p→1440p CNNx2M` soak (`54,614` frames, `30.34 FPS`)**, physical Wayland `AMD Radeon Graphics (RADV RENOIR)` rendering + SQLite restart (`p81_physical_wayland.png`), Xvfb P8.1 E2E (`PHASE_8_1_GUI_E2E_PASSED`), `.deb`/`.tar.gz` packaging, and subprocess-verified updater rollback.
2. **Linux Public Preview (`x86_64`)**: **CONDITIONAL GO** — Conditional on keeping `1080p→4K CNNx2M` opt-in/off by default on integrated GPUs (`17.14 FPS` measured, **FAIL** for 24fps target), keeping Electron `v1.1.1` fallback for WebRTC/Embed/OAuth workflows, and distributing `.deb` / `.tar.gz` while AppImage awaits `appimagetool`.
3. **Linux Production Release**: **NO-GO** — Pending AppImage (`appimagetool`), Ed25519 detached release manifest signatures, and adaptive `1080p+` CNNx2M guard / zero-copy Vulkan video composition.
4. **Windows Release (`x64`)**: **NO-GO / BLOCKED** — Workflow `.github/workflows/rust-poc.yml` prepared, zero Windows compilation/runtime validation executed (`x86_64-w64-mingw32-gcc` absent; `feat/rust-poc` unpushed).
5. **macOS Release (`arm64` / Intel)**: **NO-GO / BLOCKED** — Workflow prepared for `macos-latest` + `macos-13`, zero macOS build/signing/runtime validation executed.
6. **Full Electron Replacement**: **NO-GO** — WebRTC (`WatchPartyPage`/`CallPage`), third-party `<iframe>` embeds, and browser OAuth callbacks stay isolated on untouched Electron `v1.1.1`.

---

## 2. Phase 7 Release Acceptance Scorecard (`73 / 100`)

Exact Section 15 weights; credit assigned strictly for executed tests and observed runtime evidence.

| Category | Weight | Score | Verified Evidence | Open Gaps / Deductions |
|---|---:|---:|---|---|
| **Feature parity** | `20` | **`16`** | 13 native Iced routes: Discover (sort, pagination, Search, Continue Watching/Reading strip, `Anime-Only Mode`, Anime/Movies/Manga), Schedule, My List (status sync + AniList mutation), Details (airing countdown + adaptation/sequel relation jumps), MangaDex Reader (`single`/`strip`/`double`/`RTL`/zoom/`manga_progress`), Local Novel Reader (`.txt`/`.md`/`.html`, themes/typography/`novel_progress`), Player (MP4/HLS/tracks/SRT/ASS/6 Anime4K presets/`Mini PiP`/`Auto-Next`/stepper/shortcuts), Downloads, Community, Ascension, Settings (SQLite v5 + 5 accent presets + OS Keyring) | `-4`: `WatchPartyPage`, `CallPage` (WebRTC), `EmbedPage`, browser OAuth callbacks stay in Electron fallback; web novel scrapers excluded by policy |
| **Media playback and GPU pipeline** | `15` | **`12`** | `libmpv 2.2` (`vaapi-copy` & `hwdec=no`), `5/5` media tests, all **6 Anime4K presets** (`Fast`, `Denoise`, `ModeA`, `ModeB`, `ModeC`, `ModeAA`) Chrome WebGPU validated (`SSIM 0.9907–0.9999`), separated `upload`/`shader`/`readback`, **`1,800.03s` `720p→1440p CNNx2M` soak (`54,614` frames, `30.34 FPS`, `0.143%` drops >41.7ms, flat RSS)** | `-3`: **`1080p→4K CNNx2M` FAILS 24fps target on iGPU** (`17.14 FPS`, `172/172` drops); heavy VL presets exceed 33ms; zero-copy Vulkan presentation deferred |
| **GUI and usability** | `10` | **`9`** | Physical `wayland-1` RADV RENOIR Vulkan render (`0` llvmpipe, `p81_physical_wayland.png`), Xvfb XTest (`p81_e2e_01..04`, `p7_e2e_01..15`, `p8_e2e_01..06`), WCAG AA 5-accent themes, `NovelReader`, `MangaReader` RTL, `Mini PiP` cleanup, `LaunchIsolatedWebFallback` fixed | `-1`: Wayland compositor blocks non-privileged synthetic clicks natively; Player audio/sub track pickers expose fixed presets (`Auto (1)`/`Track 2`/`Track 1`/`Off`) rather than querying dynamic container streams; live authenticated Community/AniList mutations untested without creds |
| **Storage and migration** | `10` | **`10`** | SQLite schema **v5** (`ascension_rewards`, `migration_history`, `manga_progress`, `novel_progress`), `v1–v4 -> v5` pre-migration `.bak` backup + `AppSettings` `#[serde(default)]` (`preferred_audio_track`/`preferred_sub_track`), `.db.corrupt.bak` recovery, SHA-256 idempotency, `14/14` core tests (`sqlite_v5_migration` + `updater_acceptance`) | None |
| **Security** | `15` | **`14`** | `RUSTSEC-2026-0459` eliminated (`rusqlite 0.43.0`, `cargo audit` = `0` vulns), per-hop redirect SSRF blocking (`send_ssrf_safe_get`), bounded streaming (`read_response_bytes_bounded`), `safe_join_within`, `validate_open_path` + symlink guard, adversarial state-machine HTML novel sanitizer, verify-before-keyring auth | `-1`: Detached cryptographic update signatures pending signing key provisioning |
| **Linux release readiness** | `10` | **`8`** | `38.28 MB` release ELF, `9.57 MB` `.deb` (`dpkg-deb`, `ldd`, `--probe`), `12.57 MB` `.tar.gz` + `SHA256SUMS`, Electron isolation & recovery verified, `1,800s` soak passed | `-2`: AppImage blocked (`appimagetool` absent on host) & `1080p→4K` iGPU adaptive guard pending |
| **Windows release readiness** | `7` | **`0`** | `.github/workflows/rust-poc.yml` defines `windows-latest` build, probe, tests & `.zip` artifact | `-7`: `x86_64-w64-mingw32-gcc` missing locally; CI unpushed; zero Windows build/runtime evidence (`mpv-2.dll` bundling caveat) |
| **macOS release readiness** | `7` | **`0`** | `.github/workflows/rust-poc.yml` defines `macos-latest` (`arm64`) & `macos-13` (`x64`) jobs | `-7`: No macOS hardware/SDK; CI unpushed; zero macOS build/signing/runtime evidence |
| **Updater and rollback** | `4` | **`3`** | `tests/updater_acceptance.rs` verifies interrupted `.part` recovery, SSRF/digest fail-closed, real `--probe` health fail (`134`) → automatic `.prev.bak` rollback, post-rollback SQLite `v5` `quick_check` | `-1`: End-to-end live GitHub Release OTA download not triggered (no unauthorized tags/releases) |
| **Documentation and maintainability** | `2` | **`2`** | All authoritative docs + [PHASE_7_1_INDEPENDENT_ACCEPTANCE.md](./PHASE_7_1_INDEPENDENT_ACCEPTANCE.md) + [PHASE_8_1_ACCEPTANCE.md](./PHASE_8_1_ACCEPTANCE.md) + Nyyrox audits synchronized | None |
| **TOTAL** | **`100`** | **`74`** | **Linux Dev Preview: GO · Public Preview: CONDITIONAL GO · Prod/Win/macOS/Replace: NO-GO** | Preserve Electron `v1.1.1` fallback |

---

## 3. Remaining Blockers & Recommended Next Actions

1. **Windows & macOS Validation (P0 for Multi-Platform GO)**: Authorize pushing `feat/rust-poc` so [.github/workflows/rust-poc.yml](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/.github/workflows/rust-poc.yml) runs on `windows-latest` and `macos-latest`, then execute platform media/installer smoke checks (`mpv-2.dll`, DX12, Metal, NSIS, DMG).
2. **30-Minute Endurance Soak (P1 for Linux Production GO)**: Run `./rust/target/release/zenkai-ui --playback-matrix 1800` on dedicated AC power and record full thermal & RSS curve.
3. **Linux AppImage & Update Signing (P2)**: Install `appimagetool` in release environment and provision Ed25519 release manifest signing keys.
4. **Electron Fallback Boundary**: Keep Electron `v1.1.1` intact until an isolated WebView host or native replacement covers WatchParty, WebRTC calls, and third-party embeds.
