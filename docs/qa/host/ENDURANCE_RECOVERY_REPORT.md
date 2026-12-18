# Endurance & Failure Recovery Report — Physical Host QA (Agent 9)

**Verdict:** **PARTIAL PASS** for a monitored 15-minute browse-route endurance session. No stop condition, crash, renderer restart, or resource escalation was observed. The complete staged endurance sequence (active search/navigation, playback, network interruption/reconnection, then relaunch) was not repeated in this session; playback and UI interaction evidence below is explicitly reused from Agents 5 and 8.

## Candidate and run conditions

- **Host:** HP Laptop 15s-eq2xxx, Pop!_OS 24.04 LTS, COSMIC Wayland, kernel `7.2.15-76070215-generic`.
- **Candidate:** `rust/target/debug/zenkai-ui`, version `1.3.0`; SHA-256 `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`.
- **Source identity:** branch `integration/web-upstream-202612`, HEAD `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`, dirty working tree; candidate artifact hash, not commit alone, identifies the tested binary.
- **Run:** `2026-12-18T07:32:34Z`–`2026-12-18T07:47:36Z` (15 minutes, 30-second sampling).
- **Command:** `rust/target/debug/zenkai-ui --route /browse --data-dir /tmp/hostqa-agent9-profile/data/zenkai`.
- **Isolation:** isolated `HOME`, XDG paths, runtime directory and data directory under `/tmp/hostqa-agent9-profile`; startup update check disabled. No production AppImage or profile used. No packages, drivers, power settings, source files, or candidate artifacts were changed.
- **Test scope:** leave the real candidate open on the Browse route for a monitored 15-minute session. No scripted CPU/GPU stress or unsupported playback was forced. Terminated the owned candidate with SIGTERM at the planned duration; wrapper returned `-15`, which is the expected signal exit for this controlled stop, not an application crash.

## Measured session results

The preflight at `07:31:40Z` measured 19 GiB free disk, 6.0 GiB `MemAvailable`, 4.7 GiB zram used, CPU 52 °C and GPU 50 °C. Across 31 samples during the session:

| Metric | Min | Median | Max |
|---|---:|---:|---:|
| Candidate descendant CPU (sampled `ps` `%CPU`) | 0%* | 2% | 42%* |
| Candidate descendant RSS | 0 MiB* | 372 MiB | 378 MiB |
| System `MemAvailable` | 5.84 GiB | 5.94 GiB | 6.16 GiB |
| zram swap used | 4.73 GiB | 4.73 GiB | 4.73 GiB |
| Root filesystem free | 18.45 GiB | 18.46 GiB | 18.46 GiB |
| AMD GPU busy (`gpu_busy_percent`) | 9% | 11% | 13% |
| AMD GPU edge temperature | 46 °C | 48 °C | 54 °C |
| CPU thermal-zone temperature | 48 °C | 48 °C | 57 °C |

\* The process sampler sums descendants of the launched `zenkai-ui` PID and excludes the root process itself. The first sample occurred during startup and observed no child yet, causing zero RSS/CPU; the peak CPU sample is a startup burst. Later samples stabilized at approximately 372 MiB descendant RSS and 1.5–2.0% descendant CPU. These values are process-child measurements, not total application process-tree usage. Agent 3 separately measured a 60-second candidate route run with candidate RSS near 176 MiB and sampled CPU declining from 15.6% to 2.0%; those values use a different process scope/run and are not combined here.

- Candidate remained alive throughout the planned 15 minutes; it did not crash or restart.
- Resource values stayed near the preflight baseline. No swap growth beyond about 2 MiB, meaningful memory decline, disk pressure, thermal warning, or GPU error was observed.
- The candidate log scan found no `ERROR`, panic, fatal, crash, token, cookie, bearer-token, or JWT-like text.
- After the controlled SIGTERM, no `zenkai-ui`, WebKit web process, or WebKit network process from this run remained.
- The isolated `/tmp/hostqa-agent9-profile` directory was retained; no cleanup command was run.

## Coverage and reused evidence

| Stage | Status | Evidence |
|---|---|---|
| Idle / Browse-route endurance | **PASS (measured, 15 min)** | `cpu-memory/agent9-endurance-20261218T0732Z/samples.csv`, `candidate.log`, `run-meta.txt` |
| Search and navigation | **REUSED; not repeated during this endurance session** | Agent 8: `UI_END_TO_END_REPORT.md`, `logs/agent8-harness-run*.json`, screenshots under `screenshots/` |
| Playback, pause/resume, seeking, tracks and cleanup | **REUSED; not repeated during this endurance session** | Agent 5: `NATIVE_MEDIA_PLAYBACK_REPORT.md`, `playback/agent5-libmpv-harness.json`, `logs/agent5-gui-native-player.log` |
| Network interruption and reconnection | **NOT TESTED in the endurance session** | No network outage was induced; backend report has separate connectivity and auth limitations |
| Normal shutdown/relaunch | **REUSED; not repeated during this endurance session** | Agent 2: `STARTUP_LIFECYCLE_TEST.md`, normal close/reopen and abnormal termination/relaunch evidence |

## Limitations

This result establishes stability only for a monitored 15-minute Browse-route session on the tested debug candidate. It does not establish 60-minute stability, playback endurance, recovery from network loss, or a complete multi-stage scenario. The desktop remained usable; no intrusive automated interactions were issued. Account and authenticated sync flows remain unverified because no dedicated credentials were available.

## Evidence files

- `artifacts/host-qa/20261218-055352Z/cpu-memory/agent9-endurance-20261218T0732Z/samples.csv` — 30-second host/process measurements.
- `artifacts/host-qa/20261218-055352Z/cpu-memory/agent9-endurance-20261218T0732Z/run-meta.txt` — command, candidate hash, timestamps, stop reason and exit status.
- `artifacts/host-qa/20261218-055352Z/cpu-memory/agent9-endurance-20261218T0732Z/candidate.log` — candidate stdout/stderr.
- `artifacts/host-qa/20261218-055352Z/cpu-memory/agent9-endurance-20261218T0732Z/run_endurance.py` — sampling and safety-stop harness.
