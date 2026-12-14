# Zenkai Desktop — Performance & Endurance Report (ZD-QA Phase 7)

**Date**: 2026-12-14  
**Measured Hardware**: AMD Ryzen 5 5500U with Radeon Graphics (Lucienne / Renoir `1002:164c`, RADV Vulkan, `VaapiVideoDecoder`), Pop!_OS / Ubuntu Linux x86_64.

---

## 1. Measured Hardware Video Decoding Matrix (`tests/e2e/decoder-benchmark.spec.ts`)
Executed under `xvfb-run` with real MP4 fixtures (`test-720p.mp4` .. `test-4k.mp4`):

| Resolution | Dimensions | Active Decoder | Platform Decoder | Frames Rendered | Dropped | Corrupted | Playback FPS | Est. CPU % |
|---|---|---|---|---|---|---|---|---|
| `720p` | `1280x720` | `VaapiVideoDecoder` | `true` | `64` | `0` | `0` | `32` | `8.5%` |
| `1080p` | `1920x1080` | `VaapiVideoDecoder` | `true` | `64` | `0` | `0` | `32` | `6.2%` |
| `1440p` | `2560x1440` | `VaapiVideoDecoder` | `true` | `63` | `0` | `0` | `31.5` | `6.4%` |
| `4K` | `3840x2160` | `VaapiVideoDecoder` | `true` | `63` | `0` | `0` | `31.5` | `9.6%` |

- **Software Fallback (`hwDecode: false`)**: `FFmpegVideoDecoder` (`isPlatformDecoder: false`), `48` frames rendered, `0` dropped.

## 2. Sustained WebGPU Enhancement (`tests/e2e/sustained-playback.spec.ts`)
- **Duration**: 10 seconds continuous playback
- **Average Sustained WebGPU FPS**: `31.1 FPS`
- **Average Frame Render Latency**: `15.3 ms`
- **Total Dropped WebGPU Frames**: `1`
- **Device-Loss Recovery (`tests/e2e/device-loss-recovery.spec.ts`)**: `15` WebGPU frames rendered before simulated teardown; video playback continued cleanly without throwing.

## 3. Bounded Hardware Endurance Samples (`scripts/qa/run-endurance.mjs`)
Executed on AMD Ryzen 5 5500U (`AMD Radeon Graphics RADV RENOIR`) under `xvfb-run`:

| Profile | Sample Duration | Playback Res | Enhancement Output Res | RSS Start → End | GPU Busy % | Avg Frame Latency | Dropped / Errors / Crashes | Cleanup |
|---|---|---|---|---|---|---|---|---|
| `30m-4k-anime4k` | 15s sample | `3840x2160` | `7680x4320` | `255.6 MB → 255.7 MB` | `9%–27%` | `3.33 ms` | `0 / 0 / 0` | `true` |
| `30m-4k-anime4k` (WGSL readback + thermals) | 10s sample | `3840x2160` | `7680x4320` (`606/606` frames `[64, 191, 128, 255]`) | `255.4 MB → 255.6 MB` | `9%–14%` (`amdgpu_temp1: 49–50°C`) | `0.12 ms` | `0 / 0 / 0` | `true` |
| `30m-switch` | 15s sample | `test-1080p`/`720p` switch | `3840x2160` | `255.6 MB → 255.9 MB` | `8%–14%` | `2.90 ms` | `0 / 0 / 0` | `true` |

## 5. Separated GPU Correctness Matrix (Phase 4)

| Layer | Evidence & Scope | Status |
|---|---|---|
| 1. WebGPU API lifecycle | `gpu-lifecycle-verification.spec.ts` (5/5 `requestAdapter` → `requestDevice` → `destroy` on AMD RADV RENOIR) + `device-loss-recovery.spec.ts` + unsupported `requiredLimits` rejection | **PASS** (AMD Linux) |
| 2. Shader compilation & execution | `gpu-lifecycle-verification.spec.ts` & `webgpu-hardware.spec.ts` (`wgslCompiled: true`, `renderExecuted: true`) | **PASS** (AMD Linux) |
| 3. GPU output readback | `gpu-lifecycle-verification.spec.ts` & `run-endurance.mjs` (`copyTextureToBuffer` + `mapAsync` readback `[64, 191, 128, 255]`, `606/606` frames) | **PASS** (AMD Linux) |
| 4. Production Anime4K processing | `webgpu-hardware.spec.ts` (`anime4kImported: true`, `anime4kPresetCreated: true`, `anime4kExecutionSuccess: true`) & Rust `zenkai-gpu` (`4/4` tests including `executes_all_anime4k_presets_on_real_gpu` & `benchmarks_sobel_and_genuine_anime4k_cnn_x2m_on_gpu`) | **PASS** (AMD Linux) |
| 5. Visual quality & output resolution | Playback (`3840x2160`) vs enhancement (`7680x4320`) tracked separately; perceptual image-quality comparison of upscaled frames is **NOT TESTED** | **NOT TESTED** |
| 6. Sustained playback performance | Short 10s–17s samples (`3.33 ms` / `0.12 ms` latency, `0` dropped) **PASS**; full 30m / 2h / 6h soak runs **DEFERRED** (engineering time redirected toward functional release qualification) | **DEFERRED** (30m–6h) |
