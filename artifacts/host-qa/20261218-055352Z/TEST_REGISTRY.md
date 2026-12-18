# Host QA Test Registry — Physical HP 15s (Ryzen 5 5500U / Lucienne)

Evidence root: `artifacts/host-qa/20261218-055352Z/`
Branch: `integration/web-upstream-202612`
Candidate: working-tree build of HEAD `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c` + uncommitted integration changes (preserved, never committed/pushed by QA).
Production reference AppImage: `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage` — read-only, never modified.

## Machine-operation ownership

- All app launches use isolated `--data-dir` / temporary profile under `/tmp/hostqa-*` and isolated artifacts under this root.
- Only one GPU/playback/endurance workload at a time.
- No package installation, driver/config changes, commits, pushes, releases, or deletion of user data.

## Waves and exclusive test ownership

| Wave | Agent                                     | Deliverable                                       | Evidence dir                    | Status                               |
| ---- | ----------------------------------------- | ------------------------------------------------- | ------------------------------- | ------------------------------------ |
| A    | 1 Host Infrastructure & Hardware Baseline | docs/qa/host/HOST_HARDWARE_BASELINE.md            | system/, gpu/                   | COMPLETE                             |
| A | 7 Security & Isolation | docs/qa/host/HOST_SECURITY_TEST_REPORT.md | security/ | COMPLETE (static + runtime; SEC-01..09, OBS) |
| A    | Orchestrator candidate build              | artifacts/.../candidate/                          | candidate/, logs/               | COMPLETE (SHA 721a18e4...86534)      |
| B    | 2 Startup & Lifecycle                     | docs/qa/host/STARTUP_LIFECYCLE_TEST.md            | logs/startup-*                  | COMPLETE                             |
| B | 6 Network API & Account | docs/qa/host/REAL_BACKEND_INTEGRATION_REPORT.md | network/, logs/agent6-* | COMPLETE (account flows UNVERIFIED: no credentials) |
| B | 8 UI & End-to-End UX | docs/qa/host/UI_END_TO_END_REPORT.md | screenshots/, logs/agent8-* | COMPLETE |
| C | 4 AMD GPU & Hardware Acceleration | docs/qa/host/AMD_GPU_ACCELERATION_REPORT.md | gpu/, benchmarks/, logs/agent4-* | COMPLETE (defects A4-1..A4-6) |
| C | 5 Native Playback & libmpv | docs/qa/host/NATIVE_MEDIA_PLAYBACK_REPORT.md | playback/, logs/agent5-* | COMPLETE (PASS with caveats) |
| D | 3 CPU RAM & Thermal Performance | docs/qa/host/PERFORMANCE_RESOURCE_PROFILE.md | cpu-memory/agent3-idle-browse-* | COMPLETE (60s idle/browse; playback metrics reused from Agent 4) |
| D | 9 Endurance & Failure Recovery | docs/qa/host/ENDURANCE_RECOVERY_REPORT.md | cpu-memory/agent9-endurance-* | COMPLETE (15m browse; partial staged coverage) |
| E | 10 Independent QA Auditor | docs/qa/host/INDEPENDENT_HOST_QA_AUDIT.md | audit/ | COMPLETE (NOT QUALIFIED; evidence audit only) |
| E | Orchestrator final qualification | docs/qa/host/FINAL_PHYSICAL_HOST_QUALIFICATION.md | (summary) | COMPLETE — NOT QUALIFIED |

## Post-patch Electron recheck

- A bounded local remediation pass changed Electron IPC sender enforcement, renderer-file trust, Linux WebGPU switches/diagnostics, server proxy host matching, and shield/barrier secret defaults. SEC-05 remains open; SEC-04 is only partially remediated; deployment secret configuration requires owner validation.
- Rebuilt Electron main bundle: SHA-256 `c1ae4a3a3324f596ebf5b855b9c29cae536f5d866262f53ecafad504494a7e35`. Rust candidate stayed unchanged at `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`.
- Implementation regression validation: 49 targeted Vitest tests passed across 4 suites; `pnpm typecheck` and `pnpm build` passed. Details and limits are in `docs/qa/host/POST_PATCH_REVERIFICATION.md`.
- Physical runtime probe at `2026-12-18T08:00Z`: patched Electron selected AMD Radeon Graphics (RADV RENOIR), `fallback=false`, and submitted WebGPU compute; diagnostics returned `UNKNOWN`; an untrusted preload-bearing `data:` window's `app:version` IPC call was rejected. Evidence: `security/patched-electron-runtime.json` and `security/reverify-patched-electron.mjs`.
- Final status remains **NOT QUALIFIED** because the spoofable embed finding SEC-05 remains, proxy boundary checks are incomplete, the Rust WebKitGTK shell still lacks WebGPU, patched Anime4K playback was not verified, and authenticated backend workflows are unverified.
