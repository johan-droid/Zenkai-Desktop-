# Application Startup & Lifecycle — Physical Host QA

**Agent:** 2 — Application Startup & Lifecycle  
**Host:** HP 15s, AMD Ryzen 5 5500U / Lucienne (`pop-os`)  
**Session:** Physical desktop session (COSMIC Wayland `wayland-1`, XWayland `DISPLAY=:1`, 1920x1080)  
**Test window (UTC):** 2026-12-18T06:14:51Z – 2026-12-18T06:22:20Z  
**Candidate:** `rust/target/debug/zenkai-ui` (`zenkai-ui 1.3.0`)  
**Candidate SHA-256:** `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534` (325,348,864 bytes; verified unchanged before/after)  
**Source identity:** HEAD `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c` on `integration/web-upstream-202612` + existing uncommitted working tree (`artifacts/host-qa/20261218-055352Z/candidate/candidate-source.txt`, `candidate-artifacts.txt`). Source was not modified by this test.  
**Web assets:** `ZENKAI_WEB_DIR="$PWD/out/renderer"` for every GUI launch.  
**Evidence root:** `artifacts/host-qa/20261218-055352Z/logs/startup-*` (48 files, ~1.8 MB total). Detailed raw measurements are in `startup-result-*.json`.

## Isolation & Method

- Every GUI launch used `--data-dir /tmp/hostqa-agent2-*/data` (or isolated `HOME`/`XDG_*` under `/tmp/hostqa-agent2-socket/` for the single-instance test). No production data/app path was opened as the app data directory.
- No production AppImage, user DB, config, or desktop entry was modified: production snapshots before/after (`startup-result-cli.json`, `startup-result-socket.json`, `startup-final-state.json`) are byte/mtime-identical.
- `ZENKAI_DISABLE_STARTUP_UPDATE_CHECK=1` was set on GUI launches to avoid network update checks. `ZENKAI_DEBUG_DOM=1` was set on render-verification launches; it intentionally emits one `WARN`-level `[webview] DOM: ...` line through the bridge `debug:log` handler when the built-in screenshot triggers. That is the only WARN in non-crash logs.
- Built-in `ZENKAI_SCREENSHOT_PATH` (with `ZENKAI_SCREENSHOT_DELAY_MS=2500` unless noted) was used to verify actual page rendering, DOM text, and the graceful `UserEvent::Quit` path. PNG metrics were verified with Pillow (size, SHA-256, unique colors, non-black/non-uniform fraction, stddev).
- This host's default session runs the candidate on native Wayland (no X11 window visible in `xwininfo`). For pixel-level window timing and `WM_DELETE_WINDOW` close/reopen, the same candidate was launched with `GDK_BACKEND=x11`, `WAYLAND_DISPLAY` unset, `DISPLAY=:1`; default Wayland launches were also verified separately.
- Process sampling read the candidate PID tree from `/proc` every 50 ms (main + descendants). Orphan checks verified every observed PID/starttime was gone after exit; only candidate PIDs were ever signalled. `dbus-monitor`, `xdg-mime`, and `update-desktop-database` exist on the host.
- Disk remained 2.8 GiB free / 99% used before and after; no builds/package installs were run.

## 1. Cold Launch & First-Window Rendering

### X11 backend — spawn to first non-blank frame (5 sequential isolated cold launches)

Launch command (per run):  
`ZENKAI_WEB_DIR="$PWD/out/renderer" ZENKAI_DISABLE_STARTUP_UPDATE_CHECK=1 ZENKAI_DEBUG_DOM=1 ZENKAI_SCREENSHOT_PATH=artifacts/.../logs/startup-cold-x11-N.png ZENKAI_SCREENSHOT_DELAY_MS=2500 GDK_BACKEND=x11 ./rust/target/debug/zenkai-ui --data-dir /tmp/hostqa-agent2-cold-x11-N/data`

| Run | Window created (ms) | Window viewable (ms) | First non-blank frame (ms) | Spawn→exit (ms) | Exit | Screenshot PNG      | Colors | Non-blank |
| --: | ------------------: | -------------------: | -------------------------: | --------------: | ---: | ------------------- | -----: | --------- |
|   1 |              151.90 |               204.54 |                **1018.08** |         2956.56 |    0 | 195,008 B, 1280x640 | 12,064 | yes       |
|   2 |              142.93 |               188.52 |                 **946.00** |         2893.04 |    0 | 71,545 B, 1280x640  |    980 | yes       |
|   3 |              146.27 |               201.94 |                **1007.41** |         2923.72 |    0 | 75,012 B, 1280x640  |    989 | yes       |
|   4 |              158.58 |               210.27 |                 **995.03** |         2910.08 |    0 | 68,036 B, 1280x640  |    984 | yes       |
|   5 |              160.22 |               212.44 |                **1037.86** |         2930.99 |    0 | 68,877 B, 1280x640  |    984 | yes       |

- **First non-blank frame:** median **1007.41 ms**, min 946.00 ms, max 1037.86 ms. Window creation 142.93–160.22 ms; viewable 188.52–212.44 ms.
- Actual page render confirmed for every run: PNG non-blank (unique 984–12,064 colors, stddev ~38 per channel, up to 255), and DOM log text contains the homepage (`/`, `Zenkai`, `API`, `Community`, “What are you in the mood for?”, anime/manga/novel cards). No blank/error frame captured.
- Built-in screenshot artifact was written at ~2842–2878 ms after spawn (2,500 ms configured delay + ~343–378 ms snapshot/write/exit overhead); exit code 0 on all runs; no orphans; `--self-check` passed (`recovered=false`).

### Default Wayland session — repeated isolated cold launches (5 runs)

Same command without `GDK_BACKEND=x11`/`WAYLAND_DISPLAY` override; native Wayland has no X11 window handle for `xwininfo`, so this table reports spawn→screenshot-write latency at the configured 2500 ms delay, not first-paint latency.

| Run | Spawn→screenshot mtime (ms)* | Spawn→exit (ms) | Exit | Max procs | Peak tree RSS (KB) | Median tree RSS (KB) | CPU time (s) | Avg CPU %** | Screenshot PNG      | Colors |
| --: | ---------------------------: | --------------: | ---: | --------: | -----------------: | -------------------: | -----------: | ----------: | ------------------- | -----: |
|   1 |                      2900.43 |         2955.00 |    0 |         3 |            507,960 |              481,910 |         1.94 |        65.7 | 68,036 B, 1280x640  |    984 |
|   2 |                      2887.49 |         2941.33 |    0 |         3 |            509,636 |              485,734 |         2.00 |        68.0 | 68,036 B, 1280x640  |    984 |
|   3 |                      2878.72 |         2934.05 |    0 |         3 |            515,532 |              485,136 |         2.10 |        71.6 | 68,036 B, 1280x640  |    984 |
|   4 |                      2906.45 |         2972.72 |    0 |         3 |            521,252 |              490,048 |         2.16 |        72.7 | 127,019 B, 1280x640 |  1,558 |
|   5 |                      2894.31 |         2943.15 |    0 |         3 |            508,548 |              484,836 |         1.93 |        65.5 | 68,036 B, 1280x640  |    984 |

\* Includes the configured 2,500 ms screenshot delay; subtract delay for ~378–406 ms scheduling/snapshot overhead. First-paint timing is reported by the X11-backend runs above.  
\** Sum of max per-process CPU ticks (all candidate tree PIDs, CLK_TCK=100) divided by spawn→exit wall time.

- All 5 native-Wayland screenshots are non-blank 1280x640 PNGs; DOM text captures the full homepage. Exit 0, no orphans, logs show 1 intentional debug WARN and 0 errors, `--self-check` ok (`recovered=false`).
- Across all 10 repeated launches: observed process tree max count **3** (`zenkai-ui`, `WebKitNetworkProcess`, `WebKitWebProcess`); peak total tree RSS **503.8–521.3 MB**; median sampled tree RSS **481.9–495.3 MB**. Per-process peak RSS ranges: `zenkai-ui` 177.3–189.3 MB, `WebKitWebProcess` 255.9–274.8 MB, `WebKitNetworkProcess` 65.6–69.7 MB. Total CPU time per launch **1.91–2.40 s**, average CPU **65.5–81.2%** over the run (including the 2.5 s idle wait until screenshot). No orphan `zenkai-ui`/WebKit/dbus-monitor processes remained after any run.

## 2. Normal Shutdown & Window Close/Reopen

Isolated data dir `/tmp/hostqa-agent2-close/data`, X11 backend, normal GUI (no screenshot). Closed by sending `WM_DELETE_WINDOW` ClientMessage to the candidate's main X11 window (`0x800001`).

|                    Launch | First non-blank (ms) | X11 window capture                        | Close action       | Exit code | Time from close request to exit | Window gone | Orphans | `--self-check`        |
| ------------------------: | -------------------: | ----------------------------------------- | ------------------ | --------: | ------------------------------: | ----------- | ------- | --------------------- |
|               1 (initial) |              1028.03 | 68,666 B, 1280x640, 970 colors, non-blank | `WM_DELETE_WINDOW` |         0 |                        32.27 ms | yes         | none    | ok, `recovered=false` |
| 2 (reopen, same data dir) |               976.08 | 185,008 B, 1280x640, non-blank            | `WM_DELETE_WINDOW` |         0 |                        31.83 ms | yes         | none    | ok, `recovered=false` |

- Graceful window close path: `CloseRequested` → `cleanup_on_exit` → exit **0** in ~32 ms; process does not linger in tray; closing last window shuts the app down.
- Reopen via same `--data-dir` produced a new window (`pid 1035433`), rendered non-blank, and closed cleanly again. Both logs are 0 bytes (no errors/warnings). SQLite `integrity_check`/`quick_check` = `ok`, 16 tables, 7 migrations.
- Graceful built-in screenshot quit path also exited **0** in all 10 cold runs (~2.9 s spawn→exit with 2.5 s configured delay), with no orphan processes.

### Signal distinction (observed)

| Path                                   | Exit code / signal |                          Time | Orphans              | Self-check            |
| -------------------------------------- | ------------------ | ----------------------------: | -------------------- | --------------------- |
| `WM_DELETE_WINDOW` (graceful)          | 0                  |                  31.8–32.3 ms | none                 | ok                    |
| Built-in screenshot `Quit` (graceful)  | 0                  | ~2.9 s (includes 2.5 s delay) | none                 | ok                    |
| `SIGTERM` to root only (`pid 1037469`) | -15 (signal 15)    |                      31.98 ms | none                 | ok                    |
| `SIGKILL` to root only (`pid 1036982`) | -9 (signal 9)      |                     immediate | none after 0.5 s/2 s | ok, `recovered=false` |

## 3. Rust Process Startup/Shutdown, CLI, SQLite & IPC Initialization

Commands and outputs saved as `startup-cli-help.txt`, `startup-cli-version.txt`, `startup-cli-selfcheck-fresh.txt`, `startup-cli-probe.txt`.

- `--help`: exit 0; exposes `--help/-h`, `--version`, `--probe`, `--self-check [--data-dir D]`, `--playback-smoke`, `--apply-update`, `--route`, `--data-dir`, `--gpu-bench`, `--realtime-bench`, `--playback-matrix`, `--soak-720p`.
- `--version`: exit 0, `zenkai-ui 1.3.0`.
- `--self-check --data-dir /tmp/hostqa-agent2-cli/data` on a fresh directory: exit 0, `self-check ok version=1.3.0 db=/tmp/hostqa-agent2-cli/data/zenkai.db recovered=false`. Created a 131,072-byte `zenkai.db` (journal mode `wal`; 16 tables; 7 migrations versions 1–7; `PRAGMA integrity_check`/`quick_check` = `ok`).
- `--probe`: exit 0 in 223 ms; detected `AMD Radeon Graphics (RADV RENOIR)` Vulkan plus llvmpipe/GL, `libmpv_available=true`, `desktop_tray_indicator_present=true`, `discord_ipc_socket_present=false`. Probe log contains wgpu/Vulkan INFO lines only, no errors.
- IPC initialization: built-in `debug:log` bridge payload from the webview was received and logged (`[webview] DOM: / | text=...`) on every DEBUG_DOM launch; homepage DOM loaded over the custom `zenkai-app://localhost/` protocol. No `Invalid bridge IPC payload` or bridge warnings/errors in any run.
- Error scan: 0 ERROR lines across all non-crash functional runs (CLI, cold X11/Wayland, close/reopen, SIGTERM, socket, abnormal relaunch). Normal GUI logs without DEBUG_DOM are empty (0 bytes). Expected crash-test ERROR lines are listed below.

## 4. Renderer Crash Recovery (WebKitWebProcess)

Isolated `--data-dir` profiles; only the candidate's own child `WebKitWebProcess` PID was killed with `SIGKILL`; main process PID was untouched.

### Single WebKitWebProcess kill

- Main PID `1035803`; initial WebKitWebProcess PID `1035886`; killed at 2867.33 ms after spawn.
- Replacement WebKitWebProcess PID `1036019` appeared **54.46 ms** after kill.
- Log (`startup-renderer-crash.log`): `ERROR zenkai_ui::webview: WebKitGTK web process terminated (reason=Crashed, count=1)` at `06:19:19.218515Z`.
- Built-in screenshot at 11 s (`startup-renderer-crash.png`): 1280x640, 236,661 B, 5,929 colors, non-blank; DOM log shows the normal homepage (`/` + `Zenkai`/`API`/card text), proving reload rendered the app.
- Exit code 0 at 11,509 ms (includes 11 s delay); max process tree 3; peak RSS 529,804 KB; CPU 5.63 s; no orphans; `--self-check` ok (`recovered=false`).

### Rapid repeated kills (3× within 30 s → fallback recovery page)

- Main PID `1036219`; screenshot delay 17,000 ms; kills at 2869.43 ms (`1036302`), 4126.00 ms (`1036417`), 5382.10 ms (`1036511`); replacements spawned in ~54 ms each (`1036417`, `1036511`, `1036601`).
- Log (`startup-renderer-rapid-crash.log`): three `ERROR ... WebKitGTK web process terminated (reason=Crashed, count=1/2/3)` lines at `06:19:31.226217Z`, `06:19:32.481402Z`, `06:19:33.740626Z`.
- After count=3, fallback recovery page loaded. Final screenshot (`startup-renderer-rapid-crash.png`): 1280x640, 19,192 B, 701 colors, non-blank; DOM log text: `Renderer Recovery Needed | The WebKitGTK renderer process exited unexpectedly (Crashed). | Reload Zenkai...`.
- Exit code 0 at 17,429.76 ms; max process tree 4 during crash/reload transitions; peak RSS 511,840 KB; CPU 4.71 s; no orphans; `--self-check` ok (`recovered=false`).
- **Not verified:** clicking the fallback page's “Reload Zenkai” button was not exercised; only automatic reloads and fallback-page display/DOM were verified.

## 5. Relaunch After Abnormal Termination (same `--data-dir`)

Profile `/tmp/hostqa-agent2-abnormal/data`.

1. Initial isolated normal X11 launch (PID `1036982`) rendered first non-blank frame in 969.12 ms; `SIGKILL` sent to root PID only.
2. Process exited `-9`; no orphan child remained at 0.5 s or 2 s. Remaining DB files: `zenkai.db` (4,096 B), `-shm` (32,768 B), `-wal` (210,152 B).
3. `--self-check --data-dir` after kill: exit 0, `self-check ok ... recovered=false`; SQLite `integrity_check`/`quick_check` = `ok`, 16 tables, 7 migrations, journal mode `wal`. No corruption or quarantine file.
4. Relaunched same `--data-dir` in default Wayland env with built-in screenshot (`startup-abnormal-relaunch.png`): PID `1037228`, exited 0 at 2,925.78 ms (includes 2.5 s delay), 1280x640 PNG 68,036 B / 984 colors / non-blank, DOM homepage loaded, max 3 processes, peak RSS 509,864 KB, CPU 1.91 s, 1 debug WARN / 0 errors, no orphans.
5. Post-relaunch `--self-check` ok (`recovered=false`); SQLite `integrity_check` = `ok`, 16 tables, 7 migrations.

## 6. Stale Single-Instance Socket Recovery (safely isolated)

**Source inspection:** `zenkai_core::os_hooks::single_instance_socket_path()` computes `(XDG_RUNTIME_DIR or std::env::temp_dir()) / zenkai-desktop-instance.sock` (`rust/crates/zenkai-core/src/os_hooks.rs:28-33`). `start_single_instance_listener()` unlinks any existing path then binds the Unix socket (`os_hooks.rs:58-80`). The listener is only started when `--data-dir` is absent and `ZENKAI_SCREENSHOT_PATH` is absent (`rust/crates/zenkai-ui/src/webview.rs:547-548, 585-591`); `try_forward_to_running_instance()` connects, writes `FOCUS`/deep-link, and makes the second process exit 0 (`rust/crates/zenkai-ui/src/main.rs:552-557`). Graceful cleanup unlinks the socket (`webview.rs:531-533`).

**Safe isolation:** possible entirely via env/temp — `XDG_RUNTIME_DIR=/tmp/hostqa-agent2-socket/run` (0700), plus isolated `HOME`/`XDG_DATA_HOME`/`XDG_CONFIG_HOME`/`XDG_CACHE_HOME`/`XDG_STATE_HOME` under `/tmp/hostqa-agent2-socket/`. No production path was touched; production `/run/user/1000/zenkai-desktop-instance.sock` is a pre-existing stale socket (mtime 2026-12-18 00:32:47 +0530, inode 438) and was left untouched.

- **Pre-existing stale socket:** created stale Unix socket at isolated path; `connect()` returned `ECONNREFUSED`.
- **Primary #1 launch** (no `--data-dir`, no screenshot): socket listener started, stale path replaced, window rendered non-blank in 1700.81 ms (first isolated cache/data creation). Socket existed (`is_socket=true`, isolated path). Isolated DB `xdg_data/zenkai-desktop/zenkai.db` created; isolated desktop file `$HOME/.local/share/applications/zenkai-desktop.desktop` created in the isolated home.
- **Second instance forwarding:** second process exited **0** in 33.68 ms with no output while primary stayed alive and window viewable (FOCUS forwarded, no duplicate window).
- **Graceful close primary #1:** `WM_DELETE_WINDOW` → exit 0 in 32.02 ms; socket removed (`exists=false`); no orphans.
- **Abnormal kill / stale socket:** primary #2 (PID `1038131`, rendered 971.20 ms) `SIGKILL`ed → exit `-9`; socket **remained** as stale file (`exists=true`, `is_socket=true`); no orphan children.
- **Primary #3 recovery with stale socket present:** started successfully, rendered non-blank in 1020.88 ms, socket re-bound; second instance exited 0 in 35.48 ms while primary stayed alive/viewable; `WM_DELETE_WINDOW` exited 0 in 31.72 ms and removed socket; no orphans.
- Isolated `--self-check` (using isolated `XDG_DATA_HOME`) ok `recovered=false`; DB `integrity_check`/`quick_check` = `ok`, 16 tables, 7 migrations, WAL. Production snapshot before/after identical.

## Failures / Defects

- **No functional defects or crashes were observed** in cold launch (10 runs), repeated launches, window close/reopen, graceful quit, CLI/self-check/probe, renderer crash recovery, abnormal-kill relaunch, or isolated stale-socket recovery.
- Only expected crash-recovery ERROR logs appeared (`1` single-crash test, `3` rapid-crash test). All other logs had 0 errors; DEBUG_DOM runs had one intentional WARN.

## Limitations / UNVERIFIED Items

1. **Native Wayland first-paint timing:** default session uses native Wayland, so X11 window/pixel polling is unavailable; exact first-paint timing was measured on the candidate under X11 backend (`GDK_BACKEND=x11`, `WAYLAND_DISPLAY` unset). Default Wayland launches were verified via built-in screenshot + DOM, with spawn→screenshot latency reported (includes 2,500 ms delay).
2. **Fallback “Reload Zenkai” button click:** rapid-crash recovery page display and DOM verified; interactive button click not exercised.
3. **Crash recovery_ms:** reported replacement WebKitWebProcess spawn latency (~54 ms); full page reload completion was verified by later screenshot/DOM, not sub-frame timing.
4. **Startup update check path:** disabled via `ZENKAI_DISABLE_STARTUP_UPDATE_CHECK=1` for deterministic offline isolation; update-banner startup path not exercised here.
5. **Build flavor:** candidate is the provided debug binary (`rust/target/debug/zenkai-ui`); timings/RSS reflect this build, not a release/AppImage build.
6. **No unit/E2E test suite was run** (not required for this endpoint; no source changes were made).

## Evidence Index (`artifacts/host-qa/20261218-055352Z/logs/`)

- `startup-result-{cli,cold_x11,cold_wayland,close,crash,abnormal,sigterm,socket,final-state}.json` — raw structured measurements, PIDs, env subsets, stats, DB inspection, production snapshots.
- `startup-cli-{help,version,selfcheck-fresh,probe}.txt` — CLI outputs.
- `startup-cold-x11-{1..5}.{png,log}` — X11 cold-repeat screenshots + raw logs.
- `startup-cold-wayland-{1..5}.{png,log}` — default Wayland cold-repeat screenshots + raw logs.
- `startup-close-reopen-launch{1,2}.{png,log}` — X11 window captures and logs for close/reopen.
- `startup-renderer-crash.{png,log}`, `startup-renderer-rapid-crash.{png,log}` — crash-recovery screenshots + logs.
- `startup-abnormal-termination-{initial,relaunch}.log`, `startup-abnormal-relaunch.png` — abnormal kill + relaunch evidence.
- `startup-sigterm.log` — SIGTERM observation.
- `startup-socket-primary{1,2-killed,3-stale-recovery}.log` — isolated single-instance socket logs.
