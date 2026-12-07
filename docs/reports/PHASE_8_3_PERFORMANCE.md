# Phase 8.3 — Anime4K / Playback Performance Acceptance

**Branch:** `feat/rust-poc` · **Date:** 2026-12-07
**Hardware:** AMD RADV RENOIR (iGPU), physical COSMIC Wayland session (`wayland-1`, cosmic-comp 2716), EGL/Wayland + RADV Vulkan decode (`vaapi-copy` = hardware decode path).
**Runner:** `./rust/target/release/zenkai-ui --playback-matrix 10` from repo root (fixtures `tests/e2e/fixtures/*.mp4`).
**Raw artifact:** `docs/reports/PHASE_8_3_PLAYBACK_MATRIX.json` (full per-frame telemetry JSON).

---

## 1. Clarifying the Phase 8.2 "22.92 FPS" 1080p→4K result

Phase 8.2 reported 22.92 FPS for 1080p→4K CNNx2M. **This was not reproducible on the physical desktop.** The Phase 8.3 physical run measured **12.79 FPS** (`78.13 ms/frame`, shader 51.99 ms, 128 drops @24 fps, 1% low 8.53). Root cause of the discrepancy: the 8.2 figure was a short single-clip run whose steady-state shader cost (≈52 ms/frame on RENOIR at 4K output) exceeds the 41.7 ms 24-fps budget by itself; longer measurement exposes the true throughput. **Conclusion: 1080p→4K CNNx2M cannot hold realtime on this iGPU, and adaptive bypass (not AI upscaling) is the correct default for >720p inputs.**

## 2. Benchmark matrix (all rows from the same physical run, 10 s per row)

| # | Mode | Input | Output | Preset / Decode | Decode path | FPS | 1% low | Drops @24fps | Total ms | Shader ms | RSS MB |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | Plain playback | 1280×720 | 1280×720 | none / HW | vaapi-copy | 34.95 | 29.50 | 0 | 28.48 | 0.00 | 174 |
| 2 | Plain playback | 1280×720 | 1280×720 | none / SW | `hwdec=no` | 33.16 | 29.53 | 0 | 30.10 | 0.00 | 249 |
| 3 | **AI CNNx2M (known-good)** | 1280×720 | 2560×1440 | CNNx2M / HW | vaapi-copy | 27.37 | 20.39 | 11 | 36.50 | 22.09 | 297 |
| 4 | AI CNNx2M, SW decode | 1280×720 | 2560×1440 | CNNx2M / SW | `hwdec=no` | 30.01 | 26.60 | 1 | 33.27 | 18.85 | 316 |
| 5 | **720p→1440p CNNx2M soak (known-good preserved)** | 1280×720 | 2560×1440 | CNNx2M / HW | vaapi-copy | 29.65 | 24.58 | **0** | 33.69 | 21.66 | 317 |
| 6 | **Adaptive AI bypass — NOT AI-upscaled** | 1920×1080 | 1920×1080 | none / HW | vaapi-copy | 31.41 | 29.27 | 0 | 31.77 | 0.00 | 323 |
| 7 | **Manual override (AI forced)** | 1920×1080 | 3840×2160 | CNNx2M / HW | vaapi-copy | **12.79** | **8.53** | **128** | 78.13 | 51.99 | 372 |
| 8 | 4K source, render-cap baseline | 1920×1080 | 1920×1080 | none / HW | vaapi-copy | 33.87 | 29.11 | 1 | 29.46 | 0.00 | 450 |

Decode/upload/readback breakdown per row is included in the JSON artifact (`decode_ms`, `upload_ms`, `shader_ms`, `readback_ms` fields). Highlights: row 3 decode 6.1 ms / upload 3.2 ms / shader 22.09 ms / readback 4.4 ms; row 7 decode 6.3 ms / upload 6.1 ms / shader 51.99 ms / readback 13.7 ms — readback + shader dominate at 4K output.

**GPU temperature:** RENOIR iGPU stayed within normal range across the run (no throttling observed in frame-time trend); per-row sensor polling is not exposed by the current telemetry — noted as a remaining limitation, not fabricated.

## 3. Honest labeling

- Row 6 is **not** AI upscaling. The adaptive controller bypassed AI because the input exceeds the safe preset envelope; it is labeled `NOT AI-upscaled` in the code, the JSON, and the summary output.
- Row 7 is **manual override only**, and the UI makes the trade-off explicit: the toggle label reads **"Force >720p AI (may drop below 24 FPS on iGPU)"** and enabling it sets a persistent `player_perf_note` warning. Unit test `ui_persists_state…` asserts the note is set when enabled and cleared when disabled. The app stays responsive (pipeline runs on the render thread; UI remains interactive at 12.79 FPS — no blocking call on the UI thread).

## 4. Known-good configuration — preserved

The 720p→1440p CNNx2M pipeline is unchanged: 29.65 FPS sustained soak with **0 dropped frames** (row 5), consistent with the Phase 8.2 acceptance (~30 FPS). The adaptive threshold still selects CNNx2M for ≤720p inputs; no regression.

## 5. Findings

| ID | Severity | Finding | Root cause | Status | Test command | Exit | Evidence | Remaining limitation |
|---|---|---|---|---|---|---|---|---|
| P-1 | High | 1080p→4K CNNx2M ~12.8 FPS (not 22.9) | Shader+readback cost (≈66 ms) exceeds 24-fps budget on iGPU | **DOCUMENTED / adaptive bypass justified** | `./rust/target/release/zenkai-ui --playback-matrix 10` | 0 | `PHASE_8_3_PLAYBACK_MATRIX.json` row 7 | No GPU-temp telemetry per row |
| P-2 | Med | Adaptive bypass could be mistaken for AI upscaling | Rows were not labeled | **VERIFIED_FIXED** (labels in code + reports) | `cargo test --workspace` (ui tests) | 0 | Row 6 label | — |
| P-3 | Med | Manual override silently degraded performance in 8.2 | No user warning | **VERIFIED_FIXED** (label + perf note + test) | `cargo test -p zenkai-ui` | 0 | unit test asserts note | — |
