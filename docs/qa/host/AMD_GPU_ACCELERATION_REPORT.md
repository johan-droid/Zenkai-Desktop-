# AMD GPU Acceleration Qualification — HP 15s (Ryzen 5 5500U / Lucienne)

- **Host**: HP Laptop `15s-eq2xxx`, Pop!_OS 24.04 LTS, kernel `7.2.15-76070215-generic`
- **GPU**: AMD Radeon Graphics (Lucienne/Renoir, `1002:164c`, rev c2), amdgpu, Mesa `26.1.6`, RADV RENOIR (Vulkan API `1.4.354`), VA-API `1.20` via `radeonsi_drv_video.so`, 512 MiB VRAM carveout + 8.02 GB GTT
- **Session**: Wayland (`wayland-1`, `DISPLAY=:1` XWayland)
- **Candidate binary**: `rust/target/debug/zenkai-ui` (`zenkai-ui 1.3.0`; debug build), SHA-256 `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`
- **Candidate source**: branch `integration/web-upstream-202612`, HEAD `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`, dirty worktree `0ac4ff6bdac11fdcfe11a9d51fbeda4d72d7aac8cc9ff29eee1a8a07ec44c0e8`
- **Reference production AppImage** (read-only, never run or modified): `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage`, SHA-256 `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152`
- **Evidence root**: `artifacts/host-qa/20261218-055352Z/` (this agent's files: `agent4-*` only; 67 files, 736,000 bytes)
- **Test window (UTC)**: `2026-12-18T06:39:01Z` – `2026-12-18T06:54:34Z`

## Verdict

| Area                                                     | Result                 | Basis                                                                                                                                                                                                        |
| -------------------------------------------------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| AMD Vulkan/wgpu compute path (`zenkai-ui` CLI)           | **PASS (measured)**    | `--probe`, `--gpu-bench`: RADV RENOIR adapter, WGSL + compute shaders, no kernel GPU errors                                                                                                                  |
| AMD VA-API hardware decode (libmpv CLI harness)          | **PASS (measured)**    | `--realtime-bench`, `--playback-matrix`: `hwdec=vaapi-copy`, `decode_path=hardware`, `decode_path` flips to `software` with `hwdec=no`                                                                       |
| In-app WebGPU on AMD hardware — Electron shell           | **FAIL (defect)**      | Candidate Electron app always gets `SwiftShader Device (Subzero)` fallback; minimal Electron control with `--enable-features=Vulkan,WebGPU` gets real AMD RADV adapter (`vendor=amd`, `architecture=rdna-2`) |
| In-app WebGPU — native `zenkai-ui` (wry/WebKitGTK) shell | **FAIL / unsupported** | Measured `hasNavigatorGpu:false` in WebKitGTK 2.52.6 webview; WebGPU upscaler cannot initialize, yet diagnostics report `webGpuStatus:"AVAILABLE"`                                                           |
| GPU diagnostics truthfulness                             | **FAIL (defect)**      | Both shells report `webGpuStatus: AVAILABLE` when WebGPU is absent (native) or CPU-only SwiftShader (Electron)                                                                                               |
| `--playback-smoke` hardware decode validation            | **GAP**                | Command hardcodes `MpvEngine::open(false)` (`hwdec=no`); cannot validate VA-API                                                                                                                              |
| Thermal / stability envelope (bounded runs ≤15 s)        | **PASS (bounded)**     | Max amdgpu edge 63 °C, k10temp 69.125 °C, PPT 36 W; 0 GPU error lines in `journalctl -k` since 06:03Z                                                                                                        |

No failure occurred that required aborting a run (Tctl/k10temp never exceeded 90 °C; no GPU reset/hang).

## 1. Method & Fixtures

- All runs used isolated temp homes/profiles under `/tmp/hostqa-agent4-*`; no source, config, package, driver, Mesa, kernel, firmware, or power changes were made. The production AppImage and user profile/data were untouched.
- `benchmarks/agent4-*.json` are the clean JSON payloads extracted from raw benchmark stdout (raw loader logs preserved in `logs/agent4-*-stdout.log`). ANSI-colored wgpu loader messages precede JSON in raw stdout.
- **Benchmark fixtures**: `tests/e2e/fixtures/test-720p.mp4` and `test-1080p.mp4` were absent from the repository. Legal synthetic clips were generated with FFmpeg `lavfi testsrc2` (H.264 High, `yuv420p`, 24 fps, 3 s, `libx264 -preset veryfast -crf 30`) into `/tmp/hostqa-agent4-fixtures/tests/e2e/fixtures/`:
  - `test-720p.mp4`: 1280x720, 384,065 bytes
  - `test-1080p.mp4`: 1920x1080, 710,222 bytes
  - No 4K fixture was generated. Existing `tests/e2e/fixtures/tiny.mp4` and `test-1440p.mp4` were used for `--playback-smoke`.
- CLI benchmark commands ran with cwd `/tmp/hostqa-agent4-fixtures` (relative fixture paths) invoking the absolute candidate binary path.
- GPU monitor `/tmp/hostqa-agent4-monitor.sh` sampled `gpu_busy_percent`, VRAM/GTT sysfs counters, amdgpu edge temp/power (`hwmon4`), k10temp (`hwmon5`), and SCLK every 0.5 s into `gpu/agent4-*-monitor.log`.
- Electron runtime tests used Playwright `_electron` with the existing `node_modules/electron/dist/electron` (Electron 45.3.2 / Chromium 156.0.8078.100) and isolated `HOME`/`XDG_*`/`--user-data-dir`, `DISPLAY=:1`, `--ozone-platform=x11`. Minimal Electron controls used a secure `file://` page in `/tmp/hostqa-agent4-webgpu/minimal/` (a `data:` URL is not a secure context and lacks `navigator.gpu`).
- Native-shell probe ran the actual `zenkai-ui` binary with an isolated `--data-dir`, `GDK_BACKEND=x11`, `DISPLAY=:1`, and a minimal probe page supplied via `ZENKAI_WEB_DIR=/tmp/hostqa-agent4-webkit-probe` + `ZENKAI_SCREENSHOT_PATH`.

## 2. Measured Results

### 2.1 CLI probes — `logs/agent4-cli-probes.log`

| Command     | Exit | Elapsed | Result                                                                                                                                |
| ----------- | ---- | ------: | ------------------------------------------------------------------------------------------------------------------------------------- |
| `--version` | 0    |   31 ms | `zenkai-ui 1.3.0`                                                                                                                     |
| `--help`    | 0    |   32 ms | Expected flags (`--probe`, `--self-check`, `--playback-smoke`, `--gpu-bench`, `--realtime-bench`, `--playback-matrix`, `--soak-720p`) |
| `--probe`   | 0    |  276 ms | 3 adapters enumerated; `libmpv_available=true`; platform `linux/x86_64`, no Discord IPC socket, tray indicator present                |

`--probe` adapters (measured):

- `AMD Radeon Graphics (RADV RENOIR) vendor=0x1002 device=0x164c backend=Vulkan type=IntegratedGpu init=true buf=true wgsl=true`
- `llvmpipe (LLVM 20.1.2, 256 bits) vendor=0x10005 device=0x0000 backend=Vulkan type=Cpu init=true buf=true wgsl=true`
- `AMD Radeon Graphics (radeonsi, renoir, ACO, DRM 3.64, 7.2.15-76070215-generic) vendor=0x1002 device=0x0000 backend=Gl type=Other init=true buf=true wgsl=true`

Non-fatal Vulkan loader warnings appeared in stdout: `VK_LAYER_KHRONOS_validation` not found and `Failed to find vkGetDeviceProcAddr in layer "libVkLayer_MESA_device_select.so"`; the RADV adapter still initialized and ran.

### 2.2 Standalone wgpu GPU benchmarks — `benchmarks/agent4-gpu-bench.json`, `logs/agent4-gpu-bench.log`

- Run: `2026-12-18T06:39:49Z` → `06:40:04Z`, elapsed `14,809 ms`, exit `0`, adapter `AMD Radeon Graphics (RADV RENOIR)` / `Vulkan`.
- Monitor: 29 samples (`gpu/agent4-gpu-bench-monitor.log`): GPU busy max `24%`, VRAM used `502.2–504.8 MB` of `536.9 MB`, GTT max `1,251,577,856 B`, amdgpu edge `44–59 °C`, k10temp `46.875–69.125 °C`, PPT max `28 W`.

| Benchmark                                          | Frames | Upload+shader total (ms) | With readback total (ms) | GPU ms/frame | Quality vs bilinear               |
| -------------------------------------------------- | -----: | -----------------------: | -----------------------: | -----------: | --------------------------------- |
| Anime4K CNNx2M 720p→1440p (`1280x720`→`2560x1440`) |     15 |               192.344638 |               206.878528 |    12.822976 | PSNR `40.9248 dB`, MAE `0.389956` |
| Anime4K CNNx2M 1080p→4K (`1920x1080`→`3840x2160`)  |     10 |               306.102887 |               336.584922 |    30.610289 | PSNR `42.6249 dB`, MAE `0.287509` |
| Sobel2x WGSL 720p→1440p                            |     30 |                84.882951 |                87.126117 |     2.829432 | CPU-side `cpu_ms=4811.954743`     |
| Sobel2x WGSL 1080p→4K                              |     15 |               129.009331 |               132.059447 |     8.600622 | CPU-side `cpu_ms=5385.993094`     |

### 2.3 Realtime libmpv + wgpu soak — `benchmarks/agent4-realtime-bench.json`, `logs/agent4-realtime-bench.log`

- Run: `--realtime-bench 15`, `06:40:12Z` → `06:40:38Z`, elapsed `25,937 ms`, exit `0`.
- Both rows report `hwdec=vaapi-copy`, `decode_path=hardware`, `adapter=AMD Radeon Graphics (RADV RENOIR)`, `includes_compositor_presentation=false`.

| Metric                               | 720p→1440p CNNx2M (15.002 s) |  1080p→4K CNNx2M (10.005 s) |
| ------------------------------------ | ---------------------------: | --------------------------: |
| Frames                               |                          333 |                         176 |
| Effective FPS (min)                  |              22.197 (19.892) |             17.591 (17.877) |
| Avg total frame                      |                    40.992 ms |                   47.649 ms |
| p99 / max frame                      |           47.746 / 50.272 ms |          51.805 / 55.936 ms |
| Avg decode                           |                    23.590 ms |                   13.859 ms |
| Avg GPU upload+CNN (shader / upload) |   13.317 (11.665 / 1.649) ms |  25.986 (23.658 / 2.326) ms |
| Avg GPU readback                     |                     4.025 ms |                    7.775 ms |
| Dropped at 24 fps / 60 fps budgets   |                    172 / 333 |                   176 / 176 |
| CPU avg / RSS start→peak             |  55.72% / 183,764→248,564 kB | 91.85% / 229,208→304,556 kB |
| Avg GPU busy                         |                       30.52% |                      54.12% |
| Temps start→end (amdgpu / k10temp)   |    49→54 °C / 58.625→56.5 °C | 52→61 °C / 56.625→64.125 °C |

- Monitor (`gpu/agent4-realtime-bench-monitor.log`): 49 samples, GPU busy max `55%`, VRAM max `515,735,552 B` (`96.1%` of 512 MiB carveout), GTT max `1,316,356,096 B`, amdgpu `47–62 °C`, k10temp `56.125–64.125 °C`, PPT max `32 W`, SCLK reached 1800 MHz.

### 2.4 VA-API vs software playback matrix — `benchmarks/agent4-playback-matrix.json`, `logs/agent4-playback-matrix.log`

- Run: `--playback-matrix 10`, `06:41:08Z` → `06:42:21Z`, elapsed `72,630 ms`, exit `0`. 7 rows.

| Row                                                            | hwdec / path            | Frames |    FPS | Avg total (ms) | p99 (ms) | Avg decode (ms) | GPU upload+CNN (ms) | Readback (ms) | Drop 24/60 | CPU % | RSS peak (kB) | Avg GPU busy % |
| -------------------------------------------------------------- | ----------------------- | -----: | -----: | -------------: | -------: | --------------: | ------------------: | ------------: | ---------: | ----: | ------------: | -------------: |
| 720p HW-Decode Baseline                                        | `vaapi-copy` / hardware |    239 | 23.840 |         36.949 |   44.112 |          36.940 |                   0 |             0 |  106 / 208 | 50.87 |       217,016 |           2.26 |
| 720p SW-Decode Baseline                                        | `no` / software         |    235 | 23.480 |         37.851 |   44.289 |          37.841 |                   0 |             0 |  109 / 210 | 51.46 |       294,952 |           0.00 |
| 720p→1440p HW-Decode + CNNx2M                                  | `vaapi-copy` / hardware |    214 | 21.311 |         40.880 |   46.034 |          23.433 |              13.452 |         3.942 |  101 / 214 | 61.24 |       333,808 |          30.38 |
| 720p→1440p SW-Decode + CNNx2M                                  | `no` / software         |    214 | 21.367 |         41.096 |   45.411 |          23.426 |              13.722 |         3.919 |  107 / 214 | 60.91 |       370,760 |          29.33 |
| 720p→1440p CNNx2M Sustained Soak                               | `vaapi-copy` / hardware |    215 | 21.454 |         40.907 |   44.736 |          23.244 |              13.704 |         3.928 |   95 / 215 | 60.17 |       371,684 |          31.29 |
| 1080p HW-Decode Baseline (adaptive AI bypass, not AI-upscaled) | `vaapi-copy` / hardware |    223 | 22.267 |         39.524 |   47.086 |          39.512 |                   0 |             0 |  102 / 207 | 87.27 |       384,012 |           3.91 |
| 1080p→4K CNNx2M (manual override, AI forced)                   | `vaapi-copy` / hardware |    176 | 17.565 |         47.528 |   50.772 |          13.772 |              25.931 |         7.795 |  176 / 176 | 91.62 |       436,456 |          53.24 |

- Row details: 720p→1440p HW CNNx2M split shader/upload `11.859/1.590 ms`, max frame `51.163 ms`, temps 47→54 °C amdgpu, 51.625→54.125 °C k10temp. SW CNNx2M max frame `45.753 ms`, temps 49→54 °C / 54.375→55.25 °C. Sustained soak max frame `45.363 ms`, temps 53→56 °C / 55.375→57.375 °C. 1080p baseline temps 53→51 °C / 57.625→57.875 °C. 1080p→4K CNNx2M split shader/upload `23.564/2.365 ms`, max frame `51.757 ms`, temps 51→61 °C / 57.875→64.125 °C.
- Monitor (`gpu/agent4-playback-matrix-monitor.log`): 138 samples, busy max `55%`, VRAM max `515,735,552 B`, GTT max `1,314,123,776 B`, amdgpu `46–63 °C`, k10temp `51.125–64.0 °C`, PPT max `36 W`.
- Interpretation limits: `includes_compositor_presentation=false`; these are pipeline microbenchmark/soak measurements (no compositor/vsync/display presentation), and timing breakdown fields shift with async readback scheduling—do not treat `avg_decode_ms` deltas across rows as isolated codec cost. The measured hardware/software distinction is carried by the explicit `hwdec` / `decode_path` fields and `vaapi-copy` vs `no`.

### 2.5 Playback smoke — `logs/agent4-playback-smoke.log`

| Input                               | Exit | Elapsed | Output                                                                 |
| ----------------------------------- | ---: | ------: | ---------------------------------------------------------------------- |
| `tests/e2e/fixtures/tiny.mp4`       |    0 |  372 ms | `playback-smoke ok width=320 height=180 bytes=230400 hwdec=Some("no")` |
| `tests/e2e/fixtures/test-1440p.mp4` |    0 |  490 ms | `playback-smoke ok width=320 height=180 bytes=230400 hwdec=Some("no")` |

Defect: `--playback-smoke` always opens mpv with `hw_decode=false` (`rust/crates/zenkai-ui/src/main.rs:374`), so it cannot validate VA-API hardware decode; hardware decode evidence comes from §2.3/§2.4.

### 2.6 Electron shell WebGPU runtime and minimal controls

Evidence: `gpu/agent4-webgpu-runtime.json`, `gpu/agent4-webgpu-app-base.json`, `gpu/agent4-webgpu-app-with-vulkan.json`, `gpu/agent4-min3-base.out`, `gpu/agent4-min3-vulkan.out`, `gpu/agent4-webgpu-nogpu-failsafe.json`, `gpu/agent4-webgpu-upscaler.json`, `gpu/agent4-webgpu-videocheck.json`.

**Candidate Electron app base launch** (`out/main/index.js`, isolated profile, `06:43:42Z`):

- Page rendered normally (`title="Zenkai — Watch Anime Online Free in HD · Movies, Manga & Novels"`, body text length 857), `window.zenkai` present, `window.__gpuSupported=true`, `isSecureContext=true`, UA `Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.8078.100 Electron/45.3.2 Safari/537.36`.
- `window.zenkai.gpu.getDiagnostics()` reported: device `pci-1002:164c`, vendor `amd`, model AMD Lucienne integrated, `webGpuStatus="AVAILABLE"`, `videoDecodeStatus="AVAILABLE"`, `activeDecoder="VaapiVideoDecoder"`, `backend="vulkan"`; Chromium GPU feature status: `webgpu=enabled`, `webgl=enabled`, `video_decode=enabled`, `vulkan=disabled_off`.
- **However** `navigator.gpu.requestAdapter({powerPreference:'high-performance'})` returned:
  `vendor="google", architecture="swiftshader", device="0xc0de", description="SwiftShader Device (Subzero)", isFallbackAdapter=true`.
  `requestDevice()` succeeded, WGSL compiled, and a compute smoke returned `[3,10,17,24]` — correct output but on CPU SwiftShader, not AMD GPU.
- Measured main-process effective `enableFeatures = "WebGPU,VaapiVideoDecoder,VaapiVideoEncoder"` (no `Vulkan`). Source: `src/main/gpu.ts:352` appends that exact feature list; `configureGpuSwitches` is called at startup (`src/main/index.ts:27`).
- **CLI override is overwritten**: launching the candidate app with `--enable-features=Vulkan,WebGPU` still produced effective `enableFeatures="WebGPU,VaapiVideoDecoder,VaapiVideoEncoder"`, `vulkan=disabled_off`, and SwiftShader fallback (`gpu/agent4-webgpu-app-with-vulkan.json`). Additional app launches with `--no-sandbox` / `--disable-gpu-sandbox` also remained on SwiftShader; `--use-angle=vulkan` still gave SwiftShader plus EGL errors (recorded under `logs/agent4-webgpu-*.stderr` / `gpu/agent4-webgpu-variants.json`).

**Minimal Electron control** (same installed Electron 45.3.2 binary, minimal main + secure `file://` page):

| Control config                                      | Effective features | `vulkan` feature | Adapter                                                                                                   | Device / WGSL       |
| --------------------------------------------------- | ------------------ | ---------------- | --------------------------------------------------------------------------------------------------------- | ------------------- |
| Base (no Vulkan feature)                            | `""`               | `disabled_off`   | `google / swiftshader`, `isFallbackAdapter=true`                                                          | acquired / compiled |
| `--enable-features=Vulkan,WebGPU`                   | `Vulkan,WebGPU`    | `enabled_on`     | `amd / rdna-2`, `isFallbackAdapter=false` (GPU device `vendorId=4098`/`0x1002`, `deviceId=5708`/`0x164c`) | acquired / compiled |
| `--enable-features=Vulkan,WebGPU` + blocklist flags | enabled            | `enabled_on`     | `amd / rdna-2`, non-fallback                                                                              | acquired / compiled |

This isolates the defect to candidate switch configuration/overwrite, not host Vulkan or Electron binary capability.

**Actual WebGPU upscaler in candidate Electron app** (`gpu/agent4-webgpu-upscaler.json`, `06:50:17Z`–`06:50:28Z`):

- Source: local `file:///tmp/hostqa-agent4-fixtures/tests/e2e/fixtures/test-720p.mp4`, loaded as `1280x720`, duration `3 s` (H.264 MP4 `canPlayType`=`probably`; `video-check` measured loadeddata width/height/duration).
- `window.__startUpscale(video, canvas, {mode:'fast', ...})` initialized a `1920x1080` canvas on the SwiftShader adapter; over ~8 s it delivered 5 metrics callbacks: `renderTimeMs` min `957.4`, avg `1,579.78`, max `1,828.0`; reported FPS `0.7–1.1` (avg `1.0`). Video reached end (`currentTime=3`, paused); no error/slow/warn callbacks captured. This is not realtime-capable (compare CLI RADV Anime4K 720p→1440p at ~21–22 fps).
- Monitor (`gpu/agent4-webgpu-upscaler-monitor.log`): 25 samples, GPU busy max `33%`, VRAM max `516,050,944 B`, amdgpu `46–56 °C`, k10temp `50.375–72.0 °C`, PPT max `32 W`.

**No-GPU fail-safe control** (`gpu/agent4-webgpu-nogpu-failsafe.json`, `--disable-gpu --disable-software-rasterizer`, `06:51:28Z`):

- Page rendered (`bodyLen=1464`, `rootChildren=1`, title present, `window.zenkai` present).
- `navigator.gpu.requestAdapter()` returned `null`; calling `window.__startUpscale(document.createElement('video'), ...)` rejected with `Error: No GPU adapter found` (from `src/renderer/src/lib/upscale.ts:77`).
- `gpu:getDiagnostics` reported `webGpuStatus="UNSUPPORTED"`, `videoDecodeStatus="AVAILABLE"`, `activeDecoder="VaapiVideoDecoder"` (video decode status not exercised in this disabled-GPU mode).

### 2.7 Native `zenkai-ui` (wry/WebKitGTK) webview runtime

Evidence: `logs/agent4-webkit-webgpu-probe.log`, `logs/agent4-webkit-webgpu-probe.stdout`, `screenshots/agent4-webkit-webgpu-probe.png`.

- Actual candidate binary `zenkai-ui --data-dir /tmp/hostqa-agent4-webkit/data`, exit `0`, elapsed `2,869 ms`, `06:52:34Z`–`06:52:36Z`, with a minimal probe page supplied via `ZENKAI_WEB_DIR` (isolated profile; no config changes).
- WebView UA: `Mozilla/5.0 (X11; Ubuntu; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15` (WebKitGTK 2.52.6). `isSecureContext=true`, `window.zenkai` present as object.
- Measured `hasNavigatorGpu:false` (no `navigator.gpu` in WebKitGTK webview). `window.zenkai.gpu.getDiagnostics()` still returned `webGpuStatus:"AVAILABLE"`, `videoDecodeStatus:"AVAILABLE"`, `activeDecoder:"auto-safe"`.
- Consequence (source): `gpuSupported` is `'gpu' in navigator` (`src/renderer/src/lib/upscale.ts:4`) → false in the native shell, disabling the "Anime4K WebGPU upscaling" control (`src/renderer/src/components/CinePlayer.tsx:3535`), and `startUpscale` would throw `WebGPU is not available in this browser` (`upscale.ts:55`).
- Root cause (source): `gpu:getDiagnostics` in `rust/crates/zenkai-ui/src/bridge.rs:1839-1933` derives `webGpuStatus` from the Rust-side wgpu `probe_gpu()` result (`wgsl_compiled`), not from whether the webview exposes/uses `navigator.gpu`. Settings UI renders this as an emerald "WebGPU AVAILABLE" badge (`src/renderer/src/components/DesktopSettingsCard.tsx:572-628`).

### 2.8 Resource, thermal, and kernel stability

- Across all bounded benchmark runs (each ≤15 s), peak monitor values: GPU busy `55%`, VRAM used max `516,050,944 B` / `536,870,912 B` (`96.1%`), GTT max `1,316,356,096 B` / `8,023,257,088 B`, amdgpu edge max `63 °C`, k10temp max `72.0 °C` (during SwiftShader upscaler test; 69.125 °C in GPU bench), PPT max `36 W`.
- Kernel log: `journalctl -k --since '2026-12-18 06:03:00'` contained `0` lines matching GPU error/reset/hang/fault/fence/timeout patterns. `dmesg` was unavailable (`exit 1`, read kernel buffer Operation not permitted for non-root); `journalctl -k` used as the kernel-evidence proxy.

## 3. Defects, Root Causes, and Coverage Gaps

| ID       | Severity               | Finding                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Evidence                                                                                                                                                                                   |
| -------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **A4-1** | High                   | **Electron shell never enables AMD Vulkan WebGPU; silently runs CPU SwiftShader while reporting AVAILABLE.** `configureGpuSwitches` on Linux appends `enable-features=WebGPU,VaapiVideoDecoder,VaapiVideoEncoder` without `Vulkan` (`src/main/gpu.ts:344-360`), and overwrites a user-supplied `--enable-features=Vulkan,WebGPU`. Minimal Electron control proves same binary+host exposes real AMD `rdna-2` non-fallback adapter when `Vulkan` feature is enabled. | `gpu/agent4-webgpu-app-base.json`, `gpu/agent4-webgpu-runtime.json`, `gpu/agent4-webgpu-app-with-vulkan.json`, `gpu/agent4-min3-base.out`, `gpu/agent4-min3-vulkan.out`                    |
| **A4-2** | High                   | **GPU diagnostics falsely report `webGpuStatus: AVAILABLE` in both runtime shells.** Native WebKitGTK webview lacks `navigator.gpu` entirely, yet Rust `bridge.rs:1839-1933` reports AVAILABLE from Rust wgpu probe. Electron reports AVAILABLE from Chromium feature status/hardware presence (`src/main/gpu.ts:449-463`) even when `requestAdapter` returns SwiftShader. Users/settings UI are misled.                                                            | `logs/agent4-webkit-webgpu-probe.log` (DOM probe line), `gpu/agent4-webgpu-runtime.json`, `gpu/agent4-webgpu-app-base.json`, `src/renderer/src/components/DesktopSettingsCard.tsx:572-628` |
| **A4-3** | Medium                 | **`--playback-smoke` cannot validate hardware decode.** Opens mpv with `MpvEngine::open(false)` (`rust/crates/zenkai-ui/src/main.rs:374`), always printing `hwdec=Some("no")`; VA-API works only in `--realtime-bench` / `--playback-matrix` (`vaapi-copy` / hardware).                                                                                                                                                                                             | `logs/agent4-playback-smoke.log`, `benchmarks/agent4-playback-matrix.json`                                                                                                                 |
| **A4-4** | Medium                 | **WebGPU Anime4K upscaling is not realtime-capable in candidate Electron shell as shipped.** SwiftShader path delivered ~1.0 fps / ~1.58 s per frame for 720p→1080p canvas, versus CLI RADV ~21–22 fps for 720p→1440p. Native shell cannot run WebGPU upscaling at all (`navigator.gpu` absent).                                                                                                                                                                    | `gpu/agent4-webgpu-upscaler.json`, `benchmarks/agent4-realtime-bench.json`, `logs/agent4-webkit-webgpu-probe.log`                                                                          |
| **A4-5** | Medium (capacity)      | **512 MiB VRAM carveout is near saturation** (91–96% used by host + benchmark allocations; free ~20 MiB at peak) and benchmark throughput stays below 24 fps for 720p→1440p AI (~21–22 fps) and 1080p→4K (~17.6 fps, 176/176 dropped 24/60 budgets). No OOM/allocation errors observed.                                                                                                                                                                             | `gpu/agent4-*-monitor.log`, `benchmarks/agent4-realtime-bench.json`, `benchmarks/agent4-playback-matrix.json`                                                                              |
| **A4-6** | Low (observed warning) | Vulkan loader warns missing `VK_LAYER_KHRONOS_validation` and `Failed to find vkGetDeviceProcAddr in layer "libVkLayer_MESA_device_select.so"` in CLI/browser logs. Adapter initialization and compute succeeded; not modified (environment change prohibited).                                                                                                                                                                                                     | `logs/agent4-cli-probes.log`, `logs/agent4-gpu-bench-stdout.log`, `logs/agent4-webkit-webgpu-probe.log`                                                                                    |

## 4. Integrity, Guardrails, and Cleanup Verification

Recorded in `logs/agent4-final-verification.log` at `2026-12-18T06:54:34Z`:

- Candidate binary SHA-256 unchanged: `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534` (`rust/target/debug/zenkai-ui`).
- Production AppImage SHA-256 unchanged: `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152` (not executed).
- Disk free `/`: `2,625,372,160 B` (`2.44 GiB`; `df -h` `2.5G`, 99% used) — above the 1.5 GiB stop threshold. Initial free was ~2.88 GB; launch caches/profiles in `/tmp` consumed the delta.
- Agent-4 evidence: 67 files, `736,000 B` (`0.70 MiB`) — well under 100 MB. All snapshot/diagnostic files under `artifacts/host-qa/20261218-055352Z/{benchmarks,gpu,logs,screenshots}/agent4-*`.
- No lingering agent-4 processes (`zenkai-ui`, `out/main/index.js`, minimal Electron, probes, monitor) remained; unrelated host processes were not touched.
- Final GPU snapshot: busy `0%`, VRAM `491,282,432 / 536,870,912 B`, GTT `660,729,856 / 8,023,257,088 B`, amdgpu edge `52 °C`, PPT `11 W`, k10temp `61.875 °C`.
- No package installs, sudo, source/config edits, rebuilds, commits/pushes, production AppImage changes, driver/Mesa/kernel/firmware/power changes, or user-profile mutation were performed. The only repository write is this report.

## 5. UNVERIFIED / NOT TESTED

- **End-to-end in-app hardware WebGPU AI upscaling (AMD RADV)**: NOT ACHIEVED / UNVERIFIED. Electron candidate ran SwiftShader only; native `zenkai-ui` webview has no `navigator.gpu`. Rust CLI/wgpu RADV benchmarks are verified separately, and minimal Electron control verifies the platform adapter can be obtained, but the shipped candidate did not expose it.
- **Electron-shell VA-API video decode runtime**: NOT TESTED. Hardware/software decode comparison was measured only through the native `zenkai-ui` libmpv harness (`--realtime-bench` / `--playback-matrix`); Electron's `activeDecoder=VaapiVideoDecoder` diagnostic was not verified against actual Electron video playback.
- **Full interactive CinePlayer playback + upscaling in either shell**: NOT TESTED (only pipeline benchmarks on native harness and direct `window.__startUpscale` invocation in isolated Electron profile; native shell UI interaction not exercised).
- **4K source/8K output benchmark**: NOT TESTED (no 4K fixture present or generated; 1080p→4K was the largest measured path).
- **Compositor/vsync/display presentation and 60 fps target**: NOT TESTED; benchmark JSON explicitly records `includes_compositor_presentation=false`; dropped-frame counters are budget misses, not display-frame measurements.
- **Long-duration thermal soak (>15 s) / sustained fan/acoustic behavior / battery power**: NOT TESTED; all runs bounded ≤15 s per workload.
- **GPU device-lost / hang recovery and mid-stream fallback**: NOT TESTED. Only initial no-adapter rejection (`Error: No GPU adapter found`) was measured with `--disable-gpu --disable-software-rasterizer`; `device.lost` handling (`upscale.ts:151-156`) and live GPU reset were not triggered.
- **Hardware video decode of AV1**: NOT TESTED/unsupported by host hardware (Lucienne `vainfo` exposes no AV1 VLD profile; AV1 would software-decode, not measured here).
- **WebKitGTK WebGPU enablement or alternative browser backend**: NOT TESTED; no config/package/runtime changes were permitted. Measured result applies to the installed WebKitGTK 2.52.6 + `zenkai-ui` binary on this host.
- **Full app UI visual confirmation of disabled upscale toggle in native shell**: NOT TESTED interactively; `navigator.gpu` absence, `gpuSupported` source predicate, and disabled attribute in source were measured/inspected, and the probe page was visually captured (`screenshots/agent4-webkit-webgpu-probe.png`).
- **Production AppImage GPU behavior**: NOT TESTED (never launched or modified; read-only SHA-256 verified only).
- **`zenkai-ui --self-check`**: NOT RUN (storage-integrity command, outside GPU scope).
- **Other hardware platforms / discrete GPUs (NVIDIA/Intel/Apple)**: NOT TESTED on this single-host HP 15s qualification.
- **Kernel `dmesg` directly**: NOT AVAILABLE (`Operation not permitted`); `journalctl -k` showed 0 GPU error lines in the campaign window, but kernel ring-buffer coverage outside systemd journal was not verified.

## 6. Evidence Index

Paths relative to `artifacts/host-qa/20261218-055352Z/`:

- `logs/agent4-cli-probes.log` — CLI `--version`/`--help`/`--probe` timestamps, exit codes, adapter output
- `benchmarks/agent4-gpu-bench.json`, `logs/agent4-gpu-bench.log`, `logs/agent4-gpu-bench-stdout.log`, `gpu/agent4-gpu-bench-monitor.log`
- `benchmarks/agent4-realtime-bench.json`, `logs/agent4-realtime-bench.log`, `logs/agent4-realtime-bench-stdout.log`, `gpu/agent4-realtime-bench-monitor.log`
- `benchmarks/agent4-playback-matrix.json`, `logs/agent4-playback-matrix.log`, `logs/agent4-playback-matrix-stdout.log`, `gpu/agent4-playback-matrix-monitor.log`
- `logs/agent4-playback-smoke.log`
- `gpu/agent4-webgpu-runtime.json`, `gpu/agent4-webgpu-app-base.json`, `gpu/agent4-webgpu-app-with-vulkan.json`
- `gpu/agent4-min3-base.out`, `gpu/agent4-min3-vulkan.out`, `gpu/agent4-min3-vulkan_block.out`, `gpu/agent4-min3-nosandbox.out`
- `gpu/agent4-webgpu-nogpu-failsafe.json`, `gpu/agent4-webgpu-upscaler.json`, `gpu/agent4-webgpu-upscaler-monitor.log`, `gpu/agent4-webgpu-videocheck.json`
- `gpu/agent4-webgpu-variants.json`, `gpu/agent4-webgpu-diagnostics.json`, `logs/agent4-webgpu-*.stderr`
- `logs/agent4-webkit-webgpu-probe.log`, `logs/agent4-webkit-webgpu-probe.stdout`, `logs/agent4-webkit-webgpu-probe.stderr`, `screenshots/agent4-webkit-webgpu-probe.png`
- `logs/agent4-final-verification.log` — final checksums, disk, process, kernel-log, and sysfs snapshot
