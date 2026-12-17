# Zenkai Desktop — Rust Remediation Plan

**Date:** 2026-12-17 · **Baseline revision:** `78df718` · **Audit:** `docs/audit/RUST_DEEP_AUDIT.md`

Severity scale: **Critical** (release blocker, security/corruption) · **High** (release blocker, functional) · **Medium** (fix before next minor) · **Low** (tracked debt).

---

## Implemented in this audit (verified)

### R-1 · Medium · zenkai-media — idle-core `sub-add` surfaced opaque `mpv API error code -12`
- **Root cause:** mpv's `sub-add` command targets the active playback core; with no file loaded it returns `MPV_ERROR_COMMAND` (-12). The E2E path (`crates/zenkai-ui/tests/stremio_remote_e2e.rs`) could hit this when a remote stream silently dropped back to idle between the `file-loaded` poll and the subtitle attach.
- **Reproduction:** standalone libmpv program issuing `sub-add` immediately after `mpv_initialize` (and again after `END-FILE`) → rc=-12 both times; issued after `FILE_LOADED` → rc=0. Also reproduced via the workspace E2E test (intermittent, 1-in-N runs).
- **Corrective change:**
  - `rust/crates/zenkai-media/src/mpv.rs` — `add_external_subtitle` now fails closed **before** calling libmpv when `file_loaded == false`, with a self-describing message naming the precondition and remedy.
  - `rust/crates/zenkai-media/src/lib.rs` — new regression test `add_external_subtitle_rejects_idle_core_with_descriptive_error` (asserts the descriptive error, and that no raw `-12`/`mpv API error` string leaks).
  - `rust/crates/zenkai-ui/tests/stremio_remote_e2e.rs` — subtitle attach now re-arms (reload stream, wait for `file-loaded`) and retries up to 3 times, asserting any failure is the descriptive error, not a raw API code.
- **Completion criteria (met):** `cargo test -p zenkai-media --lib` 7/7; E2E suite green across repeated runs; full workspace 90/90 × 3 consecutive runs.
- **Dependencies:** none. **Sequencing:** none (standalone).

### R-2 · Low · workspace — yanked `serde 1.0.229` in `Cargo.lock`
- **Root cause:** upstream yanked serde/serde_core/serde_derive 1.0.229 after publication.
- **Corrective change:** `cargo update -p serde` → 1.0.230 (`rust/Cargo.lock`).
- **Verification:** `cargo audit` now reports **0 vulnerabilities**; workspace builds and all 90 tests pass on the updated lock.
- **Completion criteria (met).**

### R-3 · Medium (process) · revision-pinned evidence
- **Root cause:** historical acceptance reports certified older SHAs with no machine-checkable linkage, enabling stale-PASS assumptions.
- **Corrective change:** `docs/audit/RUST_DEEP_AUDIT.md` §1 records each historical report's certified revision and its applicability verdict; all new evidence is pinned to `78df718`.
- **Completion criteria (met).**

### R-4 · Tooling · hardware evidence harnesses (kept in-tree)
- `rust/crates/zenkai-gpu/examples/gpu_bench.rs` — repeatable 4-resolution Anime4K benchmark with per-stage timings.
- `rust/crates/zenkai-media/examples/endurance.rs` — playback endurance harness with RSS/decoder/drop statistics.
- Both are `examples/` targets (never compiled into release artifacts) so the measurements remain independently reproducible.

### R-5 · Medium (CI) · Windows native acceptance — ungated live-libmpv tests + silent-fail libmpv provisioning
- **Evidence:** GitHub Actions run `50015476357` (against `main` @ `78df718`): `live_libmpv_stremio_stream_referer_subtitles_and_variant_switch` panicked at `dynamic_track_regression.rs:652` with `libmpv shared library not found on system`; install-step log shows `Warning: could not fetch mpv-dev libmpv-2.dll:` swallowed. The runner had no `libmpv-2.dll`, so the 6 gated tests in that file no-op'd (passed) while the single ungated test failed; `cargo test --workspace` (no `--no-fail-fast`) then aborted before ever reaching `zenkai-ui`'s — also ungated — `stremio_remote_e2e.rs`.
- **Root cause:** (a) two live-libmpv tests violated their file's documented harness contract ("degrade to a no-op when libmpv is not installed"); (b) the CI provisioning step silently continued on any fetch failure and never verified the DLL was loadable.
- **Corrective change:**
  - `rust/crates/zenkai-media/tests/dynamic_track_regression.rs` and `rust/crates/zenkai-ui/tests/stremio_remote_e2e.rs` — added the `libmpv_available()` gate (no-op on hosts with libmpv; re-verified live PASS on Linux after the change: 7/7 and 2/2).
  - `.github/workflows/rust-ci.yml` — Windows install step now retries the shinchiro `mpv-dev` fetch 3×, falls back to scanning the 30 most recent releases, and **fails the job loudly** if `libmpv-2.dll` cannot be provisioned; a dedicated `LoadLibrary` verification step (own step, so `GITHUB_PATH` is in effect) confirms the DLL is loadable via the Windows loader search order before tests run — live libmpv tests can no longer be silently skipped on Windows.
  - Windows and macOS `cargo test --workspace` now run with `--no-fail-fast` so one failing binary cannot hide later suites.
- **Completion criteria (met locally):** fmt/clippy `-D warnings` on touched crates clean; fixed suites pass live on Linux; workflow YAML parses.
- **Windows-runner confirmation (met):** GitHub Actions run `50037494195` on this branch — all six jobs PASS including previously failing `Stage 3 — Windows Native Acceptance` and `Stage 4 — Final Acceptance Aggregator`; Windows log shows `libmpv-2.dll verified loadable from PATH`, after which `dynamic_track_regression` (7 tests) and `stremio_remote_e2e` (2 tests) executed **live** (gates were no-ops), with zero failures across 54 test binaries on Linux, macOS and Windows.

---

## Implemented in this qualification phase (verified)

### R-6 · High · zenkai-media — `mpv_create()` returns NULL under any GTK-launched session (native player dead on standard Linux desktops)
- **Found by:** the F-2 interactive Xvfb verification (NATIVE-JOURNEY) — clicking Play showed "mpv_create returned null" in the player error banner despite CI and all engine tests passing.
- **Root cause:** GTK (`gtk_init`) calls `setlocale(LC_ALL, "")`, switching `LC_NUMERIC` to the user locale (e.g. `en_US.UTF-8`). libmpv refuses to create a client in a non-"C" numeric locale: `mpv_create()` returns NULL ("Non-C locale detected"). Every GUI session on a standard locale therefore failed, while CI (no GTK locale init in engine tests) stayed green.
- **Reproduction (standalone, no app needed):** `python3 -c "import gi,ctypes; gi.require_version('Gtk','3.0'); from gi.repository import Gtk; Gtk.init([]); lib=ctypes.CDLL('libmpv.so.2'); lib.mpv_create.restype=ctypes.c_void_p; print(hex(lib.mpv_create() or 0))"` → `0x0`. With `locale.setlocale(locale.LC_NUMERIC, "C")` before the call → valid handle, `mpv_initialize` rc=0.
- **Corrective change:** `rust/crates/zenkai-media/src/mpv.rs` `MpvEngine::open` — declare `extern "C" setlocale` and call `setlocale(LC_NUMERIC, "C")` before loading the library (glibc/POSIX LC_NUMERIC=1; Windows=4). Rust formatting is locale-independent, so the process-wide effect is safe. No new dependencies.
- **Verification:** standalone repro now returns a valid handle; full interactive playback verified after rebuild (NATIVE-JOURNEY PASS: motion, seek, tracks, mute, Vision toggle, corrupt-file handling); `cargo clippy -p zenkai-media --all-targets -- -D warnings` clean; `cargo test -p zenkai-media` 14/14.
- **Completion criteria (met).** Note: a pure unit test cannot reproduce this without initializing GTK in-process; the interactive verification is the regression evidence (manual repro one-liner above).

### R-7 · P2 (UX, open) — natural end-of-file shows a spurious error banner
- **Evidence:** interactive run, reproduced 2×: when a local file reaches normal EOF, mpv goes idle (`file_loaded=false`, no keep-open) and `NativePlayerView` renders the red "Playback did not start. The stream URL may be unsupported by the native player." banner with 0:00/0:00 instead of an ended/replay state.
- **Minimum fix:** distinguish `ended` from `never-loaded` in `NativePlayerView.tsx` (state already carries `ended`): render a "Playback finished / Replay" affordance when `state.ended` is set, and keep the error banner only for genuine load failures. Verification: interactive EOF on a short file shows the ended state; a corrupt file still shows the error.
- **Sequencing:** before release if player UX parity is claimed; not a data-loss/security issue.

---

## Open items (prioritized)

### O-1 · High (product) — native player unreachable from shipped UI — **RESOLVED (bridge + UI wired; interactive capture captured — see R-6/NATIVE-JOURNEY)**
- **Location:** `rust/crates/zenkai-ui/src/bridge.rs` (`player:*` methods, lines ~1441–1636) vs. `src/renderer/src/pages/{WatchPage,MovieWatchPage,DownloadsPage}.tsx` and built bundle `out/renderer/assets/*`.
- **Root cause:** the React renderer was ported from the Electron app unchanged; the Electron app plays via sandboxed `<iframe>` embeds and `window.zenkai.app.openFile`. The Rust-side `zenkai.player.*` bridge (libmpv + GPU enhancement + subtitle/track APIs) has no call sites in any page or built asset (verified by exhaustive grep of `src/renderer/src` and `out/renderer/assets`).
- **Exact corrective change (when scheduled):** add a `useNativePlayer()` decision helper in the renderer (`src/renderer/src/lib/nativePlayer.ts`) that prefers `window.zenkai?.player.load` when `zenkai.player.state().loaded !== undefined` and the stream URL is a direct HTTPS/file URL; fall back to iframe embeds otherwise. Wire WatchPage/MovieWatchPage "Play with native player" affordance and DownloadsPage in-app playback through `player.load` + `player.renderFrame` canvas pipeline.
- **Completion criteria:** WatchPage and DownloadsPage each demonstrably start playback through `player:load` in an Xvfb session; frame rendering path exercised; parity matrix rows for "Anime streaming" and "Downloads playback" move from PARTIAL to IMPLEMENTED_AND_VERIFIED.
- **Dependencies:** product decision on iframe-vs-native default; no crate changes required (bridge is ready and tested).
- **Sequencing:** before the next minor release if "native player" is a marketed feature of the Rust build.
- **Resolution (this remediation):**
  - `rust/crates/zenkai-ui/src/bridge.rs` — extracted shared `BridgeState::render_player_frame` (used by both `player:renderFrame` and the new binary endpoint); new regression test `render_player_frame_fails_closed_without_an_active_player`.
  - `rust/crates/zenkai-ui/src/webview.rs` — new binary custom-protocol endpoint `zenkai-app://localhost/__player-frame?width&height` (raw RGBA, dims/upscaled/gpu-ms response headers, 503 when no player, memory-capped 1920×1080, `spawn_blocking` off the reactor). `player:renderFrame` JSON output preserved bit-for-bit for existing tests.
  - `src/renderer/src/env.d.ts` — typed optional `window.zenkai.player` namespace; `src/renderer/src/lib/nativePlayer.ts` — capability probe, proxy-wrapper unwrapping, frame-URL builder, track labels; `src/renderer/src/components/NativePlayerView.tsx` — canvas overlay player (fetch→ImageData draw loop, play/pause/seek/mute/speed, audio+subtitle track selects, external subtitles, fail-safe Zenkai Vision toggle, Escape/Space keys).
  - Wired: WatchPage ("Play with native player (libmpv)" under the CinePlayer frame, preserving progress/autoNext callbacks), MovieWatchPage (same), DownloadsPage ("Play" now opens in-app native playback when the bridge is present, OS-launcher fallback otherwise).
  - Gates: Rust fmt/clippy `-D warnings` PASS, workspace **91/91** (incl. 1 new test), renderer typecheck/lint PASS, vitest **332/332** (12 new), `pnpm qa:registry` 59/59 components, renderer bundle built and verified to contain the affordances + frame endpoint, release build + `--self-check` + `--probe` PASS.
  - **Remaining:** ~~interactive click-through of the full journey in a real Xvfb webview session~~ **DONE** (see RUST_TEST_MATRIX NATIVE-JOURNEY: full click-through captured 2026-12-17 with screenshots; parity rows #8/#9 upgraded to IMPLEMENTED_AND_VERIFIED). Found and fixed R-6 in the process.

### O-2 · Medium — endurance qualification profiles
- **Profiles missing:** idle 30 min; 720p/1080p/4K/4K+enhancement 30 min each; repeated switching 30 min; continuous 2 h; extended 6 h.
- **Procedure (executed subset = 4-min 1080p, stable):**
  1. Generate fixtures: `ffmpeg -f lavfi -i testsrc2=size=1920x1080:rate=30:duration=1800 …` (and 720p/4K variants) — H.264 + AAC.
  2. Run `ZENKAI_MPV_AO=null cargo run --release -p zenkai-media --example endurance -- <fixture> 1800` per profile; record the periodic RSS/`hwdec`/drop lines.
  3. GPU-enhanced profile: run `cargo run --release -p zenkai-gpu --example gpu_bench` before/after to detect drift; run playback and enhancement concurrently for the combined profile.
  4. Pass criteria: RSS drift < 10 %, no crash, dropped frames < 0.5 % for non-enhanced; documented fps ceiling for enhanced (see audit §3.4 — 4K enhancement is **not** real-time on this iGPU and must not be claimed).
- **Where else to verify:** any Linux AMD RADV machine (iGPU class RENOIR or better); the harnesses are in-tree.

### O-3 · Low — AniList 429 retry/backoff
- **Location:** `rust/crates/zenkai-api/src/lib.rs` (`fetch_anilist_home_rails`, details/search paths).
- **Corrective change:** on HTTP 429 (and 5xx), retry up to 2 times with exponential backoff honoring `Retry-After`. Keep deterministic tests by injecting a clock/seed only under `test-local-fixtures`.
- **Completion criteria:** unit test simulating 429-then-200 via local server under the feature flag; production behavior unchanged otherwise.

### O-4 · Low — unmaintained transitive crates
- `paste`, `zbus_names`, `zvariant`, `zvariant_derive` via `keyring`'s Linux backend. No vulnerability; monitor RUSTSEC. If the sync-secret-service feature is dropped or keyring updates its zbus line, refresh the lockfile and re-run `cargo audit`. **Do not suppress the advisories silently.**

### O-5 · Low — `cargo deny` configuration
- `cargo deny check` is not configured. Add a `deny.toml` (licenses, advisories with documented exceptions for O-4, sources) once policy is settled; wire into `rust-ci.yml` Gate alongside `cargo audit`.

---

## Verification commands (post-remediation state)

```bash
cargo fmt --manifest-path rust/Cargo.toml --all --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace
cargo build --manifest-path rust/Cargo.toml --release -p zenkai-ui   # requires ZENKAI_UPDATE_ALLOW_DEV_KEY=1 for dev-trust local builds
cargo audit --file rust/Cargo.lock
```

All executed 2026-12-17 on revision `78df718` + this audit's changes: **fmt PASS · clippy PASS · 90/90 tests PASS ×3 · audit 0 vulns · release build PASS · self-check PASS**.
