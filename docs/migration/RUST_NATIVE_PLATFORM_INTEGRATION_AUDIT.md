# Zenkai Desktop — M7.6 Native Platform Integration & Reliability Audit

> **Superseded in part by M7.7:** See [RUST_NATIVE_BACKEND_COMPLETION_AUDIT.md](RUST_NATIVE_BACKEND_COMPLETION_AUDIT.md) for updated Win32 FFI, `SingleInstanceGuard`, `TrayGuard`, `PowerEventDeduper`, `route_menu_action`, full `zenkai-api` GET resilience rollout, and `local_player_e2e.rs` results.

- **Baseline SHA:** `1a4afbe` + uncommitted M0–M7.6 working tree
- **Environment:** Strictly headless (no desktop executable, Electron, WebView, browser, dialog, shortcut, or notification activated)
- **Final Decision:** **CONDITIONAL — ADDITIONAL IMPLEMENTATION REQUIRED**

*(Why not `READY FOR MANUAL QUALIFICATION` yet? Because Windows/macOS native tray/single-instance/power/menu FFI backends and OS global hotkey grabbers are cleanly abstracted with honest capability reporting, NOT yet linked to Win32/AppKit/X11 native APIs. Do NOT fabricate cross-platform readiness from compilation alone.)*

---

## 1. Implemented Platform Abstractions & Production Integration

| Area | Abstraction / File | Production Integration Status | Honest Platform Coverage |
|---|---|---|---|
| **Native Notifications** | `zenkai-ui/src/platform/notifications.rs` (`NotificationSink`, `NoopNotificationSink`, `NativeNotificationSink`, `sanitize_notification_text`) + `zenkai-core/src/os_hooks.rs` (`send_linux_notification_dbus`, `build_windows_toast_script`, `build_macos_notification_script`) | **PASS WITH LIMITATIONS** — Attached to `AppCore.notifications` (defaults to `NoopNotificationSink` for headless safety); non-blocking dispatch off UI loop; strips control chars, redacts secrets, caps lengths, XML/PS/AppleScript escaping unit-tested. | Linux: D-Bus `org.freedesktop.Notifications` (no daemon test run). Windows: escaped PowerShell WinRT toast. macOS: escaped `osascript`. Physical display **BLOCKED — MANUAL QUALIFICATION REQUIRED**. |
| **Global Shortcuts** | `zenkai-ui/src/platform/shortcuts.rs` (`parse_shortcut`, `ShortcutBackend`, `ShortcutManager`, `MockShortcutBackend`, `PlatformShortcutBackend`) | **PASS WITH LIMITATIONS** — Full parsing, validation, duplicate-modifier rejection, conflict detection, failure recovery, and drop cleanup verified via `MockShortcutBackend`. `PlatformShortcutBackend` fails honestly with `ShortcutError::UnsupportedSession` (no fake `Ok(())`). | Native X11 (`XGrabKey` / portal), Win32 (`RegisterHotKey`), and macOS Carbon/AppKit FFI grabbers are **NOT yet linked**. Wayland restriction detected explicitly. |
| **Tray Integration** | `zenkai-core/src/os_hooks.rs` (`start_linux_tray`) + `zenkai-ui/src/platform/lifecycle.rs` (`map_tray_event`, `TrayAction`) | **PASS WITH LIMITATIONS** — `webview.rs` delegates tray event mapping to `platform::lifecycle::map_tray_event`. | Linux: `org.kde.StatusNotifierItem` + `com.canonical.dbusmenu` implemented. Windows (`Shell_NotifyIcon`) & macOS (`NSStatusItem`): **not implemented**. |
| **Single-Instance & Deep Links** | `zenkai-core/src/os_hooks.rs` + `zenkai-ui/src/platform/lifecycle.rs` (`SingleInstanceBackend`, `IsolatedSingleInstance`) | **PASS WITH LIMITATIONS** — Unix socket listener/forwarder verified in isolated temp fixture with automatic socket cleanup on drop. | Linux/Unix: implemented. Windows named-pipe/mutex & macOS AppleEvent `open-url`: **not implemented**. |
| **Power Integration** | `zenkai-core/src/os_hooks.rs` (`start_power_pause_listener_guarded`) + `zenkai-ui/src/platform/lifecycle.rs` (`should_pause_on_power_event`) | **PASS WITH LIMITATIONS** — `webview.rs` delegates sleep/wake intent to `should_pause_on_power_event`; RAII `PowerPauseGuard` kills & reaps `dbus-monitor` on shutdown (unit-tested). | Linux: `PrepareForSleep` D-Bus implemented. Windows (`WM_POWERBROADCAST`) & macOS (`IOKit`): **not implemented**. |
| **Application Menu** | `zenkai-core/src/os_hooks.rs` (`MenuSectionSpec`, `MenuItemSpec`, `build_default_menu_spec`) | **PASS WITH LIMITATIONS** — Cross-platform model mirrors Electron `menu.ts` and hides DevTools in packaged builds (unit-tested). | Native macOS `NSMenu` rendering: **not yet attached** to Tao/AppKit. |
| **Capability Probe** | `zenkai-core/src/os_hooks.rs` (`NativePlatformCapabilities`, `detect_native_platform_capabilities`) | **PASS** — Returned in `gpu:getDiagnostics` (`nativePlatformCapabilities`) without touching desktop state or claiming unimplemented OS hooks work. | Accurately distinguishes Linux `x11` / `wayland` / `xwayland` / `headless`, Windows, and macOS. |

---

## 2. API Resilience Coverage (`zenkai-api/src/resilience.rs`)

- **New Capabilities:** `RetryPolicy` (`idempotent_get`, `non_idempotent`), `backoff_delay_with_jitter`, `parse_retry_after_secs`, `retry_with_policy_and_cancel` (cooperative cancellation + strict non-idempotent POST guard + single-layer retry rule), `get_json_resilient`, and secret redaction via `zenkai_core::redact_secrets`.
- **Production Request Paths Upgraded:**
  - `anime_stream.rs`: `proxy_fetch_asset`, `forward_zenkai_api_json`
  - `extensions.rs`: `fetch_stremio_manifest`, `browse_stremio_catalog`, `fetch_stremio_meta`, `fetch_stremio_streams`
  - `movies.rs`: `tmdb_get_json` (preserves exact 401/403/429 messages)
- **Intentionally NOT Retried:** All non-idempotent `POST`/`PUT`/`PATCH`/`DELETE` mutations (`auth.rs`, `library.rs`, `progress.rs`, `schedule.rs`, `social.rs`, `shield.rs`), SSRF security rejections, and 4xx client errors.
- **Remaining Direct `reqwest` Read Paths (Future Cleanup):** `anime_stream.rs::{fetch_anime_servers, resolve_anime_stream, fetch_episode_subtitles, fetch_filler_episodes, fetch_kitsu_anime_search}`, `manga.rs`, `novel.rs`, `home.rs`, `schedule.rs` (GETs), `social.rs` (GETs), `lib.rs` (AniList GraphQL queries).
- **Mock-Server Tests:** Local `TcpListener` on `127.0.0.1:0` verified `429` + `Retry-After` retry recovery (3 hits → `200 OK`), `404` non-retry (1 hit), non-idempotent policy no-retry (1 hit), cancellation abort, SSRF block non-retry, and token redaction.

---

## 3. GPU Pipeline Metrics Coverage (`zenkai-gpu/src/policy.rs` + `bridge/mod.rs`)

- **Integrated into Real Pipeline:** `BridgeState` owns a thread-safe `GpuMetricsCollector`.
  - `render_player_frame` measures real CPU wall-clock timings separately for **decode** (`mpv.render_rgba_frame`), **upload** (`timings.upload_ms`), **enhancement** (`timings.shader_ms`), **readback** (`timings.readback_ms`), and **total wall time**.
  - Records **adaptive bypasses** (`adaptive_bypass_count`), **preset changes** (`preset_changes`), and **dropped frames** (`total_wall_ms > 41.67`).
  - Explicitly reports `None` for unavailable measurements (`gpu_execution_ms`, `presentation_handoff_ms`) and `false` for `hardware_verified` and `presented_confirmed` — zero fabricated FPS or latency values.
- **Diagnostics Endpoint:** `gpu:getDiagnostics` returns `enhancementPolicy`, `pipelineMetrics`, and `nativePlatformCapabilities`.

---

## 4. Headless Test Results

| Check | Result |
|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** (0 errors, 0 warnings) |
| `pnpm typecheck` | **PASS** |
| `pnpm lint` | **PASS** |
| `pnpm release:check` | **PASS** (532 files inspected) |
| `pnpm qa:registry` | **PASS** (37/37 features, 59/59 components, 20/20 gates) |
| `pnpm build` | **PASS** (not launched) |
| `zenkai-api` (unit + provider + security) | **PASS** (24 unit + 4 provider + 3 security = **31/31** after fixing mock-server `Content-Length: 11`) |
| `zenkai-core` (unit + migrations + updater) | **PASS** (45 + 4 + 2 + 5 = **56/56**) |
| `zenkai-gpu` (unit + policy + metrics) | **PASS** (**6/6**) |
| `zenkai-media` (unit + live libmpv dynamic tracks) | **PASS** (10 + 7 = **17/17**) |
| `zenkai-ui` (lib + main + `ipc_contract_integration`) | **PASS** (26 lib + 2 main + 5 integration = **33/33** after updating PowerShell XML-escaped assertion) |
| `zenkai-ui` `stremio_remote_e2e` | **1 PASS / 1 FAIL** — `real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors` failed at line `177` under parallel load (`14.99s`); previously **PASSED** standalone (`30.46s`). Classified as environment-dependent external stream buffering race. |

- **Total Rust Tests:** **144 passed / 145 total** (1 env-dependent remote stream test failed under parallel load).
- **Blocked — Manual Qualification Required:** Live desktop window rendering (X11/Wayland/Windows/macOS), OS notification display & click forwarding, physical hotkey grabbing, real tray interaction, DBus/Win32/IOKit power events, physical AMD/Intel/NVIDIA/Apple GPU upscaling & presentation confirmation, and live signed OTA install/rollback/restart.

---

## 5. M8 Readiness Matrix

| Feature | Electron Implementation | Rust Replacement | Production Integration | Headless Tests | Physical Qualification | Migration Risk |
|---|---|---|---|---|---|---|
| Main process & lifecycle | `src/main/index.ts` | `AppCore` + `main.rs` | Integrated | PASS | BLOCKED (Manual) | Low |
| Preload IPC bridge | `src/preload/index.ts` | `webview.rs` + `bridge/` | Integrated | PASS | BLOCKED (Manual) | Low |
| Window bounds & persistence | `src/main/window.ts` | `webview.rs` + `clamp_window_state` | Integrated | PASS | BLOCKED (Manual) | Medium (Wayland) |
| Tray & native menu | `src/main/tray.ts`, `menu.ts` | `os_hooks.rs` + `lifecycle.rs` | Linux tray only; menu model only | PASS | BLOCKED (Manual) | **High** (Win/macOS) |
| Global shortcuts | `src/main/index.ts` | `shortcuts.rs` (`ShortcutManager`) | Abstraction only; OS FFI unlinked | PASS (mock) | BLOCKED (Manual) | **High** (all OS) |
| Native notifications | `src/main/notify.ts` | `notifications.rs` + `os_hooks.rs` | Emitters implemented; `AppCore` uses noop in headless | PASS (mock/escape) | BLOCKED (Manual) | Medium |
| Protocol & single-instance | `src/main/protocol.ts` | `os_hooks.rs` + `lifecycle.rs` | Linux/Unix only | PASS (isolated) | BLOCKED (Manual) | **High** (Win/macOS) |
| Power integration | `src/main/power.ts` | `os_hooks.rs` + `lifecycle.rs` | Linux DBus only | PASS (guard/map) | BLOCKED (Manual) | Medium (Win/macOS) |
| Auto-updater | `src/main/updater.ts` | `zenkai-core::updater` + `updater_host` | Integrated | PASS | BLOCKED (Manual) | Medium (Live OTA) |
| Renderer IPC (`api:fetch`, `/__proxy`, `/__player-frame`) | `src/main/api/*` | `webview.rs` + `bridge/` | Integrated | PASS | BLOCKED (Manual) | Low |

---

## 6. Final Decision

**CONDITIONAL — ADDITIONAL IMPLEMENTATION REQUIRED**

Before beginning **M8 Electron retirement**:
1. Link native global shortcut backends (X11/portal, Win32 `RegisterHotKey`, macOS Carbon/AppKit) behind `ShortcutBackend`.
2. Implement Windows (`Shell_NotifyIcon`, named-pipe/mutex, `WM_POWERBROADCAST`) and macOS (`NSStatusItem`, `NSMenu`, AppleEvent `open-url`, `IOKit` power) native hooks.
3. Roll out `zenkai-api::resilience` to the remaining idempotent GET provider paths (`anime_stream.rs`, `manga.rs`, `novel.rs`, `home.rs`, `schedule.rs`, `social.rs`, `lib.rs`).
4. Complete manual interactive qualification on Linux X11/Wayland, Windows, and macOS + physical GPUs + live signed OTA update.

All changes remain uncommitted and unpushed; Electron has **not** been removed.
