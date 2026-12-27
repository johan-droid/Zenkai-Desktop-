# Zenkai Desktop — Rust Backend Migration Final Qualification Report

> [!NOTE]
> **Historical Snapshot:** Pre-PR #17 report captured at `1a4afbe`. For the merged M8-B CI qualification (`905eacce`, 11/11 jobs PASS) and current `main` (`6fbef862`), see [RUST_RC_BASELINE_CHECKLIST.md](RUST_RC_BASELINE_CHECKLIST.md).

- **Candidate Baseline:** `1a4afbe` (`main`, working tree with M0–M9 migration changes, uncommitted per policy)
- **Version:** `1.3.0`
- **Toolchain:** `rustc 1.98.1`, `cargo 1.98.1`, `node v24.22.1`, `pnpm 12.31.0`
- **Final Verdict:** **CONDITIONAL GO** — Core Rust backend migration, typed IPC architecture, security hardening, and headless automated verification are complete; **destructive Electron retirement (M8) is intentionally deferred** until manual GUI, physical GPU, cross-platform WebView, and live OTA qualifications are executed outside the headless session restriction.

---

## 1. Final Architecture

```text
React 19 / TypeScript Frontend (src/renderer/)
        |
        | Typed IPC (src/shared/ipc-contract.ts <-> zenkai-ui::bridge)
        v
zenkai-ui (Library Facade + Thin Binary Entry Point)
  ├── app/          AppConfig, AppCore (single-init & graceful shutdown), updater_host
  ├── runtime/      TaskSupervisor (shutdown watch, active task count, request cancel, timeout)
  ├── platform/     WindowState clamping, OS launcher (Unix reaping), NotificationSink, shortcut spec
  ├── bridge/
  │    ├── mod.rs         Dispatch entrypoint, origin authorization, state coordination
  │    ├── errors.rs      Structured BridgeError / BridgeErrorCode
  │    ├── events.rs      Typed BridgeEvent enum + EventBus
  │    ├── validation.rs  Download dir, API path, external URI, ID, server, redacted log checks
  │    ├── commands/      Typed IpcCommand enum, AuthLevel tiers, extracted api_router.rs
  │    └── tests.rs       Extracted + expanded bridge test suite
  ├── webview.rs    Tao + Wry host, custom zenkai-app:// protocol, window state persistence
  └── novel.rs      Novel HTML/Markdown parser (fuzz-tested)
        |
        +-- zenkai-core   (SQLite v7, targeted download progress/recovery, migration, SSRF,
        |                  validate_external_launch_uri, validate_api_path, redact_secrets,
        |                  Ed25519 updater, OS keyring, Discord RPC, OS hooks)
        +-- zenkai-media  (libmpv engine, SRT/ASS parsers, resumable/HLS downloader + retry/backoff)
        +-- zenkai-gpu    (wgpu probe, Anime4K presets + CNN x2M, policy.rs adaptive fallback)
        +-- zenkai-api    (AniList, TMDB, Movies, Manga, Novel, Stremio, Auth, Social, Shield, resilience.rs)
```

## 2. Electron Functionality Replaced (M1–M7)

- Replaced monolithic `bridge.rs` (4,287 lines) with modular, library-exported `zenkai-ui` crates/modules.
- Added full IPC alias parity for `updater:check`, `updater:start-download`, `updater:install`, `updater:diagnostics`, plus safe external `window:loadWebPortal` and `ipc:cancel`.
- Added origin authorization tiers (`Public`, `Sensitive`, `Privileged`), structured `BridgeErrorCode`, and `correlationId` propagation.
- Wired SQLite-backed `WindowState` persistence with bounds clamping into `webview.rs`.
- Added `NotificationSink` and `QUICK_SUMMON_SHORTCUT` (`CommandOrControl+Shift+Z`) platform abstractions with honest Wayland restriction detection.
- Added targeted download progress updates (eliminating full-table scan per chunk), startup recovery of stale `active`/`queued` downloads to `paused`, `downloads:progress` events, and HTTP retry/backoff.
- Unified external URI validation and secret redaction across `zenkai-core`, `zenkai-api`, and `zenkai-ui`.

## 3. Rust Crates & Responsibilities

- **`zenkai-core`**: Storage (SQLite v7), migrations, security/SSRF/URI/path/redaction primitives, Ed25519 updater, keyring, Discord RPC, OS hooks.
- **`zenkai-api`**: External metadata/streaming/auth/social/extension APIs + `resilience.rs` (retry/backoff, rate-limit classification, error normalization).
- **`zenkai-media`**: `libmpv` dynamic playback engine, SRT/ASS subtitle parsers, resumable HTTP & HLS VOD downloader with retry/backoff and immediate cancel abort.
- **`zenkai-gpu`**: `wgpu` probe, Anime4K presets & CNN x2M pipelines, `policy.rs` capability-based presets and adaptive 1080p+ bypass with CPU fallback.
- **`zenkai-ui`**: Library facade + thin desktop binary hosting `AppCore`, `TaskSupervisor`, typed IPC bridge, Tao/Wry custom protocol, and novel parser.

## 4. Automated Testing Results

### Frontend & Repository Checks
| Check | Result |
|---|---|
| `pnpm typecheck` (`tsc --noEmit`) | **PASS** (0 errors) |
| `pnpm lint` (`eslint .`) | **PASS** (0 warnings/errors) |
| `pnpm release:check` (zero-mock gate) | **PASS** (318 files inspected) |
| `pnpm qa:registry` | **PASS** (37/37 features, 59/59 components, 20/20 gates) |
| `pnpm build` (`electron-vite build`) | **PASS** (built in 1.30s, not launched) |
| `pnpm test` (Vitest unit suite) | **PASS** (55/55 suites, 390/390 tests after updating `version-sync.test.ts` to point to `app/updater_host.rs`) |

### Rust Workspace Checks
| Check | Result |
|---|---|
| `cargo fmt --all --check` | **PASS** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS** (0 errors, 0 warnings) |
| `cargo audit --file rust/Cargo.lock` | **PASS** (0 vulnerabilities; 4 unmaintained warnings: `paste`, `zbus_names`, `zvariant`, `zvariant_derive`) |
| Release trust-anchor guard (no signing key / no dev opt-in) | **PASS** (failed closed with `error[E0080]` on `app::updater_host::UPDATE_TRUST_PRIMARY_KEY`) |
| `zenkai-gpu` Windows cross-target check (`x86_64-pc-windows-gnu`) | **PASS** |
| `zenkai-api` tests | **PASS** (22 unit + 4 provider + 3 security = 29/29) |
| `zenkai-core` tests | **PASS** (45 unit + 4 chromium migration + 2 sqlite v5 + 5 updater = 56/56) |
| `zenkai-gpu` tests | **PASS** (5/5) |
| `zenkai-media` tests | **PASS** (10 unit + 7 live libmpv dynamic track = 17/17) |
| `zenkai-ui` lib/main/IPC tests | **PASS** (18 lib + 2 main + 4 `ipc_contract_integration` = 24/24) |
| `zenkai-ui` `stremio_remote_e2e` | **1 PASS / 1 FAIL** — `real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors` panicked at line 177 (`rendered remote stream frame must contain non-black video pixels`) |

### Blocked — Manual Qualification Required
- Interactive desktop window launch & WebView rendering (Linux X11/Wayland, Windows WebView2, macOS WKWebView).
- Physical AMD / Intel / NVIDIA / Apple Silicon GPU acceleration & presentation timing benchmarks.
- Native system tray, global shortcut (`Ctrl/Cmd+Shift+Z`), DBus sleep/wake events, and native notification popups.
- Live signed OTA update download, install, health check, rollback, and relaunch.
- Full Windows/macOS linking & packaging (CI workflows remain intact in `.github/workflows/rust-ci.yml`).

## 5. Security & Update Architecture Summary

- **IPC Boundary**: Typed command enum + origin authorization check denying untrusted frames all commands + parameter shape checks + structured error codes + request cancellation.
- **External Launchers**: Single unified `zenkai_core::validate_external_launch_uri` (`https`/`mailto` only, SSRF-checked, no shell/control/whitespace chars).
- **API Bridge**: `validate_api_path` blocks literal/encoded traversal, backslashes, control chars, `@`, and embedded URI schemes; method allow-list enforced.
- **Log Redaction**: `redact_secrets` scrubs `Bearer` tokens and secret key/value pairs in `debug:log` and normalized API errors.
- **Updater**: Compile-time fail-closed Ed25519 trust anchor verified; anti-replay state fail-closed on corruption; health-check + automatic rollback preserved.
- **Accepted Legacy Risk**: Hardcoded `"desktop-session-token"` injected into `sessionStorage` in both Electron preload and Rust `webview.rs` (`R-07`) pending upstream web Shield support for ephemeral tokens.

## 6. M8 Electron Retirement Status

**NOT EXECUTED (Conditional Gate).** Because physical desktop rendering, cross-platform WebView behavior, physical GPU enhancement, and live OTA relaunch could not be qualified under the strict headless environment rule, Electron (`src/main/`, `src/preload/`, Electron packages) has been preserved intact as a safe reference/rollback shell.

## 7. Production-Readiness Verdict

**CONDITIONAL GO** — The Rust backend architecture is cleanly modularized, security-hardened, and verified across all executable headless unit, integration, contract, security, audit, and build gates (with 1 live external-stream test failure preserved transparently). Before retiring Electron (M8) or declaring full desktop production readiness:
1. Run manual interactive GUI / WebView / tray / shortcut / power / notification qualification on Linux X11, Linux Wayland, Windows, and macOS.
2. Re-run `stremio_remote_e2e` against a reachable test stream / investigate remote stream seek decoding latency.
3. Run physical GPU qualification on target AMD, Intel, NVIDIA, and Apple Silicon hardware.
4. Execute full signed OTA staging/install/rollback verification in CI or a dedicated test machine.
5. Upgrade `zbus` (and remove `paste` if transitive) in a future maintenance pass to clear the 4 unmaintained `cargo audit` warnings.
