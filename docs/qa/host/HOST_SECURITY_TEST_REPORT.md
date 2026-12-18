# Host Security & Isolation Test Report — Wave A

**Status:** Static/source review complete; targeted unit tests passed; **isolated runtime probes of the built candidate completed (post-build follow-up)**. Prior static findings reclassified below. Runtime probes ran `2026-12-18T06:39Z–06:56Z` in isolated `/tmp/hostqa-agent7-*` directories; no source/config, production profile/data, AppImage, or unrelated processes were touched.

## Candidate & constraints

- Evidence root: `artifacts/host-qa/20261218-055352Z/security/`
- Source candidate identity (`artifacts/host-qa/20261218-055352Z/candidate/candidate-source.txt`):
  - Captured (`captured_utc`): `2026-12-18T06:03:55Z` (evidence directory timestamped `20261218-055352Z`)
  - Host: `pop-os`
  - Branch: `integration/web-upstream-202612`
  - HEAD: `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`
  - Worktree: dirty, 72 entries; diff SHA-256 `0ac4ff6bdac11fdcfe11a9d51fbeda4d72d7aac8cc9ff29eee1a8a07ec44c0e8`
  - Production reference AppImage SHA-256: `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152` (read-only reference, untouched)
- Built candidate probed in follow-up:
  - `rust/target/debug/zenkai-ui` v1.3.0: `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`
  - `out/main/index.js`: `fb27ae2ac3100aca3857556a0af812625e0df9ba4bf58291cc00feba1d6a3ad3`
  - `out/preload/index.js`: `c827c3993fa39a58e1eacefff97a99750cb9993a7337a4ac00b889d7d5e56b2e`
- No source or config files were modified; no package installation, build, commit, push, destructive operation, or production-profile access occurred. Added evidence is under the security evidence directory plus this report.
- **Evidence distinction:** all runtime claims below are backed by captured probe output in `runtime-*.txt` and summarized in `runtime-evidence.md`. Static-only and untested items are explicitly marked.

## Evidence artifacts

| Artifact                                                                    | Contents                                                                |
| --------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `artifacts/host-qa/20261218-055352Z/security/README.md`                     | Index and evidence provenance                                           |
| `artifacts/host-qa/20261218-055352Z/security/static-evidence.md`            | Sanitized source excerpts with line references (static pass)            |
| `artifacts/host-qa/20261218-055352Z/security/findings.json`                 | Structured findings with severity, locations, runtime status/evidence   |
| `artifacts/host-qa/20261218-055352Z/security/unit-security-tests.txt`       | Captured targeted Vitest command/output                                 |
| `artifacts/host-qa/20261218-055352Z/security/runtime-evidence.md`           | Runtime probe commands, methods, results, reclassification, limitations |
| `artifacts/host-qa/20261218-055352Z/security/runtime-server-probe.txt`      | Redacted server runtime probe output (`37/37` checks passed)            |
| `artifacts/host-qa/20261218-055352Z/security/runtime-electron-probe.txt`    | Redacted Electron runtime probe output (`42/42` checks passed)          |
| `artifacts/host-qa/20261218-055352Z/security/runtime-rust-socket-probe.txt` | Redacted Rust single-instance socket runtime probe output               |
| `artifacts/host-qa/20261218-055352Z/security/checksums.sha256`              | SHA-256 integrity manifest of evidence files                            |

Embedded placeholder tokens/literals and the deep-link test sentinel are redacted in report/evidence; placeholder token values are reported by length only.

## Material findings

| ID                   | Severity                 | Runtime status                                 | Finding                                                                                                                           | Key locations                                                                                                                                                                | Evidence / impact                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| -------------------- | ------------------------ | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| SEC-01               | Medium                   | **Runtime-confirmed**                          | All `file:` URLs trusted for navigation/popups/preload bridge                                                                     | `src/main/security.ts:51-60`, `src/main/security.ts:165-195`, `src/main/security.ts:186-195`, `src/main/window.ts:173-181`, `src/preload/index.ts:23-71`                     | Probe: `https`/`http`/`data:` navigations prevented (external opens only to shim; `data:` popup denied), but arbitrary local `file://` HTML loaded in-app via `location.href` and `window.open`, creating a second window with candidate preload bridge (`window.zenkai.isDesktop === true`, no Node globals). Any local HTML loaded in a preload window is treated as trusted.                                                                                                                                                                                                                |
| SEC-02               | Low (expanded by SEC-09) | **Runtime-confirmed**                          | IPC sender validation fails open on missing `senderFrame.url` and omits `ipcMain.on` channels                                     | `src/main/ipc/index.ts:6-18`, `src/main/ipc/window.ipc.ts:5-23`, `src/main/ipc/playback.ipc.ts:9-14`, `src/main/ipc/index.ts:38-47`                                          | Probe: `data:` frame with candidate preload successfully invoked privileged invoke handlers (`app:version`, `settings:get`), `rejection_log_lines=0`. Built bundle also shows wrapper runs after all handler registrations (see SEC-09); `ipcMain.on` (`playback:state`, `window:loadWebPortal`) remains outside any origin wrapper.                                                                                                                                                                                                                                                           |
| SEC-03               | Medium                   | **Runtime-confirmed**                          | Server shield/barrier accepts public hardcoded defaults and spoofable embed signals                                               | `server/shield.js:10`, `server/shield.js:122-145`, `server/shield.js:158-160`, `server/shield.js:193-215`, `src/shared/config.ts:15-16`, `src/preload/index.ts:18-20`        | Probe: missing env secrets + default barrier yielded `ALLOW(null)`; default barrier still accepted when configured env token differed; configured env barrier accepted; spoofed `Referer` containing `/embed` bypassed shield without Origin; `X-Zenkai-Embed` alone returned `BLOCK(401)` at shield; wrong barrier returned `BLOCK(401)`; evil Origin + `/embed` referer returned `BLOCK(403)`. Barrier/default values remain public fallback secrets.                                                                                                                                        |
| SEC-04               | Medium                   | **Runtime-confirmed (DNS rebinding untested)** | `/proxy` unauthenticated, loose media-keyword host/path matching, wildcard CORS                                                   | `server/shield.js:196-199`, `server/ssrf.js:211-268`, `server/handler.js:43-49`, `server/handler.js:252-270`, `server/handler.js:779`                                        | Probe: shield returned `ALLOW(null)` for `/proxy`; `validateProxyUrl` accepted plain `http://` and loose media hosts/paths (`example.com/stream.m3u8`, `cdn.evil.example/anything`, etc.); loopback/localhost/`::1`/metadata/private/credentials/`file:` were blocked by `validateProxyUrl`+`assertSafeUrl`; handler `/proxy` rejected loopback/localhost/metadata with `403` before fetch (`sinkHits=0`). `/api/` and `/proxy` errors returned `Access-Control-Allow-Origin: *` + `Access-Control-Allow-Private-Network: true`. Live external fetch and DNS-rebinding TOCTOU remain untested. |
| SEC-05               | Low                      | **Runtime-confirmed**                          | `/api/stream` private-extraction guard spoofable by headers/referer                                                               | `server/handler.js:813-837`                                                                                                                                                  | Probe: cross-site without spoof → `403` private-extraction error; `X-Zenkai-Embed: 1` alone skipped handler guard to `400 Missing id or title`; combined `/embed` Referer spoof bypassed shield + handler on configured-env server path. Guard is not an authentication boundary.                                                                                                                                                                                                                                                                                                              |
| SEC-06               | Medium (dormant)         | **Runtime-confirmed dormant**                  | Renderer OTA updater trusts self-supplied SHA-256 from unsigned manifest; currently unwired                                       | `src/main/renderer-updater.ts:7-37`, `src/main/renderer-updater.ts:65-75`, `src/main/renderer-updater.ts:105-157`, `src/main/window.ts:4-6`, `src/main/updater.ts:451-456`   | Probe: unpackaged candidate (`app.isPackaged=false`), 0 `[renderer-updater]` log mentions, no `renderer-updates` dir created; built `out/main/index.js` contains no `fetchManifest`/`checkForRendererUpdate`/`downloadAndStageRenderer`/`activateStagedRenderer` functions (tree-shaken). Auto-updater setup early-returns for unpackaged builds. Manifest/artifact signature integration remains untested.                                                                                                                                                                                    |
| SEC-07               | Low                      | **Runtime-confirmed (auth storage untested)**  | Hardcoded placeholder session token/long expiry seeded in sessionStorage; unverified auth token storage posture                   | `src/preload/index.ts:18-20`, `rust/crates/zenkai-ui/src/webview.rs:287-288`, `src/renderer/src/lib/shield.ts:10-11`, `src/renderer/src/lib/supabase.ts:1-13`                | Probe at DOMContentLoaded: `sessionStorage` contained `zenkai_shield_token` (len 21, placeholder) and `zenkai_shield_exp` (~3650 days) on app page and fresh `file://` page with candidate preload; later app-page snapshot no longer had them (cause not instrumented). Fresh profile had no other auth-like keys. Deep-link sentinel absent from early/late session/local storage, logs, console, and 328-file/10.7 MB run-dir disk scan (`sentinel_hits=0`); placeholder token not echoed in logs/console. Live Supabase authenticated storage not exercised.                               |
| SEC-08               | Low                      | **Runtime-confirmed (peer/fallback untested)** | Rust single-instance Unix socket lacks explicit mode/peer checks and falls back to `/tmp`                                         | `rust/crates/zenkai-core/src/os_hooks.rs:28-33`, `rust/crates/zenkai-core/src/os_hooks.rs:59-82`, `rust/crates/zenkai-ui/src/webview.rs:531-533,585-595`                     | Probe with isolated HOME/XDG_RUNTIME_DIR and no `--data-dir`: socket created at `$XDG_RUNTIME_DIR/zenkai-desktop-instance.sock`, mode `775` (umask `0002`, owner current user) inside runtime dir mode `700`; second instance forwarded and exited `0` in `35 ms` while primary stayed alive; SIGTERM exited `143` leaving socket file until next launch unlinks it (`os_hooks.rs:64`). No explicit chmod/peer-credential check in source; containment relies on runtime dir mode. Cross-UID peer and `/tmp` fallback launch not run.                                                          |
| SEC-09 (new runtime) | Medium                   | **Runtime-confirmed**                          | Built candidate installs IPC sender-validation wrapper after all 25 `ipcMain.handle` registrations; all invoke handlers unwrapped | `src/main/ipc/index.ts:5-35`, `src/main/ipc/index.ts:38-48`, `out/main/index.js:4235-4255`, `out/main/index.js:526`, `out/main/index.js:2576-2586`, `out/main/index.js:3996` | ESM static imports of `app.ipc`/`settings.ipc`/etc. evaluate before `src/main/ipc/index.ts` module body assigns `ipcMain.handle`. Built bundle has 25 `electron.ipcMain.handle(` calls at lines 526–3996 before wrapper at line 4235. Runtime: `data:` frame with candidate preload invoked `window.zenkai.app.version()` (`1.3.0`) and `window.zenkai.settings.get()` (`12` keys) with zero `Rejected IPC` log lines. Requires attacker-controlled content in a preload-bearing window (SEC-01 shows local `file://` is accepted); direct remote vector not demonstrated.                     |

### Other observations (non-findings / follow-up review)

- **OBS-01:** Electron `openFile` blocklist (`src/main/ipc/open-file.ipc.ts:10-62`) excludes `.desktop`, while Rust's list (`rust/crates/zenkai-core/src/security.rs:166-173`) includes it. **Still NOT runtime-tested**; OS shell handling for `.desktop`/executable-bit files remains to be verified.
- **OBS-02:** CSP includes `'unsafe-inline'` in `script-src` and allows `connect-src https:` (`src/main/security.ts:13-19`, duplicated in `src/renderer/index.html:6`). Header injection occurs only for allowed-origin main/sub frames (`src/main/security.ts:290-307`); **CSP `file://` runtime enforcement remains NOT tested**.
- **OBS-03:** Deep-link auth tokens are broadcast to every non-destroyed `BrowserWindow` (`src/main/protocol.ts:33-71`); validation/email/state/PKCE binding is left to renderer/Supabase. Runtime probe confirmed log/storage/disk/console redaction in a fresh profile, but **multi-window broadcast and auth-token validity/login-CSRF/state/PKCE remain untested**.
- **OBS-04 (new runtime):** Isolated Rust primary exited `143` after SIGTERM and the Unix socket file remained in the runtime dir (`runtime-rust-socket-probe.txt`); next startup unlinks that path before bind (`os_hooks.rs:64`). Not a standalone vulnerability; graceful cleanup handler (`webview.rs:531-533`) was not reached on signal termination.

## Runtime probe results (isolated follow-up)

### Probe commands and result

| Probe       | Command                                                                                           | Result                                                            |
| ----------- | ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| Server      | `cd /tmp/hostqa-agent7-runner && node server-probe.mjs > server-probe.out 2>&1`                   | `37/37` passed, exit 0 (`timestamp_utc=2026-12-18T06:39:30.060Z`) |
| Electron    | `cd /tmp/hostqa-agent7-runner && xvfb-run -a node electron-probe.mjs > electron-probe.out 2>&1`   | `42/42` passed, exit 0 (`timestamp_utc=2026-12-18T06:56:31.617Z`) |
| Rust socket | `cd /tmp/hostqa-agent7-runner && xvfb-run -a ./rust-socket-probe.sh > rust-socket-probe.out 2>&1` | Completed, exit 0 (`timestamp_utc=2026-12-18T06:55:34.678Z`)      |

All probes used isolated `/tmp/hostqa-agent7-*` temp dirs and cleaned them up. Probe details and limitations are in `runtime-evidence.md`; raw (redacted) outputs are in `runtime-*.txt`.

### Server runtime findings

- **SEC-03:** missing env secrets + hardcoded default barrier token bypass succeeded (`ALLOW(null)`); default barrier token still accepted when configured env token differed; configured env token accepted; spoofed `Referer` with `/embed` bypassed token without Origin; wrong barrier token rejected `401`; `X-Zenkai-Embed` alone did not bypass shield; spoofed Origin on embed referer was barrier-blocked `403`.
- **SEC-04:** `/proxy` shield gate returned `null` (unauthenticated); heuristic/plain-HTTP targets accepted by `validateProxyUrl`; loopback/localhost/metadata/private/credential/`file:` rejected by `validateProxyUrl`/`assertSafeUrl`; handler `/proxy` rejected local targets `403` before fetch (`sinkHits=0`); wildcard CORS + `Allow-Private-Network: true` observed on `/api/` and `/proxy` errors.
- **SEC-05:** `/api/stream` private guard `403` bypassed with `X-Zenkai-Embed: 1` or `/embed` Referer; combined spoof bypassed shield+handler and reached handler `400 Missing id or title`.
- **Local-media positive controls:** allowed file served `200`; Range returned `206` (`bytes 0-5/25`); disallowed extension, path traversal outside root, symlink escape outside root, and NUL byte all returned `403`.
- **Limit:** no live external fetch, redirect-hop private-target test, or DNS-rebinding TOCTOU test was performed.

### Electron runtime findings

- **Isolation positive:** runtime `webPreferences` showed `contextIsolation: true`, `sandbox: true`, `nodeIntegration: false`, `webSecurity: true`, `allowRunningInsecureContent: false`, `webviewTag: false`; no `--no-sandbox` main switch/cmdline flag (probe wrapper stripped Playwright's injected `--no-sandbox`); renderer was a distinct `Tab` process with `Seccomp: 2`, `NoNewPrivs: 1`, and separate user namespace; renderer had no raw Node globals; trusted `app.version()` returned `1.3.0`; malformed settings payload rejected.
- **SEC-01:** `https`/`http`/`data:` navigations prevented; `https` popup denied and opened via external shim; `data:` popup denied; arbitrary local `file://` navigation and popup loaded in-app and received the candidate preload bridge (no Node globals).
- **SEC-02 / SEC-09:** untrusted `data:` frame with candidate preload successfully invoked `app:version` and `settings:get`; no `Rejected IPC` log lines. Bundle ordering shows all 25 `ipcMain.handle` registrations precede the wrapper; `ipcMain.on` listeners are not wrapped.
- **SEC-07:** preload seeded placeholder `zenkai_shield_token` (21 chars) + `zenkai_shield_exp` (~3650 days) in sessionStorage at DOMContentLoaded on app and fresh file page; later app snapshot no longer had them (cause not instrumented). No other auth-like keys in fresh profile. Deep-link sentinel not found in storage, logs, console, or isolated-run disk scan; placeholder token not echoed in logs/console.
- **Deep-link positive:** second-instance deep link processed with `[protocol] auth link received (token redacted)`; sentinel absent from main/second logs and console.
- **SEC-06:** `app.isPackaged=false`; no renderer-updater log mentions, no `renderer-updates` dir; bundle tree-shook manifest fetch/staging/activation functions; auto-updater path early-returns unpackaged.
- **Probe limitation:** Playwright adds `--inspect=0`/`--remote-debugging-port=0` (observed `hasInspect=true`), and the probe ran under Xvfb against an unpackaged candidate; external opens were shim-logged only.

### Rust single-instance socket findings

- **SEC-08:** isolated launch without `--data-dir` (the flag causes `webview.rs:548` to skip single-instance management) created `$XDG_RUNTIME_DIR/zenkai-desktop-instance.sock` mode `775` (umask `0002`), owner current user, inside runtime dir mode `700`; isolated DB existed under temp `XDG_DATA_HOME`. Second instance forwarded and exited `0` in `35 ms` while primary remained alive. SIGTERM produced exit `143` and left socket file present in the run dir; cleanup handler was not reached; next launch unlinks before bind.
- **Limits:** no cross-UID peer check test, no `/tmp` fallback launch (host `/tmp/zenkai-desktop-instance.sock` observed and untouched), no Rust webview/updater runtime test.

## Positive controls observed

- **Runtime Electron:** isolation prefs/sandbox indicators verified live; typed preload bridge only, no raw Node globals; https/http/data navigation/popup blocked except allowlisted origins; malformed IPC payload rejected; deep-link token redacted from logs/storage/disk/console in fresh profile.
- **Runtime server:** loopback/localhost/metadata/private/credential/`file:` proxy targets rejected with zero sink hits; `/api/stream` without spoof rejected cross-site; local-media 200/206 allowed and traversal/symlink/extension/NUL rejected 403.
- **Runtime Rust:** socket stayed within mode-700 runtime dir; second instance forwarding exited cleanly; primary remained alive.
- **Static (unchanged):** `openFile` canonical-root containment/UNC/NUL/executable-bitness/`.app` blocks; Zod settings validation; logger redaction; Rust updater detached Ed25519 manifest verification; Rust webview navigation/external-open checks; server local-media containment.

## Tests run

### Targeted unit tests (earlier static pass)

Command (captured in `unit-security-tests.txt`):

```bash
./node_modules/.bin/vitest run tests/unit/ipc-validation.test.ts tests/unit/logger.test.ts tests/unit/protocol.test.ts tests/unit/sanitize.test.ts tests/unit/security-hardening-fixes.test.ts
```

Result: 5 test files passed, 34 tests passed, exit status 0, duration ~541 ms.

### Runtime probes (follow-up)

Commands and results are listed in the runtime table above; exact output is in `runtime-server-probe.txt`, `runtime-electron-probe.txt`, and `runtime-rust-socket-probe.txt`.

## Still NOT TESTED / limitations

1. **DNS rebinding/TOCTOU** between `validateProxyUrl`/`assertSafeUrl` and actual fetch; live public `/proxy` fetch, redirect chains, and private-target redirect hops.
2. **Electron `openFile`** containment, `.desktop`/executable-bit extension behavior, and OS shell handling (OBS-01).
3. **CSP enforcement** on `file://` responses and impact of `'unsafe-inline'`/`connect-src https:` (OBS-02).
4. **Authenticated storage and deep-link auth security:** live Supabase session persistence/encryption at rest; multi-window token broadcast; email/state/PKCE/login-CSRF binding (SEC-07/OBS-03).
5. **Untrusted-content delivery vector** to a preload-bearing window (SEC-01/SEC-09 exploitability); probe manually loaded a `data:` window/file page with preload, so remote reachability is not demonstrated. Subframe preload behavior not tested.
6. **Packaged Electron behavior:** packaged build (`app.isPackaged=true`), OS protocol registration, packaged auto-updater/update integrity path; renderer OTA manifest/artifact signature testing (currently unwired).
7. **Rust runtime surfaces:** webview navigation/external-open/openFile/SSRF, Rust updater signature verification runtime, cross-UID socket peer checks, `/tmp` fallback path, signal-cleanup behavior beyond SIGTERM observation.
8. **Production state/hardware:** production profile/AppImage/socket/processes were not modified or tested; no physical hardware verification is claimed.

## Recommended prioritization

1. Fix IPC origin enforcement root cause: install the wrapper before any handler modules evaluate (separate wrapper module or registration helper), wrap `ipcMain.on`, fail closed on missing `senderFrame`/URL, and add an integration test asserting rejection from untrusted `data:`/`file:` frames (SEC-02/SEC-09). Restrict `file:` trust to exact active renderer path and popup policy (SEC-01).
2. Harden server trust boundaries: remove hardcoded secret/barrier fallbacks and fail closed when env secrets are absent; stop accepting the legacy default barrier; replace heuristic proxy allowlists with strict host matching; authenticate `/proxy`; remove spoofable embed/header private gates and wildcard CORS where possible; add DNS-rebinding-safe egress checks (SEC-03/04/05).
3. Remove placeholder shield token sessionStorage seeding and evaluate secure short-lived auth storage (SEC-07); set explicit socket mode/peer UID checks and graceful socket cleanup on SIGTERM (SEC-08/OBS-04).
4. Keep renderer OTA updater disabled until detached signature verification exists (SEC-06); complete still-untested packaged build, `openFile`, CSP, and Rust runtime probes before claiming production runtime readiness.
