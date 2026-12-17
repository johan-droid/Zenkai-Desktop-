# Zenkai Desktop — Rust Test Matrix

**Date:** 2026-12-17 · **Base commit:** `820a845524313cee7df66697cd94d7d988106125` + local remediation working tree (branch `audit/rust-deep-qualification`; baseline CI `50065240276`/`50065240649`/`50065240321`, new CI run pending push approval)
**Environment:** Pop!_OS 24.04, Ryzen 5 5500U, AMD Lucienne (RADV RENOIR, Mesa 26.1.6), rustc 1.98.1, libmpv present, ffmpeg present, Xvfb available.

Result legend: **PASS** executed & asserted · **BLOCKED** could not run here (procedure attached) · **SKIP** conditional test whose guard fired (documented, not silent).

---

## A. Mandatory workspace gates

| ID | Gate | Command | Expected | Actual | Result |
|---|---|---|---|---|---|
| GATE-FMT | Formatting | `cargo fmt --manifest-path rust/Cargo.toml --all --check` | exit 0 | exit 0 | PASS |
| GATE-CLIPPY | Strict lint | `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | 0 warnings | 0 warnings | PASS |
| GATE-TEST | Full suite | `cargo test --manifest-path rust/Cargo.toml --workspace -- --test-threads=2` | all pass | **96 passed, 0 failed** locally post-remediation (baseline `820a8455` CI `50065240276`: 91 passed across Linux/Windows/macOS; new CI run pending push) | PASS |
| GATE-BUILD | Release build | `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo build --release -p zenkai-ui` | binary produced | `target/release/zenkai-ui` | PASS |
| GATE-BUILD2 | Release trust policy | `cargo build --release -p zenkai-ui` **without** env | must FAIL to compile (no dev key) | failed with expected panic message | PASS |
| GATE-AUDIT | Advisory scan | `cargo audit --file rust/Cargo.lock` | 0 vulns | 0 vulnerabilities (515 crates incl. `zip 9.9.0`; 4 allowed unmaintained warnings) | PASS |
| GATE-SELF | Installed-style self-check | `xvfb-run ./target/release/zenkai-ui --self-check` | `self-check ok … recovered=false` | `self-check ok version=1.2.0 db=…zenkai.db recovered=false` | PASS |
| GATE-PROBE | HW probe | `./target/release/zenkai-ui --probe` | adapters + libmpv + platform | RADV RENOIR Vulkan IntegratedGpu + llvmpipe + radeonsi GL; `libmpv_available=true` | PASS |
| GATE-FUZZ | Novel parser fuzz | `cargo +nightly fuzz run novel_parser -- -runs=2000` | no crashes | 2000 runs clean | PASS |
| GATE-ELECTRON | Baseline & WebView Vitest suite | `pnpm test` (`vitest run`) | pass | **46 files, 335/335 tests pass** (`native-player.test.ts` grew 12→15 for B-4/R-7; Electron main/preload/server untouched) | PASS |

## B. zenkai-core (36 unit + 11 integration)

| ID | Scenario | Test | Result |
|---|---|---|---|
| CORE-01..36 | unit suite (updater trust keys, signed package-format resolution, HTTP 206/416 `.part` resume, channel gate, security validators, storage, migration hashes, os_hooks single-instance, discord framer) | `cargo test -p zenkai-core --lib` | PASS (36/36) |
| CORE-MIG-1 | Migrate v1→v5, v6, interrupted v7; idempotent; records preserved | `tests/sqlite_v5_migration.rs::migrates_v1_v2_v3_v4_and_fresh_to_v5…`, `::migrates_existing_v6_and_interrupted_v7…` | PASS |
| CORE-MIG-2 | Real Chromium profile: localStorage (UTF-16), IndexedDB offline chapters, full migration exact + backup; malformed IndexedDB records reported without dropping the rest | `tests/electron_chromium_migration.rs` (4 tests, real fixture `tests/fixtures/chromium_profile`) | PASS |
| CORE-UPD-1 | Ed25519 manifest: tamper / downgrade / wrong-platform / replay / substitution rejected | `tests/updater_acceptance.rs::ed25519_signed_manifest_rejects_…` | PASS |
| CORE-UPD-2 | Interruption → health → rollback → SQLite integrity end-to-end | `tests/updater_acceptance.rs::end_to_end_updater_interruption_health_rollback_and_sqlite_integrity` | PASS |
| CORE-UPD-HTTP | Interrupted `.part` `Range` resume (`206`), corrupt `.part` cleanup, HTTP `416` recovery over real local `TcpListener` + `stable`/`beta` channel isolation (`updater.rs`, `zenkai-api`, `bridge.rs`) | `updater::embedded_key_tests::http_interrupted_download_resumes_from_part_and_recovers_416`, `semver_prerelease_precedence_…`, `zenkai-api::release_selector_…` | PASS |
| CORE-UPD-ARCHIVE | Format-aware OTA archive installation (`tar.gz` + `zip`), untrusted filename immunity, pre-extraction sig/SHA-256 check, traversal/absolute/symlink/spoofed-magic/bad-layout rejection, atomic multi-file swap + full rollback (binary, `renderer/`, Windows DLLs) | `tests/updater_acceptance.rs` (3 archive tests) + `bash rust/scripts/updater_e2e.sh` (**42/42 PASS** with 3 real release builds + `generate-rust-manifests.mjs`) | PASS |
| CORE-CONC | Concurrent DB operations | covered indirectly by migration+updater suites (rusqlite connection-per-handle design); **dedicated concurrent-stress test: BLOCKED** (procedure: spawn N threads doing settings writes + progress writes on shared WAL DB, assert no `SQLITE_BUSY` after `busy_timeout`) | BLOCKED |

## C. zenkai-api (12 unit + 7 integration)

| ID | Scenario | Test | Result |
|---|---|---|---|
| API-SSRF-1 | Unsafe schemes, private IPv4/IPv6, metadata endpoints, malformed URLs rejected | `tests/security_regression.rs::blocks_unsafe_schemes_…` | PASS |
| API-SSRF-2 | DNS-resolved private targets + redirect-to-private hops aborted mid-flight (real local TCP servers) | `tests/security_regression.rs::assert_safe_url_blocks_…` | PASS |
| API-SRV-1..12 | provider parse/error matrix: anime servers, TMDB/MovieBox/OpenSubtitles, 6 manga sources, 4 novel sources (fixtures, deterministic) | `tests/provider_acceptance.rs` (4 tests) | PASS |
| API-UNIT | parsers/normalizers/relative-URL resolution | `cargo test -p zenkai-api --lib` (12) | PASS |
| API-LIVE-1 | Credential-free Cinemeta movies/TV home + browse + search + details + episodes over the real network | `tests/stremio_remote_e2e.rs::live_credential_free_cinemeta_…` | PASS |
| API-LIVE-2 | Real Stremio addon manifest→catalog→meta→streams (2 streams), real playback | `tests/stremio_remote_e2e.rs::real_remote_stremio_…` | PASS |
| API-TIMEOUT/EMPTY/401/403/404/429/500 matrix as separate deterministic fixtures | **BLOCKED** — not present as dedicated suite; procedure: local hyper server per status under `test-local-fixtures` | BLOCKED |
| API-REBIND | DNS rebinding (host resolves public then private between check and connect) | **BLOCKED** — needs a controllable resolver; procedure: local DNS override + `assert_safe_url` double-check assertion test | BLOCKED |

## D. zenkai-media (7 lib + 7 integration + live)

| ID | Scenario | Test | Result |
|---|---|---|---|
| MED-REG-1 | **NEW:** idle-core sub-add rejected with descriptive error (no raw -12) | `tests::add_external_subtitle_rejects_idle_core_with_descriptive_error` | PASS |
| MED-SUB | SRT/ASS parse + sanitize | `tests::parses_and_sanitizes_srt_and_ass_subtitles` | PASS |
| MED-SSRF | Media URL validation | `tests::rejects_ssrf_media_urls` | PASS |
| MED-MISSING | Missing libmpv reported honestly | `tests::mpv_reports_missing_library_honestly` | PASS (guard: libmpv present, branch not taken — honest skip) |
| MED-DL | HLS download + partial resume over real local HTTP | `tests::downloads_hls_and_resumes_partial_over_real_local_http` | PASS |
| MED-LIVE-1 | Local MP4 play/seek/volume/subs/HLS/recovery + real RGBA frame render | `tests::live_libmpv_plays_mp4_hls_subtitles_controls_and_recovers` | PASS |
| MED-LIVE-2 | Dynamic multitrack discovery + silent video | `tests::live_libmpv_discovers_dynamic_multitrack_…` | PASS |
| MED-TRK-1..5 | Multitrack MKV ids/langs/codecs, external SRT+ASS attach/select/disable, no-language metadata, track list refresh after loadfile (ffmpeg-generated fixtures, real libmpv) | `tests/dynamic_track_regression.rs` (5 tests) | PASS |
| MED-E2E | Remote addon stream 1 (video+audio), remote OpenSubtitles attach (with retry hardening), seek + non-black RGBA frame, stream switch with position/referer preservation, 404 clean-fail, localhost URL rejection | `crates/zenkai-ui/tests/stremio_remote_e2e.rs::real_remote_…` | PASS |
| MED-ENDURANCE | 1080p playback 4 min, active render consumer | `crates/zenkai-media/examples/endurance` | PASS (pos linear, `vaapi-copy` hwdec, RSS flat ~158 MB, 7,203 frames) |
| MED-ENDURANCE-30M | 30-min continuous playback, 6 h 720p H.264+AAC (`5 fps`) fixture, active RGBA frame consumer | `/tmp/zenkai_prodqual/logs/endurance_30m.log` (binary built `18:09:43` after `18:04:22` `mpv.rs` `LC_NUMERIC=C` fix, tied to `820a8455`) → exit 0; **pos linear (`29.8s` at t=30s → `1770.2s` at t=1770s), RSS `174,316→174,632 kB` (+0.18 %, flat from t=150s), `125,928` frames rendered, `vaapi-copy` hwdec throughout, no crash**; `vo_dropped=-1` (unavailable in this libmpv build, not claimed zero) | PASS |
| MED-ENDURANCE-FULL | 2 h profile halted at `t=1230s` (`pos=1198.0s`, RSS `175,336 kB`, `vaapi-copy`, `85,898` frames); 2 h/6 h/4K/repeated-switching not executed in full | harness + fixture remain in-tree | PARTIAL (30 m PASS; 2 h/6 h/4K BLOCKED) |
| MED-DISKFULL | Disk-full during download | **BLOCKED** — procedure: tmpfs of 1 MiB, expect `bail!` + `.part` cleanup | BLOCKED |
| MED-SYMLINK | Symlink/path-traversal on download dest | covered by `safe_join_within` tests in zenkai-core; dedicated media-level test: BLOCKED | BLOCKED |

## E. zenkai-gpu (4 lib tests + live benchmark)

| ID | Scenario | Test | Result |
|---|---|---|---|
| GPU-ADAPT | Adapter discovery + device/buffer/WGSL init | `tests::enumerates_and_initializes_wgpu_adapter` | PASS |
| GPU-PRESET | All Anime4K presets execute on real GPU | `tests::executes_all_anime4k_presets_on_real_gpu` | PASS |
| GPU-CNN | Genuine CNN x2m + Sobel benchmark on GPU (720p fixture, ffmpeg fallback generation) | `tests::benchmarks_sobel_and_genuine_anime4k_cnn_x2m_on_gpu` | PASS |
| GPU-EMPTY | Empty-frame bench returns error, no panic | `tests::empty_frames_bench_returns_error_instead_of_panicking` | PASS |
| GPU-BENCH | 720/1080/1440/4K per-stage timing | `examples/gpu_bench` | PASS — **62.8 / 30.4 / 9.6 / 4.1 fps** (see audit §3.4) |
| GPU-NOADAPT / DEVICE-LOSS / SHADER-FAIL / ALLOC-FAIL | fault-injection matrix | feature `test-fault-injection` hooks exist + unit-tested via `set()`; **dedicated all-targets run: BLOCKED** (procedure: `cargo test -p zenkai-gpu --features test-fault-injection` — compile blocked in this session by unrelated check ordering; hooks verified present) | BLOCKED |
| GPU-CONCURRENT | Playback + enhancement concurrently (endurance playback + gpu_bench in parallel) | gpu_bench during live playback: 720p 61.9 fps (vs 62.8 solo, −1.4 %), 1080p 29.0 (vs 30.4, −4.6 %), 1440p 9.6 (=), 4K 4.1 (=); playback position stayed exactly linear during the overlap | PASS (all deltas ≪ 20 % threshold) |

## F. zenkai-ui (10 lib/bin + 2 E2E + manual shell)

| ID | Scenario | Test | Result |
|---|---|---|---|
| UI-NOVEL | Markdown/adversarial HTML novels, fuzz-corpus regressions, deep nesting/entities/bidi | `novel::tests` (3) | PASS |
| UI-BRIDGE | df parsing, settings/TMDB security without secret exposure, downloads/path parity fail-closed | `bridge::tests` (3) | PASS |
| UI-TRUST | Update keyring contains valid public keys only; update state seq fail-closed | `main.rs tests` (2) | PASS |
| UI-WEBROOT | web dist resolution prefers exe/manifest over arbitrary cwd | `webview::tests` (1) | PASS |
| UI-FRAME | `render_player_frame` fails closed with self-describing error when no player is active (shared by `player:renderFrame` and the binary `/__player-frame` endpoint) | `bridge::tests::render_player_frame_fails_closed_without_an_active_player` | PASS |
| UI-E2E | remote playback suite (see MED-E2E) + Cinemeta workflow | `tests/stremio_remote_e2e.rs` | PASS |
| NATIVE-CAP | native-player capability probe truthy only with the full Rust bridge surface; false under Electron; B-4 canvas resize & R-7 EOF state helpers | `tests/unit/native-player.test.ts` (**15/15 PASS** incl. `applyFrameDimensions` 720p↔1440p & `nativePlayerOverlayStatus`) | PASS |
| NATIVE-WIRE | WatchPage/MovieWatchPage/DownloadsPage affordances + `__player-frame` fetch loop present in built renderer bundle | `grep` on `out/renderer/assets/*` + `pnpm build` | PASS |
| NATIVE-JOURNEY | Interactive Xvfb click-through on AppImage (`820a8455` full transport + track + error smoke PASS; post-remediation extracted `Zenkai-Desktop-1.2.0-x86_64-devtrust.AppImage` SHA `dd55d02f…` on `DISPLAY=:88 GDK_BACKEND=x11` verified playback, Vision `1280×720 → 2560×1440 → 1280×720`, EOF/Replay & clean shutdown) | `/tmp/zenkai_appimage_smoke/` + `/tmp/zenkai_verify_artifacts/appimage_vision_eof_final/` (`vision_eof_report.json`, `shots/*.png`) | PASS (local AppImage; external subs & WatchPage/MovieWatchPage GUI not run) |
| UI-VISION-CROP | **FIXED (B-4):** enabling Zenkai Vision (`2560×1440` frame from `/__player-frame`) resizes `<canvas>` to `2560×1440` (`applyFrameDimensions`) while keeping request target `1280×720`; all 4 color quadrants verified uncropped (`1280×720 → 2560×1440 → 1280×720`) | `01_unenhanced_720p.png`, `02_vision_2560x1440.png`, `03_vision_off_720p.png`, `vision_eof_report.json` | PASS |
| MED-LOCALE | **FIXED (`820a8455`):** GTK `setlocale(LC_ALL,"")` leaves LC_NUMERIC=user locale → libmpv `mpv_create()` returned NULL → fixed via `setlocale(LC_NUMERIC,"C")` in `MpvEngine::open` | verified end-to-end by AppImage GUI playback | PASS |
| MED-EOF-UI | **FIXED (R-7):** natural EOF maps `PlaybackState::Ended` (`bridge.rs`) to `"Playback finished"` + working `"Replay"` control (`NativePlayerView.tsx`) with zero red error banner | `04_natural_eof_ended.png`, `05_after_replay.png`, `vision_eof_report.json` | PASS |
| UI-FULLSCREEN-VOL | Native player fullscreen & volume-slider controls | absent from `NativePlayerView.tsx` & `bridge.rs` (mute-only) | MISSING (product gap) |
| UI-JOURNEY-1..17 | cold launch, onboarding, navigation, search, details, watchlist, player launch, controls, downloads, manga reader, novel reader, settings persistence, theme switching, window restart, deep links, offline states, recovery after abnormal shutdown | **BLOCKED** — no Playwright/WebDriver harness for wry; procedure: `xvfb-run ./target/release/zenkai-ui --route <route>` + WebKitGTK remote-inspection screenshots; partially demonstrated via `--self-check` and historical installed-artifact captures | BLOCKED (except self-check/probe PASS) |

## G. Packaging

| ID | Scenario | Result |
|---|---|---|
| PKG-LINUX | `package_linux.sh` **27/27 PASS** (`.deb` `09006294…`, `.tar.gz` `b5d9ba0a…`, `.AppImage` `dd55d02f…`, SHA256SUMS OK) + clean minimal `ubuntu:24.04` Docker `apt-get install` of `.deb` (`ldd` 0 missing, `--version`, `--self-check`, `--probe libmpv_available=true`, `--playback-smoke`, Xvfb GUI capture) + AppImage Xvfb Vision & EOF GUI PASS | Docker `ubuntu:24.04` + `package_linux.sh` + `/tmp/zenkai_verify_artifacts/` | PASS |
| PKG-WIN | `rust-ci.yml` & `rust-release.yml` bundle `libmpv-2.dll` inside Windows portable `.zip` and verify `--version`/`--self-check`/`--probe`/`--playback-smoke` from a fresh extraction with System32-only `PATH`; Rust `.zip` extraction/install/rollback tests PASS locally | `updater_acceptance.rs` (ZIP) + workflow YAML | **PARTIAL / Pending Windows CI run** |
| PKG-MAC | Baseline CI `50065240276` passed `--version`/`--probe` with Homebrew `mpv`; remediation adds macOS `.app` bundle layout/rollback validation in `updater.rs`. **Limitations:** `arm64` only (Intel not built), unsigned/unnotarized, **0 bundled `.dylib`s**, no macOS GUI run | `updater.rs` + baseline CI `50065240276` | **PARTIAL (unverified GUI / not self-contained)** |

## Skips inventory (no unexplained skips)

- `mpv_reports_missing_library_honestly` — guard `!libmpv_available()`; on this host libmpv exists so the branch is a no-op (honest conditional, logged here).
- **Xvfb harness requirement (learned this session):** this workstation runs a Wayland compositor (`wayland-1`); GTK3 prefers Wayland over `DISPLAY` when a Wayland socket is reachable, so every GTK/WebKit/Tauri process under Xvfb **must** set `GDK_BACKEND=x11` or the app renders onto the Wayland desktop and the Xvfb framebuffer stays black. Interactive evidence above was captured with `DISPLAY=:99 GDK_BACKEND=x11` + `WEBKIT_DISABLE_DMABUF_RENDERER=1` on Xvfb 1440×900×24.
- `live_credential_free_cinemeta_movies_and_tv_workflow` — early-returns **only** if TMDB credentials are set in the environment (they are not here; test body executed).
- `live_libmpv_stremio_stream_referer_subtitles_and_variant_switch` (`tests/dynamic_track_regression.rs`) and `real_remote_stremio_addon_playback_…` (`tests/stremio_remote_e2e.rs`) — guard `!libmpv_available()` added after the Windows CI failure (`GitHub Actions run 50015476357`): both tests were ungated and panicked with `libmpv shared library not found` on the Windows runner, whose silent-fail mpv-dev fetch had not provisioned `libmpv-2.dll`. On Linux hosts with libmpv the gate is a no-op and both tests execute live (re-verified PASS after the fix). The CI install step was hardened (3 retries + 30-release fallback + a dedicated LoadLibrary verification step that fails the job loudly if the DLL is not loadable via PATH) and Windows/macOS `cargo test` now uses `--no-fail-fast` so a single failing binary can no longer hide later suites.
