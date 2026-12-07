# Zenkai Desktop — Phase 9.0 Media, GPU & Desktop Acceptance

**Hardware:** `AMD Radeon Graphics (RADV RENOIR)` (`0x1002:0x164c`, Vulkan Mesa `26.1.6`), Pop!_OS `24.04` Wayland (`wayland-1`), `libmpv 2.2.0`  
**Note:** Withdrawn Phase 8.2 `22.92 FPS` figure is omitted; all figures below are newly measured Phase 9.0 release runs or preserved Phase 8.4 idle telemetry.

## 1. Dynamic `libmpv` `track-list` & Playback Matrix
- `zenkai-media` unit tests (`6/6` PASS) + `tests/dynamic_track_regression.rs` (`6/6` PASS):
  - Multi-audio (`eng`, `jpn`) & multi-subtitle (`eng`, `spa`) discovery with runtime IDs, languages, titles, codecs, and `selected` state.
  - Missing language metadata labeled safely (`#id · und`), external `.srt`/`.ass` dynamically loaded/selected/disabled, silent video-only MP4 handled cleanly with empty audio/sub selectors, compatible preference restoration (falls back safely when absent), and `track-list` refreshed across consecutive `loadfile` calls.

## 2. Phase 9.0 Release Benchmark (`./rust/target/release/zenkai-ui --playback-matrix 10`)

| Workload | FPS | 1% Low | Drops (>41.7ms) | Decode / Up / Shader / RB (ms) | RSS End (KB) | GPU Temp End |
|---|---:|---:|---:|---|---:|---:|
| `720p HW-Decode Baseline (no AI)` | `30.70` | `29.49` | `0 / 307` | `29.87 / 0 / 0 / 0` | `182,256` | `65°C` |
| `720p SW-Decode Baseline (hwdec=no)` | `31.10` | `29.52` | `0 / 311` | `30.84 / 0 / 0 / 0` | `255,240` | `62°C` |
| **`720p->1440p HW-Decode + CNNx2M`** | **`26.69`** | `15.39` | `9 / 267` | `14.69 / 1.31 / 12.59 / 5.00` | `291,384` | `70°C` |
| `720p->1440p SW-Decode + CNNx2M` | `27.18` | `21.96` | `7 / 272` | `15.75 / 1.41 / 11.51 / 4.44` | `326,044` | `71°C` |
| `720p->1440p CNNx2M Sustained Soak (10s)` | `27.22` | `23.23` | `4 / 273` | `15.85 / 1.30 / 11.45 / 4.50` | `326,844` | `72°C` |
| **`1080p HW-Decode (Adaptive AI Bypass)`** | **`28.66`** | `29.15` | **`0 / 287`** | `31.96 / 0 / 0 / 0` (`NOT AI-upscaled`) | `337,740` | `69°C` |
| `1080p->4K CNNx2M (Manual Override Forced)` | `18.67` | `13.60` | `127 / 187` | `5.87 / 2.57 / 25.73 / 10.07` | `383,284` | `76°C` |
| `4K HW-Decode (1080p RenderCap, no AI)` | `31.24` | `28.98` | `0 / 313` | `31.28 / 0 / 0 / 0` | `450,488` | `74°C` |

- Preserved Phase 8.4 300s idle soak (`30.13 FPS`) & Phase 7.1 1,800s soak (`30.34 FPS`, `54,614` frames) confirm 720p→1440p CNNx2M endurance. `1080p→4K` remains auto-bypassed by default (`phase82_adaptive_upscale_guard_and_track_parsing`).

## 3. Physical Wayland vs Xvfb Verification
- **Physical `WAYLAND_DISPLAY=wayland-1`**: Release binary selected `AMD Radeon Graphics (RADV RENOIR)` Vulkan (`0` llvmpipe), cold-restarted cleanly, persisted SQLite `v6` (`PRAGMA quick_check = ok`, `window_state = 1024x628`).
- **Xvfb `:99` E2E (`run_p81_gui_e2e.py`)**: **PASS (`PHASE_8_1_GUI_E2E_PASSED`)** — `Mini PiP` (`720x440`) <-> `1280x800`, sanitized HTML novel (`schema=v6`, `quick_check=ok`), Crimson + Light cold restart, Continue strip. Synthetic XTest input on COSMIC Wayland remains **BLOCKED** by compositor security.
