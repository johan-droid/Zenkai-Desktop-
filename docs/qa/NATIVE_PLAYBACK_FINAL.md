# Native Playback, libmpv, GPU Frame Loop & Bridge Verification Report

**Date:** 2026-12-18  
**Branch:** `integration/web-upstream-202612`

## Summary of Implemented Fixes

### 1. Native Playback & `libmpv` (`rust/crates/zenkai-media/src/mpv.rs`)
- **Loading -> Playing state race:** `MpvEngine::play()` and `MpvEngine::pause()` no longer overwrite `PlaybackState::Loading` before `MPV_EVENT_FILE_LOADED` fires; `MPV_EVENT_FILE_LOADED` transitions to `Paused` or `Playing` based on mpv's `pause` property, and `MPV_EVENT_START_FILE` / `MPV_EVENT_END_FILE(STOP)` keep loading/idle transitions consistent.
- **Referer cleanup:** `MpvEngine::set_stream_referer(None)` now clears both `referrer` and `http-header-fields` instead of retaining the previous stream's `Referer`.
- **Stream reconnect resilience:** `MpvEngine::open()` sets `network-timeout=15` and `stream-lavf-o=reconnect=1,reconnect_streamed=1,reconnect_delay_max=5`, and `MpvEngine::load()` re-applies `stream-lavf-o` across loads.
- **Exact multi-track ID selection:** `select_compatible_track_preference()` parses and prioritizes exact numeric IDs (`"2"` or `"#2"`) before falling back to `display_label`, `lang`, or `title`, enabling independent selection when multiple audio or subtitle tracks share a language code (e.g., `eng`).
- **Seek input guard:** `seek_seconds()` clamps non-finite or negative positions to `>= 0.0`.

### 2. Renderer Native Player & Helpers (`src/renderer/src/lib/nativePlayer.ts`, `src/renderer/src/components/NativePlayerView.tsx`)
- **Multi-track selection:** `NativePlayerView` passes `String(t.id)` instead of `t.lang` to `player:selectTrack` for both audio and subtitle selectors.
- **Proxy-bound URL preservation:** `nativePlayableSource()` preserves proxy wrappers for IP-bound / header-bound hosts (`ravok.buzz`, `as-cdn`, `parse-flixcloud`, `flixcloud`, `bcdnxw`) and `/api/stream` endpoints while still unwrapping generic `/proxy?url=...` CDNs.
- **External subtitles (`directSubtitles`):** Added `normalizeNativeSubtitleUrl()` to unwrap generic proxy URLs for `libmpv` `sub-add`, auto-attach the default normalized subtitle once `state.loaded` is true, queue early selections until loaded, reset the manual `<select>` cleanly, and isolate subtitle errors into `subWarn` instead of `upscaleWarn`.
- **Paused frame-loop idle & AbortController:** Halts `/__player-frame` `requestAnimationFrame` polling while `paused` or `ended` (waking on resume, seek, or Zenkai Vision toggle) and aborts in-flight fetches on unmount.
- **Seek & error recovery:** Fixed `ArrowRight` seek clamping when `state.duration === 0`, added an explicit `Retry` button (`data-native-player-retry`) on `overlayStatus === 'error'`, kept HTML5 `<video>` elements silenced while mounted, and re-keyed effect dependencies on `source.url`/`source.referer`.

### 3. GPU Upscaler & Frame Diagnostics (`rust/crates/zenkai-gpu/src/lib.rs`, `rust/crates/zenkai-ui/src/bridge.rs`)
- **Per-frame SQLite removal & upscaler race prevention:** `BridgeState` caches `ai_upscale_enabled` (`AtomicBool`), `gpu_preference` (`Mutex<String>`), and `player_generation` (`AtomicU64`), avoiding per-frame SQLite reads and preventing `render_player_frame` from re-creating `LiveGpuUpscaler` after `player:close`.
- **GPU init backoff & bounds clamping:** Failed `LiveGpuUpscaler` initialization backs off for 30s (reset on explicit `player:setUpscale(true)` or `settings:set` changes), and `render_player_frame` / `player:renderFrame` / `LiveGpuUpscaler::process_rgba` clamp dimensions to `16..=3840` x `16..=2160` (`1..=3840` x `1..=2160` in `zenkai-gpu`).
- **Truthful decoder diagnostics:** `gpu:getDiagnostics` reports `mpv.hwdec_current()` when playback is active and `"software"` when software fallback is active instead of hardcoding `"vaapi/auto"`.

### 4. Consolidated `bridge.rs` Fixes (Local API Fallbacks, Security & DB Recovery)
- **Local API fallback shape alignment:** Aligned `/api/novel/*` (`/api/novel/read`, `novelSlug`/`chapterSlug`, `slug`, `{ results }`, `{ detail }`, `{ chapters }`), `/api/manga/*` (`newRelease`, `chapterId`, `chapterId` query param, `{ results }`, `{ chapters }`, `{ pages }`), and REST `/api/movies/*` & `/api/tmdb/*` fallback JSON shapes with renderer callers.
- **Security hardening:**
  - `app:installUpdate` rejects any caller-supplied `targetPath`, enforces `current_self_update_capability()`, and installs solely to `std::env::current_exe()`.
  - `app:openFile` enforces `zenkai_core::validate_open_path()` plus Unix executable-bit (`0o111`) rejection on regular files.
  - `open_with_os_launcher` removes `cmd /C start` on Windows in favor of direct `ShellExecuteW` Win32 API calls.
  - `settings:set` validates `downloadDir` strictly (rejecting empty, relative, traversal `..`, UNC, system directories, and sensitive home dirs).
- **SQLite crash recovery:** `BridgeState::new_with_data_dir()` uses `Storage::open_file_with_recovery(&db_path)` to quarantine corrupt SQLite databases instead of failing startup.

---

## Executed Checks & Observed Results

| Check | Scope | Observed Result |
|---|---|---|
| `cargo clippy --manifest-path rust/Cargo.toml -p zenkai-media -p zenkai-gpu -p zenkai-ui --all-targets` | Rust lint/static checks | **Pass** (0 errors, 0 warnings in `zenkai-ui`, `zenkai-gpu`, `zenkai-media`) |
| `cargo test --manifest-path rust/Cargo.toml -p zenkai-media -p zenkai-gpu -- --test-threads=2 --nocapture` | `zenkai-gpu` (4 unit/GPU tests) + `zenkai-media` (8 unit + 7 `dynamic_track_regression` live `libmpv` tests) | **Pass** (4/4 `zenkai-gpu`, 8/8 `zenkai-media` unit, 7/7 `dynamic_track_regression`; note `live_libmpv_stremio_stream_referer_subtitles_and_variant_switch` is timing-sensitive under parallel load and passed both in full `-p zenkai-media -p zenkai-gpu` run and standalone) |
| `cargo test --manifest-path rust/Cargo.toml -p zenkai-ui --bin zenkai-ui -- --test-threads=1` | `zenkai-ui` binary unit tests (bridge, security, recovery, TMDB shapes, webview, updater) | **Pass** (15/15 passed) |
| `cargo test --manifest-path rust/Cargo.toml -p zenkai-ui --features test-fault-injection --bin zenkai-ui gpu_faults_fall_back_to_normal_playback_and_recover` | GPU init & shader fault fallback + recovery | **Pass** (1/1 passed) |
| `npx vitest run tests/unit/native-player.test.ts tests/unit/native-player-fixes.test.ts` | Native player JS helpers & proxy/subtitle/overlay unit tests | **Pass** (2 files, 22/22 tests passed) |
| `pnpm typecheck` (`tsc --noEmit`) | Full TypeScript typecheck | **Pass** (0 errors) |
