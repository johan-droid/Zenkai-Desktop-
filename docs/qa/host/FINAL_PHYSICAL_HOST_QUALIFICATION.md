# Final Physical Host Qualification — Zenkai Desktop

**Final status: NOT QUALIFIED**

The candidate was exercised on the physical HP 15s. Startup, browsing, libmpv playback, hardware decode capability, resource use, and a monitored 15-minute browse session were measured. A post-patch Electron runtime probe confirmed AMD RADV WebGPU compute and rejection of privileged IPC from an untrusted frame. Qualification remains blocked by unresolved server shield/embed security findings, incomplete native-shell WebGPU support, and unverified authenticated backend workflows.

## Host and candidate identity

| Item | Measured value |
|---|---|
| Laptop | HP Laptop 15s-eq2xxx, board HP 887A, BIOS F.38 |
| OS / session | Pop!_OS 24.04 LTS, COSMIC Wayland; XWayland `DISPLAY=:1` |
| Kernel / architecture | Linux `7.2.15-76070215-generic`, x86_64 |
| CPU / memory | AMD Ryzen 5 5500U, 6 cores / 12 threads; 15,670,428 KiB RAM (about 14.94 GiB) |
| GPU | AMD Lucienne integrated graphics, PCI `1002:164c`, `amdgpu`; no discrete GPU |
| Graphics stack | Mesa `26.1.6`, RADV RENOIR, Vulkan API `1.4.354`, OpenGL 4.6 / radeonsi |
| Video stack | VA-API 1.20 / `radeonsi_drv_video.so`; `libmpv.so.2.2.0`, mpv 0.37.0 |
| Storage | Root ext4 on `/dev/nvme0n1p7`, 146 GiB filesystem; 19 GiB free at final check |
| Tested branch / commit | `integration/web-upstream-202612`, `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c` |
| Candidate source state | Existing dirty integration worktree; initial HIL source diff SHA-256 `0ac4ff6bdac11fdcfe11a9d51fbeda4d72d7aac8cc9ff29eee1a8a07ec44c0e8`; later bounded Electron security/GPU source fixes remain uncommitted |
| Rust candidate | `rust/target/debug/zenkai-ui`, version `1.3.0`, SHA-256 `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534` |
| Initial Electron candidate | `out/main/index.js` SHA-256 `fb27ae2ac3100aca3857556a0af812625e0df9ba4bf58291cc00feba1d6a3ad3`; this was the bundle in the original security/GPU probes |
| Patched Electron candidate | `out/main/index.js` SHA-256 `c1ae4a3a3324f596ebf5b855b9c29cae536f5d866262f53ecafad504494a7e35`; preload SHA-256 `c827c3993fa39a58e1eacefff97a99750cb9993a7337a4ac00b889d7d5e56b2e`; renderer SHA-256 `6c5f399cbfcee2ff3099322ee91955706da8b504d8bdfde857566cccd583dff0`; see [patched artifact checksum manifest](../../../artifacts/host-qa/20261218-055352Z/checksums/PATCHED_ELECTRON_CANDIDATE.sha256) |
| Installed production AppImage | `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage`, SHA-256 `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152`; read-only reference, not launched or modified |

The tested Rust GUI is a debug candidate. Electron behavior was tested separately from the unpackaged `out/` tree. This campaign does not qualify a packaged release or the installed AppImage.

## Qualification matrix

| Category | Status | Evidence and limits |
|---|---|---|
| Host detection | **PASS** | Host, kernel, driver, RADV, OpenGL, VA-API, render-node access, runtime dependencies, memory, storage, and thermal baseline captured. |
| Startup and lifecycle | **PASS** | Isolated cold launches, close/reopen, renderer crash recovery, abnormal termination/relaunch, and stale-socket recovery passed on the Rust debug candidate. |
| CPU and memory | **PASS (measured scope)** | One-minute isolated browse profile and separate playback benchmarks recorded CPU, RSS, memory, swap, and temperatures. No full per-process trace was captured for every interactive workflow. |
| AMD GPU | **PARTIAL** | Patched Electron acquired AMD RADV RENOIR (`fallback=false`) and submitted a WebGPU compute workload. Its diagnostics now say `UNKNOWN`; the Rust WebKitGTK shell still lacks `navigator.gpu`, and post-patch Anime4K video upscaling was not tested. |
| Hardware decoding | **PASS (libmpv measured)** | `vaapi-copy` hardware decode was observed and compared with software decoding in the libmpv harness and playback matrix. The CLI `--playback-smoke` itself hardcodes software decode. |
| Native playback | **PASS (with caveats)** | Real H.264 clips, GUI video, pause/resume, EOF/error handling, and libmpv controls were exercised. Some controls and formats were only tested in a harness; AV1 hardware decode is unavailable on this GPU. |
| Audio selection | **PASS (selection only)** | GUI track selection changed from English to Japanese commentary; actual audible output was not tested because the isolated GUI used a null audio output. |
| Subtitle selection | **UNVERIFIED** | libmpv harness selected embedded and external subtitles and observed rendered-frame changes. Full user-facing GUI selection and subtitle delay were not verified. |
| Real backend | **UNVERIFIED for authenticated workflows** | Anonymous public endpoints and local route behavior were tested. No test account or credentials were available; login, session restore, and authenticated reads/writes were not attempted. |
| Account synchronization | **UNVERIFIED** | AniList/Supabase user library, progress, watchlist, profile, and realtime sync require authenticated accounts and were not exercised. |
| UI workflows | **PASS (exercised routes)** | 15 isolated E2E tests passed after selecting X11 for the host’s Wayland session; screenshots and route interactions were captured. Authenticated and several specialized routes remain untested. |
| Security | **FAIL** | Patched Electron rejects untrusted-frame IPC and arbitrary renderer files are no longer trusted; strict proxy-host and fail-closed secret tests pass. SEC-03 defaults were removed, but deployment configuration was not verified. Spoofable embed-bypass SEC-05 remains; proxy authentication/CORS/DNS rebinding were not re-probed. |
| Endurance | **PASS (15-minute browse scope)** | Candidate remained open on `/browse` for 15:02 with 31 telemetry samples and no crash or resource escalation. Playback/network interruption were not part of this session; those stages were not represented as run. |
| Independent audit | **PASS (evidence audit only)** | Auditor checked candidate hashes, report consistency, and evidence coverage without rerunning application workloads. Its verdict is **NOT QUALIFIED**. |

## Agent findings

1. **Agent 1 — Host infrastructure:** AMDGPU bound to Lucienne; RADV, accelerated OpenGL, `/dev/dri/renderD128` access, VA-API, libmpv and runtime dependencies were present. UMA exposes a 512 MiB VRAM carveout backed by shared system memory. See [HOST_HARDWARE_BASELINE.md](HOST_HARDWARE_BASELINE.md).
2. **Agent 2 — Startup/lifecycle:** isolated Rust candidate launches rendered nonblank screens, shut down and reopened cleanly, recovered from renderer crashes, and relaunched after abnormal termination. See [STARTUP_LIFECYCLE_TEST.md](STARTUP_LIFECYCLE_TEST.md).
3. **Agent 3 — CPU/RAM/thermal:** during a 60-second `/browse` run, candidate RSS stabilized around 176 MiB; sampled CPU fell from 15.6% to 2.0%; available RAM stayed near 5.9–6.1 GiB; CPU Tctl peaked at 65 °C and GPU edge at 55 °C. Playback measurements are separate Agent 4 runs. See [PERFORMANCE_RESOURCE_PROFILE.md](PERFORMANCE_RESOURCE_PROFILE.md).
4. **Agent 4 — AMD GPU:** initial Electron candidate used CPU SwiftShader; the native WebKitGTK shell had no WebGPU API while reporting `AVAILABLE`. After a scoped patch, a physical-host Electron probe acquired AMD RADV RENOIR and submitted compute successfully, while diagnostics returned `UNKNOWN`. Native-shell WebGPU and post-patch Anime4K video processing remain unverified. Earlier 720p-to-1440p processing averaged about 21–22 fps; forced 1080p-to-4K averaged about 17.6 fps and dropped all measured 24/60 fps frame budgets. See [AMD_GPU_ACCELERATION_REPORT.md](AMD_GPU_ACCELERATION_REPORT.md) and [POST_PATCH_REVERIFICATION.md](POST_PATCH_REVERIFICATION.md).
5. **Agent 5 — Native playback:** libmpv initialized, decoded H.264 with VA-API and software controls, exercised seeking and audio/subtitle tracks in a harness, and rendered video in the Rust GUI. Audible output, several GUI controls, network interruption, and some codec paths remain unverified. See [NATIVE_MEDIA_PLAYBACK_REPORT.md](NATIVE_MEDIA_PLAYBACK_REPORT.md).
6. **Agent 6 — Backend/account:** anonymous AniList GraphQL and selected public APIs responded; other endpoints timed out, required authentication, or returned expected errors. No login or account data mutation was attempted. Authenticated backend and sync workflows are unverified. See [REAL_BACKEND_INTEGRATION_REPORT.md](REAL_BACKEND_INTEGRATION_REPORT.md).
7. **Agent 7 — Security:** initial runtime probes confirmed IPC sender-validation ordering/fail-open issues and server shield/proxy weaknesses. The later patch moved guards ahead of handler registration, added fail-closed invoke/event checks, narrowed renderer-file trust, removed heuristic proxy host matching and public default secrets, and added missing-secret failure behavior. A physical-host probe rejected privileged IPC from an untrusted preload-bearing `data:` window. SEC-05 and parts of SEC-04 remain blockers; deployment secret configuration also needs owner validation. See [HOST_SECURITY_TEST_REPORT.md](HOST_SECURITY_TEST_REPORT.md) and [POST_PATCH_REVERIFICATION.md](POST_PATCH_REVERIFICATION.md).
8. **Agent 8 — UI/E2E:** 15 tests passed across exercised workflows; screenshots showed rendered pages. Unauthenticated states and documented test scope limits remain. See [UI_END_TO_END_REPORT.md](UI_END_TO_END_REPORT.md).
9. **Agent 9 — Endurance:** monitored 15-minute browse session completed without crash, meaningful memory growth, swap growth, disk pressure, or thermal warning. Search, playback, and relaunch evidence was reused from other agents; network loss/reconnection was not tested. See [ENDURANCE_RECOVERY_REPORT.md](ENDURANCE_RECOVERY_REPORT.md).
10. **Agent 10 — Independent audit:** candidate hashes matched the manifest; report scope and evidence were reviewed. Auditor independently retained **NOT QUALIFIED** because of confirmed security/WebGPU defects and incomplete coverage. See [INDEPENDENT_HOST_QA_AUDIT.md](INDEPENDENT_HOST_QA_AUDIT.md).

## Confirmed defects and material gaps

- **Initial security findings and remediation:** initial runtime probes confirmed IPC validation ordering/fail-open issues, public default shield/barrier secrets, spoofable embed signals, and heuristic proxy host acceptance. The patched Electron bundle fixes IPC handler guard ordering, fail-open sender validation, arbitrary-file trust, and heuristic proxy-host acceptance. Server code removes public default secrets and returns a non-secret 503 when a protected route lacks `SHIELD_SECRET`; APK bypass requires an explicitly configured barrier. Runtime verification confirms the untrusted-frame call is rejected. Spoofable embed bypass remains, the proxy endpoint is still unauthenticated, and CORS/DNS-rebinding behavior was not re-probed.
- **GPU/WebGPU:** the initial Electron bundle selected SwiftShader rather than AMD RADV. The patched Electron bundle acquired RADV RENOIR and submitted generic compute successfully; its diagnostics report `UNKNOWN`, not a false positive. The native WebKitGTK shell still does not expose `navigator.gpu`, and post-patch Anime4K video upscaling was not verified.
- **Performance limits:** the shared-memory GPU has only a 512 MiB dedicated carveout. Forced 1080p-to-4K AI processing missed frame budgets and had high CPU use. No 4K playback qualification is claimed.
- **Backend coverage:** authenticated sign-in, session restoration, account synchronization, and remote progress/library changes remain unverified because no dedicated test account was supplied.
- **Minor UI observations:** the unpackaged Electron settings page displayed Electron `45.3.2` as the app version `1.3.0`; `/api/docs` retained the previous route's document title. Both are documented in [UI_END_TO_END_REPORT.md](UI_END_TO_END_REPORT.md).
- **Endurance coverage:** user-selected 15-minute browse-only scope passed. A 60-minute run, playback endurance, and network interruption/reconnection were not performed.
- **Packaging scope:** this campaign tested a debug Rust binary and unpackaged Electron bundles, not a distributable build.

## Evidence and safety record

Shared evidence is in `artifacts/host-qa/20261218-055352Z/`; the run registry is [TEST_REGISTRY.md](../../../artifacts/host-qa/20261218-055352Z/TEST_REGISTRY.md). Screenshots are under `screenshots/`, GPU and benchmark records under `gpu/` and `benchmarks/`, playback records under `playback/`, and monitored Agent 3/9 data under `cpu-memory/`.

The production AppImage and production user profile were not modified or run. Application runs used isolated temporary profiles. No packages or system drivers were installed or changed, no unrelated processes were terminated, and no commit, push, merge, tag, release, or deployment was performed. Scoped local source changes and a rebuilt Electron bundle remain uncommitted. No Rust binary rebuild was performed. The remaining server security findings are unresolved.

## Final decision

**NOT QUALIFIED** — SEC-05 remains a confirmed security failure and proxy trust-boundary coverage is incomplete. The Rust WebKitGTK shell still lacks WebGPU and the post-patch Anime4K path was not tested. The successful startup, UI, playback, hardware decode, patched Electron compute, and 15-minute browse results do not override those blockers or the unverified authenticated-backend workflows.
