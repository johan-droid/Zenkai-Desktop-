# Zenkai Desktop — Master Test Matrix (ZD-QA)

**Date**: 2026-12-14  
**Environment**: Pop!_OS / Ubuntu Linux x86_64, AMD Ryzen 5 5500U with Radeon Graphics (RADV RENOIR `1002:164c`), Node `v24.22.1`, pnpm `12.29.0`, Electron `45.3.2`, Rust workspace (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`).

Status legend: **PASS** · **FAIL** · **BLOCKED** · **NOT TESTED**

---

## A. Application Lifecycle

| Test ID | Scenario | Preconditions | Procedure | Expected Result | Actual Result | Evidence | Severity | Environment | Status |
|---|---|---|---|---|---|---|---|---|---|
| APP-001 | Cold application launch | `pnpm build` complete | Launch Electron via `_electron.launch` (`app.spec.ts`) | Window opens, preload bridge active | Launched cleanly in 677ms | `tests/e2e/app.spec.ts` | Critical | Linux Xvfb | **PASS** |
| APP-002 | Second application launch | Primary instance running | Spawn second instance with `zenkai://auth` (`shell.spec.ts`) | Single-instance lock forwards URI | Second instance forwarded `auth:callback` | `tests/e2e/shell.spec.ts` | High | Linux Xvfb | **PASS** |
| APP-003 | Application restart | Settings persisted | Persist modal dismissal, relaunch (`integrated-renderer.spec.ts`) | State preserved without corruption | Dismissal persisted across restart | `tests/e2e/integrated-renderer.spec.ts` | High | Linux Xvfb | **PASS** |
| APP-004 | Window minimize / restore | Window open | Tray/window hide & restore (`shell.spec.ts`, `zenkai-ui`) | Restores cleanly, emits playback pause | Window hide emitted `playback:pause` | `tests/e2e/shell.spec.ts` | Medium | Linux Xvfb | **PASS** |
| APP-005 | Window maximize / resize | Window open | Resize layout / hero pager (`home-layout.spec.ts`) | Layout remains functional | Hero pager visible, shelves below | `tests/e2e/home-layout.spec.ts` | Medium | Linux Xvfb | **PASS** |
| APP-006 | Close application | App running | Close window / quit app | Clean process shutdown | Exited cleanly across all E2E specs | `tests/e2e/*.spec.ts` | High | Linux Xvfb | **PASS** |
| APP-007 | Crash recovery | Corrupt SQLite / OTA canary | Corrupt SQLite recovery & OTA canary check (`zenkai-core`, `canary-health.test.ts`) | Recoverable state restored | Rust SQLite recovery + canary listeners passed | `zenkai-core`, `tests/unit/canary-health.test.ts` | Critical | Linux | **PASS** |
| APP-008 | Offline startup | Offline / bundled snapshot | Load bundled snapshot (`zenkai-api`, `integrated-renderer.spec.ts`) | Last-known-good renderer & snapshot load | Bundled home snapshot & renderer loaded | `zenkai-api`, `tests/e2e/integrated-renderer.spec.ts` | High | Linux | **PASS** |
| APP-009 | Missing configuration | Empty userData dir | Load settings with defaults (`settings.test.ts`, `zenkai-core`) | Safe defaults applied | Safe defaults verified | `tests/unit/settings.test.ts`, `zenkai-core` | High | Linux | **PASS** |
| APP-010 | Corrupted settings | Corrupt JSON in userData | Load corrupt JSON (`zenkai-core`) | Recovers without crash | Handled corrupt JSON cleanly | `zenkai-core` | High | Linux | **PASS** |

---

## B. Electron Security & IPC

| Test ID | Scenario | Preconditions | Procedure | Expected Result | Actual Result | Evidence | Severity | Environment | Status |
|---|---|---|---|---|---|---|---|---|---|
| SEC-001 | Context isolation & no Node in renderer | Electron window open | Inspect `window.zenkai` & renderer globals | No `require`/`fs`/`child_process` exposed | Verified via `desktop-integration.test.ts` & `app.spec.ts` | `tests/unit/desktop-integration.test.ts` | Critical | Linux | **PASS** |
| SEC-002 | Zod IPC payload validation | IPC handlers registered | Send valid & malformed payloads (`ipc-validation.test.ts`, `desktop-integration.test.ts`) | Invalid payloads rejected | All `IpcContract` channels validated | `tests/unit/ipc-validation.test.ts` | Critical | Linux | **PASS** |
| SEC-003 | SSRF & unsafe URL blocking | Proxy / API resolver | Probe private IPv4/IPv6, metadata IPs, `file://`, redirect hops | Blocked before outbound fetch | Blocked in both Node (`ssrf-maturity.test.ts`) and Rust (`security_regression.rs`) | `tests/unit/ssrf-maturity.test.ts`, `security_regression.rs` | Critical | Linux | **PASS** |
| SEC-004 | Path traversal & executable block | File/download handler | Attempt `../` traversal and executable writes | Rejected with containment error | Blocked in `zenkai-core` and `zenkai-api` | `zenkai-core`, `security_regression.rs` | Critical | Linux | **PASS** |
| SEC-005 | Navigation & popup lockdown | WebView / Electron active | External navigation & `window.open` (`security.ts`, `webview.rs`) | Restricted to allowlisted/app origin | Enforced in `security.ts` and `webview.rs` | `src/main/security.ts`, `rust/crates/zenkai-ui/src/webview.rs` | Critical | Linux | **PASS** |
| SEC-006 | Secret isolation | API keys configured | Dispatch settings/TMDB bridge calls (`bridge.rs`) | Secrets never returned to renderer JS | Verified `bridge_settings_tmdb_and_security_work_without_exposing_secrets` | `rust/crates/zenkai-ui/src/bridge.rs` | Critical | Linux | **PASS** |

---

## C. Media Engine & Playback

| Test ID | Scenario | Preconditions | Procedure | Expected Result | Actual Result | Evidence | Severity | Environment | Status |
|---|---|---|---|---|---|---|---|---|---|
| MED-001 | MP4 playback | `test-720p..4k.mp4`, `libmpv2` | Decode & play real MP4 fixtures | Smooth playback, 0 corrupted frames | Electron VA-API (`63-64` frames, `0` dropped) & Rust `libmpv` passed | `tests/e2e/decoder-benchmark.spec.ts`, `zenkai-media` | Critical | Linux AMD | **PASS** |
| MED-002 | MKV playback | Multi-track MKV fixture | Load MKV in `libmpv` (`dynamic_track_regression.rs`) | Tracks discovered & played | Multitrack MKV audio/sub tracks verified | `zenkai-media/tests/dynamic_track_regression.rs` | High | Linux | **PASS** |
| MED-003 | WebM playback | WebM fixture | Play WebM in Electron/libmpv | Decodes cleanly | No dedicated standalone WebM E2E fixture in `tests/e2e/fixtures/` | `tests/e2e/fixtures/` | Medium | Linux | **NOT TESTED** |
| MED-004 | HLS playback | Local/remote `.m3u8` | Play HLS VOD & live Stremio stream | Segments decode cleanly | Verified in `zenkai-media` & `stremio_remote_e2e.rs` | `zenkai-media`, `stremio_remote_e2e.rs` | Critical | Linux | **PASS** |
| MED-005 | Unsupported codec / missing lib | Invalid codec / missing lib | Probe error handling (`zenkai-media`) | Honest error, no crash | Reported missing library / error cleanly | `zenkai-media` | High | Linux | **PASS** |
| MED-006 | Seek, pause, resume, speed | Active playback | Seek, pause, resume (`zenkai-media`, `bridge.rs`) | Position updates & preserves on switch | Verified in `zenkai-media` & `bridge.rs` | `zenkai-media`, `bridge.rs` | Critical | Linux | **PASS** |
| MED-007 | Audio & subtitle tracks | Multi-track media / SRT / ASS | Switch audio/sub tracks & external SRT/ASS | Track selection updates `libmpv` state | Verified in `dynamic_track_regression.rs` | `zenkai-media/tests/dynamic_track_regression.rs` | High | Linux | **PASS** |
| MED-008 | Stream switching & network interruption | Stremio remote stream | Switch variant preserving position & test error path | Position preserved, errors recovered | Verified in `stremio_remote_e2e.rs` (21.6s) | `zenkai-ui/tests/stremio_remote_e2e.rs` | High | Linux | **PASS** |

---

## D. GPU & Anime4K

| Test ID | Scenario | Preconditions | Procedure | Expected Result | Actual Result | Evidence | Severity | Environment | Status |
|---|---|---|---|---|---|---|---|---|---|
| GPU-001 | WebGPU initialization | AMD RADV Vulkan | Acquire adapter & device (`webgpu-hardware.spec.ts`, `zenkai-gpu`) | Real hardware adapter acquired | Acquired `AMD Radeon Graphics (RADV RENOIR)` (`1002:164c`) | `tests/e2e/webgpu-hardware.spec.ts`, `zenkai-gpu` | Critical | Linux AMD | **PASS** |
| GPU-002 | AMD GPU detection | AMD Ryzen 5 5500U | `getGpuDiagnostics` & `wgpu` enumeration | Correct AMD adapter reported | `03:00.0 Advanced Micro Devices [AMD/ATI] Lucienne` | `tests/e2e/webgpu-hardware.spec.ts` | High | Linux AMD | **PASS** |
| GPU-003 | Intel GPU detection | Intel GPU hardware | Physical hardware run | Physical Intel adapter verified | Only unit-tested via switch synthesis (`gpu.test.ts`); no physical Intel GPU here | `tests/unit/gpu.test.ts` | Medium | N/A | **NOT TESTED** |
| GPU-004 | NVIDIA GPU detection | NVIDIA GPU hardware | Physical hardware run | Physical NVIDIA adapter verified | Only unit-tested via switch synthesis (`gpu.test.ts`); no physical NVIDIA GPU here | `tests/unit/gpu.test.ts` | Medium | N/A | **NOT TESTED** |
| GPU-005 | Anime4K shader init & execution | WebGPU / `wgpu` active | Compile WGSL & execute Anime4K presets | Output frames produced | `anime4kExecutionSuccess: true` (Electron) & `4/4` `zenkai-gpu` tests passed | `tests/e2e/webgpu-hardware.spec.ts`, `zenkai-gpu` | Critical | Linux AMD | **PASS** |
| GPU-006 | Device loss & software fallback | Active WebGPU playback | Teardown WebGPU mid-playback (`device-loss-recovery.spec.ts`) & disable `hwDecode` | Video continues in software (`FFmpegVideoDecoder`) | Video kept playing after WebGPU teardown; `FFmpegVideoDecoder` rendered 48/48 frames | `tests/e2e/device-loss-recovery.spec.ts`, `decoder-benchmark.spec.ts` | Critical | Linux AMD | **PASS** |

---

## E–O. Remaining Domains Summary

| Test ID | Domain | Scenario | Actual Result | Evidence | Severity | Environment | Status |
|---|---|---|---|---|---|---|---|
| CINE-001 | E. CinePlayer | Player controls, subtitles, PiP, resize | PiP toggle & controls verified (`shell.spec.ts`, `subtitles-engine.test.ts`) | `tests/e2e/shell.spec.ts` | High | Linux Xvfb | **PASS** |
| DL-001 | F. Downloads | HTTP/HLS download, resume, cancel, duplicate guard | Verified in `shell.spec.ts`, `hls.test.ts`, `zenkai-media`, and `bridge.rs` | `tests/e2e/shell.spec.ts`, `zenkai-media` | Critical | Linux | **PASS** |
| UPD-001 | G. OTA Updater | Manifest, SHA-256/512, Ed25519, rollback, UI popup | Verified in `ota-updater-lifecycle.spec.ts`, `update-notification.spec.ts`, `updater_acceptance.rs` | `tests/e2e/ota-updater-lifecycle.spec.ts`, `updater_acceptance.rs` | Critical | Linux | **PASS** |
| PERS-001 | H. Persistence | SQLite v5 migrations, Chromium migration, settings | Verified in `sqlite_v5_migration.rs` and `electron_chromium_migration.rs` | `zenkai-core/tests/` | Critical | Linux | **PASS** |
| DESK-001 | I. Discord RPC, Tray & Keys | IPC framing, tray registration, global shortcut | Framed IPC & tray D-Bus unit-tested; live Discord client not running | `zenkai-core` | Medium | Linux | **PASS** (Unit) / **NOT TESTED** (Live Discord) |
| UI-001 | J. UI & Accessibility | Core routes, search modal, dark/light screenshots | 10 workflows passed (`qa-workflows.spec.ts`); `qa/screenshots/` missing for `validate-qa-registry.mjs` | `tests/e2e/qa-workflows.spec.ts` | High | Linux Xvfb | **PASS** (E2E) / **FAIL** (Registry screenshots) |
| PERF-001 | K. Performance | 10s sustained WebGPU (`31.1 FPS`, `15.3 ms` latency) | 10s sustained passed; 30m/2h/6h endurance not run | `tests/e2e/sustained-playback.spec.ts` | Medium | Linux AMD | **PASS** (10s) / **NOT TESTED** (30m–6h) |
| PLAT-001 | L. Cross-Platform | Linux `.deb`/`.tar.gz`/`.AppImage` vs Windows/macOS | Linux packaging verified (24/24); Windows/macOS not runnable on Linux host | `rust/scripts/package_linux.sh` | Critical | Linux / Win / Mac | **PASS** (Linux) / **BLOCKED** (Win/Mac host) |
| SUP-001 | M. Supply Chain | Lockfile policy, zero-mock gate, secret scan | `pnpm install` lockfile check & `verify-zero-mock.mjs` (311 files) passed | `scripts/verify-zero-mock.mjs` | Critical | Linux | **PASS** |
| REG-001 | N. Regression | Permanent regression tests for fixed bugs | Dynamic tracks, WebGPU fallback, GPU lazy init in `bridge.rs` | `tests/unit/`, `rust/` | High | Linux | **PASS** |
| REL-001 | O. Release Gate | Full release certification | Blocked by missing `qa/screenshots/`, missing Windows/macOS runtime verification, and 30m–6h endurance | `docs/qa/RELEASE-ACCEPTANCE.md` | Critical | Multi-platform | **BLOCKED** |
