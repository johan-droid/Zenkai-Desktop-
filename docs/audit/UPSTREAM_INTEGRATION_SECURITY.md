# Upstream Integration Security Audit — Zenkai Desktop (v1.3.x / integration/web-upstream-202612)

## Executive Summary
This audit documents the **verified** security boundaries, SSRF controls, IPC protections, credential handling, and log-redaction mechanisms in **Zenkai Desktop** across both the Electron main/preload/renderer runtime and the Rust (`zenkai-core`, `zenkai-api`, `zenkai-ui`) workspace.

> **Reconciliation Note:** An earlier draft of this document referenced non-existent symbols (`playback_gateway`, `zenkai_session` HttpOnly cookie, `redactRequestUrl`, and unimplemented IPC channels such as `episode:sources:request` / `library:sync:request`). Those inaccurate claims have been removed and replaced below with the verified implementation details.

---

## Threat Model & Verified Controls

### 1. SSRF (Server-Side Request Forgery)
- **Risk:** HIGH if renderer-supplied or upstream-returned URLs can reach loopback (`127.0.0.1`, `::1`), RFC-1918 private subnets (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local / cloud metadata (`169.254.169.254`, `metadata.google.internal`), or non-HTTP(S) schemes (`file:`, `javascript:`, `data:`).
- **Verified Electron Mitigations:**
  - `src/main/api/ssrf.ts` (`validateExternalUrlSync`, `assertSafeExternalUrl`, `safeFetch`):
    - Rejects non-`http:`/`https:` schemes, embedded URL credentials (`user:pass@`), forbidden internal hostnames (`localhost`, `*.local`, `*.internal`, `169.254.169.254`, `metadata.google.internal`), and private/reserved IPv4 & IPv6 ranges (including IPv4-mapped IPv6 in both dotted and hex `::ffff:7f00:1` forms).
    - Performs DNS resolution (`dns.lookup(..., { all: true })`) and rejects any host resolving to a private/loopback/reserved IP.
    - Follows redirects manually (`redirect: "manual"`, max 5 hops) and re-validates every `Location` target via `assertSafeExternalUrl`.
  - `src/main/api/proxy.ts` (`fetchViaProxy`): requires `https:` and verifies the target hostname against the resolved stream's `allowedHosts`.
  - `src/main/ipc/downloads.ipc.ts` (`downloads:start`): validates legacy `url` and `thumbnail` at the Zod schema boundary (`validateExternalUrlSync`) and via `assertSafeExternalUrl` before queuing.
  - `src/main/downloads/manager.ts` (`downloadDirect`): routes direct HTTP(S) downloads through `safeFetch` (with loopback permitted only for local Vitest non-packaged fixtures when `ZENKAI_ENFORCE_STRICT_SSRF !== "1"`).
  - `src/main/downloads/subtitles.ts` (`downloadSubtitles`): validates external subtitle URLs via `assertSafeExternalUrl` before proxy fetch, never falls back to raw `fetch(subUrl)` on `ProxyProtocolDenied`, and guards any proxy-failure fallback with `safeFetch`.
- **Verified Rust Mitigations:**
  - `rust/crates/zenkai-core/src/security.rs`: `validate_external_url` (`https:` and `zenkai:` only in production), `assert_safe_url` (pre-request DNS resolution check), `build_ssrf_safe_client` (`Policy::none()`), and `send_ssrf_safe_get` (max 5 redirect hops, each validated with `assert_safe_url`).
  - `rust/crates/zenkai-api/src/lib.rs`: `safe_http_client` enforces max 5 redirects and validates each hop with `validate_external_url` (note: DNS resolution on redirect hops is enforced by `send_ssrf_safe_get` in `zenkai-core`, while `safe_http_client` validates URL syntax/IP literals per hop).
  - Modules `zenkai-api/src/{auth,home,library,progress,schedule}.rs` are tracked separately under Agent 2 remediation for full `assert_safe_url` / `safe_http_client` integration.

### 2. Credential Storage & Auth Surface
- **Reality Check:** There is **no** `zenkai_session` HttpOnly cookie mechanism in Zenkai Desktop.
- **Verified Implementation:**
  - **TMDB Credentials (Rust):** Stored in the OS keyring via `rust/crates/zenkai-core/src/keyring_store.rs` (`tmdb_api_key`, `tmdb_bearer_token`), hydrated into Rust runtime state in `zenkai-ui`, and never returned to JavaScript (`tmdb:status` returns `{ configured: boolean }`).
  - **Shield Client Marker:** `src/preload/index.ts` and `rust/crates/zenkai-ui/src/webview.rs` set `sessionStorage.setItem("zenkai_shield_token", "desktop-session-token")` as a non-secret desktop client marker.
  - **Deep Links:** `zenkai://auth?token=...` callbacks are routed by `src/main/protocol.ts` (Electron) and `rust/crates/zenkai-core/src/platform.rs` (Rust) to the `auth:callback` event channel.
  - **Preload / Contract Gap Note:** `src/preload/index.ts` and `src/shared/ipc-contract.ts` expose/type `auth:login`, `auth:logout`, `auth:me` (owned by Agent 1/Agent 2); `src/shared/ipc-contract.ts` currently declares raw `token` in the `"auth:login"` return type, and backend handlers are tracked outside this Electron main/core security scope.

### 3. Log & URL Redaction
- **Reality Check:** There is **no** `redactRequestUrl` symbol in the codebase.
- **Verified Implementation:**
  - `src/main/logger.ts`: exports `redactUrl` and `redactSensitiveString`, invoked automatically by `sanitizeArg` across all `log.*` scopes (`main`, `net`, `api`, `ipc`, `security`, `download`, `updater`, etc.).
  - Redacts URL userinfo (`scheme://user:pass@host`), sensitive query/fragment parameters (`token`, `access_token`, `refresh_token`, `id_token`, `auth`, `secret`, `password`, `passwd`, `api_key`, `apikey`, `key`, `code`, `session`, `cookie`, `sig`, `signature`, `zenkai_session`), `Bearer`/`Basic` authorization values, and `zenkai_session` cookies across primitives, nested objects, arrays, and `Error` messages/stacks.
  - `src/main/index.ts`: passes startup deep-link arguments through `redactUrl(initial)` before logging (`Launched with deep link argument:`).
  - `src/main/protocol.ts`: logs `[protocol] auth link received (token redacted)` without echoing raw URLs.

### 4. Electron Process Isolation, CORS, and Navigation Security
- **BrowserWindow Hardening (`src/main/window.ts`):**
  - `contextIsolation: true`, `sandbox: true`, `nodeIntegration: false`, `webSecurity: true`, `allowRunningInsecureContent: false`, `webviewTag: false`.
- **Origin & Navigation Lockdown (`src/main/security.ts`):**
  - `isAllowedOrigin` permits only `file:`, `http://localhost:5173` (when unpackaged), and exact origin matches in `ALLOWED_ORIGINS` (`https://zenkai-web.pages.dev`, `https://zenkaii.pages.dev`). `data:` is explicitly rejected.
  - `will-navigate` and `setWindowOpenHandler` block non-allowlisted navigations and forward only `https:` / `zenkai:` URLs to `shell.openExternal` when initiated by an app origin.
  - Permission requests are deny-by-default except `notifications`, `fullscreen`, and `media`.
- **CORS & SubFrame Header Policy (`src/main/security.ts`):**
  - `applyCorsHeadersForInitiator` restricts `Access-Control-Allow-Origin` overrides strictly to trusted app initiators (`isTrustedCorsInitiator`). Untrusted third-party origins, opaque `"null"` origins, and `data:` initiators receive **no** CORS override.
  - `Access-Control-Allow-Credentials: true` is never paired with `Access-Control-Allow-Origin: *`.
  - `X-Frame-Options` / `CSP frame-ancestors` stripping on `subFrame` responses is scoped to app origins and the approved player/trailer embed domain allowlist (`ALLOWED_SUBFRAME_EMBED_DOMAINS`).
- **IPC Sender & Payload Validation (`src/main/ipc/index.ts`, `src/main/ipc/*.ts`):**
  - `ipcMain.handle` wrapper rejects calls whose `event.senderFrame.url` fails `isAllowedOrigin`.
  - Individual IPC handlers validate payloads with Zod (`downloads.ipc.ts`, `settings.ipc.ts`, `open-file.ipc.ts`, `app.ipc.ts`, `rpc.ipc.ts`, `updater.ipc.ts`).
  - `settings.ipc.ts` rejects system directories and UNC paths for `downloadDir`.

### 5. Local File Open Containment (`open-file.ipc.ts` & `zenkai-core::security::validate_open_path`)
- **Electron (`src/main/ipc/open-file.ipc.ts`):** Canonicalizes via `fs.realpathSync`, enforces containment within allowed roots (`downloadDir`, `videos`, `downloads`, `userData`), rejects UNC/network paths, rejects `.app` bundles, blocks 51 dangerous executable/script extensions, and blocks extensionless POSIX `+x` binaries.
- **Rust (`rust/crates/zenkai-core/src/security.rs`):** `validate_open_path` rejects `\0` / UNC `\\` / `//` paths, canonicalizes target and roots via `std::fs::canonicalize` (blocking symlink escapes), blocks `.app` bundle directories, blocks all 52 dangerous extensions (`BLOCKED_EXECUTABLE_EXTS`, aligned with Electron + `.desktop`), and blocks POSIX `+x` regular files on Unix (`mode & 0o111 != 0`).

---

## Verification Commands
```bash
# Rust core security unit tests
cargo test --manifest-path rust/Cargo.toml -p zenkai-core security -- --test-threads=2

# Electron security & hardening unit tests
pnpm test -- tests/unit/security-hardening-fixes.test.ts tests/unit/logger.test.ts tests/unit/downloads.test.ts tests/unit/downloads-page-and-rpc.test.ts tests/unit/ssrf-maturity.test.ts

# Code quality & dependency audits
pnpm typecheck
pnpm lint
cargo audit --file rust/Cargo.lock
pnpm audit --prod
```
