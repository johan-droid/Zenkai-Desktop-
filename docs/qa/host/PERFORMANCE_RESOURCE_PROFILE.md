# CPU, Memory and Thermal Resource Profile — Physical Host

- **Host:** HP 15s-eq2xxx, Ryzen 5 5500U / Lucienne, Pop!_OS 24.04, kernel 7.2.15-76070215-generic.
- **Candidate:** `rust/target/debug/zenkai-ui` 1.3.0, branch `integration/web-upstream-202612`, HEAD `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c` plus the existing uncommitted integration worktree.
- **Candidate SHA-256:** `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534` (rechecked during this run).
- **Profile run:** 2026-12-18 07:29:33–07:30:35 UTC; isolated data directory `/tmp/hostqa-agent3-data`, isolated HOME `/tmp/hostqa-agent3-home`; route `/browse`; no production profile or AppImage touched.
- **Evidence:** `artifacts/host-qa/20261218-055352Z/cpu-memory/agent3-idle-browse-20261218T0730Z/`.

## Conditions and method

This was a short, controlled candidate GUI run. The app opened directly to `/browse` and remained running for roughly 60 seconds. A sample was taken every five seconds of candidate PID RSS/CPU, system `MemAvailable`/`SwapFree`, and AMD/CPU temperatures and PPT. The app was then sent SIGTERM and exited; no unrelated process was signalled. The host was otherwise not placed under synthetic load.

The first process sample at process age 0 seconds reported 49 MB RSS and 600% CPU during startup; by age 5 seconds RSS was 176 MB and CPU 15.6%. For the remainder, RSS stayed between 176.1 and 176.2 MB and sampled process CPU declined from 10.4% to 2.0%. These are per-process `ps` samples, not summed WebKit process-tree usage or whole-system CPU averages.

## Measurements

| Scenario | Evidence and result |
|---|---|
| Host idle before app | Available RAM 6.0 GiB; zram free 10.0 GiB (about 4.7 GiB used); load average 0.72 / 0.81 / 1.04; Tctl 52.6°C; GPU edge 46°C; root filesystem 19 GiB free (87% used). |
| Candidate startup + browse route, ~60 s | Candidate RSS 176.1–176.2 MB after initialization; sampled process CPU fell from 15.6% at 5 s to 2.0% at 56 s. System available RAM remained 5.9–6.1 GiB; zram free remained about 10.0 GiB. GPU edge 47–55°C; CPU Tctl peaked at 65.0°C; measured PPT ranged 6–36 W. No thermal or memory safety stop condition occurred. |
| Interactive normal browsing | **Not measured during Agent 3 sampling.** Agent 8 independently exercised real GUI browsing/search/detail routes in isolated profiles and captured screenshots and harness results in `UI_END_TO_END_REPORT.md` and `logs/agent8-harness-run*.json`. These were separate runs, not concurrent with this resource sample; no per-process resource trace was recorded for those interactions. |
| Playback | Not run by Agent 3. Agent 4's isolated hardware/software playback matrix and realtime benchmark are the playback resource evidence in `AMD_GPU_ACCELERATION_REPORT.md` and `benchmarks/agent4-{playback-matrix,realtime-bench}.json`. It measured 720p hardware-decoded baseline around 51% CPU and 217 MB RSS peak, 720p hardware-decoded CNN upscale around 61% CPU and 334 MB RSS peak, and forced 1080p-to-4K CNN upscale around 92% CPU and 436 MB RSS peak. The report records dropped-frame counts; these workloads are not evidence of ordinary playback efficiency. |

CPU temperature and PPT are reported independently from the corresponding sensors; neither is inferred from the other. GPU/system memory is shared UMA, so GPU allocations should not be treated as dedicated VRAM. Host context and driver details are in `HOST_HARDWARE_BASELINE.md`.

## Interpretation and recommendation

The one-minute idle GUI sample showed stable RSS after startup, declining CPU use, available RAM near 6 GiB, and temperatures below the campaign stop conditions. This is a short observation and does not establish long-session memory stability or power efficiency. Playback/upscaling can be CPU intensive on this laptop, with the forced 1080p-to-4K case dropping frames.

**Endurance-wave recommendation: SAFE for a controlled, attended, short endurance run only**, after the orchestrator confirms no competing workload and the fresh disk/memory/temperature snapshot remains acceptable. This profile alone does not justify an unattended 60-minute run. Stop if the desktop becomes unresponsive, memory pressure rises materially, disk free space becomes critical, or temperatures approach the campaign stop limits.
