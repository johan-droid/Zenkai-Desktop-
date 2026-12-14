# Zenkai Desktop — Security Audit Report (ZD-QA Phase 8)

**Date**: 2026-12-14  
**Scope**: Electron main/preload/IPC, Wry WebView/Rust bridge, SSRF/URL validation, secret isolation, dependency audit, and update integrity.

---

## 1. Electron Security Controls
- **Context Isolation & Node Integration**: Verified via `tests/unit/desktop-integration.test.ts` and `tests/e2e/app.spec.ts`. Preload (`src/preload/index.ts`) exposes typed `window.zenkai` namespaces without leaking raw `ipcRenderer` or Node.js APIs (`fs`, `child_process`, `net`).
- **Navigation & Popup Lockdown (`src/main/security.ts`)**: `will-navigate` restricts in-app navigation to `file:`, `data:`, dev origin (when unpackaged), and `ALLOWED_ORIGINS`; external URLs are routed via `openExternalSafe` (allowing only `https:` and `zenkai:`). `setWindowOpenHandler` denies unauthorized popups.
- **Permission Lockdown (`src/main/security.ts`)**: Deny-by-default; only `"notifications"`, `"fullscreen"`, and `"media"` are permitted.
- **CSP (`src/main/security.ts`)**: Enforces `object-src 'none'`, `base-uri 'none'`, and no `'unsafe-eval'`.
- **IPC Validation (`src/shared/ipc-contract.ts`, `src/main/ipc/`)**: Zod schemas validate incoming IPC payloads; verified by `tests/unit/ipc-validation.test.ts` and `tests/unit/desktop-integration.test.ts`.

## 2. Rust & Wry WebView Security Controls
- **WebView Origin & Navigation (`rust/crates/zenkai-ui/src/webview.rs`)**: `with_navigation_handler` restricts navigation to `zenkai-app://localhost/` and `about:blank`; `with_new_window_req_handler` denies popups and opens validated external URLs in the OS browser.
- **SSRF & Path Containment (`rust/crates/zenkai-api`, `rust/crates/zenkai-core`)**: Verified via `security_regression.rs` (3/3 passed) and `zenkai-core` unit tests (`blocks_ssrf_and_unsafe_schemes`, `enforces_path_containment_and_blocks_executables`) blocking private IPv4/IPv6, metadata endpoints, unsafe schemes, redirect hops, and `../` traversal.
- **Secret Isolation (`rust/crates/zenkai-ui/src/bridge.rs`)**: Verified via `bridge_settings_tmdb_and_security_work_without_exposing_secrets` that API keys/keyring secrets are never returned to renderer JavaScript.
- **OTA Update Integrity**: Verified via `updater_acceptance.rs` (Ed25519 manifest signature rejection on tamper/downgrade/wrong-platform/replay/substitution) and `tests/e2e/ota-updater-lifecycle.spec.ts` (SHA-256/SHA-512 mismatch abort + `.part` cleanup).

## 3. Supply-Chain & Secret Scan
- **`pnpm audit --prod`**: `No known vulnerabilities found` (exited 0).
- **`node scripts/verify-zero-mock.mjs`**: `PASS` (311 production source & build files inspected).

## 4. Findings & Verdict
- **Critical / High Open Findings**: **0**
- **Advisory Note**: Release builds of `zenkai-ui` fail closed (`E0080`) unless `ZENKAI_UPDATE_PUBLIC_KEY_B64` (production ceremony key) or `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` (explicit dev opt-in) is provided.
- **Security Gate Verdict**: **PASS**
