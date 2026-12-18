# Runtime Security Evidence — Wave A Follow-up (2026-12-18)

Isolated runtime probes of the built candidate. This file supplements `static-evidence.md`; static observations remain in that file unchanged except for a cross-reference note. All values that could be tokens/secrets are redacted or reported only by length/count; the deep-link sentinel is redacted in probe output and never copied here.

## Candidate identity

| Artifact                               | SHA-256                                                            |
| -------------------------------------- | ------------------------------------------------------------------ |
| `rust/target/debug/zenkai-ui` (v1.3.0) | `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534` |
| `out/main/index.js`                    | `fb27ae2ac3100aca3857556a0af812625e0df9ba4bf58291cc00feba1d6a3ad3` |
| `out/preload/index.js`                 | `c827c3993fa39a58e1eacefff97a99750cb9993a7337a4ac00b889d7d5e56b2e` |

All probes ran in isolated `/tmp/hostqa-agent7-*` directories with temporary HOME/XDG/user-data/profile/runtime dirs, then cleaned up. No source/config files, production profile/data, installed AppImage, or unrelated processes were modified. No packages were installed and no commits/pushes were made.

## Probe 1 — Server shield / proxy / SSRF / local-media

- Command: `cd /tmp/hostqa-agent7-runner && node server-probe.mjs > server-probe.out 2>&1`
- Output: `runtime-server-probe.txt`
- Run header: `timestamp_utc=2026-12-18T06:39:30.060Z`, Node `v24.22.1`, isolated tmp `/tmp/hostqa-agent7-server/run-FDyteP`
- Method: loaded `server/handler.js`, `server/shield.js`, `server/ssrf.js` in-process; a read-only Node module loader hook supplied JSON import attributes required by Node 24 (no source edits). A loopback listener served only as an SSRF negative sink; no intentional external requests were made.
- Result: `SUMMARY total=37 passed=37 failed=0`

Key observed results:

- **SEC-03 runtime-confirmed:** `/api/stream` without token was `BLOCK(401)`; with missing env secrets + default barrier token the shield returned `ALLOW(null)`; default barrier token was still accepted when `ZENKAI_BARRIER` differed; wrong barrier token was `BLOCK(401)`; configured env barrier was accepted; spoofed `Referer` containing `/embed` (no Origin) returned `ALLOW(null)`; `X-Zenkai-Embed` header alone returned `BLOCK(401)` at shield; evil Origin + `/embed` Referer was `BLOCK(403)` barrier-blocked. Default barrier token literal is loaded from source but redacted in output.
- **SEC-04 runtime-confirmed:** `/proxy` returned `ALLOW(null)` from shield (unauthenticated). `validateProxyUrl` accepted plain `http://` and loose media-keyword hosts/paths (examples: `http://example.com/stream.m3u8`, `http://example.com/random.mp4`, `https://evil-stream-host.example/anything`, `https://cdn.evil.example/anything`) while rejecting a non-media host/path baseline. `validateProxyUrl` and `assertSafeUrl` blocked loopback/localhost/IPv6 loopback/metadata/private hosts/credentials/`file:`. Handler `/proxy` rejected loopback/localhost/metadata targets with `403` before fetch (`sinkHits=0`). `/api/` and `/proxy` error responses carried `Access-Control-Allow-Origin: *` and `Access-Control-Allow-Private-Network: true`.
- **SEC-05 runtime-confirmed:** `/api/stream` cross-site without spoof was `403` private-extraction error; with `X-Zenkai-Embed: 1` it skipped the handler private guard and reached `400 {"error":"Missing id or title"}`; combined `/embed` Referer spoof bypassed shield and handler on the configured-env path.
- **Local-media positive controls:** allowed file served `200` (`video/mp4`), byte range returned `206` with `Content-Range: bytes 0-5/25`; disallowed extension, traversal outside root, symlink escape outside root, and NUL-byte path each returned `403`.

## Probe 2 — Electron candidate runtime

- Command: `cd /tmp/hostqa-agent7-runner && xvfb-run -a node electron-probe.mjs > electron-probe.out 2>&1`
- Output: `runtime-electron-probe.txt`
- Run header: `timestamp_utc=2026-12-18T06:56:31.617Z`, Node `v24.22.1`, isolated tmp `/tmp/hostqa-agent7-electron/run-574lLT`
- Method: launched `./node_modules/electron/dist/electron` against `.` with isolated HOME/XDG dirs and `--user-data-dir=<isolated profile>`, with `--ozone-platform=x11` and `WAYLAND_DISPLAY`/`XDG_SESSION_TYPE` unset. Playwright automatically injects `--no-sandbox` on Linux; the probe wrapper stripped only that harness-injected flag so the candidate ran with its native Chromium sandbox. The xdg-open/gio/browser commands were replaced with PATH shims that logged invocations instead of opening external programs. `ZENKAI_DISABLE_STARTUP_UPDATE_CHECK=1` was set. The harness still passes Playwright's `--inspect=0`/`--remote-debugging-port=0` flags (observed `hasInspect=true`), which is a probe artifact, not candidate behavior.
- Result: `SUMMARY total=42 passed=42 failed=0` (exit 0)

Key observed results:

- **Baseline isolation positive:** runtime `webPreferences` had `contextIsolation: true`, `sandbox: true`, `nodeIntegration: false`, `nodeIntegrationInWorker: false`, `nodeIntegrationInSubFrames: false`, `webSecurity: true`, `allowRunningInsecureContent: false`, `webviewTag: false`. Main had no `--no-sandbox` switch/cmdline flag; renderer was a distinct process reported as type `Tab` by `app.getAppMetrics()`, with `/proc/<pid>/status` `Seccomp: 2`, `NoNewPrivs: 1`, and a user namespace different from the probe process.
- **Bridge positive:** `window.zenkai` exposed typed namespaces (`app`, `downloads`, `gpu`, `settings`, `rpc`, etc.); renderer had no raw `require`, `process`, `module`, or `Buffer` (`undefined`); trusted `window.zenkai.app.version()` returned `1.3.0`; malformed `settings.set` payload was rejected by Zod.
- **SEC-01 runtime-confirmed:** navigation to `https://example.com/...` was prevented in-app and sent to the xdg-open shim; `data:` navigation was prevented; `http://` navigation was prevented and not opened externally; `window.open(https)` was denied in-app and sent to shim; `window.open(data:)` was denied (window count stayed 1). In contrast, `window.open(file:///.../agent7-outside.html)` created a second in-app window, direct `location.href` to that arbitrary local file loaded it, and the candidate preload bridge was injected into that page (`window.zenkai.isDesktop === true`, no Node globals). `security_log_summary` showed `[security] opened external: https://example.com` and `[security] rejected external scheme: http:`/`data:`.
- **SEC-02 / SEC-09 runtime-confirmed:** a hidden `BrowserWindow` loaded with `data:text/html` and the candidate preload invoked `window.zenkai.app.version()` (`1.3.0`) and `window.zenkai.settings.get()` (`settingsKeys=12`) with no rejection; probe recorded `versionRejected=false`, `settingsOk=true`, `senderUrlScheme=data:`. Main log had `rejection_log_lines=0` (`Rejected IPC`). Bundle inspection explains why: `src/main/ipc/index.ts:38-47` statically imports all handler modules, which evaluate and call `ipcMain.handle` before the wrapper body at `src/main/ipc/index.ts:6-35` runs. `out/main/index.js` contains 25 `electron.ipcMain.handle(` registrations (lines 526 through 3996) before the wrapper at lines 4235-4255; `ipcMain.on` listeners at lines 3547 and 4220 remain unwrapped.
- **SEC-07 runtime-confirmed:** at DOMContentLoaded, `sessionStorage` contained `zenkai_shield_token` (length 21) and `zenkai_shield_exp` (length 13, ~3650 days / 10 years) on the app page and on a fresh `file://` page loaded with the candidate preload. A later app-page snapshot (after ~2.5 s) no longer contained those seeded keys; cause was not instrumented. Fresh isolated profile had no other token/auth-like keys in session/local storage (local keys observed: `zenkai-theme`, daily login marker, `zk:ascension:v2`, later `zk:showcase:v1`). Deep-link sentinel was absent from early/late session/local storage, main/stdout/stderr log capture, renderer console capture, and a disk scan of the isolated run dir (`files_scanned=328`, `bytes_scanned=10722110`, `sentinel_hits=0`). Seeded placeholder token was not echoed in logs/console (`checked_len=21`).
- **Deep-link redaction positive:** second instance launched with a test deep link exited `0`; protocol log line was `[protocol] auth link received (token redacted)`; sentinel did not appear in main or second-instance logs/console/storage/disk. Malformed/untrusted deep-link content was not otherwise fuzzed.
- **SEC-06 runtime-dormant:** `app.isPackaged=false` (unpackaged built candidate). `updater_probe` showed `logLines=[]`, `rendererUpdaterLogMentions=0`; no `renderer-updates` directory in the isolated profile (`otaDirExists=false`). Bundle scan found no `fetchManifest`, `checkForRendererUpdate`, `downloadAndStageRenderer`, or `activateStagedRenderer` functions; `src/main/updater.ts:451-456` early-returns when `!app.isPackaged`, so the packaged auto-updater path was not exercised.

## Probe 3 — Rust single-instance Unix socket

- Command: `cd /tmp/hostqa-agent7-runner && xvfb-run -a ./rust-socket-probe.sh > rust-socket-probe.out 2>&1`
- Output: `runtime-rust-socket-probe.txt`
- Run header: `timestamp_utc=2026-12-18T06:55:34.678Z`, isolated tmp `/tmp/hostqa-agent7-rust/run-tOeOKz`, `umask=0002`, launched without `--data-dir` (because `rust/crates/zenkai-ui/src/webview.rs:548` disables single-instance management when `--data-dir` is set) with isolated `HOME`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_RUNTIME_DIR`, `TMPDIR`. `ZENKAI_DISABLE_STARTUP_UPDATE_CHECK=1`; Wayland vars unset.
- Result: primary created socket at `/tmp/hostqa-agent7-rust/run-tOeOKz/runtime/zenkai-desktop-instance.sock` (`type=socket mode=775 owner=ashutoshsahoo group=ashutoshsahoo`) inside runtime dir mode `700`; DB files were under isolated `XDG_DATA_HOME`; a second instance forwarded and exited `0` in `35 ms` while primary stayed alive; after SIGTERM primary exited `143` and the socket file still existed until the run directory was removed. Primary log had only two libEGL DRI3 warnings.
- **SEC-08 runtime-confirmed (partial):** socket permissions inherit umask (`775` with `0002`) with no explicit chmod/peer check in source; containment relies on the mode-700 `XDG_RUNTIME_DIR`. Stale-socket-after-SIGTERM was observed (next startup unlinks before bind per `os_hooks.rs:64`). Fallback `/tmp` path and cross-user/cross-UID peer test were NOT run; the host `/tmp/zenkai-desktop-instance.sock` was observed to exist and was not touched.

## Evidence limitations

- Server probe exercised in-process handlers and validation helpers; no live external internet fetch, redirect-chain private-target test, or DNS-rebinding TOCTOU test was performed. `/proxy` validation and local-target rejections only.
- Electron probe is an unpackaged built candidate run under Xvfb via Playwright (`--inspect=0` harness flag); packaged OS protocol registration and packaged auto-updater path were not exercised. `openFile` path containment/extension behavior (OBS-01), CSP header enforcement (OBS-02), multi-window deep-link broadcast/token validity (OBS-03), and authenticated Supabase storage were not runtime-tested.
- Rust probe ran GUI under Xvfb with isolated env dirs; it did not test Rust webview navigation/SSRF/updater signature verification, cross-UID socket peers, or fallback `/tmp` path. `--data-dir` intentionally skips single-instance management.
