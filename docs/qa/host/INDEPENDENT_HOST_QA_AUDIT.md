# Independent Physical Host QA Audit

- **Auditor:** Agent 10 (read-only evidence audit; no application or hardware workload launched)
- **Initial audit:** 2026-12-18T07:29:03Z (evidence review)
- **Follow-up audit:** 2026-12-18T08:05Z (shield patch, targeted tests, and patched Electron runtime evidence reviewed)
- **Host identity stated by campaign:** HP 15s-eq2xxx, Pop!_OS 24.04, Ryzen 5 5500U / Lucienne
- **Evidence root:** `artifacts/host-qa/20261218-055352Z/`
- **Candidate identity stated by campaign:** `integration/web-upstream-202612` at `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`, with a dirty working tree

## Auditor verdict

**NOT QUALIFIED.** The latest checks support the shield fixes for missing-secret failure behavior and removal of default/UA-based APK authorization, and the patched Electron evidence demonstrates AMD RADV WebGPU compute plus untrusted IPC rejection. GPU diagnostics return `UNKNOWN`, accurately avoiding a claim that the diagnostics API itself verified the renderer adapter. Spoofable embed bypasses remain under SEC-03/SEC-05; SEC-04 proxy authorization, CORS, and DNS-rebinding coverage remains incomplete. Authenticated backend and full playback/endurance verification are also incomplete.

This audit checks evidence consistency and coverage. It does not independently reproduce application behavior or independently confirm that the evidence files were captured on this host.

## Identity and evidence integrity checks

- Recomputed SHA-256 for `rust/target/debug/zenkai-ui`: `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`, matching `checksums/CANDIDATE_AND_REFERENCE.sha256` and the startup/GPU/playback reports.
- Recomputed SHA-256 for Rust candidate, Electron preload and renderer HTML; these match the campaign manifest. The post-patch Electron `out/main/index.js` is a new build with SHA-256 `c1ae4a3a3324f596ebf5b855b9c29cae536f5d866262f53ecafad504494a7e35`, matching `security/patched-electron-runtime.json`'s `candidate_main_sha256` and differing from the original campaign manifest hash.
- Candidate source is not a clean commit build: reports identify 72 dirty entries plus an untracked-tree digest. The candidate identity is therefore the recorded source state and built artifact hashes, not the commit SHA alone.
- The production AppImage hash in the manifest matches the reports. No audit action accessed or launched it.
- The evidence tree contained 201 files at initial audit and 210 at follow-up. Agent 3 and Agent 9 reports now exist; CPU/memory evidence is under `cpu-memory/agent3-idle-browse-20261218T0730Z/` and `cpu-memory/agent9-endurance-20261218T0732Z/`.
- The latest `security/final-targeted-vitest.txt` reports 4 files / 49 tests passed (Vitest 5.1.0). `tests/unit/shield-server.test.ts` covers: missing `SHIELD_SECRET` => 503 `SHIELD_CONFIG_UNAVAILABLE`; removed default barrier plus spoofed client/UA headers => verification required; exact configured `ZENKAI_BARRIER` => authorized; explicit development bypass remains. This is direct unit coverage of `shield()`; it is not a live deployed-backend test.
- Agent 3's candidate SHA matches the manifest. Agent 9's metadata also records candidate SHA `721a18e4…86534`, isolated profile, 15-minute run timestamps and planned SIGTERM stop. The sampler records 31 samples through 902 seconds. Evidence supports a real monitored browse session, with the stated process-scope caveat.
- Dates and measured periods are reported consistently as 2026-12-18 UTC in the reports inspected. Hashes establish artifact consistency, not source provenance or capture authenticity.

## Evidence-backed findings

| Area | Audit result | Evidence basis |
|---|---|---|
| Host detection | **PASS (captured)** | Baseline includes `uname`, `lscpu`, memory/storage, PCI driver binding, Vulkan/OpenGL/VA-API, render-node access, thermal and runtime versions. Freshness is limited to the reported capture window. |
| Candidate startup/lifecycle | **PASS with caveats** | Ten isolated native-shell cold launches, close/reopen, renderer-process crash/recovery, stale-socket recovery and abnormal relaunch are documented with timings/logs/screenshots. This is the Rust `zenkai-ui` debug candidate, not a packaged release artifact. |
| CPU/RAM/thermal profile | **PARTIAL** | Agent 3 measured an isolated ~60-second `/browse` run: candidate RSS stabilized around 176 MB; sampled CPU fell from 15.6% to 2.0%; available memory stayed near 5.9–6.1 GiB; CPU Tctl peaked at 65 °C. Interactive browsing/search/detail and shutdown resource traces were not measured by Agent 3. Agent 4 provides separate playback/upscaling metrics, including high CPU and dropped frames at forced 1080p→4K. |
| AMD GPU | **PASS for patched Electron WebGPU compute; PARTIAL overall** | Later runtime evidence in `patched-electron-runtime.json` reports AMD Radeon Graphics (RADV RENOIR), vendor `amd`, device `0x164c`, `fallback:false`, and `computeSubmitted:true`. This supports a compute submission on the AMD adapter for the patched Electron main build. It does not prove realtime upscaling or WebGPU in native WebKitGTK. Earlier SwiftShader results apply to the earlier bundle. |
| Hardware decoding | **PASS for measured libmpv harness only** | The GPU report records `vaapi-copy` hardware decode and a software-decoding control. The app's `--playback-smoke` hardcodes `hwdec=no`, so that command is not evidence of hardware decoding. |
| Native playback | **PARTIAL** | Real generated H.264 clips and libmpv harness cases were exercised. GUI-level audio/video controls and several codecs/tracks are explicitly unverified in the playback report. |
| Audio/subtitle selection | **UNVERIFIED / PARTIAL** | Harness metadata and some control behavior exist, but actual user-facing track switching/rendering is not established as a full pass in the report. |
| Real backend | **PARTIAL** | Anonymous public reads and endpoint/error behavior were tested; account login, session restore, authenticated library/progress sync and other account workflows are explicitly UNVERIFIED because no test credentials were supplied. |
| UI workflows | **PASS for exercised routes; incomplete scope** | Isolated E2E reports 15/15 passing tests after unsetting Wayland variables, plus screenshots/interactions. Several listed suites and authenticated states were not run. The app version IPC returned Electron `45.3.2` rather than candidate `1.3.0` in the unpackaged harness. |
| Security | **PARTIAL / FAIL for qualification** | Patched Electron runtime rejects an untrusted frame's `app:version` IPC call. Shield tests now cover missing-secret 503 and removal of default barrier/UA authorization, with exact configured barrier accepted. The referer/header embed bypass in SEC-03/SEC-05 remains; SEC-04 unauthenticated proxy/CORS/DNS-rebinding concerns are not cleared by these targeted tests. |
| Endurance | **PARTIAL PASS** | Agent 9 monitored an isolated Browse-route candidate session for 15 minutes, sampling every 30 seconds. No crash/restart or significant memory, swap, disk, thermal, or GPU escalation was reported. Search/navigation, playback and relaunch evidence was reused from Agents 8, 5 and 2, not exercised during that endurance session. Network interruption/reconnection was not tested. The user selected 15 minutes; this does not qualify the requested 60-minute/multistage endurance case. |
| Independent audit | **PASS (evidence audit only)** | Hash consistency and report/evidence coverage were reviewed. No application/hardware tests were re-run, so this status is limited to the audit activity and does not change the qualification verdict. |

## Material defects and caveats requiring attention

1. **WebGPU scope:** patched Electron runtime evidence reports AMD RADV adapter acquisition and a compute submission. It does not establish realtime video upscaling or native WebKitGTK WebGPU. Diagnostics report `UNKNOWN`, correctly reflecting that the diagnostics API does not itself inspect the renderer adapter.
2. **Remaining security findings:** the shield patch and 49 passing targeted tests address missing `SHIELD_SECRET`, default barrier acceptance, and spoofable APK user-agent authorization. They do not remove the separate spoofable embed referer/header path (SEC-03/SEC-05). SEC-04 unauthenticated proxy behavior, CORS policy, and DNS-rebinding/redirect behavior remain unresolved or unverified.
3. **Limited endurance evidence:** a monitored 15-minute browse-only session passed its observed scope. It does not establish 60-minute stability, playback endurance, network interruption recovery, or the full staged scenario. Agent 5/8 evidence is separate and must not be presented as exercised during Agent 9's session.
4. **Candidate/build scope:** tests exercised a debug Rust candidate and unpackaged Electron artifacts. They do not qualify the installed AppImage, which was intentionally left untouched.
5. **Performance profile remains partial:** only a 60-second browse-route sample plus separate Agent 4 playback metrics were captured. There is no resource trace for search/detail interactions, shutdown, or long-term growth.
6. **Machine constraints:** initial baseline had about 2.75 GiB root free and ~5 GiB zram used. Later Agent 3/9 preflights measured ~19 GiB disk free and ~4.7 GiB zram used; treat these as separate time-specific snapshots.

## Files checked

- `artifacts/host-qa/20261218-055352Z/TEST_REGISTRY.md`
- `artifacts/host-qa/20261218-055352Z/candidate/candidate-source.txt`
- `artifacts/host-qa/20261218-055352Z/candidate/candidate-artifacts.txt`
- `artifacts/host-qa/20261218-055352Z/checksums/CANDIDATE_AND_REFERENCE.sha256`
- `docs/qa/host/HOST_HARDWARE_BASELINE.md`
- `docs/qa/host/STARTUP_LIFECYCLE_TEST.md`
- `docs/qa/host/AMD_GPU_ACCELERATION_REPORT.md`
- `docs/qa/host/NATIVE_MEDIA_PLAYBACK_REPORT.md`
- `docs/qa/host/REAL_BACKEND_INTEGRATION_REPORT.md`
- `docs/qa/host/HOST_SECURITY_TEST_REPORT.md`
- `docs/qa/host/UI_END_TO_END_REPORT.md`
- `docs/qa/host/PERFORMANCE_RESOURCE_PROFILE.md`
- `docs/qa/host/ENDURANCE_RECOVERY_REPORT.md`
- `artifacts/host-qa/20261218-055352Z/security/patched-electron-runtime.json`
- `artifacts/host-qa/20261218-055352Z/security/final-targeted-vitest.txt`
- `tests/unit/shield-server.test.ts`, `server/shield.js` (read-only test/source review)
- `src/main/gpu.ts`, `src/main/ipc/index.ts`, `src/main/security.ts`, `server/ssrf.js` (read-only diff review)
- Current SHA-256 of `out/main/index.js`, preload, renderer HTML and Rust candidate
- Read-only directory inventory of `artifacts/host-qa/20261218-055352Z/` and its `cpu-memory/` subdirectory

## Remaining gaps before any stronger qualification

- Keep the Agent 3 profile classified PARTIAL; additional interactive browsing/search/playback/shutdown sampling would be needed for a complete resource profile.
- Keep endurance classified PARTIAL PASS for the measured 15-minute browse-only scope. Do not extrapolate it to 60 minutes or network/playback recovery.
- Remove or safely authenticate the embed bypass paths; complete targeted SEC-04 proxy/CORS/DNS-rebinding checks before considering a security pass.
- Keep account sync, GUI track switching, and untested formats marked `UNVERIFIED` unless real evidence is added.
- Final report must preserve the incomplete/failed categories and choose **NOT QUALIFIED** unless material blockers are resolved and retested.
