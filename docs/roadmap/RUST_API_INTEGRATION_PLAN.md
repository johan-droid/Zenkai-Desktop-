# Rust API Integration — Phase 3: Shared zenkai-api Layer

## Current State

The  crate at  already exists with modules for:
-  — Stream resolution and server options
-  — Manga chapter and source resolution
-  — Movie details and streaming
-  — Novel/reading progress
-  — Community features (Anilist watchlists, comments)

## Required Changes for Upstream Alignment

### 1. API Base URL Configuration

**Current**: Hardcoded default 
**Required**: Configurable base URL through environment variable , with fallback to upstream backend URL

**Change needed in **:
- Make  a configurable fallback
- Support  env var override
- Ensure all API calls use the configured base

### 2. New API Endpoint Functions

Add the following functions aligned with the upstream API catalog:

**Authentication**:
- 
- 
- 
- 

**User Library & Progress**:
- 
- 
- 
- 
- 
- 
- 
- 
- 

**Home/Catalogue**:
- 
- 
- 

**Schedule**:
- 
- 

**Manga**:
- 
- 
- 

**Playback/Sources**:
- 
- 

## Phase 3 Exit Gate Requirements

All new API layer tests pass:
- [ ] Serialization/deserialization tests for all response types
- [ ] Invalid response tests (malformed JSON, missing fields)
- [ ] Authentication lifecycle tests (login, register, logout, me)
- [ ] Session expiry tests
- [ ] Timeout tests (SSRF-backed timeout configuration)
- [ ] Cancellation tests
- [ ] Retry/idempotency tests (for safe operations)
- [ ] Rate-limit tests
- [ ] Redacted logging tests (no sensitive URLs in logs)
- [ ] IPC validation tests (renderer cannot bypass Rust layer)
- [ ] Mock-server contract tests

Existing desktop tests remain green.

No secret exposure is found (API keys, tokens not hardcoded).

## Implementation Sequence

1. Add  base URL configuration
2. Add authentication module functions
3. Add user library/progress module functions  
4. Add home/catalogue module functions
5. Add schedule module functions
6. Add manga module functions (align with existing)
7. Add playback/source resolution functions
8. Write comprehensive test suite
9. Run 
[1m[30m[46m RUN [49m[39m[22m [36mv5.1.0 [39m[90m/home/ashutoshsahoo/Downloads/Zenkai Desktop[39m

[90mstdout[2m | tests/unit/gpu.test.ts[2m > [22m[2mGPU configuration switches (configureGpuSwitches)[2m > [22m[2mconfigures Linux with hardware decode enabled (default)
[22m[39m[90m[01:34:06.878][0m [1m[36m[MAIN    ][0m [96mINF[0m GPU configuration initialized: platform=linux, hwDecode=true, pref=auto, switches=enable-unsafe-webgpu, enable-webgpu-developer-features, ignore-gpu-blocklist, enable-gpu-rasterization, enable-zero-copy, enable-features=WebGPU,VaapiVideoDecoder,VaapiVideoEncoder

[90mstdout[2m | tests/unit/gpu.test.ts[2m > [22m[2mGPU configuration switches (configureGpuSwitches)[2m > [22m[2mconfigures Linux with hardware decode disabled by user
[22m[39m[90m[01:34:06.883][0m [1m[36m[MAIN    ][0m [96mINF[0m GPU configuration initialized: platform=linux, hwDecode=false, pref=auto, switches=enable-unsafe-webgpu, enable-webgpu-developer-features, ignore-gpu-blocklist, enable-gpu-rasterization, enable-zero-copy, enable-features=WebGPU, disable-accelerated-video-decode

[90mstdout[2m | tests/unit/gpu.test.ts[2m > [22m[2mGPU configuration switches (configureGpuSwitches)[2m > [22m[2mapplies power/performance GPU switches
[22m[39m[90m[01:34:06.884][0m [1m[36m[MAIN    ][0m [96mINF[0m GPU configuration initialized: platform=win32, hwDecode=true, pref=high-performance, switches=force_high_performance_gpu, enable-features=WebGPU, enable-gpu-rasterization, enable-zero-copy
[90m[01:34:06.885][0m [1m[36m[MAIN    ][0m [96mINF[0m GPU configuration initialized: platform=linux, hwDecode=true, pref=power-saving, switches=force_low_power_gpu, enable-unsafe-webgpu, enable-webgpu-developer-features, ignore-gpu-blocklist, enable-gpu-rasterization, enable-zero-copy, enable-features=WebGPU,VaapiVideoDecoder,VaapiVideoEncoder

[90mstdout[2m | tests/unit/gpu.test.ts[2m > [22m[2mGPU configuration switches (configureGpuSwitches)[2m > [22m[2mconfigures Windows correctly
[22m[39m[90m[01:34:06.886][0m [1m[36m[MAIN    ][0m [96mINF[0m GPU configuration initialized: platform=win32, hwDecode=true, pref=auto, switches=enable-features=WebGPU, enable-gpu-rasterization, enable-zero-copy

[90mstdout[2m | tests/unit/gpu.test.ts[2m > [22m[2mGPU configuration switches (configureGpuSwitches)[2m > [22m[2mconfigures macOS correctly with hwDecode disabled
[22m[39m[90m[01:34:06.888][0m [1m[36m[MAIN    ][0m [96mINF[0m GPU configuration initialized: platform=darwin, hwDecode=false, pref=auto, switches=enable-features=WebGPU, enable-gpu-rasterization, enable-zero-copy, disable-accelerated-video-decode

 [32m✓[39m tests/unit/gpu.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 91[2mms[22m[39m
[90mstdout[2m | tests/unit/downloads.test.ts[2m > [22m[2mdownloads metadata persistence & security (Phase C)[2m > [22m[2mpersists optional metadata across simulated restart and exposes it via listDownloads
[22m[39m[90m[01:34:06.987][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "Frieren_E05.mp4" (meta-1)

[90mstdout[2m | tests/unit/downloads.test.ts[2m > [22m[2mdownloads metadata persistence & security (Phase C)[2m > [22m[2mupdates metadata on active/queued entry without corrupting bytes, total, or status
[22m[39m[90m[01:34:07.002][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "ep1.mp4" (prog-1)

[90mstdout[2m | tests/unit/downloads.test.ts[2m > [22m[2mdownloads metadata persistence & security (Phase C)[2m > [22m[2mremoveDownload cleans up persisted metadata from downloads.json
[22m[39m[90m[01:34:07.013][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "rm.mp4" (rm-1)

 [32m✓[39m services/update-control/tests/update-service.test.ts [2m([22m[2m12 tests[22m[2m)[22m[32m 111[2mms[22m[39m
[90mstdout[2m | tests/unit/downloads.test.ts
[22m[39m[90m[01:34:07.062][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Download paused: "Frieren_E05.mp4" (meta-1)

 [32m✓[39m tests/unit/updater-webhook.test.ts [2m([22m[2m8 tests[22m[2m)[22m[32m 263[2mms[22m[39m
 [32m✓[39m tests/unit/downloads.test.ts [2m([22m[2m13 tests[22m[2m)[22m[32m 199[2mms[22m[39m
 [32m✓[39m tests/unit/updater.test.ts [2m([22m[2m19 tests[22m[2m)[22m[33m 346[2mms[22m[39m
[90mstdout[2m | tests/unit/hls.test.ts[2m > [22m[2mT-API5: Subtitles[2m > [22m[2m.srt written for known title with IMDb id (or gracefully skips if none)
[22m[39m[90m[01:34:07.227][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/mapping/21 -> 200 OK (352ms)

 [32m✓[39m tests/unit/update-notice.test.ts [2m([22m[2m18 tests[22m[2m)[22m[32m 59[2mms[22m[39m
 [32m✓[39m tests/unit/webgpu-upscale.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 30[2mms[22m[39m
 [32m✓[39m tests/unit/ssrf-maturity.test.ts [2m([22m[2m27 tests[22m[2m)[22m[32m 32[2mms[22m[39m
 [32m✓[39m tests/unit/version-sync.test.ts [2m([22m[2m2 tests[22m[2m)[22m[32m 16[2mms[22m[39m
 [32m✓[39m tests/unit/upstream-parity-sync.test.ts [2m([22m[2m31 tests[22m[2m)[22m[32m 136[2mms[22m[39m
[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.387][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "ep1.bin" (resume-ep1)

 [32m✓[39m tests/unit/downloads-page-and-rpc.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 26[2mms[22m[39m
[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.427][0m [1m[35m[DOWNLOAD][0m [92mOK [0m Download completed: "ep1.bin" (/tmp/zenkai-desktop-int-98oldc/downloads/ep1.bin)

[90mstdout[2m | tests/unit/stream-proxy.test.ts[2m > [22m[2mT-API2: Stream resolver[2m > [22m[2mReturns m3u8 for known sub id (One Piece, ep 1)
[22m[39m[90m[01:34:07.442][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/stream?id=21&ep=1&server=megaplay&audio=sub&title=One+Piece -> 200 OK (565ms)

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.451][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "retry416.bin" (dl-416)

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.464][0m [1m[35m[DOWNLOAD][0m [92mOK [0m Download completed: "retry416.bin" (/tmp/zenkai-desktop-int-98oldc/downloads/retry416.bin)

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.484][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "q-1.bin" (q-1)
[90m[01:34:07.486][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "q-2.bin" (q-2)
[90m[01:34:07.488][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "q-3.bin" (q-3)

 [32m✓[39m tests/unit/upstream-sync-detector.test.ts [2m([22m[2m8 tests[22m[2m)[22m[32m 17[2mms[22m[39m
[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.516][0m [1m[35m[DOWNLOAD][0m [92mOK [0m Download completed: "q-1.bin" (/tmp/zenkai-desktop-int-98oldc/downloads/q-1.bin)
[90m[01:34:07.517][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "q-4.bin" (q-4)

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.519][0m [1m[35m[DOWNLOAD][0m [92mOK [0m Download completed: "q-2.bin" (/tmp/zenkai-desktop-int-98oldc/downloads/q-2.bin)
[90m[01:34:07.521][0m [1m[35m[DOWNLOAD][0m [96mINF[0m Starting download worker for "q-5.bin" (q-5)

 [32m✓[39m tests/unit/protocol.test.ts [2m([22m[2m10 tests[22m[2m)[22m[32m 25[2mms[22m[39m
[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.525][0m [1m[35m[DOWNLOAD][0m [92mOK [0m Download completed: "q-3.bin" (/tmp/zenkai-desktop-int-98oldc/downloads/q-3.bin)

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.531][0m [1m[35m[DOWNLOAD][0m [92mOK [0m Download completed: "q-4.bin" (/tmp/zenkai-desktop-int-98oldc/downloads/q-4.bin)

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m3. Download queue persistence, HTTP 206 byte-range resume, 416 recovery & MAX_ACTIVE concurrency
[22m[39m[90m[01:34:07.532][0m [1m[35m[DOWNLOAD][0m [92mOK [0m Download completed: "q-5.bin" (/tmp/zenkai-desktop-int-98oldc/downloads/q-5.bin)

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m4. Updater semver downgrade prevention, SHA-256 verification, and playback readiness boundaries
[22m[39m[90m[01:34:07.562][0m [1m[94m[PLAYBACK][0m [96mINF[0m Playback state: PLAYING

[90mstdout[2m | tests/unit/desktop-integration.test.ts[2m > [22m[2mDesktop Integration Suite[2m > [22m[2m4. Updater semver downgrade prevention, SHA-256 verification, and playback readiness boundaries
[22m[39m[90m[01:34:07.564][0m [1m[94m[PLAYBACK][0m [96mINF[0m Playback state: PAUSED

 [32m✓[39m tests/unit/settings-ipc.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 16[2mms[22m[39m
 [32m✓[39m tests/unit/desktop-integration.test.ts [2m([22m[2m5 tests[22m[2m)[22m[33m 597[2mms[22m[39m
   [32m✓[39m Desktop Integration Suite [2m(5)[22m
     [33m[2m✓[22m[39m 1. Main <-> Preload <-> IPC Zod validation across all IpcContract channels[33m 376[2mms[22m[39m
[90mstdout[2m | tests/unit/notify.test.ts[2m > [22m[2mnotifications (T10)[2m > [22m[2mshows with silent:false and the given title/body
[22m[39m[notify] shown: dl1

[90mstdout[2m | tests/unit/notify.test.ts[2m > [22m[2mnotifications (T10)[2m > [22m[2mclick → focuses window and sends notify:click with the id
[22m[39m[notify] shown: dl42

[90mstdout[2m | tests/unit/notify.test.ts[2m > [22m[2mnotifications (T10)[2m > [22m[2mclick → restores a minimized window first
[22m[39m[notify] shown: x

 [32m✓[39m tests/unit/notify.test.ts [2m([22m[2m4 tests[22m[2m)[22m[32m 12[2mms[22m[39m
 [32m✓[39m tests/unit/settings.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 18[2mms[22m[39m
 [32m✓[39m tests/unit/watch-order-and-spoiler.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 13[2mms[22m[39m
 [32m✓[39m tests/unit/native-player.test.ts [2m([22m[2m16 tests[22m[2m)[22m[32m 13[2mms[22m[39m
 [32m✓[39m tests/unit/vision-hardware.test.ts [2m([22m[2m8 tests[22m[2m)[22m[32m 13[2mms[22m[39m
 [32m✓[39m tests/unit/ipc-validation.test.ts [2m([22m[2m3 tests[22m[2m)[22m[32m 12[2mms[22m[39m
 [32m✓[39m tests/unit/early-episodes.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 14[2mms[22m[39m
 [32m✓[39m tests/unit/logger.test.ts [2m([22m[2m3 tests[22m[2m)[22m[32m 9[2mms[22m[39m
 [32m✓[39m tests/unit/ascension-progression.test.ts [2m([22m[2m4 tests[22m[2m)[22m[32m 10[2mms[22m[39m
 [32m✓[39m tests/unit/servers.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 9[2mms[22m[39m
 [32m✓[39m tests/unit/renderer-updater.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 11[2mms[22m[39m
[90mstdout[2m | tests/unit/canary-health.test.ts[2m > [22m[2mOTA Canary Health Check (5-Second Safety Net)[2m > [22m[2mattaches crash and fail-load listeners for OTA renderer updates
[22m[39m[canary] OTA renderer passed 5-second health check

 [32m✓[39m tests/unit/canary-health.test.ts [2m([22m[2m2 tests[22m[2m)[22m[32m 12[2mms[22m[39m
 [32m✓[39m tests/unit/desktop-navigation.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 8[2mms[22m[39m
[90mstdout[2m | tests/unit/stream-proxy.test.ts[2m > [22m[2mT-API2: Stream resolver[2m > [22m[2mReturns m3u8 for known dub id (One Piece, ep 1)
[22m[39m[90m[01:34:08.035][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/stream?id=21&ep=1&server=megaplay&audio=dub&title=One+Piece -> 200 OK (582ms)

[90mstdout[2m | tests/unit/hls.test.ts[2m > [22m[2mT-API5: Subtitles[2m > [22m[2m.srt written for known title with IMDb id (or gracefully skips if none)
[22m[39m[90m[01:34:08.036][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/subtitles?id=21&ep=1&title=One+Piece -> 200 OK (799ms)

[90mstdout[2m | tests/unit/api.test.ts[2m > [22m[2mT-API1: Typed API client[2m > [22m[2mgetMapping(21) returns mapping data with anilist id 21
[22m[39m[90m[01:34:08.046][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/mapping/21 -> 200 OK (1171ms)

 [32m✓[39m tests/unit/sanitize.test.ts [2m([22m[2m8 tests[22m[2m)[22m[32m 10[2mms[22m[39m
 [32m✓[39m tests/unit/subtitles-engine.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 14[2mms[22m[39m
 [32m✓[39m tests/unit/servers-maturity.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 7[2mms[22m[39m
 [32m✓[39m tests/unit/chapter-cache.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 14[2mms[22m[39m
 [32m✓[39m tests/unit/movie-filters.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 10[2mms[22m[39m
 [32m✓[39m tests/unit/catalogue-sort.test.ts [2m([22m[2m7 tests[22m[2m)[22m[32m 9[2mms[22m[39m
 [32m✓[39m tests/unit/release-automation.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 11[2mms[22m[39m
 [32m✓[39m tests/unit/shield.test.ts [2m([22m[2m6 tests[22m[2m)[22m[32m 7[2mms[22m[39m
[90mstdout[2m | tests/unit/stream-proxy.test.ts[2m > [22m[2mT-API3: Proxy fetcher (guarded)[2m > [22m[2mLive: fetch one segment via proxy → 200 with segment bytes
[22m[39m[90m[01:34:08.319][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/stream?id=21&ep=1&server=megaplay&audio=sub&title=One+Piece -> 200 OK (275ms)

[90mstdout[2m | tests/unit/api.test.ts[2m > [22m[2mT-API1: Typed API client[2m > [22m[2mgetStream query params match source expectations
[22m[39m[90m[01:34:08.319][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/stream?id=21&ep=1&server=megaplay&audio=sub&title=One+Piece -> 200 OK (261ms)

 [32m✓[39m tests/unit/embed-guard.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 8[2mms[22m[39m
 [32m✓[39m tests/unit/episodes.test.ts [2m([22m[2m2 tests[22m[2m)[22m[32m 5[2mms[22m[39m
 [32m✓[39m tests/unit/movie-providers.test.ts [2m([22m[2m4 tests[22m[2m)[22m[32m 7[2mms[22m[39m
 [32m✓[39m tests/unit/playback-correctness.test.ts [2m([22m[2m5 tests[22m[2m)[22m[32m 7[2mms[22m[39m
 [32m✓[39m tests/unit/player-context.test.ts [2m([22m[2m4 tests[22m[2m)[22m[32m 4[2mms[22m[39m
[90mstdout[2m | tests/unit/playback-state.test.ts[2m > [22m[2mPlayback State Tracking (Active Playback Guard)[2m > [22m[2mupdates correctly on play and pause transitions
[22m[39m[90m[01:34:08.472][0m [1m[94m[PLAYBACK][0m [96mINF[0m Playback state: PLAYING
[90m[01:34:08.473][0m [1m[94m[PLAYBACK][0m [96mINF[0m Playback state: PAUSED

 [32m✓[39m tests/unit/playback-state.test.ts [2m([22m[2m2 tests[22m[2m)[22m[32m 4[2mms[22m[39m
 [32m✓[39m tests/unit/ranking.test.ts [2m([22m[2m2 tests[22m[2m)[22m[33m 1649[2mms[22m[39m
   [32m✓[39m Ranking & Leaderboard Cache Engine [2m(2)[22m
     [33m[2m✓[22m[39m returns array when Supabase returns error or empty[33m 1646[2mms[22m[39m
[90mstdout[2m | tests/unit/hls.test.ts[2m > [22m[2mT-API5: Subtitles[2m > [22m[2mmissing IMDb id → skip subs, log info, download still succeeds
[22m[39m[90m[01:34:09.022][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/mapping/999999999 -> 200 OK (697ms)

[90mstdout[2m | tests/unit/hls.test.ts[2m > [22m[2mT-API5: Subtitles[2m > [22m[2mmissing IMDb id → skip subs, log info, download still succeeds
[22m[39m[subtitles] missing IMDb id for anilistId=999999999; skipping subtitles

 [32m✓[39m tests/unit/hls.test.ts [2m([22m[2m6 tests[22m[2m)[22m[33m 2203[2mms[22m[39m
   [32m✓[39m T-API5: Subtitles [2m(2)[22m
     [33m[2m✓[22m[39m .srt written for known title with IMDb id (or gracefully skips if none)[33m 1489[2mms[22m[39m
     [33m[2m✓[22m[39m missing IMDb id → skip subs, log info, download still succeeds[33m 700[2mms[22m[39m
 [32m✓[39m tests/unit/stream-proxy.test.ts [2m([22m[2m6 tests[22m[2m)[22m[33m 2220[2mms[22m[39m
   [32m✓[39m T-API2: Stream resolver [2m(3)[22m
     [33m[2m✓[22m[39m Returns m3u8 for known sub id (One Piece, ep 1)[33m 627[2mms[22m[39m
     [33m[2m✓[22m[39m Returns m3u8 for known dub id (One Piece, ep 1)[33m 586[2mms[22m[39m
   [32m✓[39m T-API3: Proxy fetcher (guarded) [2m(3)[22m
     [33m[2m✓[22m[39m Live: fetch one segment via proxy → 200 with segment bytes[33m 994[2mms[22m[39m
[90mstdout[2m | tests/unit/api.test.ts[2m > [22m[2mT-API1: Typed API client[2m > [22m[2mgetSubtitles query params match source expectations
[22m[39m[90m[01:34:09.589][0m [1m[34m[API     ][0m [90mDBG[0m GET https://zenkaii.pages.dev/api/subtitles?id=21&ep=1&title=One+Piece -> 200 OK (1267ms)

 [32m✓[39m tests/unit/api.test.ts [2m([22m[2m3 tests[22m[2m)[22m[33m 2774[2mms[22m[39m
   [32m✓[39m T-API1: Typed API client [2m(3)[22m
     [33m[2m✓[22m[39m getMapping(21) returns mapping data with anilist id 21[33m 1237[2mms[22m[39m
     [33m[2m✓[22m[39m getSubtitles query params match source expectations[33m 1269[2mms[22m[39m

[2m Test Files [22m [1m[32m46 passed[39m[22m[90m (46)[39m
[2m      Tests [22m [1m[32m336 passed[39m[22m[90m (336)[39m
[2m   Start at [22m 01:34:06
[2m   Duration [22m 3.08s[2m (tests 75%, import 18%, transform 5%, worker 2%)[22m

[2m    Isolate [22m [33m46 workers spawned[39m[2m · ~162ms startup each (spawn + environment, per file)[22m
[2m            [22m [2mat least ~515ms faster with [22m[33misolate: false[39m[2m — reuses workers across files instead of one per file[22m - all pass
10. Verify no new dependencies introduced beyond what's already in Cargo.toml
