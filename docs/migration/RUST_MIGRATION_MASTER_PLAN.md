# Zenkai Desktop — Rust Backend Migration Master Plan

- **Baseline Commit:** `1a4afbe` (`main`, `origin/main`)
- **Workspace Version:** `1.3.0` (`package.json`, `rust/Cargo.toml`)
- **Toolchain:** `rustc 1.98.1`, `cargo 1.98.1`, `node v24.22.1`, `pnpm 12.31.0`
- **Installed Rust Targets:** `x86_64-unknown-linux-gnu`, `x86_64-unknown-linux-musl`, `x86_64-pc-windows-gnu`, `x86_64-pc-windows-msvc`, `x86_64-apple-darwin`
- **Environment Constraint:** Strict headless mode — no desktop windows, WebViews, GUI binaries, notifications, or browser sessions launched during automated execution.

---

## 1. Executive Summary

Zenkai Desktop already contains a substantial 5-crate Rust backend (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui` — ~35K LOC including tests and WGSL presets) alongside a legacy Electron shell (`src/main/`, `src/preload/`, ~3.7K LOC excluding renderer) and standalone Node resolvers (`server/`).

The primary architectural problem at `1a4afbe` is **split ownership and a monolithic UI bridge**:
1. `rust/crates/zenkai-ui/src/bridge.rs` is **4,287 lines** combining state storage, updater orchestration, download spawning, directory validation, OS launcher, 35+ untyped string-dispatched IPC handlers, TMDB serialization, `/api/*` routing, and 1,500+ lines of unit tests.
2. `zenkai-ui/src/lib.rs` only exports `pub mod novel;` — the bridge, app core, runtime, and typed IPC contracts cannot be cleanly imported by integration tests or external harnesses.
3. Several Electron runtime services exist in `src/main/` without full parity wiring in Rust:
   - Window state persistence (`load_window_state`/`save_window_state` exist in `zenkai-core`, unused in `webview.rs`).
   - `updater:*` IPC command aliases (only `app:*` exists in `bridge.rs`).
   - `window:loadWebPortal` (no-op in `webview.rs`).
   - Global quick-summon shortcut (`CommandOrControl+Shift+Z`).
   - Native notification service abstraction (`notify:click`).
4. Several security and robustness issues require hardening:
   - `system:openExternal` in `bridge.rs` uses `validate_external_url` (allows `zenkai://` and skips shell-metacharacter/control-character rejection) instead of unified strict external launch validation.
   - `api:fetch` drops `method`, `headers`, and `body` and only blocks literal `..`/`@` rather than URL-encoded traversal, backslashes, and control characters.
   - Detached `tokio::spawn` tasks lack centralized cancellation tokens and graceful shutdown tracking.
   - `bridge.rs` download progress handler scans `st.list_downloads()` on every chunk instead of targeted record lookup/update.
   - Hardcoded `"desktop-session-token"` injected into `sessionStorage` in both Electron preload and Rust `webview.rs` (mirrors upstream web Shield expectation; tracked as accepted legacy risk requiring backend token design).

---

## 2. Target Architecture

```text
React 19 / TypeScript Frontend (src/renderer/)
        |
        | Typed IPC Contract (src/shared/ipc-contract.ts <-> zenkai-ui::bridge)
        v
Rust Desktop Runtime (zenkai-ui: app/, runtime/, bridge/, platform/, services/, webview/)
        |
        +-- zenkai-core   (Storage SQLite v7, Settings, Migration, Security/SSRF, Keyring,
        |                  Updater Ed25519 + anti-replay, OS hooks, Discord RPC, Platform)
        +-- zenkai-media  (libmpv engine, Subtitle parsers, Resumable/HLS downloader)
        +-- zenkai-gpu    (wgpu adapter probe, Anime4K presets + CNN x2M, device-loss recovery)
        +-- zenkai-api    (AniList, TMDB, Movies, Manga, Novel, Stremio, Auth, Social, Shield)
        v
Native Operating System (Linux X11/Wayland, Windows, macOS)
```

---

## 3. Staged Milestone Roadmap

| Stage | Milestone | Focus | Exit Gate |
|---|---|---|---|
| Foundation | **M0** | Repository Discovery & Baseline Docs | All 5 migration docs created against `1a4afbe` |
| Foundation | **M1** | Rust Application Core & Bridge Refactor | Modular `zenkai-ui` (`app/`, `runtime/`, `bridge/`, `services/`, `platform/`), centralized state, cancellation, graceful shutdown, exported via `lib.rs` |
| Foundation | **M2** | Typed Rust IPC & Frontend Contract | Typed command/response enums, structured error codes, validation, authorization matrix, request correlation IDs, `updater:*` & `window:*` parity, TypeScript bridge contract |
| Native Runtime | **M3** | Native Rust Desktop Runtime | Window state persistence, notification abstraction, global shortcut abstraction, dialog/power/tray/single-instance/deep-link lifecycle, platform capability guards |
| Product Backend | **M4** | Media & Download Backend | Rust-owned media/download state machines, startup recovery of interrupted downloads, targeted DB updates, progress events, retry/backoff, mock headless tests |
| Product Backend | **M5** | GPU & Vision Engine | Capability-based presets, adaptive resolution policy, unified GPU diagnostics, structured timing breakdown, mock/headless fallback & recovery verification |
| Product Backend | **M6** | API, Auth & Data Layer | Strict `api:fetch` routing, centralized retry/backoff/error normalization, secret-safe logging, SQLite migration/backup/integrity fixture tests |
| Production Hardening | **M7** | Security & Update Infrastructure | Unified URI validation, path containment & symlink hardening, log redaction, updater trust-anchor & rollback tests, `cargo audit` report |
| Final Transition | **M8** | Electron Retirement (Conditional) | **Do not execute destructive removal unless M0–M7 exit criteria and platform qualification requirements are satisfied.** |
| Final Transition | **M9** | Final Headless Qualification | Full headless check matrix (`fmt`, `clippy`, `test`, frontend checks, cross-target checks, packaging validation without launch) + final GO / CONDITIONAL GO / NO-GO report |

---

## 4. Non-Negotiable Rules

1. **Do not remove Electron before M8** — and in M8, clearly separate code readiness from physical GUI qualification (which is blocked by the user's headless environment rule).
2. **Never launch any GUI binary, Electron, Tao, Wry, or browser.**
3. **Never silently ignore failing, skipped, or blocked tests.** Every unavailable/GUI test is labeled **BLOCKED — MANUAL QUALIFICATION REQUIRED**.
4. **Preserve all user data, SQLite schemas, and existing Git history.** No unauthorized commits, pushes, tags, or releases.
5. **Never weaken Ed25519 signature verification, SSRF filters, or Electron/WebView security boundaries.**
