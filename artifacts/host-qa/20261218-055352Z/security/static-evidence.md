# Static Security Evidence — Wave A (2026-12-18)

> Follow-up note: runtime probes were executed after this static capture; see `runtime-evidence.md` and `runtime-*.txt` for runtime results and reclassification in `findings.json`.

All excerpts are from the candidate source tree in this workspace at the static review pass. Values that look like credentials or embedded shared secrets are redacted.

## E1. Electron BrowserWindow security baseline

`src/main/window.ts:173-181`:

```ts
webPreferences: {
  preload: join(__dirname, "../preload/index.js"),
  contextIsolation: true,
  sandbox: true,
  nodeIntegration: false,
  webSecurity: true,
  allowRunningInsecureContent: false,
  webviewTag: false,
}
```

Static result: process isolation/sandbox baseline is enabled. No `nodeIntegration` or `webSecurity: false` occurrences were found in `src/main/` or `src/preload/`.

## E2. Preload bridge and hardcoded placeholder session token

`src/preload/index.ts:18-24`:

```ts
try {
  sessionStorage.setItem("zenkai_shield_token", "<REDACTED_HARDCODED_PLACEHOLDER_TOKEN>");
  sessionStorage.setItem("zenkai_shield_exp", String(Date.now() + 315360000000));
} catch {}

contextBridge.exposeInMainWorld("isElectron", true);
contextBridge.exposeInMainWorld("zenkai", {
```

`src/preload/index.ts:24-77` exposes only typed wrappers over `ipcRenderer.invoke`/`on`/`send`; no raw `ipcRenderer` or Node.js API is exposed.
`src/preload/index.ts:34`: `loadWebPortal: () => ipcRenderer.send("window:loadWebPortal")`
`src/preload/index.ts:75-77`: auto-pause `playback:state` sends via `ipcRenderer.send`.

Rust native init script contains the same placeholder pattern at `rust/crates/zenkai-ui/src/webview.rs:287-288`.

## E3. Origin trust, navigation/popups, CSP, permissions

`src/main/security.ts:51-60`:

```ts
export function isAllowedOrigin(
  url: string,
  isPackaged = app.isPackaged,
): boolean {
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "file:") return true;
    if (!isPackaged && parsed.origin === "http://localhost:5173") return true;
    return (ALLOWED_ORIGINS as readonly string[]).includes(parsed.origin);
  } catch {
    return false;
  }
}
```

`src/main/security.ts:185-195`:

```ts
wc.on("will-navigate", (details) => {
  if (isAllowedOrigin(details.url)) return;
  details.preventDefault();
  openExternalSafe(details.url);
});

wc.setWindowOpenHandler((details) => {
  if (isAllowedOrigin(details.url)) return { action: "allow" };
  if (isAppReferrer(details.referrer)) openExternalSafe(details.url);
  return { action: "deny" };
});
```

`src/main/security.ts:13-17` CSP includes `script-src 'self' 'unsafe-inline' https://www.gstatic.com` and `connect-src 'self' https: blob: data:`. Same CSP is present in `src/renderer/index.html:6`.
`src/main/security.ts:10,199-206`: permissions allowlist is only `notifications`, `fullscreen`, `media`.
`src/main/security.ts:72-76`: CORS trust helper treats file initiators as trusted, returning non-credentialed `Access-Control-Allow-Origin: *`; no credentialed reflection for `file:`.
`src/main/security.ts:290-306`: CSP is injected only for responses whose URL passes `isAllowedOrigin` and resource type is main/sub-frame. Runtime verification on `file://` responses is pending.

## E4. IPC sender validation coverage and `ipcMain.on` handlers

`src/main/ipc/index.ts:6-18`:

```ts
const originalHandle = ipcMain.handle.bind(ipcMain);
(ipcMain as unknown as { handle: typeof originalHandle }).handle = (channel, listener) => {
  return originalHandle(channel, async (event, ...args) => {
    const senderUrl = event?.senderFrame?.url;
    if (senderUrl && !isAllowedOrigin(senderUrl)) {
      log.security.warn(`Rejected IPC [${channel}] from untrusted sender frame: ${senderUrl}`);
      throw new Error(`Unauthorized IPC sender for ${channel}`);
    }
    ...
```

Only `ipcMain.handle` is intercepted. `ipcMain.on` listeners bypass this wrapper:

- `src/main/ipc/window.ipc.ts:5`: `ipcMain.on("window:loadWebPortal", () => { ... loadWebPortal(win) ... shell.openExternal(...) })`
- `src/main/ipc/playback.ipc.ts:9-14`: `ipcMain.on("playback:state", (_e, raw) => { zod parse; setPlaybackState(...) })`

Registered `ipcMain.handle` channels found: `app:openFile`, `updater:check`, `updater:start-download`, `updater:install`, `app:checkUpdate`, `app:startUpdateDownload`, `app:installUpdate`, `app:updateDiagnostics`, `updater:diagnostics`, `settings:get`, `settings:set`, `settings:pickDownloadDir`, `app:version`, `gpu:getDiagnostics`, `playback:isActive`, `downloads:resolve`, `downloads:start`, `downloads:list`, `downloads:remove`, `downloads:pause`, `downloads:resume`, `downloads:retry`, `downloads:storage`, `rpc:set`, `rpc:clear`.

## E5. File/settings validation (Electron)

- `src/main/ipc/open-file.ipc.ts:103-172`: rejects invalid/UNC paths and NUL bytes, decodes `file://` URLs, resolves via `fs.realpathSync`, requires containment under `downloadDir`, `videos`, `downloads`, or `userData` roots, blocks `.app` bundles, blocks a named executable-extension list, blocks extensionless Unix executable-bit files, then calls `shell.openPath`.
  - Note: the Electron extension blocklist at `src/main/ipc/open-file.ipc.ts:10-62` does not list `.desktop` (Rust's list includes `desktop` at `rust/crates/zenkai-core/src/security.rs:166-173`).
- `src/main/ipc/settings.ipc.ts:28-82, 95-100`: per-key schema validation, unknown keys rejected, `downloadDir` rejects UNC/relative/NUL and system roots (`/`, `/bin`, `/usr`, `/etc`, `/proc`, `/sys`, Windows system paths, etc.).
- `src/main/settings.ts:33-51`: plain JSON written to `userData/settings.json` via temp file + rename; no secrets embedded in settings schema.

## E6. SSRF / network guards

Electron (`src/main/api/ssrf.ts`):

- `validateExternalUrlSync` (line 106): http/https only, no embedded credentials, blocks forbidden hosts/internal suffixes, private/loopback IPv4/IPv6 including IPv4-mapped forms.
- `assertSafeExternalUrl` (line 146): resolves DNS with `lookup(host, { all: true })` and rejects any private/loopback record.
- `safeFetch` (line 189): manual redirects, max 5 hops, validates every hop before `fetch`.
- Residual static note: DNS lookup and `fetch` are separate operations (DNS rebinding TOCTOU possible); runtime local-DNS test pending.

Rust (`rust/crates/zenkai-core/src/security.rs`):

- `validate_external_url` (line 86): allows `https` and `zenkai`; blocks localhost/metadata/private IP; `test-local-fixtures` is compile-time feature-gated for test fixtures only.
- `assert_safe_url` (line 119): resolves and rejects private/loopback addresses.
- `build_ssrf_safe_client` (line 294) disables automatic redirects; `send_ssrf_safe_get` (line 303) validates initial URL and up to 5 redirect hops.
- `read_response_bytes_bounded` enforces response cap; updater and media callers use bounded reads.
- `assert_safe_url` followed by normal HTTP client request also re-resolves DNS at request time; same residual TOCTOU class as above.

Rust bridge/webview:

- `rust/crates/zenkai-ui/src/webview.rs:112`: `is_allowed_navigation_uri` permits only `about:blank` or `zenkai-app://localhost/...` paths not starting with `__proxy`/`__player-frame`; navigation handler installed at line 778; popup handler installed at line 779 (validates external URI then denies in-app popup).
- `rust/crates/zenkai-ui/src/webview.rs:127`: proxy content types reject active content (`text/html`, SVG/JS/XML variants per source); proxy route at lines 717-755 checks `proxy_fetch_asset`; `zenkai-api/src/anime_stream.rs:318-346` calls `assert_safe_url`, enforces 15s timeout, sends validated referer only, caps response bytes at 32 MiB.
- `rust/crates/zenkai-ui/src/bridge.rs:1802-1836`: `app:openFile` uses `validate_open_path` against data dir + download dir and blocks executable-bit files; `system:openExternal` calls `validate_external_url` before OS launcher. Additional actions such as `api:fetch` (line 2175) route through `route_api_fetch` (line 2310) which allowlists paths and forwards to fixed Zenkai API base.

## E7. Server handler shield/barrier, proxy, local media, `/api/stream`

`server/shield.js`:

- Line 10: hardcoded fallback barrier token literal `<REDACTED_DEFAULT_BARRIER_TOKEN>`.
- Lines 122-137: `isAllowedDomain` accepts exact `zenkai.cfd`, any `*.zenkai.cfd`, `zenkaii.pages.dev`, any `*.pages.dev`, `localhost`, `127.0.0.1`.
- Lines 140-145: `isApkAuthorized` accepts `X-Zenkai-Barrier` equal to env token **or** the hardcoded default token; permanently accepts default token even when env secret is configured.
- Line 160: fallback HMAC secret literal `<REDACTED_DEFAULT_SHIELD_SECRET>` if env `SHIELD_SECRET` is unset.
- Lines 193-210: `X-Zenkai-Embed` header or referer containing `/embed` makes `isEmbedReq` true, and stream/embed/movies/server endpoints return `null` (no shield token required) when `isEmbedReq` or `isWebOrigin`. `/proxy` returns `null` for all callers after rate limit (lines 196-199).

`server/ssrf.js:211-268` (`validateProxyUrl`):

- Rejects non-http(s), credentials, listed forbidden hosts, private IP literals, `.internal/.local/.lan`.
- Lines 253-261: also accepts any host matching heuristic regex (`cdn|stream|video|m3u8|hls|media|chunk|segment|seg-|sub|caption|fetch|anime|harbor|drift|frontier|vertex|space|sora`) or any path containing `stream|anime|subtitles|sora`, or media extension. This is not a strict host allowlist.
  `server/handler.js`:
- Lines 252-270: after `validateProxyUrl`, calls `assertSafeUrl` (DNS + private IP) before proxying; line 779 routes `/proxy` and `/api/proxy`; lines 43-49 define wildcard `Access-Control-Allow-Origin: *` CORS for general JSON/API responses.
- Lines 571-572, 613-695: local media routes allow only `mp4/mkv/webm/ts/m3u8/srt/vtt/ass`, resolve against configured root, canonicalize and check containment/symlink escape, reject escaped paths.
- Lines 813-837 (`/api/stream`): comment says direct stream extraction is private; actual gate sets `isEmbedPlayer` true if request host is localhost/127.0.0.1/`*.zenkai.cfd`, `Referer` contains `/embed`, `/watch`, `localhost`, `127.0.0.1`, `zenkai.cfd`, or if `X-Zenkai-Embed` header is present. If `isEmbedPlayer`, both Origin and `Sec-Fetch-Site: cross-site` checks are skipped.

## E8. Logging and deep-link redaction

`src/main/logger.ts:55-97`: `redactUrl`, `redactSensitiveString` and recursive object `sanitizeArg` redact keys matching `token|secret|password|key|authorization|cookie|session|credential`, URL userinfo/query/fragment secret params, `Bearer`/`Basic` schemes, and session cookies.
`src/main/protocol.ts:33-70`: accepts `zenkai://auth` token query/hash params (length limits 8192 direct / 4096 access+refresh) and sends `auth:callback` to all non-destroyed windows; logs only `[protocol] auth link received (token redacted)` or `[protocol] malformed deep link ignored`. Deep link args are logged via `redactUrl(initial)` in `src/main/index.ts:49`.
`tests/unit/protocol.test.ts` and `tests/unit/logger.test.ts` exercise redaction; see `unit-security-tests.txt`.

## E9. Updater and renderer OTA

- Rust updater (`rust/crates/zenkai-core/src/updater.rs:212-270, 312-390`): signed manifest verification with embedded Ed25519 keyring + previous rotation key, target OS/arch, expiry/issued timestamps, anti-replay sequence, version monotonicity, SHA-256/SHA-512 checks, bounded downloads.
- Electron `src/main/renderer-updater.ts:30-37`: default manifest URLs are `https://zenkai.pages.dev/renderer/manifest.json` and `https://zenkaii.pages.dev/renderer/manifest.json`.
- `src/main/renderer-updater.ts:65-75`: fetches manifest JSON via HTTPS and schema-parses it (no signature field in schema at lines 7-15).
- `src/main/renderer-updater.ts:105-136`: downloads `artifactUrl`, computes SHA-256 and compares only to `manifest.sha256` from the same unsigned manifest.
- `src/main/renderer-updater.ts:139-157`: activation moves `userData/renderer-updates/staged` into `active` and `getActiveRendererPath` loads `active/index.html` if present (`src/main/renderer-updater.ts:42-56`).
- Caller search in `src/` found no production call sites for `checkForRendererUpdate`, `downloadAndStageRenderer`, or `activateStagedRenderer` (only definitions and tests). Risk is latent unless wired up.
- Electron `autoUpdater` path (`src/main/updater.ts:477-495, 909-936`): disables auto-download/auto-install-on-quit; direct download path verifies SHA-256 or SHA-512 from release metadata; no detached Ed25519 verification found in that path.

## E10. Single-instance Unix socket (Rust)

`rust/crates/zenkai-core/src/os_hooks.rs:28-33, 59-82`:

```rust
pub fn single_instance_socket_path() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR").map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("zenkai-desktop-instance.sock")
}
...
let _ = std::fs::remove_file(&sock_path);
let listener = UnixListener::bind(&sock_path).ok()?;
...
for stream in listener.incoming().flatten() {
    ... s.take(8192).read_to_string(&mut buf) ...
    parse_deep_link(trimmed) -> DeepLink/ Focus
}
```

No explicit `chmod 0600`, socket ownership check, or peer-credential verification; security relies on `$XDG_RUNTIME_DIR` permissions/umask when that variable is set, and falls back to a predictable `/tmp/zenkai-desktop-instance.sock` path otherwise.

## E11. Tests run in this pass

See `unit-security-tests.txt`. Exact command:

```bash
./node_modules/.bin/vitest run tests/unit/ipc-validation.test.ts tests/unit/logger.test.ts tests/unit/protocol.test.ts tests/unit/sanitize.test.ts tests/unit/security-hardening-fixes.test.ts
```

Result: `5` test files passed, `34` tests passed, exit status `0`, duration ~541 ms. No production profile, build, package installation, or source/config modification occurred.
