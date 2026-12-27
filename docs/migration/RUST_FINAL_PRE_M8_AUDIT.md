# Zenkai Desktop — M7.8 Final Native Backend & Production Integration Audit (Updated for M7.9A)

- **Baseline SHA:** `1a4afbe` + uncommitted M0–M7.9A working tree
- **Execution Mode:** Strictly headless (`env -u DBUS_SESSION_BUS_ADDRESS`, `ZENKAI_MPV_AO=null`). No desktop app, Electron, WebView, browser, tray icon, notification, dialog, or real global hotkey was activated.
- **Electron Status:** **Preserved intact** (nothing removed).
- **M7.8 Final Decision:** **NO-GO — material native integration or architectural gaps remain**
- **M7.9A Remediation Outcome:** **PASS** for the three targeted correctness blockers (kernel `flock` single-instance locking, honest Windows shortcut unsupported status with zero unsafe FFI, and active-backend notification capability reporting). Broader M8 retirement remains held back pending M7.9B–M7.9E.

> [!NOTE]
> **M7.9A fixed all three critical correctness defects** without expanding migration scope:
> 1. **Unix single-instance locking (`os_hooks.rs`):** Replaced PID-file `create_new`/unlink + `kill(pid, 0)` with safe stdlib `std::fs::File::try_lock()` (`flock(LOCK_EX | LOCK_NB)`) on a persistent non-unlinked `.lock` inode, plus explicit `f.unlock()` before drop (eliminates TOCTOU unlink race, PID-reuse false positives, and concurrent `fork()`-window lock retention). Zero `unsafe` code on Unix.
> 2. **Global shortcuts (`shortcuts.rs`):** Removed the incomplete `Send + Sync` Win32 `RegisterHotKey(0, ...)` / `UnregisterHotKey(0, ...)` FFI stub (zero `unsafe` code in `shortcuts.rs`). `global_shortcut_supported()` and `PlatformShortcutBackend` now honestly return unsupported on **all** platforms until a thread-pinned message-pump + `WM_HOTKEY` callback + safe shutdown lifecycle is built.
> 3. **Notification capability reporting (`os_hooks.rs`, `app/mod.rs`, `bridge/mod.rs`):** `detect_native_platform_capabilities()` defaults `notifications_implemented: false`; `AppConfig.enable_native_notifications` explicitly selects `NativeNotificationSink` vs `NoopNotificationSink` (default `false`); `gpu:getDiagnostics` overrides `nativePlatformCapabilities.notifications_implemented` from the **active** sink (`notificationStatus`).

---

## 1. Native Implementation Classification (Strict A / B / C / D)

Legend:
- **A** — Native implementation exists **and** is wired into production.
- **B** — Native implementation exists **but is NOT wired** into production.
- **C** — Abstraction / mock / data-model implementation only.
- **D** — Unsupported or not implemented.

| Feature / Platform | Class | Native API Used | Source File & Function | Production Call Site | Ownership & Cleanup | Error / Unsupported Behavior | Headless Verification |
|---|---|---|---|---|---|---|---|
| **Global Shortcuts — Windows Win32** | **D** | None (incomplete FFI removed in M7.9A) | `zenkai-ui/src/platform/shortcuts.rs::PlatformShortcutBackend` | `webview.rs:563` (logs probe only) | Zero `unsafe` code; pure `shortcut_to_win32_vk_mods` helper retained | Honest `Err(ShortcutError::UnsupportedSession)` until dedicated `WM_HOTKEY` message-pump + callback exists | **PASS** (mapping + honest unsupported unit test run unconditionally) |
| **Global Shortcuts — Linux X11** | **D** | None (`libX11` `XGrabKey` not linked) | `shortcuts.rs::global_shortcut_supported` / `PlatformShortcutBackend` | `webview.rs:563` (logs probe only) | N/A | Honest `Err(ShortcutError::UnsupportedSession)` | Unit test verifies honest failure + X11 keysym mapping |
| **Global Shortcuts — Linux Wayland** | **D** | None (`org.freedesktop.portal.GlobalShortcuts` not linked) | `shortcuts.rs::global_shortcut_supported` | `webview.rs:563` (logs probe only) | N/A | Honest `Err(ShortcutError::UnsupportedSession)` | Unit test verifies honest failure |
| **Global Shortcuts — macOS** | **D** | None (Carbon/CGEventTap not linked) | `shortcuts.rs::global_shortcut_supported` | `webview.rs:563` (logs probe only) | N/A | Honest `Err(ShortcutError::UnsupportedSession)` | Unit test verifies honest failure |
| **Tray — Linux** | **A** | `zbus` D-Bus `org.kde.StatusNotifierItem` + `com.canonical.dbusmenu` | `zenkai-core/src/os_hooks.rs::start_linux_tray_guarded` | `webview.rs:631` | `TrayGuard` oneshot sender stopped in `cleanup_on_exit` | Returns `None` if no `DBUS_SESSION_BUS_ADDRESS` or registration times out (2s) | `TrayBackend` trait in `lifecycle.rs` is **C** (mock-only); live D-Bus test skipped via `env -u DBUS_SESSION_BUS_ADDRESS` |
| **Tray — Windows** | **D** | None (`Shell_NotifyIconW` absent) | `os_hooks.rs::detect_native_platform_capabilities` | None | N/A | Reports `tray_implemented: false` | **NOT IMPLEMENTED** |
| **Tray — macOS** | **D** | None (`NSStatusItem` absent) | `os_hooks.rs::detect_native_platform_capabilities` | None | N/A | Reports `tray_implemented: false` | **NOT IMPLEMENTED** |
| **Single-Instance — Unix (Linux/macOS)** | **A** | stdlib `File::try_lock()` / `unlock()` (`flock(LOCK_EX \| LOCK_NB)`), `UnixListener`/`UnixStream` | `os_hooks.rs::{acquire_single_instance_lock, start_single_instance_listener, try_forward_to_running_instance}` | `main.rs:368`, `webview.rs:645` | `SingleInstanceGuard::release` removes `.sock`, explicitly calls `f.unlock()`, drops `File` (persistent `.lock` inode never unlinked) | Returns `None` on `WouldBlock`; immune to TOCTOU, PID reuse, and `SIGKILL` crashes | **PASS** (5/5 tests: stale/reused PID text, 8-thread race, 10 acquire/release cycles, `flock -x -o` `SIGKILL` recovery, isolated socket) |
| **Single-Instance — Windows** | **A (lock) / D (forwarding)** | `kernel32` `CreateMutexW("Local\\ZenkaiDesktopSingleInstance", 0, ...)`, `GetLastError`, `CloseHandle` | `os_hooks.rs::acquire_single_instance_lock`, `try_forward_to_running_instance` | `webview.rs:645` (forwarding stub returns `false` on non-Unix) | `SingleInstanceGuard::release` closes mutex handle and zeroes it | Duplicate returns `None` on `ERROR_ALREADY_EXISTS (183)` | **BLOCKED — missing toolchain**; `detect_native_platform_capabilities` still reports `single_instance_implemented: false` |
| **Single-Instance — macOS `open-url`** | **D** | None (AppleEvent `open-url` absent) | — | None | N/A | Only Unix socket + lock exist | **NOT IMPLEMENTED** |
| **Power Events — Linux** | **A** | `dbus-monitor --system` (`PrepareForSleep`) | `os_hooks.rs::start_power_pause_listener_guarded` + `lifecycle.rs::PowerEventDeduper` | `webview.rs:662-671`, `993` | `PowerPauseGuard::shutdown` / `Drop` kills & reaps child | Returns `None` if spawn fails; wake does not auto-resume | **PASS** (`power_pause_guard_terminates_and_reaps_child_process`, deduper test) |
| **Power Events — Windows / macOS** | **D** | None (`WM_POWERBROADCAST` / `IOKit` absent) | `os_hooks.rs::detect_native_platform_capabilities` | None | N/A | Reports `power_events_implemented: false` | **NOT IMPLEMENTED** |
| **Native Menus** | **C** | Data model only (`MenuSectionSpec`, `route_menu_action`) | `os_hooks.rs::{build_default_menu_spec, route_menu_action}` | `webview.rs:579-581` (startup log only; no native menu bar created) | N/A | `devtools` denied when `!cfg!(debug_assertions)` | **PASS** (spec + router unit tests) |
| **Notifications** | **B (Emitter) / Accurate Reporting** | Linux D-Bus `org.freedesktop.Notifications`, Windows escaped PowerShell WinRT toast, macOS escaped `osascript` | `notifications.rs::NativeNotificationSink` + `app/mod.rs` (`AppConfig.enable_native_notifications`, default `false`) | `app/mod.rs:62` selects `NoopNotificationSink` by default; `bridge/mod.rs` (`gpu:getDiagnostics`) reports active sink capability | Detached thread per call when explicitly enabled | `detect_native_platform_capabilities()` defaults `notifications_implemented: false`; overridden by active sink capability | **PASS** (`default_app_core_reports_inactive_noop_notification_backend`, `ipc_contract_integration` asserts `false`/`"noop"`) |
| **External URL Launch** | **A** | Linux `xdg-open`, macOS `open`, Windows `shell32::ShellExecuteW` | `zenkai-ui/src/platform/mod.rs::open_with_os_launcher` | `bridge/` (`system:openExternal`, `window:loadWebPortal`) | Unix child reaped on detached waiter thread | Validated via `validate_external_launch_uri` first | **PASS** (validation unit tests; OS launch **BLOCKED — physical**) |
| **Protocol Registration (`zenkai://`)** | **A (Linux) / D (Win/macOS)** | Linux `.desktop` + `xdg-mime` | `os_hooks.rs::register_linux_protocol_handler` | `main.rs:374` | Best-effort; skips ephemeral AppImage mount | No Windows registry / macOS Info.plist runtime wiring | **PASS** (`protocol_exec_path_prefers_appimage_and_skips_ephemeral_mount`) |
| **Shutdown & Resource Ordering** | **A** | `cleanup_on_exit` | `webview.rs:495-538` | `CloseRequested`, `RestartApp`, `Tray::Quit`, `Quit` | Saves clamped `WindowState` → `core.shutdown()` → `shutdown_presence()` → `tray_guard.shutdown()` → `power_guard.shutdown()` → `drop(instance_guard)` → `remove_file(sock)` | Redundant final `remove_file` is harmless after guard drop | **PASS** (`app_core_initializes_once_and_shuts_down_gracefully`) |

---

## 2. FFI & `unsafe` Safety Audit

| Location | Symbol / Block | Assessment |
|---|---|---|
| `zenkai-core/src/os_hooks.rs` (Unix) | `File::try_lock()` / `unlock()` | **FIXED (M7.9A):** `kill(pid, 0)` and PID-file unlink removed completely. **0 `unsafe` blocks on Unix.** |
| `zenkai-core/src/os_hooks.rs:153-160` (Windows) | `CreateMutexW`, `GetLastError`, `CloseHandle` | `initial_owner = 0` (no thread-affine ownership); handle closed on duplicate and zeroed on `release()`/`Drop` (no double-close). Windows compile check **BLOCKED — missing toolchain**. |
| `zenkai-ui/src/platform/shortcuts.rs` | None | **FIXED (M7.9A):** Incomplete `RegisterHotKey(0, ...)` / `UnregisterHotKey(0, ...)` FFI stub removed. **0 `unsafe` blocks.** |
| `zenkai-ui/src/platform/mod.rs:116` | `ShellExecuteW` | Valid NUL-terminated UTF-16 buffers outlive call; return code `<= 32` checked as error. Target pre-validated by `validate_external_launch_uri`. Windows compile check **BLOCKED — missing toolchain**. |
| `zenkai-media/src/mpv.rs:116` | `setlocale(LC_NUMERIC_CAT, c"C".as_ptr())` | Guarded by `std::sync::Once`; static NUL-terminated literal; eliminates concurrent `MpvEngine::open` data race. |
| `zenkai-media/src/mpv.rs:100,139-661` | `libloading`, `libmpv` C-FFI, `Drop` | `MpvEngine` drops `render_ctx` **before** `handle` and nulls both pointers (no double-free / use-after-free). `unsafe impl Send for MpvEngine {}` assumes single-owner access via `Mutex`; verify callers never share raw handles across threads (true today). |
| `zenkai-gpu/src/lib.rs:1741` | `Waker::from_raw` in `pollster_block_on` | Stateless noop vtable; pointer is null and never dereferenced. Sound, though spin/sleep fallback is only safe for short `wgpu` futures. |

---

## 3. Single-Instance Correctness Audit

| Property | Unix (`acquire_single_instance_lock`) | Windows (`CreateMutexW`) |
|---|---|---|
| Atomic acquisition | Yes (`OpenOptions::create_new(true)`) | Yes (kernel named mutex) |
| Concurrent startup (8 threads) | **PASS** (`single_instance_lock_concurrent_threads_allow_only_one_winner`) | Not runnable on Linux |
| Stale PID recovery | Yes — **but TOCTOU defect:** two processes seeing the same stale PID can both call `remove_file(&lock_path)`; the second may unlink the first's freshly-created live lockfile. | Automatic (kernel destroys mutex on process exit/crash) |
| PID reuse | **Defect:** `kill(pid_i32, 0)` can report an unrelated reused PID as alive, causing permanent false-positive startup failure after crash. | Immune (kernel object lifetime) |
| Overflow safety | **Fixed in M7.8:** `is_unix_pid_alive_rejects_zero_and_overflow` passes (`0`, `u32::MAX`). | N/A |
| Crash recovery | Lockfile cleared only on next startup after stale PID check | Automatic |
| Deep-link / focus forwarding | Yes (`UnixStream` → `UnixListener`) | **Missing** (`try_forward_to_running_instance` returns `false` on non-Unix) |

**Recommended pre-M8 fix:** Replace Unix `.lock` PID check with `flock(LOCK_EX | LOCK_NB)` on a persistent non-unlinked lockfile, and add Windows named-pipe forwarding.

---

## 4. HTTP Resilience Inventory (`zenkai-api` — Every `.send()` Site)

Total raw `.send()` sites remaining across `rust/crates/zenkai-api/src/`: **36** (all verified below; every other GET uses `resilience::send_get_resilient`).

| Category | Sites | Retry Layer / Semantics |
|---|---|---|
| **Core helper** | `resilience.rs:226` (`send_get_resilient`) | Single layer, bounded `max_attempts`, bounded `Retry-After` (≤ `max_delay`), explicit `is_timeout()`/`is_connect()`, secret redaction. `get_json_resilient` enforces `.error_for_status()?`. |
| **Wrapped safe GETs** | `anime_stream.rs` (5), `manga.rs` (5), `novel.rs` (5), `home.rs` (3), `schedule.rs` (5), `social.rs` (4), `movies.rs` (3), `auth.rs` (1), `library.rs` (1), `progress.rs` (2), `lib.rs` (7), `extensions.rs` (4) | All route through `send_get_resilient` (2 attempts max; no nested retries). |
| **Custom single-layer retry GETs** | `anime_stream.rs:342` (`proxy_fetch_asset`, 2 attempts, bounded 32 MiB — NOT unbounded streaming), `anime_stream.rs:386` (`forward_zenkai_api_json`, 3 attempts), `movies.rs:361` (`tmdb_get_json`, 2 attempts) | Single layer, bounded, redacts errors. **Minor gap:** these 3 closures do not parse `Retry-After` headers (only `send_get_resilient` does). |
| **Fast-fallback GETs (intentionally 1 attempt)** | `anime_stream.rs:630` (Jikan → falls back to resilient Kitsu), `manga.rs:276` (chapters API → falls back to resilient MangaDex) | Avoids multiplied timeout latency across fallback chains. |
| **Auth / Challenge flow (1 attempt)** | `shield.rs:45` (`GET /api/shield/challenge`), `shield.rs:84` (`POST /api/shield/verify`) | Intentionally unretried to avoid anti-bot churn. |
| **Non-idempotent mutations (NEVER retried)** | `auth.rs:57,78,117` (POST), `schedule.rs:195` (POST), `library.rs:89,114,142` (PUT/DELETE/POST), `progress.rs:153,178,196,224` (PUT/DELETE/POST), `social.rs:224,250,268,330,402,429` (POST/PATCH), `lib.rs:883,909,1039,1054` (POST) | Single attempt only. |
| **AniList GraphQL read-only POST queries** | `lib.rs:356,427,475,793,1104,1166`, `social.rs:429` | Single attempt (POST classified as provider-specific). |
| **Unit tests only** | `lib.rs:1398`, `anime_stream.rs:829` | Local mock server tests. |
| **Live video streaming** | Handled directly by `libmpv` (never retried inside `zenkai-api`). | Safe. |

Note: `cancellation` is supported in `retry_with_policy_and_cancel` (unit-tested); `send_get_resilient` currently relies on per-client HTTP timeouts rather than a `watch::Receiver<bool>` cancellation handle (callers cancel via `TaskSupervisor` dropping the future).

---

## 5. Media & GPU Audit

- **libmpv thread safety & lifecycle:** `setlocale` guarded by `std::sync::Once`; `render_ctx` freed before `handle` in `Drop`; loopback HTTP & unsafe referers rejected; `local_player_e2e.rs` passes deterministically (`0.42s`).
- **GPU metrics honesty (`zenkai-gpu/src/policy.rs`):**
  - `gpu_execution_ms: None` (wgpu timestamp queries not enabled on live path).
  - `presentation_handoff_ms: None` (no compositor presentation feedback).
  - `hardware_verified: false`, `presented_confirmed: false` — never fabricated.
  - `dropped_frames` uses a fixed `41.67ms` (24fps) wall-time threshold (not display refresh rate).
  - `recommend_enhancement_policy` enforces CPU fallback for software/unready/missing adapters and adaptive bypass for `>=1080p` unless manually overridden.

---

## 6. Electron Dependency Retirement Inventory

- **Runtime Electron imports (`from "electron"` / `require("electron")`):**
  - **24** files in `src/main/`, **1** file in `src/preload/index.ts`
  - **1** Playwright spec (`tests/e2e/shell.spec.ts`)
  - **8** legacy check scripts (`scripts/t{3,5,6,7,8,9,10,11}-check.mjs`)
- **Build / Packaging / Updater deps (`package.json`):**
  - `electron@45.3.2` (`devDependencies`), `electron-vite@^6.0.0` (`devDependencies`), `electron-builder@26.18.0` (`devDependencies`), `electron-updater@6.8.11` (`dependencies`)
  - Configs: `electron-builder.yml`, `electron.vite.config.ts`, `scripts/after-sign.mjs`, `scripts/qa/ensure-electron-binary.mjs`
- **Renderer coupling:** **91** `window.zenkai` call sites in `src/renderer/` (already compatible with Rust `init_script` bridge). **1** `ELECTRON_RENDERER_URL` reference in `src/main/window.ts` only.
- **CI workflows referencing Electron:** `.github/workflows/{qa-pr,release,ci,windows-acceptance}.yml` (parallel Rust pipelines already exist in `rust-ci.yml` and `rust-release.yml`).
- **Tests/Scripts referencing `electron-updater` / `ELECTRON_RUN_AS_NODE`:** 17 `tests/e2e/*.spec.ts`, 10 `scripts/*check*.mjs`, 4 Vitest mocks (`updater*.test.ts`, `desktop-integration.test.ts`).

```text
Category                          Status for M8
-----------------------------------------------------------------------
src/main/**, src/preload/**       REQUIRED (current prod app) — keep until M8
electron, electron-vite, builder  REQUIRED (current prod build) — keep until M8
electron-updater                  COMPATIBILITY FALLBACK (Rust Ed25519 updater exists)
src/renderer/ (91 window.zenkai)  REPLACEABLE HOST (works against Rust init_script)
services/update-control/          EXTERNAL NODE MICROSERVICE (keep permanently)
scripts/t*-check.mjs, e2e/*.spec  SAFE TO RETIRE ONLY AFTER Rust manual qualification
```

---

## 7. Verification Matrix (M7.8 Headless Run)

| Check | Status | Details |
|---|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** | Clean |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** | 0 errors, 0 warnings |
| `zenkai-api` | **PASS** | **32/32** (25 unit + 4 provider + 3 security) |
| `zenkai-core` | **PASS** | **60/60** (49 unit incl. 8-thread race & PID overflow + 4 chromium + 2 sqlite_v5 + 5 updater) |
| `zenkai-gpu` | **PASS** | **6/6** |
| `zenkai-media` | **PASS** | **17/17** (10 unit + 7 dynamic_track_regression) |
| `zenkai-ui` (lib + main + `ipc_contract_integration` + `local_player_e2e`) | **PASS** | **37/37** (29 lib + 2 main + 5 integration + 1 local fixture) |
| `stremio_remote_e2e` | **FAIL (Env-Dependent)** | **1/2** (`live_credential_free_cinemeta_movies_and_tv_workflow` PASS; `real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors` FAIL at line `177` in `14.49s` under parallel load — previously passed standalone in `30.46s`) |
| `pnpm typecheck`, `pnpm lint`, `pnpm release:check`, `pnpm qa:registry`, `pnpm build` | **PASS** | Ran in M7.8 (exit `0`; no frontend files changed in M7.9A); 532 files zero-mock; 37/59/20 registry; `pnpm build` succeeded — resulting executable was **not** launched |
| `cargo check --target x86_64-pc-windows-gnu -p zenkai-gpu` | **PASS** | Verified in M7.7 (`19.09s`; crate unchanged in M7.8) |
| `cargo check --target x86_64-pc-windows-gnu -p zenkai-core` / `-p zenkai-ui` | **BLOCKED — missing toolchain** | `ring v0.17.14` requires `x86_64-w64-mingw32-gcc` (not installed) |
| Physical GUI / Tray / Hotkeys / Notifications / GPU / OTA | **BLOCKED — physical/manual qualification** | Prohibited by user environment policy |
| Win/macOS Tray, Power, Menu, Hotkeys, Protocol, Win Forwarding | **NOT IMPLEMENTED** | See §1 table |

## 7B. M7.9A Verification Run

| Check | Status | Details |
|---|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** | Clean |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** | 0 errors, 0 warnings |
| `zenkai-api` | **PASS** | **32/32** (25 unit + 4 provider + 3 security) |
| `zenkai-core` | **PASS** | **62/62** (51 unit incl. 5 kernel `flock` tests + 4 chromium + 2 sqlite_v5 + 5 updater) |
| `zenkai-gpu` | **PASS** | **6/6** |
| `zenkai-media` | **PASS** | **17/17** (10 unit + 7 dynamic_track_regression) |
| `zenkai-ui` | **PASS** | **40/40** (30 lib + 2 main + 5 `ipc_contract_integration` + 1 `local_player_e2e` + 2/2 `stremio_remote_e2e`) |

- **Total Rust tests (M7.9A):** **157 passed / 157 total** (`stremio_remote_e2e` passed `2/2` in `21.86s` here; remains flagged as **environment-dependent** because it previously failed at line `177` under parallel load in `14.49s`–`16.10s`).
- **M7.9A Final Outcome:** **PASS** (all three targeted correctness defects fixed and verified headlessly). M8 remains blocked until required native backends, Windows compilation, and approved manual qualification (M7.9B–M7.9E) are completed.

---

## 8. Final Decision: **NO-GO**

M8 (Electron retirement) is **NO-GO** until the following material gaps are closed:
1. **Wire or remove dead native paths:** Wire `NativeNotificationSink` into `AppCore` (opt-out for headless mode), fix `PlatformShortcutBackend` thread affinity (`HWND`/dedicated thread) and `WM_HOTKEY` pump, and align `detect_native_platform_capabilities()` with real runtime wiring.
2. **Fix Unix single-instance defects:** Replace PID-file unlink recovery with `flock(LOCK_EX | LOCK_NB)` to eliminate TOCTOU and PID-reuse bugs; implement Windows named-pipe deep-link/focus forwarding.
3. **Complete missing native OS hooks:** Linux X11 (`XGrabKey`) / Wayland (`GlobalShortcuts` portal), macOS Carbon/AppKit hotkeys, Windows/macOS tray, power events, native menus, and Windows/macOS protocol registration.
4. **Verify Windows compilation** of `zenkai-core` and `zenkai-ui` on a runner with MinGW or MSVC.
5. **Complete approved manual qualification (M7.9)** across Linux X11/Wayland, Windows, macOS, physical GPUs, and live signed OTA updates.
