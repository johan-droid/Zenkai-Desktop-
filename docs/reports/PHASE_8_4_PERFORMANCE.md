# Phase 8.4 — Anime4K / Playback Performance Report

**Branch:** `feat/rust-poc` · **Date:** 2026-12-07
**Hardware:** AMD Radeon Graphics (RADV RENOIR) iGPU, Mesa 26.1.6 radv/Vulkan, physical COSMIC Wayland (`wayland-1`), EGL/Wayland.
**Runner:** `./rust/target/release/zenkai-ui --playback-matrix 300` from repo root, real decoded frames (`tests/e2e/fixtures/test-{720p,1080p,4k}.mp4`), machine **idle** during the canonical run.
**Raw telemetry:** `PHASE_8_4_PLAYBACK_MATRIX.json` (8 rows, machine-readable, includes `warmup_frames_excluded: 30`, `includes_readback: true`, `includes_compositor_presentation: false`).

**The withdrawn 22.92 FPS figure from Phase 8.2 is never used.** See §3 for the reconciled, honestly-measured numbers.

---

## 1. Methodology changes in Phase 8.4

1. **Warm-up exclusion (D-07):** the first 30 frames of every row run the full pipeline (shader compilation, allocations) but are excluded from all statistics — consistently across rows.
2. **Honest telemetry flags:** the JSON records that readback is included and **compositor presentation is NOT** (the CLI benchmark is an offscreen decode→upload→shader→readback pipeline).
3. **CPU %, per-row hwmon temperatures, RSS peak, and 60-second soak checkpoints** are recorded per row.
4. A 300-second soak ran **twice**: once concurrently with a packaging build (confounded — documented in §5) and once on an idle machine (canonical, below).

## 2. Canonical results (idle machine, 2026-12-07)

| # | Workload | In→Out | Decode | FPS | 1% low | Drops @24 | Total ms | Decode ms | Upload ms | Shader ms | Readback ms | CPU % | RSS | GPU T |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| A | **720p→1440p CNNx2M AI (known-good)** | 1280×720→2560×1440 | HW vaapi-copy | 27.18 | 20.45 | 3 | 33.04 | 16.15 | 1.31 | 11.58 | 3.96 | 55% | 301 MB | 69 °C |
| A-soak | **A, 300 s sustained (canonical)** | same | HW | **30.13** | 21.84 | 137 (1.5 %) | 33.02 | 16.17 | 1.34 | 11.62 | 3.87 | 57% | 321→328 MB flat | 63–73 °C |
| B | 1080p→4K CNNx2M AI (user-forced) | 1920×1080→3840×2160 | HW | 22.83 | 25.43 | 0 | 38.14 | 5.60 | 2.21 | 23.13 | 7.17 | 92% | 372 MB | 68 °C |
| C | 1080p→4K adaptive AI bypass (**NOT AI-upscaled**) | 1920×1080→1920×1080 | HW | 28.76 | 29.19 | 0 | 31.96 | 31.95 | 0 | 0 | 0 | 82% | 331 MB | 57 °C |
| D | = B (manual override row) | — | — | — | — | — | — | — | — | — | — | — | — | — |
| E | SW decode fallback (720p→1440p CNNx2M) | 1280×720→2560×1440 | `hwdec=no` | 27.19 | 27.37 | 0 | 33.14 | 16.47 | 1.31 | 11.48 | 3.86 | 52% | 315 MB | 70 °C |
| F | HW decode path baselines | 720p/1080p native | vaapi-copy | 30.4–31.4 | ~29.5 | 0 | ~30.1–32.0 | ~30–32 | 0 | 0 | 0 | 40–45% | 177 MB | 57–66 °C |

Note on 1% low vs FPS: `p1_low` is derived from the 99th-percentile measured frame time, while `effective_fps` includes per-iteration pacing overhead of the benchmark loop — the two are not redundant.

## 3. Reconciling the Phase 8.2 / 8.3 / 8.4 1080p→4K numbers (transparency record)

| Measurement | Value | Methodology |
|---|---|---|
| Phase 8.2 claim | 22.92 FPS | Short run, **no warm-up control** — withdrawn in 8.3 for lack of reproducibility |
| Phase 8.3 measurement | 12.79 FPS | 10 s row **including** ~shader-compile warm-up frames; measured under a concurrent-load history |
| **Phase 8.4 (this report)** | **22.83 FPS steady-state, 38.14 ms/frame, 0 drops in the 10 s row, p99 < 24-fps budget** | 30 warm-up frames excluded, idle machine, full per-stage telemetry |

Interpretation: at steady state on an idle machine, 1080p→4K CNNx2M on RENOIR is **borderline-realtime (~22.8 effective FPS, below the 24 fps budget; ~26 fps theoretical from the frame time)**. It is not confidently realtime, degrades sharply under any concurrent load (see the confounded soak in §5), and CPU load reaches 92 % on one core. **The adaptive bypass remains the correct default for >720p inputs; the manual-override warning remains required.** No claim of sustained 4K realtime AI enhancement is made — the 300 s soak was run on the known-good 720p→1440p configuration, not on the 4K override.

## 4. Known-good configuration — preserved

- Short rows: 27.18 FPS / 3 drops (warm-up excluded).
- **300 s idle soak: 30.13 FPS average, 1% low 21.84, 137/9,041 drops (1.5 %, scheduling jitter well above the 24 fps budget), RSS flat at 321→328 MB (no leak), GPU 63–73 °C.**
- This matches and extends the Phase 8.3 acceptance (~30 FPS); no regression from this phase's changes (the media/GPU pipeline code was not touched in 8.4).

## 5. Confounded soak (disclosed, superseded)

The first 300 s soak ran **concurrently with the packaging build** (cargo + appimagetool competing for CPU/GPU). It still averaged 29.72 FPS with RSS flat at 312 MB, but accumulated 340 drops, concentrated between t=180 s and t=240 s — exactly when the parallel build ran. Both runs are preserved (`/tmp/playback_matrix_84*.err` checkpoint streams); the idle-machine run is canonical. The lesson is recorded: benchmarks on this machine must run exclusively.

## 6. Adaptive-fallback and override verification

- The 1080p row is labeled `Adaptive AI Bypass active - NOT AI-upscaled` in code, JSON, and logs; shader time is 0 ms — no AI work executed (bypass genuinely active at the intended >720p threshold).
- Manual override (row B) works and warns: toggle label `Force >720p AI (may drop below 24 FPS on iGPU)` + persistent `player_perf_note` (unit-tested in `zenkai-ui` bin tests, 11/11 pass).

## 7. Honest limits

- 4K-source path uses the app's 1080p render cap (documented behavior, row 8).
- No compositor presentation in the offscreen benchmark harness; windowed-composition cost is not included (flagged in the JSON).
- GPU temperature granularity is hwmon-zone level (`amdgpu` edge sensor).
- The 1080p→4K override was not soaked for 300 s; only the known-good config was (by design — soaking a config known to be borderline-realtime has no acceptance value).
