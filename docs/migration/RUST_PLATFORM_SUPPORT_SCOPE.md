# Zenkai Desktop — Platform Support Scope & M8 Exit Gate (M7.9B)

- **Effective Milestone:** M7.9B (authoritative platform-support matrix)
- **Baseline SHA:** `6fbef862` (`main`, doc advance over M8-B CI baseline `905eacce`; originally established at `1a4afbe`)
- **Electron Status:** Preserved intact (do NOT retire until Tier 1/2 Essential & Important gates pass qualification)

> [!IMPORTANT]
> **Architectural Rule:** Electron retirement depends on **Essential** capabilities and explicitly promised **Important** features on supported release targets — **NOT** on reproducing every optional Electron convenience API. This file is the **single authoritative platform-support matrix** for Zenkai 2.

---

## 1. Supported Operating System Tiers

| Tier | Platform | Release Scope | Notes |
|---|---|---|---|
| **Tier 1 (Primary)** | **Linux** (Pop!_OS / Ubuntu 24.04+, `libc6 >= 2.39`, X11 & Wayland) | Full desktop target | Primary development and release qualification target (CI `52101579511`: 171/171 PASS). Physical M8-C pending. Wayland global shortcuts remain explicitly unsupported without XDG portal. |
| **Tier 2 (Preview)** | **Windows 10/11** (`x86_64-pc-windows-msvc`) | Preview target | CI `52101579511`: 162/162 PASS & portable ZIP smoke check PASS. Missing `CreateMutexW` unit tests, URI handler, named-pipe deep-link forwarding, tray, power events, and `.rc` embedding. |
| **Deferred** | **macOS** (`arm64`) | **Explicitly deferred** | CI `52101579511`: 169/169 PASS (opt-in `include_macos: false` in `rust-release.yml`). AppKit/Carbon/AppleEvent integrations remain deferred until Apple hardware & signing are available. |

---

## 2. Feature Classification & Tiered Support Matrix

### Essential (MUST work & be qualified before M8)

| Feature | Linux (Tier 1) | Windows (Tier 2) | macOS (Deferred) | Production Owner |
|---|---|---|---|---|
| App lifecycle & graceful shutdown | Integrated (`AppCore` + `cleanup_on_exit`) | Integrated (needs Windows build/QA) | Deferred | `zenkai-ui/src/app/mod.rs`, `webview.rs` |
| Typed IPC & origin authorization | Integrated & verified | Integrated (same contract) | Deferred | `zenkai-ui/src/bridge/`, `src/shared/ipc-contract.ts` |
| Media playback (`libmpv`) & local fixture | Integrated (`local_player_e2e` PASS) | Needs Windows `libmpv-2.dll` QA | Deferred | `zenkai-media/src/mpv.rs` |
| Download manager, retry & crash recovery | Integrated & verified | Integrated (same core) | Deferred | `zenkai-media/src/downloader.rs`, `zenkai-core::storage` |
| Security (SSRF, API path, URI, redaction) | Integrated & verified | Integrated (`ShellExecuteW` needs Win QA) | Deferred | `zenkai-core/src/security.rs`, `zenkai-ui/src/platform/mod.rs` |
| SQLite storage, migrations & keyring | Integrated (`65/65` `zenkai-core` PASS; Rust desktop falls back to ephemeral in-memory map if keyring unavailable) | Needs Windows keyring QA | Deferred | `zenkai-core/src/storage.rs`, `keyring_store.rs` |
| Ed25519 signed auto-updater & rollback | Integrated (`updater_acceptance` PASS) | Needs Windows `.zip`/NSIS QA | Deferred | `zenkai-core/src/updater.rs`, `app/updater_host.rs` |
| GPU enhancement policy & safe CPU fallback | Integrated (honest metrics; GPU QA pending) | `zenkai-gpu` cross-check PASS; Win GPU QA pending | Deferred | `zenkai-gpu/src/policy.rs` |
| API resilience (`send_get_resilient`) | Integrated (`32/32` `zenkai-api` PASS) | Same crate | Deferred | `zenkai-api/src/resilience.rs` |

### Important (Required on Tier 1; scoped for Tier 2)

| Feature | Linux (Tier 1) | Windows (Tier 2) | macOS (Deferred) | Notes |
|---|---|---|---|---|
| Single-instance lock (`SingleInstanceGuard`) | **Implemented** (kernel `flock`, 0 `unsafe`, 6 tests PASS incl. full acquire/listen/forward/release/reacquire + `SIGKILL`) | **Lock implemented** (`CreateMutexW(..., 0, ...)`; needs Win compile & QA) | Deferred | Persistent `.lock` inode never unlinked; explicit `unlock()` on release. |
| Single-instance focus / deep-link forwarding | **Implemented** (`UnixListener`/`UnixStream`) | **NOT IMPLEMENTED** (named-pipe forwarding needed if Tier 2 deep links promised) | Deferred | `try_forward_to_running_instance` returns `false` on non-Unix. |
| `zenkai://` protocol registration | **Implemented** (`.desktop` + `xdg-mime`) | **NOT IMPLEMENTED** (installer / registry) | Deferred | Typically handled by installer on Windows. |
| System tray | **Implemented** (`start_linux_tray_guarded` + `TrayGuard`, manual QA pending) | **NOT IMPLEMENTED** (`Shell_NotifyIconW`) | Deferred | Optional fallback: close-to-exit if Win tray deferred. |
| Desktop notifications | **Implemented, opt-in** (`ZENKAI_ENABLE_NATIVE_NOTIFICATIONS=1`; default `NoopNotificationSink` honestly reported) | **Implemented, opt-in** (escaped PowerShell WinRT; manual QA pending) | Deferred | Diagnostics (`gpu:getDiagnostics`) report active backend truthfully. |
| Power-event sleep pause | **Implemented** (`dbus-monitor` + `PowerPauseGuard` + `PowerEventDeduper`) | **NOT IMPLEMENTED** (`WM_POWERBROADCAST`) | Deferred | Wake intentionally does not auto-resume playback. |

### Optional (May stay explicitly disabled without blocking M8)

| Feature | Current Status | Policy |
|---|---|---|
| Global shortcuts (`Ctrl/Cmd+Shift+Z`) | **Explicitly unsupported** (`ShortcutError::UnsupportedSession`, 0 `unsafe` in `shortcuts.rs`) | Do **not** add fragile FFI unless global hotkey is explicitly promoted to Important. Wayland restricts arbitrary global grabs. |
| Native application menu bar (`NSMenu` / GTK) | Spec & `route_menu_action` model only (blocks packaged DevTools) | Optional on Linux/Windows (React UI exposes all navigation & settings). Only required when macOS is un-deferred. |
| Discord Rich Presence | Integrated (`zenkai-core::discord_rpc`) | Optional enhancement; fails gracefully when Discord socket absent. |

---

## 3. React-Without-Electron IPC Compatibility Proof

Scanned all of `src/renderer/src/`:
- **`window.electron` / `ipcRenderer` / `require(` / `ELECTRON_`:** **0 matches**.
- **Only Electron-aware line in entire renderer:** `src/renderer/src/lib/shield.ts:42` checks `typeof process !== 'undefined' && (Boolean(process.versions?.electron) || process.env?.NODE_ENV === 'test')`, and **already checks `!!window.zenkai` first** (line 37).
- **100% method match** between React `window.zenkai.*` call sites and `rust/crates/zenkai-ui/src/webview.rs::build_init_script`:
  - `settings.{get, set, pickDownloadDir}` — MATCH
  - `downloads.{start, resolve, list, remove, pause, resume, retry, storage, onProgress}` — MATCH
  - `rpc.{set, clear}` — MATCH
  - `app.{version, checkUpdate, startUpdateDownload, installUpdate, diagnostics, openFile, loadWebPortal, onStatus, flags.disableStartupUpdateCheck}` — MATCH
  - `ipc.cancel`, `gpu.getDiagnostics`, `system.openExternal` — MATCH
  - `tmdb.{status, setCredentials, clearCredentials}` — MATCH
  - `player.{load, play, pause, close, seek, setMuted, setVolume, setFullscreen, setSpeed, setUpscale, renderFrame, addSubtitle, selectTrack, state, onState}` — MATCH
  - `onPlaybackPause`, `onNotifyClick`, `onAuthCallback` — MATCH

---

## 4. Next Steps (M7.9C → M7.9E)

- **M7.9C — Cross-platform compilation (Done locally — CONDITIONAL):** Linux debug/release workspace checks, trust-anchor fail-closed check, `tests/unit/rust-ipc-contract.test.ts` (5/5), and frontend gates all **PASS**. Local Windows compilation of `zenkai-core`/`api`/`media`/`ui` remains **BLOCKED — missing toolchain**; existing `.github/workflows/rust-ci.yml` `windows-acceptance` (`windows-latest` MSVC) job must run on CI before declaring Windows compiled. See [RUST_CROSS_PLATFORM_QUALIFICATION.md](RUST_CROSS_PLATFORM_QUALIFICATION.md).
- **M7.9D — Final parity review:** Decide whether Windows named-pipe forwarding, `Shell_NotifyIconW`, and `WM_POWERBROADCAST` are required before M8 or formally scoped as post-M8 enhancements.
- **M7.9E — Manual qualification (requires explicit user approval):** Test Linux X11/Wayland GUI, tray, notifications (with `ZENKAI_ENABLE_NATIVE_NOTIFICATIONS=1`), sleep pause, libmpv/GPU playback, and signed OTA update flow.
