# Zenkai Desktop — M7.9D IPC Contract Closure & Windows CI Qualification

- **Baseline SHA:** `1a4afbe` + uncommitted M0–M7.9D working tree
- **Execution Mode:** Strictly headless (no desktop app, Electron, WebView, browser, tray, notification, shortcut, or media playback launched)
- **Electron Status:** Preserved intact
- **Final Decision:** **CONDITIONAL — IPC gaps closed; Windows CI has not yet executed against the uncommitted M0–M7.9D working tree**

---

## 1. Closed IPC Compatibility Gaps

### A. Structured IPC Error Propagation (`webview.rs`, `src/shared/ipc-contract.ts`)
- Updated `window.__zenkaiResolve` in `rust/crates/zenkai-ui/src/webview.rs` to preserve:
  - `err.message` (human-readable error message, fallback `"Bridge error"`)
  - `err.code = resp.errorCode || "INTERNAL"` (stable `BridgeErrorCode`)
  - `err.correlationId = resp.correlationId` (when present)
  - `err.cancelled = true` (when `err.code === "CANCELLED"`)
- Added optional `opts.correlationId` forwarding in `invoke(method, params, opts)` without changing default callers.
- Exported `BridgeIpcError` interface in `src/shared/ipc-contract.ts`.
- **Verified:** `tests/unit/rust-ipc-contract.test.ts` actually executes the extracted `window.__zenkaiResolve` function in Node against success, structured error (`UNAUTHORIZED` + `correlationId`), missing `errorCode` (`INTERNAL` fallback), and `CANCELLED` (`cancelled: true`).

### B. Aggregate HTML5 + Native `libmpv` Playback State (`bridge/commands/mod.rs`, `bridge/mod.rs`, `webview.rs`)
- Confirmed HTML5 `<video>` IS actively used in `src/renderer/src/components/CinePlayer.tsx` (lines 2384, 2699) and `src/renderer/src/components/ChatMedia.tsx` (lines 59, 83).
- Added `IpcCommand::PlaybackState` (`"playback:state"`, `AuthLevel::Public`) and separate atomic flags `mpv_playing` and `html5_playing` on `BridgeState` with `set_mpv_playing`, `set_html5_playing`, and `is_any_playback_active` keeping `is_playing` synchronized as `mpv || html5`.
- Updated `pause_active_mpv`, `begin_shutdown` (clears **both** sources), `snapshot_player_state`, `PlayerPlay`, `PlayerPause`, `PlayerClose`, and `UpdaterInstall` (checks aggregate `is_any_playback_active()`).
- Updated `webview.rs::build_init_script` to track playing `<video>` elements in an in-page `Set` (`activeVideos`), prune disconnected elements, handle `play`/`pause`/`ended`/`emptied`/`abort`, clear on `pagehide`/`beforeunload`, and post `playback:state` only when the aggregate boolean flips.
- **Verified:** `ipc_contract_integration::aggregate_playback_state_protects_updater_install` (**PASS**).

### C. `window:loadWebPortal` Contract Reconciliation (`src/renderer/src/env.d.ts`)
- Audited every caller: `src/main/ipc/window.ipc.ts`, `src/preload/index.ts`, `src/shared/ipc-contract.ts`, `src/renderer/src/env.d.ts`, `tests/unit/desktop-integration.test.ts`, and `webview.rs`.
- Reconciled `src/renderer/src/env.d.ts:36` to `loadWebPortal?: () => void | Promise<{ opened: boolean; url: string }>;`, preserving compatibility with both Electron (`IpcContract`: `() => void`) and Rust (`RustIpcContract`: `() => Promise<{ opened: boolean; url: string }>`).
- **Verified:** `desktop-integration.test.ts` (**5/5 PASS**) and `rust-ipc-contract.test.ts` (**7/7 PASS**).

---

## 2. Windows CI Qualification Status (Read-Only Evidence)

- **GitHub CLI (`gh`) status:** Authenticated as `johan-droid` (read-only checks only; **no commit, push, or workflow dispatch performed**).
- **Baseline `1a4afbe` CI Run (`.github/workflows/rust-ci.yml`, run ID `52076012680`):**
  - `Stage 1 — Repository & Electron Validation`: **success**
  - `Stage 2 — Rust Validation, Security & Updater E2E`: **success**
  - `Stage 3 — Windows Native Acceptance` (`windows-latest`, `x86_64-pc-windows-msvc`): **success**
  - `Stage 3 — Linux Native Acceptance & Packaging`: **success**
  - `Stage 3 — macOS Native Acceptance (macos-arm64)`: **success**
  - `Stage 4 — Final Acceptance Aggregator`: **success**
- **Workflow Coverage Verified in `.github/workflows/rust-ci.yml` (`windows-acceptance` lines 290–450):**
  - Checks all 5 crates transitively via `cargo test --workspace --no-fail-fast` and `cargo build --release --target x86_64-pc-windows-msvc -p zenkai-ui`.
  - Verifies `LoadLibrary("libmpv-2.dll")` via `PATH` before tests.
  - Builds portable ZIP and executes `--version`, `--self-check`, `--probe` (`libmpv_available=true`), and `--playback-smoke` with CI `PATH` stripped.
- **Uncommitted M0–M7.9D Working Tree Status:** **NOT RUN on Windows CI** — requires explicit authorization to commit/push (or a branch dispatch). Cannot claim Windows qualification for M0–M7.9D until that run passes:
  ```bash
  # After explicit approval to commit & push to a branch/PR:
  gh workflow run rust-ci.yml --ref <approved-branch>
  ```
- **Local Windows Cross-Compile:** Still **BLOCKED — missing toolchain** (`x86_64-w64-mingw32-gcc` absent on host).

---

## 3. Exact Verification Results (M7.9D)

| Command / Check | Status | Details |
|---|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** | Clean |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** | 0 errors, 0 warnings |
| `env -u DBUS_SESSION_BUS_ADDRESS cargo test -p zenkai-ui --lib --test ipc_contract_integration` | **PASS** | **30/30** lib (`23.66s`) + **6/6** integration (`0.24s`) |
| `pnpm vitest run tests/unit/rust-ipc-contract.test.ts tests/unit/desktop-integration.test.ts` | **PASS** | **7/7** + **5/5** (`12/12`) |
| `pnpm typecheck` | **PASS** | `tsc --noEmit` |
| `pnpm lint` | **PASS** | `eslint .` |
| `pnpm release:check` | **PASS** | 532 files zero-mock |
| `pnpm qa:registry` | **PASS** | 37/37 features, 59/59 components, 20/20 gates |
| `pnpm build` | **PASS** | Built in `876ms`; resulting binary **not** launched |
| Windows CI on uncommitted M0–M7.9D tree | **NOT RUN** | Requires authorized commit/push; baseline `1a4afbe` passed (`52076012680`) |
| Physical Linux/Windows GUI, GPU & OTA qualification | **BLOCKED — physical/manual qualification** | Prohibited by headless policy |

---

## 4. M7.9E Audit Addendum (Concurrency & Strict Contract Typing)

- **Real Concurrency Bug Found & Fixed (`bridge/mod.rs`):** In M7.9D, `set_mpv_playing` and `set_html5_playing` wrote the atomic flag *outside* `is_playing.lock()`, creating a stale-overwrite race window (`mpv=false` preempted before locking could overwrite a concurrent `html5=true` back to `false`). Both methods now store the source atomic **and** recompute `*p = other || playing` inside the same `is_playing` mutex critical section; `is_any_playback_active()` reads under the same lock (falling back to atomics only if poisoned). Updated `bridge/tests.rs` lines 548/560 to use `set_mpv_playing`. Verified by deterministic 500-round 3-thread `Barrier` test (`concurrent_mpv_and_html5_transitions_never_leave_stale_aggregate`, **PASS**).
- **Strict `window:loadWebPortal` Typing (`src/shared/ipc-contract.ts`, `src/renderer/src/env.d.ts`):** Removed the permissive `void | Promise<...>` union from `env.d.ts` (prevents shared React code from calling `.then()` and crashing on Electron's `ipcRenderer.send`). Exported `WebPortalResult = { opened: boolean; url: string }`; `IpcContract` retains `() => void` (Electron fire-and-forget `send`), `RustIpcContract` explicitly uses `Omit<IpcContract, "window:loadWebPortal">` to expose `() => Promise<WebPortalResult>`, and `env.d.ts` uses `IpcContract["window:loadWebPortal"]`.
- **Evidence Classification:**
  - *Verified on current local working tree:* `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `zenkai-ui` lib (**30/30**), `ipc_contract_integration` (**7/7**), `rust-ipc-contract.test.ts` (**7/7**), `desktop-integration.test.ts` (**5/5**), `pnpm typecheck`, `pnpm lint`, `pnpm release:check` (532 files), `pnpm qa:registry` (37/59/20), `pnpm build` (`970ms`, binary not launched).
  - *Verified on baseline commit `1a4afbe`:* All 6 `rust-ci.yml` jobs (run `52076012680`), including `Stage 3 — Windows Native Acceptance` (`windows-latest` MSVC).
  - *Not run:* Windows CI on the uncommitted M0–M7.9E working tree.
  - *Blocked by manual qualification:* Physical Linux/Windows GUI, tray, notifications, GPU upscaling, and live signed OTA updates.

---

## 5. Final Decision: **CONDITIONAL**

All three documented IPC contract gaps are **closed and verified headlessly**, Electron compatibility tests remain green, and baseline `1a4afbe` is green across all 6 CI jobs including Windows MSVC. Final decision is **CONDITIONAL** solely because the uncommitted M0–M7.9D changes have **not yet been executed on Windows CI** and physical Linux qualification (M7.9E) remains pending explicit user approval.
