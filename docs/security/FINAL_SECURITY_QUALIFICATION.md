# Final Security Qualification Report — Zenkai Desktop (Draft — Pre-Phase 3/5 Signoff)

**Status:** DRAFT (Phase 2 Security & Privacy remediation applied; final commit SHA and full-workspace Phase 3/5 re-scan pending integration of peer agent fixes in `bridge.rs`, `webview.rs`, `zenkai-api`, `protocol.ts`, and `ipc-contract.ts`).

---

## 1. Scope of Phase 2 Security Remediations (Agent 5 Owned Files)

| Control Area | Vulnerability Addressed | Fix Applied | File(s) |
|---|---|---|---|
| **Rust Local File Launch Containment** | `validate_open_path` only blocked 9 extensions and did not block Unix `+x` regular files or `//` network paths | Aligned `BLOCKED_EXECUTABLE_EXTS` with Electron's list (52 extensions incl. `.desktop`), blocked `.app` bundles even as dirs, blocked `//` & `\0`, and blocked POSIX `+x` regular files on Unix | `rust/crates/zenkai-core/src/security.rs` |
| **Deep-Link & URL Log Redaction** | Startup deep-link `zenkai://auth?token=...` logged raw in `src/main/index.ts:50`; `logger.ts` did not redact strings, URL query/fragment params, Bearer headers, or nested objects | Added `redactUrl` & `redactSensitiveString`, updated `sanitizeArg` to recurse and redact URL secrets/Bearer/cookies, and applied `redactUrl(initial)` in `index.ts` | `src/main/logger.ts`, `src/main/index.ts` |
| **Electron Download & Subtitle SSRF** | `downloads:start` legacy URL lacked private/loopback IP/DNS check; `downloadDirect` used `fetch()` with auto-redirect; `subtitles.ts` fell back via `.catch(() => fetch(subUrl))` | Added `src/main/api/ssrf.ts` (`validateExternalUrlSync`, `assertSafeExternalUrl`, `safeFetch` with manual redirect validation); enforced on `downloads:start`, `downloadDirect`, and `downloadSubtitles` (removed unguarded `fetch()` fallback) | `src/main/api/ssrf.ts`, `src/main/ipc/downloads.ipc.ts`, `src/main/downloads/manager.ts`, `src/main/downloads/subtitles.ts` |
| **Electron CORS & Frame Isolation** | `onHeadersReceived` reflected `Access-Control-Allow-Origin` + `Allow-Credentials: true` for *any* initiator (incl. untrusted iframes) and stripped frame headers on all subframes; `isAllowedOrigin` permitted `data:` and prefix-matched `ALLOWED_ORIGINS` | Added `isTrustedCorsInitiator` + `applyCorsHeadersForInitiator` (never pairs `*` with credentials; never overrides CORS for untrusted/null/`data:` initiators), scoped `subFrame` header stripping to app + embed allowlist, removed `data:` from `isAllowedOrigin`/`isAppReferrer`, fixed origin matching | `src/main/security.ts` |
| **Electron IPC Sender & `downloadDir` Guard** | IPC `handle` wrapper did not validate `senderFrame.url`; `settings:set` allowed setting `downloadDir` to system roots | Added `isAllowedOrigin` check on `event.senderFrame.url` in `ipc/index.ts`; added `isSafeDownloadDir` rejection of system/UNC dirs in `settings.ipc.ts` | `src/main/ipc/index.ts`, `src/main/ipc/settings.ipc.ts` |
| **Security Documentation Accuracy** | `UPSTREAM_INTEGRATION_SECURITY.md` contained unverified claims (`playback_gateway`, `zenkai_session` cookie, `redactRequestUrl`) | Reconciled document to reflect verified code paths and explicit gaps | `docs/audit/UPSTREAM_INTEGRATION_SECURITY.md` |

---

## 2. Dependency & License Baseline (Observed in Phase 1/2)
- **`cargo audit --file rust/Cargo.lock`:** 0 known security vulnerabilities across 515 crate dependencies; 4 unmaintained warnings (`paste` 1.0.15 / `RUSTSEC-2024-0436`, `zbus_names` 3.0.0 / `RUSTSEC-2026-0371`, `zvariant` 4.2.0 / `RUSTSEC-2026-0370`, `zvariant_derive` 4.2.0 / `RUSTSEC-2026-0372`).
- **`pnpm audit --prod`:** 1 moderate advisory (`semver >=7.0.0 <7.8.6` via `electron-updater`, `GHSA-rfgr-cjwv-66j6`).
- **`pnpm audit` (incl. devDependencies):** 31 advisories (1 critical `cross-spawn <7.1.0` in `eslint`/`electron-builder` [`GHSA-ghv9-86vm-4v8m`], 24 high, 5 moderate, 1 low).
- **`pnpm licenses list`:** 422 packages across permissive / weak-copyleft licenses (`MIT`, `ISC`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `BlueOak-1.0.0`, `MPL-2.0`, `Python-2.0`, `CC-BY-4.0`, `WTFPL`, `0BSD`); no GPL copyleft packages.

---

## 3. Items Assigned to Peer Agents (Pending Phase 3/5 Verification)
- `rust/crates/zenkai-ui/src/bridge.rs`: Remove `targetPath` override in `app:installUpdate`, route `app:openFile` through `zenkai_core::validate_open_path`, replace Windows `cmd /C start` in `open_with_os_launcher`, harden `api:fetch` normalization (assigned to Agent 4).
- `rust/crates/zenkai-ui/src/webview.rs`: Restrict `/__proxy` MIME/navigation and `proxy_fetch_asset` response size bounds, replace Windows `cmd /C start` in `with_new_window_req_handler` (assigned to Agent 6).
- `rust/crates/zenkai-api/src/{auth,home,library,progress,schedule}.rs` & `src/main/protocol.ts`: Enforce `assert_safe_url` / `safe_http_client`, fix `progress.rs:12` syntax error, fix `auth::logout` `.await`, encode/validate path parameters, prevent raw token return (assigned to Agent 2).
- `src/shared/ipc-contract.ts` & `src/preload/index.ts`: Remove `token` exposure / dead RPC signatures from `IpcEvents` (assigned to Agent 1).

---

## 4. Final Signoff Criteria (Phase 3/5)
Final qualification requires:
1. Clean `cargo check --all-targets` and `cargo test --manifest-path rust/Cargo.toml` across all workspace crates.
2. Clean `pnpm typecheck && pnpm lint && pnpm test && pnpm qa:registry`.
3. Re-running `cargo audit` and `pnpm audit --prod` after any dependency lockfile updates, and recording the final verified commit SHA.
