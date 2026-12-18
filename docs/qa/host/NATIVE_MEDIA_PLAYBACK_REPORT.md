# Native Media Playback QA Report (Agent 5)

**Status:** PASS with caveats — native libmpv playback, decode fallback, traversal,
pause/play, exact seek, tracks, embedded/external subtitles, EOF, error survival, and
cleanup are measured on this host. Some items are **UNVERIFIED / NOT TESTED** and listed
below (no rebuild/network/account allowed).
**Date:** 2026-12-18 (UTC); runs from `2026-12-18T06:58:45Z` through cleanup
`2026-12-18T07:18:43Z`.
**Candidate under test:** `rust/target/debug/zenkai-ui` (reports `zenkai-ui 1.3.0`),
SHA-256 `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`
(verified before runs, after runs, and after cleanup — unchanged).
**Constraints honored:** no source/config modifications, no rebuilds, no package
installs/sudo/driver/power/audio changes, no downloads, no production AppImage or user
profile touched, no commits/pushes; only owned processes launched/killed and only owned
`/tmp/hostqa-agent5-*` temp dirs removed.

---

## 1. Deliverable & Evidence Index

| Artifact                                            | Path                                                                                                             |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| This report                                         | `docs/qa/host/NATIVE_MEDIA_PLAYBACK_REPORT.md`                                                                   |
| CLI smoke/probe log                                 | `artifacts/host-qa/20261218-055352Z/logs/agent5-cli-smoke.log`                                                   |
| libmpv harness results (JSON)                       | `artifacts/host-qa/20261218-055352Z/playback/agent5-libmpv-harness.json`                                         |
| libmpv harness script (ctypes, mirrors `MpvEngine`) | `artifacts/host-qa/20261218-055352Z/playback/agent5-libmpv-harness.py`                                           |
| Broken-VA fallback probe + log                      | `artifacts/host-qa/20261218-055352Z/playback/agent5-fallback-probe.py`, `.../playback/agent5-fallback-libva.log` |
| Real `zenkai-ui` GUI native-player log              | `artifacts/host-qa/20261218-055352Z/logs/agent5-gui-native-player.log`                                           |
| GUI screenshots (12 PNGs)                           | `artifacts/host-qa/20261218-055352Z/screenshots/agent5-gui-*.png`                                                |
| Evidence metadata / checksum / disk                 | `artifacts/host-qa/20261218-055352Z/logs/agent5-evidence-meta.log`                                               |
| Artificial no-EGL probe panic log                   | `artifacts/host-qa/20261218-055352Z/logs/agent5-probe-noegl-panic.log`                                           |
| Artificial no-EGL WebKit abort log                  | `artifacts/host-qa/20261218-055352Z/logs/agent5-gui-noegl-webkit-abort.log`                                      |
| Cleanup verification                                | `artifacts/host-qa/20261218-055352Z/logs/agent5-cleanup.log`                                                     |

Total evidence directory size: 15 MB (limit <150 MB). Disk observed: ~2.5 GiB free / 99%
at campaign start; 19 GiB free / 87% at cleanup (same check at `2026-12-18T07:18:43Z`);
owned temp dirs removed, candidate checksum unchanged.

Environment facts (measured):

- `libmpv.so.2.2.0` (mpv 0.37.0, libplacebo v6.338.2) at `/usr/lib/x86_64-linux-gnu/libmpv.so.2`;
  headers `/usr/include/mpv/client.h`, `/usr/include/mpv/render.h`.
- `--probe` exit 0: `GPU: AMD Radeon Graphics (RADV RENOIR) vendor=0x1002 device=0x164c backend=Vulkan type=IntegratedGpu init=true buf=true wgsl=true`; also llvmpipe Vulkan and RADV GL; `libmpv_available=true`.
- Real GUI used `out/renderer` via `ZENKAI_WEB_DIR` with isolated `--data-dir` and
  `ZENKAI_MPV_AO=null`; real audio output was not exercised (headless isolated profile).

---

## 2. Source Map (file:line)

### Rust shell native libmpv engine (`zenkai-media`)

- `rust/crates/zenkai-media/src/mpv.rs`
  - `MpvEngine::open(hw_decode)` 104–250; option setup 185–196 (`vo=libmpv`, `ao` from
    `ZENKAI_MPV_AO` else default, `hwdec=auto-safe` when true / `no` when false, `terminal=no`,
    `sub-ass=yes`, `sub-visibility=yes`, `network-timeout=15`, `stream-lavf-o` reconnect opts);
    render context creation 204–231 (SW render API).
  - `cmd` 264–276; `set_prop` 278–286; `get_prop` 288–299.
  - `poll_events` 301–349: START_FILE=6, FILE_LOADED=8, END_FILE=7 (EOF→Ended, STOP→Idle,
    ERROR→`Error("mpv playback error code {code}")` at **328–331**), SHUTDOWN→Idle.
  - `tracks` 351–393; `select_compatible_track_preference` 420–482.
  - `render_rgba_frame` 485–524; `hwdec_current` read 582–586.
  - `add_external_subtitle` 542–550 (validates URL via `validate_media_url`, rejects idle
    core with explicit message, then `sub-add <url> select`); `set_subtitle_delay` 552–557
    (clamps ±60 s); `set_stream_referer` 559–568.
  - `MediaEngine` impl 590–641: `load` 590–597 (URL validation), `play` 599–608 (rejects
    after error if file not loaded), `pause` 610–616, `seek_seconds` 618–625 (non-finite→0,
    `max(0.0)`, `seek %.3f absolute+exact`), `set_audio_track` 627–629 (`aid`),
    `set_subtitle_track` 631–637 (`sid` or `no`).
  - `Drop` 643–658 frees render context before `mpv_terminate_destroy`.
- `rust/crates/zenkai-media/src/lib.rs`
  - `validate_media_url` 90–103 (allows local absolute paths/`file://`, else external URL
    SSRF validation); `libmpv_available` 106–117.
  - Unit tests at lines 131, 138, 156, 168, 190, 481, 587 and mpv.rs tests (e.g. 775/779)
    cover SSRF rejection, subtitle parsing, missing libmpv, idle `sub-add` error,
    track-preference, cycles — **not executed** (no prebuilt test binaries; rebuild
    prohibited).

### Rust shell CLI harness (`zenkai-ui/src/main.rs`)

- `--probe` 313–331; `--version` 335–338; `--playback-smoke` 357–417 — canonicalizes existing
  local path, passes raw string otherwise; **hardcodes `MpvEngine::open(false)` at 374**
  (software decode), 10 s load timeout, 5 s render deadline, non-black check, prints
  `playback-smoke ok width=320 height=180 bytes=230400 hwdec=...`.
- `--realtime-bench` 518–522 / `run_realtime_bench` 942; `--playback-matrix` 524 /
  `run_playback_matrix` 838; `--soak-720p` 530; `bench_realtime_clip_cfg` 657–836 uses
  `MpvEngine::open(hw_decode)` at 669 with `loop-file=inf`, warmup 30 frames, reports hwdec,
  decode_path, fps, p99, dropped-frame budgets, CPU, RSS, temps, GPU busy.
- GUI startup 552–573 (`--data-dir`, `--route`, `ZENKAI_DISABLE_STARTUP_UPDATE_CHECK=1`,
  `webview::run_webview_app`).

### Rust shell playback IPC (`zenkai-ui/src/bridge.rs`, `webview.rs`)

- `BridgeState.mpv: Mutex<Option<MpvEngine>>`, `pending_seek_after_load` 167–168;
  `render_player_frame` 291–371 (clamps 16–3840 / 16–2160; polls mpv; passes frame through
  GPU upscaler only when `ai_upscale_enabled`; on init failure sets 30 s backoff and on
  `process_rgba` error falls through to raw libmpv frame); `snapshot_player_state` 373+;
  `ensure_mpv` 776–781; `gpu:getDiagnostics` 1839.
- IPC handlers: `player:load` 1960–1988 (`hw_decode` from settings default true; pending
  `preservePosition` seek; `set_stream_referer`; `mpv.load`), `player:play` 1989,
  `player:pause` 1998, `player:setUpscale` 2026–2067 (returns
  `{aiUpscale, gpuInitialized}`), `player:renderFrame` 2069–2088, `player:seek` 2089–2100
  (finite/`max(0.0)` clamp only), `player:setMuted` 2101, `player:setVolume` 2108,
  `player:setSpeed` 2128, `player:addSubtitle` 2135–2144, `player:selectTrack` 2145–2153,
  `player:state` 2154–2174.
- Tests exist in bridge.rs (~2749+; real libmpv cycles ~2964;
  `gpu_faults_fall_back_to_normal_playback_and_recover` 3480, behind
  `#[cfg(all(test, feature = "test-fault-injection"))]`) — **not executed**.
- `zenkai-ui/src/webview.rs`: `ZENKAI_WEB_DIR` resolution 75; static assets 543; custom
  `zenkai-app://` protocol `/__player-frame` 664–711 (clamps requested w/h, raw RGBA with
  `X-Zenkai-Frame-W/H`, `X-Zenkai-Upscaled`, `X-Zenkai-Gpu-Ms`; 503 on unavailable),
  `/__proxy` 712+; IPC handler 761+. There is **no external HTTP bridge port**; bridge is
  reachable only from inside the webview custom scheme.

### Renderer integration (shared frontend; bundled into `out/renderer`)

- `src/renderer/src/lib/nativePlayer.ts`: `NATIVE_FRAME_REQUEST_W/H = 1280/720` (42–43);
  `nativePlayerOverlayStatus` 74; `isNativePlayerAvailable` 92–98 (requires
  `window.zenkai.player.load/state`); `nativeFrameUrl` 128;
  `nativePlayableSource` 141–181 (accepts `https://`, absolute POSIX/Windows local paths;
  unwraps proxy wrappers; rejects `http://`, `/proxy?...`, `/api/...`);
  `normalizeNativeSubtitleUrl` 183.
- `src/renderer/src/components/NativePlayerView.tsx`: frame fetch/draw loop 255–312
  (1280×720 canvas, `zenkai-app://localhost/__player-frame`, `ImageData` draw, backoff,
  abort on unmount); keyboard shortcuts 322–355; `seekTo` 369; `togglePlay` 379;
  `toggleUpscale` 449–460 ("GPU unavailable — enhancement off" warning when
  `aiUpscale && !gpuInitialized`); `selectTrack` 462; `attachExternalSubtitle` 472;
  `replay` 493; UI and overlays 516–732 (error overlay 544–557, ended overlay 560–573,
  controls 581–732, Zenkai Vision button ~710).
- `src/renderer/src/pages/WatchPage.tsx` 1202–1290: "Play with native player (libmpv)"
  button `data-testid="watch-native-player"` only when `isNativePlayerAvailable()` and
  `nativePlayableSource(...)`; renders `NativePlayerView` 1258.
- `src/renderer/src/pages/MovieWatchPage.tsx` 604–670: same native-player gating/component.
- `src/renderer/src/pages/DownloadsPage.tsx` 95–108 `handlePlayFile` uses
  `isNativePlayerAvailable()` + `nativePlayableSource(filePath)` → `nativePlayback`;
  Play button 440; `NativePlayerView` 473.

### Shell distinction

- **Rust `zenkai-ui` shell** (`rust/crates/zenkai-ui`): embeds libmpv via `zenkai-media`,
  exposes `window.zenkai.player.*` through webview IPC, frame protocol `/__player-frame`.
  This is the shell exercised end-to-end in the GUI here.
- **Electron shell** (`src/preload/index.ts:24–71`): exposes `window.zenkai` with
  `isDesktop`, `settings`, `downloads`, `rpc`, `app`, `gpu`, etc., and **no `player`
  namespace**, so `isNativePlayerAvailable()` is false and Electron continues to use the
  HTML5/hls.js CinePlayer — **not exercised** in this report.
- **CLI harness** (`--playback-smoke` etc.): direct in-process `MpvEngine` calls without
  webview; uses software decode for `--playback-smoke`.

---

## 3. Measured Results

### 3.1 CLI (`--version`, `--probe`, `--playback-smoke`)

Command log: `logs/agent5-cli-smoke.log` (`2026-12-18T06:58:45Z`).

- `--version` → `zenkai-ui 1.3.0`, exit 0.
- `--probe` → exit 0 (values above). Note: verbose wgpu RADV loader logs on stderr; not a
  failure.
- `--playback-smoke` (software decode by design; fixed 320×180 = 230400 bytes):

| Input                                               | Result                                                                 | wall_s | maxrss_kb | Exit |
| --------------------------------------------------- | ---------------------------------------------------------------------- | ------ | --------: | ---: |
| `simple.mp4` (created fixture, 5 s h264+AAC)        | `playback-smoke ok width=320 height=180 bytes=230400 hwdec=Some("no")` | 0.39   |    123388 |    0 |
| `multi.mkv` (created fixture, 6 s, 2 audio + 2 SRT) | same ok, `hwdec=Some("no")`                                            | 0.55   |    121804 |    0 |
| `tests/e2e/fixtures/tiny.mp4`                       | same ok, `hwdec=Some("no")`                                            | 0.36   |    110724 |    0 |
| `tests/e2e/fixtures/test-1440p.mp4`                 | same ok, `hwdec=Some("no")`                                            | 0.45   |    259628 |    0 |
| `missing.mp4`                                       | `Error: native playback smoke error: mpv playback error code -13`      | 0.09   |     83144 |    1 |
| `corrupt.mp4` (200 KB random)                       | `... error code -17`                                                   | 0.15   |     97232 |    1 |
| `notmedia.txt`                                      | `... error code -17`                                                   | 0.11   |     96472 |    1 |
| directory `/tmp/.../fixtures`                       | `... error code -17`                                                   | 0.14   |     97896 |    1 |

- `--realtime-bench` / `--playback-matrix` / `--soak-720p`: **NOT RUN** — they require
  `tests/e2e/fixtures/test-720p.mp4`, `test-1080p.mp4`, `test-4k.mp4` which are absent from
  the repo (only `test-1440p.mp4` and `tiny.mp4` exist), and adding them would modify the
  repo. Agent 4 covered broad GPU benchmarks (`gpu/agent4-gpu-bench-monitor.log`).

### 3.2 libmpv harness (mirrors `MpvEngine` options/calls; NOT the app binary)

Script `playback/agent5-libmpv-harness.py`, JSON `playback/agent5-libmpv-harness.json`.
Options mirror `mpv.rs:185-196` (`vo=libmpv`, `ao=null`, `hwdec=auto-safe|no`, `terminal=no`,
`sub-ass=yes`, `sub-visibility=yes`, `network-timeout=15`, `stream-lavf-o=...`), SW render
context, `loadfile replace`, `seek ... absolute+exact`, property reads, `track-list/*`.
Because no prebuilt app test binaries exist and rebuild is prohibited, this is the only
measured path for seek/tracks/subtitle/error internals; marked as harness evidence.

#### Decode + SW render loop (1280×720 render requested)

| Case                                      | `hwdec-current` | frames ok / elapsed | fps loop | avg / p99 ms  |    time-pos advance | CPU % |  RSS KB | GPU busy % | temps °C (amdgpu / k10temp) | drops (frame/decoder) |
| ----------------------------------------- | --------------- | ------------------: | -------: | ------------- | ------------------: | ----: | ------: | ---------: | --------------------------- | --------------------- |
| `test-1440p.mp4` (2560×1440), `auto-safe` | **vaapi-copy**  |         91 / 3.02 s |    30.13 | 33.08 / 35.24 | 0.067→3.067 (3.0 s) |  98.7 |  525724 |       15.1 | 46.0 / 50.5                 | 1 / 0                 |
| `test-1440p.mp4`, `hwdec=no`              | no              |        91 / 3.002 s |    30.31 | 32.91 / 35.17 | 0.033→3.033 (3.0 s) |  85.3 | 1056828 |       16.2 | 47.0 / 55.9                 | 1 / 0                 |
| `multi.mkv` (640×360), `auto-safe`        | **vaapi-copy**  |          73 / 3.0 s |    24.33 | 40.94 / 44.44 |             0→3.042 |  38.7 | 1139784 |       10.6 | 47.0 / 54.1                 | 1 / 0                 |
| `multi.mkv`, `hwdec=no`                   | no              |        73 / 3.001 s |    24.33 | 41.02 / 42.46 |             0→3.042 |  32.7 | 1129780 |       12.7 | 46.0 / 53.1                 | 1 / 0                 |

Note: harness loop is not rAF-paced/display-vsync like the GUI; its frame count is
render-request throughput, not an app FPS benchmark. `hwdec-active` property returned
absent (`None`) on this mpv build; `hwdec-current` is the effective indicator.

#### Hardware-unavailable graceful fallback (broken VA-API driver env)

`LIBVA_DRIVER_NAME=invalid LIBVA_DRIVERS_PATH=/nonexistent python3 .../agent5-fallback-probe.py`
on `test-1440p.mp4` (with `hwdec=auto-safe`):

- exit 0; stderr warning `Failed to open VDPAU backend libvdpau_nvidia.so` (harmless probe).
- `loaded=true`, **`hwdec-current="no"`**, `render_ok_frames=273` in 2.0 s (harness unpaced,
  `fps=135.03`, avg 7.31 ms / p99 33.53 ms), time-pos `0.0 → 1.966667` (~real time),
  avg GPU busy 12.4%, frame drop 0 / decoder drop 0. → auto-safe falls back to software
  decode and continues rendering frames.

#### Controls, tracks, subtitles, seek, EOF (`multi.mkv`, `auto-safe`)

- Load: `loadfile` → `playing` on FILE_LOADED; duration 6.023 s; `hwdec-current=vaapi-copy`;
  first frame 640×360 RGBA 921600 bytes, non-black sampled pixels 57467 (of 57600 samples).
- Track discovery (`track-list`): video id 1 h264 selected; audio id 1 `eng` "English Main"
  selected, id 2 `jpn` "Japanese Commentary" not selected; subtitle embedded id 1 `eng`
  "English Signs" selected, id 2 `eng` "English Full" not selected. All external=false.
- Pause/resume: progression before pause 0.041 s; after `pause=yes` pos stayed 0.083 →
  0.083 over ~0.6 s render loop (drift **0.0 s**); after `pause=no` advanced 1.542 s and
  state resumed. (App `play()` rejects after Error if not loaded at `mpv.rs:599-608`.)
- Exact seeks:
  - forward to 4.5: rc 0, reached 4.5 in **0.007 s** (frame after seek non-black 57469).
  - backward to 1.0: rc 0, reached in **0.218 s**.
  - scrub 2.5 → 4.0 → 1.5 → 3.0: each rc 0, arrival 0.204 / 0.232 / 0.218 / 0.234 s,
    final pos equal to target.
  - out-of-range raw seek 999.0 on 6 s clip: rc 0, observed `time-pos=999.0` while state
    still `playing` (no upper clamp in `seek_seconds`); raw negative `-5.000` rc 0;
    raw `nan` rc **-4** (mpv invalid parameter). App layer clamps non-finite/negative to
    0.0 before calling mpv (`bridge.rs:2089-2100`, `mpv.rs:618-625`).
- Track selection: `aid=2` rc 0 → selected audio changed to id 2 "Japanese Commentary"
  (id 1 deselected); `sid=1` rc 0 selects id 1; `sid=no` rc 0 turns subtitles off.
  Rendered frame difference when subtitle id 1 on vs off at 0.6 s: 3488 sampled byte
  differences (out of 14400 sampled) — subtitle rendering visibly changes output.
- External subtitles:
  - `sub-add ext_good.srt select` rc 0 → new external track id 3 title `ext_good.srt`
    selected; frame differs from no-sub frame by 3461 sampled bytes.
  - `sub-add ext_bad.srt select` (non-SRT content) rc **-12**; missing `nope.srt` rc **-12**;
    `http://127.0.0.1:9/x.srt` rc **-12** at raw mpv command layer.
  - raw `sub-add` before load rc **-12**; app guards this in
    `MpvEngine::add_external_subtitle` (`mpv.rs:542-550`) with explicit error
    `"cannot add external subtitle: no media file is loaded ..."` (source-verified; test not
    executed). App also rejects SSRF/non-local URLs via `validate_media_url` before command.
- Properties (app setter equivalence): `speed=1.50` rc 0 (`speed=1.500000`), `mute=yes`
  rc 0, `volume=80` rc 0 (`80.000000`). Subtitle delay clamp ±60 s reviewed in source
  (`mpv.rs:552-557`); not directly forced in harness.
- EOF/stop/close: after seek to 5.2 s, END_FILE reason EOF reached in 0.8 s → state
  `ended`, `file_loaded=false`, `eof-reached` property returned null (mpv build property
  read returned None; state machine uses END_FILE). Render after EOF still returned a frame
  (last frame/hold). `set pause=no` after EOF rc 0; state stayed `ended` (app `play()`
  only guards Error state, not Ended — not tested through GUI). Engine close freed render
  context then terminated mpv cleanly (no lingering processes).
- Natural playback EOF (no seeks) on `simple.mp4`: `hwdec-current=vaapi-copy`, duration
  5.023 s, sampled time-pos 0.0, 0.92, 1.83, 2.75, 3.67, 4.58; EOF reached at **5.24 s**
  wall → state `ended`.

#### Load error handling + mid-playback failure/recovery

| Case         | Outcome                                   |     Time to error | State            | Exit/cleanup |
| ------------ | ----------------------------------------- | ----------------: | ---------------- | ------------ |
| missing file | loadfile rc 0 then END_FILE error **-13** | immediate (0.0 s) | `error:code -13` | close clean  |
| corrupt.mp4  | END_FILE error **-17**                    |           0.038 s | `error:code -17` | close clean  |
| notmedia.txt | END_FILE error **-17**                    |           0.004 s | `error:code -17` | close clean  |
| directory    | END_FILE error **-17**                    |           0.041 s | `error:code -17` | close clean  |

- After load error: duration null; `set pause=no` rc 0; render still returned placeholder
  without crash; engine closed cleanly.
- Mid-playback failure: while `simple.mp4` was loaded/playing, `loadfile corrupt.mp4` →
  state `error:code -17`, loaded=false. Reloading `multi.mkv` recovered to `loaded=true`,
  state `playing`. (Initial pre-decode render returned sampled non-black 0 because script
  rendered before first decoded frame; not a playback defect.)

### 3.3 Real `zenkai-ui` GUI native player (`/downloads` route)

Full details/log: `logs/agent5-gui-native-player.log`; screenshots in
`screenshots/agent5-gui-*.png`. Isolated Xvfb `:77` 1440×900, isolated profile
`/tmp/hostqa-agent5-data2`; completed download rows injected into that isolated DB pointing
at local fixtures. Exact launch command/environment recorded in log (real candidate binary,
`ZENKAI_WEB_DIR=out/renderer`, `--data-dir`, `--route /downloads`, `ZENKAI_MPV_AO=null`).

Measured/observed:

- Real webview rendered `/downloads` non-blank (638 unique colors).
- Clicking Play opened `NativePlayerView`: real test pattern frames shown on 1280×720
  canvas (displayed 1120×630), time `00:00:02.500 / 0:06` frame 60 captured at
  `07:03:58Z`, one second after `07:03:57Z` capture; frame-region diff bbox `(0,0,1120,630)`.
  Rendered embedded subtitle "Embedded Signs Line" visible. Controls showed audio
  "English Main", subtitle "English Signs", hwdec label **`vaapi-copy`** (real app using
  `hw_decode=true` default from `zenkai-core/src/storage.rs:146`). `/proc/<pid>/fd` showed
  `/tmp/hostqa-agent5-fixtures/multi.mkv` open.
- Pause: button switched to "Play"; two captures 1.5 s apart at `00:00:01.125` frame 27
  had frame-region diff bbox `None` (frozen). Audio select changed UI to "Japanese Comr..."
  while paused; Replay restarted from ended overlay; ended state shows "Playback finished"
  - Replay after natural EOF (`07:04:17Z`). GUI slider seek to a specific target was
    **not independently verified** (see UNVERIFIED); libmpv harness measured seek.
- Zenkai Vision toggle while playing (`long.mkv`, 42 s fixture): button inactive→active
  (green-pixel signal 0→1551); RADV Vulkan adapter initialized at `07:13:31.806Z`; app RSS
  276176→361732 KB; frames kept advancing after toggle (diff bbox `(1,4,1128,638)` for
  before→after and after→+1 s); video at `00:00:03.125` with subtitle visible and hwdec
  `vaapi-copy`; `aiUpscale=1` persisted. Also captured earlier active capture at 2.750 s
  (`agent5-gui-native-zenkai-vision-active.png`) with Japanese audio/Subtitles off.
- Errors through real GUI: corrupt fixture Play → overlay **`mpv playback error code -17`**
  - Retry; missing fixture → **`mpv playback error code -13`** + Retry; app stayed alive;
    both screenshots captured (`07:07:47Z`, `07:07:51Z`).
- Cleanup/close: Close overlay released fixture file handle (`/proc/<pid>/fd` grep count
  0), no `mpv`/`ffmpeg` child processes; closing app via X11 `WM_DELETE_WINDOW` exited
  process cleanly and WebKit children disappeared. No orphan processes after runs.

---

## 4. Fail-Safe Assessment (Video Continues If GPU Enhancement Fails)

- **Decode engine hw→sw fallback (Measured, runtime):** with broken VA-API env,
  `hwdec=auto-safe` reported `hwdec-current=no`, loaded and rendered frames while time
  advanced (see 3.2 fallback probe). Normal host uses `vaapi-copy`.
- **Zenkai Vision GPU enhancement (Partially Verified):**
  - Source path is fail-safe: `bridge.rs:291-371` falls back to the raw libmpv frame on
    upscaler init failure (with 30 s backoff) and on `process_rgba` error;
    `player:setUpscale` returns `gpuInitialized:false` instead of failing
    (`bridge.rs:2026-2067`); `NativePlayerView.tsx:449-460` shows amber
    "GPU unavailable — enhancement off" while the canvas render/fetch loop keeps running.
  - Existing fault-injection unit test `gpu_faults_fall_back_to_normal_playback_and_recover`
    (`bridge.rs:3480`, requires `test-fault-injection` feature) — **NOT RUN**.
  - Runtime forced-failure attempt: `WGPU_BACKEND=dx12` did not disable Vulkan (wgpu 23
    `Instance::default()` still created RADV adapter), so that run exercised the successful
    path, not failure. Adding `VK_ICD_FILENAMES=/nonexistent` made wgpu fall back to GL
    (probe exit 0, `backend=Gl`). Adding `__EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent` made
    `--probe` **exit 101** with panic inside `wgpu-hal-23.0.1/src/gles/egl.rs:899:88`
    (`Option::unwrap()` on None), and the GUI under that env was blank because WebKit
    itself aborted with `Could not create default EGL display: EGL_BAD_PARAMETER. Aborting...`.
    So app-level runtime fault-injection for GPU enhancement **UNVERIFIED**; the artificial
    no-EGL probe panic is recorded as a third-party robustness observation.
  - Normal GPU path while Zenkai Vision active: video kept advancing in real GUI (measured).

---

## 5. Defects / Findings

| ID  | Severity            | Finding                                                                                                                                                                                                                                                       | Evidence / Repro                                                                                                                                          |
| --- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | Minor UX            | User-facing playback errors expose raw numeric mpv codes (`mpv playback error code -13` / `-17`) instead of human-readable meanings.                                                                                                                          | `mpv.rs:328-331`; GUI overlays `screenshots/agent5-gui-native-error-corrupt.png`, `...-missing.png`; CLI log. Repro: Play corrupt or missing local file.  |
| D2  | Tooling gap         | `--playback-smoke` hardcodes software decode (`MpvEngine::open(false)`) so CLI smoke always prints `hwdec=Some("no")` and cannot smoke-test VA-API/hw path.                                                                                                   | `main.rs:374`; `logs/agent5-cli-smoke.log` all 4 ok cases `hwdec=Some("no")`.                                                                             |
| D3  | Tooling gap         | `--realtime-bench`, `--playback-matrix`, `--soak-720p` depend on repo fixtures `test-720p.mp4`/`test-1080p.mp4`/`test-4k.mp4` that are not present; commands not runnable without adding files to repo.                                                       | `main.rs:518-530`, `838+`; repo fixture listing only `test-1440p.mp4`, `tiny.mp4`.                                                                        |
| D4  | Minor robustness    | `seek_seconds` clamps non-finite/negative to 0 but does not clamp upper bound to duration; `absolute+exact` seek 999 s on 6 s clip returned rc 0 and `time-pos=999.0` while still `playing` in harness. Raw `nan` rejected with -4 by mpv; app clamps before. | `mpv.rs:618-625`, `bridge.rs:2089-2100`; harness JSON `control_tracks_seek_eof.seek_beyond_duration` / `seek_nan_raw`.                                    |
| D5  | Minor               | External subtitle with malformed/missing file returns raw libmpv command error `-12` from `sub-add` (app returns `MpvError::ApiError(-12)` without friendly mapping); idle-core case is already descriptive.                                                  | `mpv.rs:542-550`; harness `external_subtitles.sub_add_bad_content_rc=-12`, `sub_add_missing_file_rc=-12`; GUI external-subtitle error path not exercised. |
| D6  | Info (architecture) | Electron preload exposes no `window.zenkai.player`, so native libmpv player is Rust-shell-only; Electron continues HTML5 CinePlayer by design (`isNativePlayerAvailable` false).                                                                              | `src/preload/index.ts:24-71`; `nativePlayer.ts:92-98`; not a regression.                                                                                  |
| D7  | Info/third-party    | Under artificial no-EGL env (`__EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent` + no Vulkan ICD), `--probe` exits 101 due to panic in `wgpu-hal` 23.0.1 `gles/egl.rs:899`; GUI cannot be used for fail-safe test there because WebKit aborts on EGL display.       | `logs/agent5-probe-noegl-panic.log`, `logs/agent5-gui-noegl-webkit-abort.log`.                                                                            |

---

## 6. UNVERIFIED / NOT TESTED (Explicit)

- **NOT TESTED:** Rust `cargo test` unit/integration tests (including libmpv cycles and
  `gpu_faults_fall_back_to_normal_playback_and_recover`) — no prebuilt test binaries in
  `rust/target/debug/deps`; rebuild prohibited.
- **NOT TESTED:** Native player via WatchPage / MovieWatchPage streaming flows (requires
  production content/account/network; dubs, remote subtitle lists, proxy URLs, referer
  handling through those pages).
- **NOT TESTED:** Electron shell HTML5/CinePlayer playback and Electron native-player
  fallback behavior (Electron has no `window.zenkai.player` by design).
- **NOT RUN:** `--realtime-bench`, `--playback-matrix`, `--soak-720p` (missing repo
  fixtures; adding files would modify repo).
- **NOT VERIFIED:** App-runtime forced GPU/WebGPU enhancement failure fail-safe (fault
  injection compiled out; artificial env breaks WebKit or panics wgpu-hal in `--probe`).
  Source path reviewed and normal-toggle runtime behavior measured, but failure path is
  unverified at app runtime.
- **NOT VERIFIED:** Specific-target seek via GUI slider (drag occurred only after natural
  EOF in run 1); seek behavior was measured via libmpv harness and source/bridge review.
- **NOT VERIFIED:** External subtitle add/select/off and subtitle delay via real GUI; only
  libmpv harness measured external SRT add/select/off/diff. GUI audio track switch was
  observed; GUI embedded subtitle on/off not independently captured.
- **NOT VERIFIED:** Speed/fullscreen/volume/mute controls via real GUI (properties set in
  harness; controls present in source/UI).
- **NOT VERIFIED:** Mid-playback corrupt-file failure and reload recovery through real GUI
  (harness verified reload recovery; GUI verified separate corrupt/missing initial loads).
- **NOT TESTED:** Network streaming URLs, HTTP reconnect, referer propagation, remote
  subtitle URLs, and runtime SSRF rejection (no network/downloads allowed; source review
  only).
- **NOT VERIFIED:** A/V sync/audio output (audio output deliberately disabled with
  `ao=null` / `ZENKAI_MPV_AO=null` in headless isolated profile; no audible verification).
- **NOT TESTED:** Non-AMD GPUs/platforms (NVIDIA/Intel/Apple Silicon), Windows/macOS
  packaging paths; only this host's AMD Radeon Graphics (RADV RENOIR) integrated GPU was
  exercised.
- **Hardware claim scope:** Host AMD Radeon Graphics (RADV RENOIR) VA-API decode is
  **Physically Verified on this host only** (real libmpv `hwdec-current=vaapi-copy` plus
  GUI hwdec label `vaapi-copy` and frame rendering). No other GPU/platform is claimed.
