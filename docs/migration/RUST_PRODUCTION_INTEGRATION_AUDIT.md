# Zenkai Desktop — M7.5 Production Integration Audit

- **Audit Baseline:** `1a4afbe` + uncommitted M0–M7.5 working tree
- **Environment:** Strictly headless (no Electron, Rust binary, WebView, browser, dialog, or notification launched)
- **Verdict:** **CONDITIONAL GO — Do NOT retire Electron yet (M8 NOT READY)**

---

## 1. Integration Audit Summary (Task 1)

Denominator = **13 core architectural components** traced from definition to real production call sites.

| # | Component | Before M7.5 | After M7.5 | Exact Production Call Site(s) |
|---|---|---|---|---|
| 1 | Typed IPC commands (`IpcCommand`) | Implemented & production-integrated | **1. Implemented and production-integrated** | `zenkai-ui/src/bridge/mod.rs::dispatch_bridge_with_origin` |
| 2 | Origin authorization (`dispatch_bridge_with_origin`, `is_trusted_ipc_origin`) | Not integrated (`trusted_origin=true` hardcoded) | **1. Implemented and production-integrated** | `zenkai-ui/src/webview.rs` (`with_ipc_handler` checks `msg.uri()` via `is_trusted_ipc_origin`) |
| 3 | Request cancellation (`TaskSupervisor`, `run_with_cancel_and_timeout`) | Partially integrated (`_cancel_rx` dropped) | **1. Implemented and production-integrated** | `bridge/mod.rs::dispatch_bridge_with_origin` awaits `run_with_cancel_and_timeout(dispatch_typed(...))`; `ipc:cancel` aborts in-flight futures (`IpcCancel` & `UpdaterInstall` exempt) |
| 4 | EventBus & typed `BridgeEvent` | Partially integrated (raw `emit_ui_event` for updater) | **1. Implemented and production-integrated** | All updater, restart, fullscreen, and download-progress emissions call `emit_event(BridgeEvent::...)` in `bridge/mod.rs` |
| 5 | Window-state persistence (`clamp_window_state` + SQLite) | Implemented & production-integrated (headless) | **1. Implemented and production-integrated** *(GUI placement: **5. Blocked by platform qualification**)* | `webview.rs` loads/clamps on window build and saves in `cleanup_on_exit` |
| 6 | Notification abstraction (`NotificationSink`) | Test-only | **3. Partially integrated** *(OS display: **5. Blocked**)* | Owned by `AppCore.notifications` (defaults to `NoopNotificationSink`); no native libnotify/WinRT/UNUserNotificationCenter backend wired yet |
| 7 | Download progress (`update_download_progress`, `downloads:progress`, `onProgress`) | Partially integrated (no frontend listener) | **1. Implemented and production-integrated** | `bridge/mod.rs` → `webview.rs` (`window.zenkai.downloads.onProgress`) → `src/renderer/src/pages/DownloadsPage.tsx` (polling kept as Electron fallback) |
| 8 | Download recovery (`recover_interrupted_downloads`, `get_download`) | Implemented & production-integrated | **1. Implemented and production-integrated** | `bridge/mod.rs::BridgeState::new_with_data_dir_and_supervisor` on startup |
| 9 | Download retry & backoff (`send_get_with_retry`) | Implemented & production-integrated | **1. Implemented and production-integrated** | All 4 HTTP call sites in `zenkai-media/src/downloader.rs` (resumable SSRF/non-SSRF, HLS playlist, HLS segment) |
| 10 | GPU capability policy (`recommend_enhancement_policy`, `GpuPipelineMetrics`) | Test-only | **3. Partially integrated** *(Physical GPU: **5. Blocked**)* | `recommend_enhancement_policy` is called in `bridge/mod.rs::render_player_frame` and `gpu:getDiagnostics` (with `cached_primary_adapter`); `GpuPipelineMetrics` is not yet emitted per frame |
| 11 | API resilience (`retry_with_backoff`, `is_retryable_status`, `normalize_api_error`) | Test-only | **3. Partially integrated** | Wired into `zenkai-api/src/anime_stream.rs` (`proxy_fetch_asset`, `forward_zenkai_api_json`); remaining provider modules (`movies.rs`, `manga.rs`, `novel.rs`, `extensions.rs`, `social.rs`, etc.) still call `reqwest` directly |
| 12 | Security validation (`validate_external_launch_uri`, `validate_api_path`, `redact_secrets`) | Implemented & production-integrated | **1. Implemented and production-integrated** | `bridge/validation.rs`, `webview.rs`, `bridge/mod.rs` (`system:openExternal`, `window:loadWebPortal`, `api:fetch`, `debug:log`), `zenkai-api/src/resilience.rs` |
| 13 | Updater integration (`updater_host`, trust anchor, anti-replay, rollback) | Implemented & production-integrated (headless) | **1. Implemented and production-integrated** *(Live OTA restart: **5. Blocked by platform qualification**)* | `zenkai-ui/src/app/updater_host.rs` shared by `main.rs` and `bridge/mod.rs` |

- **Integration Score (Before M7.5):** **6 / 13 (46.2%)** fully production-integrated.
- **Integration Score (After M7.5):** **10 / 13 (76.9%)** fully production-integrated, **3 / 13 (23.1%)** partially integrated, **0 / 13** unintegrated/test-only.
- **Platform Qualification Status:** Components 5, 6, 10, and 13 carry physical GUI/OS/GPU/OTA qualification gates that remain **BLOCKED — MANUAL QUALIFICATION REQUIRED**.

---

## 2. `AppCore` Lifecycle Verification
- Before M7.5: `AppCore` existed only in `app/mod.rs` and `ipc_contract_integration.rs`.
- After M7.5: `webview.rs::run_webview_app` constructs `AppCore::new(...)`, enforces single-init via `core.mark_initialized()`, shares `core.bridge`, and runs `rt.block_on(core.shutdown())` in `cleanup_on_exit` to drain tracked background tasks and cancel in-flight requests.

---

## 3. Failed Stremio Test Investigation (Task 3)

Test: `stremio_remote_e2e::real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors`

- **Observed Results:**
  - Inside `cargo test --workspace` (Run 1, parallel load): **FAILED** (`22.37s`) at `crates/zenkai-ui/tests/stremio_remote_e2e.rs:177` (`rendered remote stream frame must contain non-black video pixels`).
  - Standalone `timeout 60s env ZENKAI_MPV_AO=null cargo test -p zenkai-ui --test stremio_remote_e2e real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors -- --nocapture`: **PASSED** (`30.46s`, exit code `0`).
  - Inside `cargo test --workspace` (Run 3, parallel load): **FAILED** (`15.36s`) at line `177` with the exact same assertion.
- **Root Cause:** Lines `159-176` seek a live external HTTPS stream (`d0d76533837f-pmw-archive-stremio-addon.baby-beamup.club`) to `2.0s` and poll `render_rgba_frame(320, 180)` for only `20 × 0.2s = 4.0s`. Under concurrent test load or variable remote CDN latency, buffering after seek exceeds 4 seconds and returns black frames.
- **Classification:** **Environment-dependent external stream buffering/timing race** — NOT a migration regression. The test was NOT disabled, skipped, or weakened.

---

## 4. Remaining Integration Gaps & Electron Dependencies

### Confirmed Remaining Gaps (Post-M7.5)
1. **`NotificationSink` native OS emitter:** No libnotify/WinRT/UNUserNotificationCenter backend wired; `AppCore.notifications` currently defaults to `NoopNotificationSink`.
2. **`GpuPipelineMetrics` per-frame telemetry:** Struct exists in `zenkai-gpu/src/policy.rs`, not yet emitted per frame from `render_player_frame`.
3. **Broader `zenkai-api` resilience rollout:** `retry_with_backoff` / `normalize_api_error` are wired in `anime_stream.rs` (`proxy_fetch_asset`, `forward_zenkai_api_json`), not yet across `movies.rs`, `manga.rs`, `novel.rs`, `extensions.rs`, `social.rs`, `auth.rs`, `library.rs`, `progress.rs`.
4. **`api:fetch` write verbs:** Explicitly rejects `POST`/`PUT`/`DELETE` instead of silently downgrading to `GET`. (No frontend `window.zenkai` caller requires mutating `/api/*` via `api:fetch` today; direct Supabase/external HTTPS calls handle mutations.)
5. **Global shortcut actual registration:** `global_shortcut_supported()` is logged on startup, while native X11/Win32/macOS hotkey registration is not yet wired.
6. **Legacy static `"desktop-session-token"` (`R-07`):** Still injected in both Electron preload and Rust `webview.rs` for upstream Shield compatibility.
7. **Windows & macOS OS hooks:** Single-instance, tray, and power listeners remain Linux-only in `zenkai-core/src/os_hooks.rs`.

### Remaining Electron Dependencies (`package.json`)
- `electron` (`45.3.2`)
- `electron-builder` (`26.18.0`)
- `electron-vite` (`^6.0.0`)
- `electron-updater` (`6.8.11`)
- `@xhayper/discord-rpc` (`^1.5.1`)
- Legacy runtime source trees: `src/main/`, `src/preload/`

---

## 5. M8 Electron Retirement Readiness Assessment (Task 6)

| Electron Responsibility | Rust Equivalent | Classification | Justification |
|---|---|---|---|
| Main process lifecycle | `zenkai-ui::app::AppCore` + `main.rs` | **MANUAL QUALIFICATION REQUIRED** | Wired end-to-end and headless-tested; full desktop lifecycle launch blocked. |
| Preload bridge (`window.zenkai`) | `webview.rs::build_init_script` + `bridge/` | **READY (code)** / **MANUAL QUALIFICATION REQUIRED (WebView)** | Every renderer `window.zenkai.*` method maps cleanly; `downloads.onProgress`, `loadWebPortal`, `ipc.cancel`, `updater:*` aliases wired. |
| Window lifecycle & bounds | `webview.rs` + `clamp_window_state` + SQLite | **MANUAL QUALIFICATION REQUIRED** | Code wired; Wayland/X11/Windows/macOS rendering & placement untested visually. |
| Tray and native menu | `os_hooks.rs::start_linux_tray` (no macOS menu bar) | **NOT READY** | Linux-only tray; Windows/macOS tray and macOS application menu unimplemented. |
| Global shortcuts (`Ctrl/Cmd+Shift+Z`) | `platform::QUICK_SUMMON_SHORTCUT` probe only | **NOT READY** | Capability probe integrated; actual hotkey grabber not wired on any OS. |
| Native notifications (`notify:click`) | `platform::NotificationSink` (`NoopNotificationSink`) | **NOT READY** | Abstraction exists on `AppCore`; native OS notification sender not implemented. |
| Protocol handling & single-instance | `os_hooks.rs` + `platform::parse_deep_link` | **NOT READY** (cross-OS) | Linux Unix-socket & desktop handler work; Windows named-pipe/mutex and macOS `open-url` unimplemented. |
| Power integration (sleep/lock pause) | `os_hooks.rs` (`dbus-monitor` guard) | **NOT READY** (cross-OS) | Linux DBus only; Windows/macOS sleep/lock listeners unimplemented. |
| Updater (Ed25519 + anti-replay + rollback) | `zenkai-core::updater` + `app::updater_host` | **MANUAL QUALIFICATION REQUIRED** | Fail-closed trust anchor, anti-replay, archive staging, and rollback unit-tested; live OTA install/relaunch blocked. |
| Renderer communication (`api:fetch`, `/__proxy`, `/__player-frame`) | `webview.rs` custom protocol + `bridge/` | **MANUAL QUALIFICATION REQUIRED** | Security hardening and typed dispatch complete; real WebKitGTK/WebView2/WKWebView behavior unverified interactively. |

**M8 Decision:** **NOT READY** — Do **not** remove Electron until tray/menu, global shortcuts, notifications, Windows/macOS single-instance/power hooks, and physical cross-platform GUI/GPU/OTA qualifications are completed.

---

## 6. M7.5 Verification Results (Task 5)

| Check | Result |
|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** (0 errors, 0 warnings) |
| `cargo test --manifest-path rust/Cargo.toml --workspace --no-fail-fast` | **133 passed, 1 failed** (`zenkai-api` 29/29, `zenkai-core` 56/56, `zenkai-gpu` 5/5, `zenkai-media` 17/17, `zenkai-ui` 26/27 — only `stremio_remote_e2e` failed under parallel load; passed `30.46s` standalone) |
| `pnpm typecheck` | **PASS** |
| `pnpm lint` | **PASS** |
| `pnpm release:check` | **PASS** (532 files inspected) |
| `pnpm qa:registry` | **PASS** (37/37 features, 59/59 components, 20/20 gates) |
| `pnpm build` | **PASS** (not launched) |
| Targeted Vitest (`downloads-page-and-rpc`, `ipc-validation`, `version-sync`) | **PASS** (3/3 suites, 11/11 tests) |

---

## 7. Exact Next Engineering Milestone

**M7.6 — Cross-Platform Native Desktop Parity & Remaining Partial Integrations** (before attempting M8):
1. Implement native OS `NotificationSink` backends (Linux `notify-rust`/`zbus`, Windows toast, macOS `UNUserNotificationCenter`) emitting `BridgeEvent::NotifyClick`.
2. Wire actual global shortcut registration (X11/Win32/macOS) behind `QUICK_SUMMON_SHORTCUT`.
3. Add Windows/macOS tray, single-instance, power-pause listeners, and macOS application menu.
4. Roll out `zenkai-api::resilience` across remaining provider clients and emit per-frame `GpuPipelineMetrics` from `render_player_frame`.
5. Execute approved **manual interactive qualification** on Linux X11/Wayland, Windows, and macOS + physical GPUs + live signed OTA update before authorizing **M8 Electron retirement**.
