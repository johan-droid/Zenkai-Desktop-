# TypeScript, IPC Contract, Preload & Build Integrity Report

**Branch:** `integration/web-upstream-202612`  
**Scope:** Agent 1 — TypeScript contracts, Electron preload bridge, Updater UI, and Vite/Electron build verification

---

## 1. Changes Implemented

1. **`src/shared/ipc-contract.ts`**
   - Added `selfUpdateReason?: string | null;` to `IpcEvents["updater:status"]` so it matches `UpdateDiagnostics`, `IpcContract["app:checkUpdate"]`, `IpcContract["updater:check"]`, and the Rust bridge (`rust/crates/zenkai-ui/src/bridge.rs`).
   - Removed the 18 unimplemented `IpcContract` stub channels (`profile:get` through `user:sync`) that had no `ipcMain.handle` implementations and no renderer callers.
   - Removed the misplaced/corrupted `IpcEvents` entries (`library:sync:complete`, `progress:sync:complete`, and the 11 RPC function signatures `search:anime` through `genres:get`), restoring `IpcEvents` to valid event payload mappings (`playback:pause`, `notify:click`, `auth:callback`, `updater:status`).

2. **`src/preload/index.ts`**
   - Removed the broken `login`, `logout`, and `me` bridge stubs (which targeted non-existent `auth:*` handlers and failed to invoke the curried `call(...)()` helper).
   - Restored the `DOMContentLoaded` listener block (`#mobileAppBanner` cleanup, `playback:pause` `<video>` pause handler, and global `HTMLMediaElement` `play` / `pause` / `ended` -> `ipcRenderer.send("playback:state", { isPlaying })` forwarding required by `src/main/ipc/playback.ipc.ts` and Active Playback Protection).

3. **`src/renderer/src/env.d.ts`**
   - Removed the dead `window.zenkai.vision` declaration block (19 `IpcContract["vision:*"]` / `IpcEvents["vision:*"]` lookups that had no definitions in `src/shared/ipc-contract.ts`, no preload bindings, and no callers in `src/` or `tests/`).

4. **`src/renderer/src/components/UpdatePrompt.tsx`**
   - Removed redundant `as string | undefined` casts on `selfUpdateReason` at lines 78 and 122 now that `IpcEvents["updater:status"]` includes `selfUpdateReason?: string | null`.
   - Preserved explicit `null` handling (`res.selfUpdateReason !== undefined ? res.selfUpdateReason : prev.selfUpdateReason`) and clean fallback rendering (`status.manualUpgradeHint || status.selfUpdateReason || ...`).

5. **`src/renderer/src/components/DesktopSettingsCard.tsx`**
   - Updated the manual-upgrade notice (`selfUpdateSupported === false` on either `updaterStatus` or `updateDiag`) to label all `installKind` values accurately: `'deb'` -> `.deb package`, `'appimage'` -> `AppImage`, `'portable'` -> `Portable archive` (previously `'portable'` fell through to `'AppImage'`), with fallback to `'this package'`.
   - Surfaced `manualUpgradeHint` and `selfUpdateReason` from either `updaterStatus` or `updateDiag`.

6. **`tests/unit/update-prompt-contract.test.ts`**
   - Added unit and compile-time type tests verifying `IpcEvents["updater:status"]` alignment with `updater:check` / `app:checkUpdate` / `UpdateDiagnostics`, all updater lifecycle states (`idle` through `restarting` and `error`), nullable `selfUpdateReason`/`manualUpgradeHint`, and preload exports without dead auth stubs.

---

## 2. Verification Results

All checks below were executed after the final edit:

| Check | Command | Result |
|---|---|---|
| TypeScript check | `pnpm exec tsc --noEmit` | **PASS** (exit code 0, 0 errors) |
| ESLint (JS/MJS) | `pnpm lint` (`eslint .`) | **PASS** (exit code 0) |
| Targeted unit tests | `npx vitest run tests/unit/update-prompt-contract.test.ts tests/unit/update-notice.test.ts tests/unit/desktop-integration.test.ts tests/unit/updater.test.ts` | **PASS** (4 test files, 46 tests passed) |
| Full unit suite | `pnpm test` (`vitest run`) | **PASS** (47 test files, 340 tests passed) |
| Production build | `pnpm build` (`electron-vite build`) | **PASS** (main `145.82 kB`, preload `2.80 kB`, renderer `2806 modules transformed`) |
| QA registry gate | `pnpm qa:registry` | **PASS** (37/37 features, 59/59 components, 20/20 gates) |
| Zero-mock gate | `pnpm release:check` | **PASS** (516 files inspected, 0 mocks) |

> Note: `eslint.config.mjs` scopes ESLint to `**/*.{js,mjs,cjs}` only (due to TypeScript `7.0.2`); TypeScript validation is enforced by `pnpm exec tsc --noEmit`.
