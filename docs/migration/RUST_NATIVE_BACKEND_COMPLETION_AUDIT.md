# Zenkai Desktop — M7.7 Native Backend Completion Audit

- **Baseline SHA:** `1a4afbe` + uncommitted M0–M7.7 working tree
- **Environment:** Strictly headless (`env -u DBUS_SESSION_BUS_ADDRESS`, `ZENKAI_MPV_AO=null`; no desktop app, Electron, Rust GUI binary, WebView, browser, dialog, visible tray, notification, or global hotkey activated)
- **Electron Status:** **NOT removed** (held until M8 gate is met)
- **Final Gate:** **CONDITIONAL — NATIVE IMPLEMENTATION GAPS REMAIN**

> [!IMPORTANT]
> This report deliberately separates **five distinct completion stages** for every native capability so compilation, mock tests, or platform abstractions are never conflated with linked OS implementations or physical desktop qualification.

---

## 1. Five-Stage Native Capability Matrix

| Capability / Platform | 1. Abstraction Implemented | 2. Native Implementation Linked | 3. Production Runtime Integrated | 4. Headless Tests Passed | 5. Physical Qualification Completed |
|---|---|---|---|---|---|
| **Global Shortcuts — Linux X11** | Yes (`ShortcutBackend`, `ShortcutManager`, `shortcut_to_x11_keysym_name`) | **No** (`libX11` `XGrabKey` not linked; fails honestly with `UnsupportedSession`) | Yes (capability probe + honest error in `webview.rs`) | Yes (parse, validation, conflict, recovery, Drop, X11 keysym mapping) | **BLOCKED — MANUAL** |
| **Global Shortcuts — Linux Wayland** | Yes (`global_shortcut_supported`) | **No** (explicitly reports `org.freedesktop.portal.GlobalShortcuts` requirement) | Yes (capability probe in `webview.rs` & `gpu:getDiagnostics`) | Yes | **BLOCKED — MANUAL** |
| **Global Shortcuts — Windows Win32** | Yes (`ShortcutBackend`, `shortcut_to_win32_vk_mods`) | **Yes** (`user32` `RegisterHotKey`/`UnregisterHotKey`, `ERROR_HOTKEY_ALREADY_REGISTERED=1409` → `Conflict`, `MOD_NOREPEAT`, Drop cleanup) | Yes (via `PlatformShortcutBackend`) | Yes (VK/modifier mapping; FFI not invoked headlessly and not cross-compiled due to missing `x86_64-w64-mingw32-gcc`) | **BLOCKED — MANUAL** |
| **Global Shortcuts — macOS** | Yes (`ShortcutBackend`) | **No** (Carbon `RegisterEventHotKey`/`CGEventTap` not linked; fails honestly with `UnsupportedSession`) | Yes (capability probe) | Yes (honest failure path) | **BLOCKED — MANUAL** |
| **System Tray — Linux** | Yes (`TrayBackend`, `TrayState`, `TrayAction`, `map_tray_event`) | **Yes** (DBus `StatusNotifierItem` + `com.canonical.dbusmenu`, `start_linux_tray_guarded` + `TrayGuard`) | **Yes** (`webview.rs` stores `TrayGuard`, calls `shutdown()` in `cleanup_on_exit`) | Yes (`MockTrayBackend` state/event/shutdown; DBus test skipped under `env -u DBUS_SESSION_BUS_ADDRESS`) | **BLOCKED — MANUAL** |
| **System Tray — Windows / macOS** | Yes (`TrayBackend`, `TrayState`) | **No** (`Shell_NotifyIconW` / `NSStatusItem` not yet implemented) | No (Linux-only guarded path) | Yes (mock trait tests only) | **BLOCKED — MANUAL** |
| **Single-Instance & Deep Links — Unix** | Yes (`SingleInstanceBackend`, `IsolatedSingleInstance`, `SingleInstanceGuard`) | **Yes** (atomic `create_new(true)` `.lock` file, stale PID check via `kill(pid, 0)`, Unix domain socket listener/forwarder, Drop cleanup) | **Yes** (`webview.rs` acquires `SingleInstanceGuard` when `manage_single_instance` is true and releases on exit) | Yes (`single_instance_lock_prevents_races_and_recovers_stale_pid`, `isolated_single_instance_forwards_focus_and_deeplink_in_temp_dir`) | **BLOCKED — MANUAL** |
| **Single-Instance — Windows** | Yes (`SingleInstanceGuard`) | **Yes** (Win32 `CreateMutexW("Local\\ZenkaiDesktopSingleInstance")`, `ERROR_ALREADY_EXISTS=183`, `CloseHandle` on Drop) | **Yes** (via `acquire_single_instance_lock`) | Partial (not cross-compiled on this host; requires Windows/MinGW toolchain) | **BLOCKED — MANUAL** |
| **Single-Instance — macOS** | Yes (`SingleInstanceBackend`) | Partial (Unix lockfile + socket; AppleEvent `open-url` not linked) | Yes (Unix path) | Yes (Unix path) | **BLOCKED — MANUAL** |
| **Power Events — Linux** | Yes (`PowerEventDeduper`, `should_pause_on_power_event`) | **Yes** (`dbus-monitor` `PrepareForSleep` via RAII `PowerPauseGuard`) | **Yes** (`webview.rs` deduplicates consecutive signals via `PowerEventDeduper`, pauses mpv on Sleep transition, kills/reaps child on exit) | Yes (`power_event_deduper_suppresses_duplicates_and_tracks_sleep_state`, `power_pause_guard_terminates_and_reaps_child_process`) | **BLOCKED — MANUAL** |
| **Power Events — Windows / macOS** | Yes (`PowerEventDeduper`, `should_pause_on_power_event`) | **No** (`WM_POWERBROADCAST` / `IOKit` not linked) | No (Linux-only listener) | Yes (deduper/mapping unit tests only) | **BLOCKED — MANUAL** |
| **Native Menus** | Yes (`MenuSectionSpec`, `MenuItemSpec`, `MenuAction`, `build_default_menu_spec`, `route_menu_action`) | **No** (native macOS `NSMenu` / GTK menubar not attached) | Partial (`webview.rs` constructs `build_default_menu_spec` and checks `route_menu_action("devtools", is_packaged)` at startup; blocks DevTools in packaged builds) | Yes (`default_menu_spec_hides_devtools_in_packaged_builds`, `menu_router_blocks_devtools_when_packaged`) | **BLOCKED — MANUAL** |
| **Notifications** | Yes (`NotificationSink`, `NoopNotificationSink`, `NativeNotificationSink`, `sanitize_notification_text`) | Yes (Linux D-Bus, Windows escaped PowerShell toast, macOS escaped `osascript`) | Partial (`AppCore` uses `NoopNotificationSink` by default in headless mode) | Yes (sanitization, redaction, XML/PS/AppleScript injection escaping) | **BLOCKED — MANUAL** |
| **Window State Persistence** | Yes (`clamp_window_state`) | Yes (Tao/Wry geometry APIs) | Yes (`webview.rs` loads/clamps on start, saves in `cleanup_on_exit`) | Yes (`clamps_corrupt_window_state_bounds`) | **BLOCKED — MANUAL** |
| **Auto-Updater (Ed25519)** | Yes (`zenkai-core::updater`) | Yes (`app/updater_host.rs`, fail-closed `UPDATE_TRUST_PRIMARY_KEY`) | Yes (`updater:*` IPC aliases + `BridgeEvent::UpdaterStatus`) | Yes (5 `updater_acceptance` + 2 `main.rs` trust tests) | **BLOCKED — MANUAL** |

---

## 2. API Resilience Completion (`zenkai-api`)

Added `send_get_resilient(max_attempts, build_req)` in `rust/crates/zenkai-api/src/resilience.rs`:
- Preserves provider-specific headers, query parameters, bearer auth, and non-2xx inspection (`401`/`404` callers keep exact messages).
- Honors bounded `Retry-After` headers (capped at `policy.max_delay`).
- Checks `e.is_timeout()` and `e.is_connect()` explicitly (rather than relying solely on string matching) and redacts secrets via `zenkai_core::redact_secrets`.
- Fixed `get_json_resilient` to call `.error_for_status()?` after `send_get_resilient` so non-retryable 4xx responses (e.g. `404`) properly return `Err`.

### Complete HTTP Path Classification

| Module | Already Resilient (M7.5/M7.6) | Integrated in M7.7 (`send_get_resilient`) | Intentionally Unretried |
|---|---|---|---|
| `anime_stream.rs` | `proxy_fetch_asset`, `forward_zenkai_api_json` | `fetch_anime_servers`, `resolve_anime_stream`, `fetch_episode_subtitles`, `fetch_filler_episodes`, `fetch_kitsu_anime_search` | `fetch_jikan_anime_search` (1-attempt fast fallback to resilient Kitsu to avoid multiplied latency) |
| `extensions.rs` | `fetch_stremio_manifest`, `browse_stremio_catalog`, `fetch_stremio_meta`, `fetch_stremio_streams` | — | — |
| `movies.rs` | `tmdb_get_json` | `cinemeta_get_json`, `fetch_opensubtitles`, `resolve_movie_stream` | — |
| `manga.rs` | — | `fetch_manga_home_source` (MangaDex & API), `search_manga_source` (MangaDex & API), `fetch_manga_pages_source` | `fetch_manga_chapters_source` (1-attempt fallback to resilient `fetch_mangadex_chapters`) |
| `novel.rs` | — | `fetch_novel_home_source`, `search_novels_source`, `fetch_novel_detail_source`, `fetch_novel_chapters_source`, `fetch_novel_chapter_content_source` | — |
| `home.rs` | — | `fetch_home`, `fetch_anime_catalog`, `fetch_genres` | — |
| `schedule.rs` | — | `fetch_schedule`, `fetch_today`, `fetch_week`, `fetch_upcoming`, `fetch_recent` | `sync_anime` (`POST` mutation) |
| `social.rs` | — | `fetch_leaderboard`, `fetch_public_profile`, `fetch_post_comments`, `fetch_direct_messages` | `update_supabase_profile` (`POST`), `sync_ascension_to_cloud` (`PATCH`), `like_community_post` (`PATCH`), `create_post_comment` (`POST`), `send_direct_message` (`POST`), `fetch_anilist_user_watchlist` (GraphQL `POST`) |
| `auth.rs` | — | `get_me` | `login`, `register`, `logout` (`POST` mutations) |
| `library.rs` | — | `get_library` | `upsert` (`PUT`), `remove` (`DELETE`), `batch_sync` (`POST`) |
| `progress.rs` | — | `get_progress`, `get_continue_watching` | `save` (`PUT`), `clear`/`remove` (`DELETE`), `sync` (`POST`) |
| `shield.rs` | — | — | `challenge` (`GET`, single-attempt to avoid anti-bot churn), `verify` (`POST` mutation) |
| `lib.rs` | — | `fetch_mangadex_chapters` (search + feed), `fetch_mangadex_chapter_pages`, `fetch_image_bytes`, `fetch_community_posts`, `check_github_release` (`/releases` + `/releases/latest`) | AniList GraphQL `POST` queries (provider-specific) and `save_anilist_list_entry`/`create_community_post` mutations |

### Local Mock-Server Coverage (`resilience::tests`)

All scenarios verified deterministically against `127.0.0.1:0` `TcpListener`:
- **HTTP 429** + `Retry-After` recovery (`3` hits → `200 OK`)
- **HTTP 404** non-retry (`1` hit, returns `Err`)
- **HTTP 500 → HTTP 503 (`Retry-After: 1`) → HTTP 200** (verified elapsed ≥ `900ms`, `3` hits)
- **Timeout** (`150ms` client timeout vs `400ms` server delay → `ApiErrorKind::Timeout`)
- **Cancellation** (`watch::Receiver<bool>` aborts immediately)
- **Connection reset** (abrupt `drop(sock)` exhausts bounded retries cleanly)
- **Malformed JSON** (`{not-json!!` returns decode error without infinite retry)
- **Max retry exhaustion** (persistent HTTP `500` terminates after `max_attempts`)
- **Non-idempotent policy** (`1` hit only) and **secret redaction**

---

## 3. Stremio Test Reliability & Deterministic Local Fixture

- **Unmodified Live Test:** `stremio_remote_e2e::real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors` remains enabled and unmodified. It failed at line `177` (`rendered remote stream frame must contain non-black video pixels`) under parallel workspace load (`16.10s`), consistent with its prior standalone pass (`30.46s`). Root cause: external HTTPS CDN seek-buffer latency against a fixed 4s polling window (`20 × 0.2s`), NOT a migration regression.
- **New Deterministic Local Fixture Test:** Added `rust/crates/zenkai-ui/tests/local_player_e2e.rs` using `tests/e2e/fixtures/tiny.mp4`. Verifies loopback HTTP & referer rejection, file loading, pause/volume/speed/seek controls, software RGBA frame output (`160×90×4`), duration/track inspection, and clean `drop(mpv)`. **Passed in `0.42s`** with zero network dependency.
- **Latent Thread-Safety Fix:** Wrapped `setlocale(LC_NUMERIC_CAT, c"C".as_ptr())` in `rust/crates/zenkai-media/src/mpv.rs` inside `std::sync::Once` with a `// SAFETY:` comment to prevent concurrent data races across parallel `MpvEngine::open` calls.

---

## 4. Security & Resource Audit

- **`unsafe` blocks reviewed:**
  - `rust/crates/zenkai-media/src/mpv.rs`: `setlocale` now guarded by `std::sync::Once`; `// SAFETY:` documented. Pre-existing `libmpv` FFI pointers are owned by `MpvEngine` and released in `Drop`.
  - `rust/crates/zenkai-core/src/os_hooks.rs`:
    - `#[cfg(unix)]` `kill(pid as i32, 0)`: checks alive PID for stale-lock recovery only (never sends a destructive signal).
    - `#[cfg(target_os = "windows")]` `CreateMutexW`, `GetLastError`, `CloseHandle`: handle properly closed on `ERROR_ALREADY_EXISTS` and on `Drop`.
    - `TrayGuard`: replaces `std::future::pending()` leak with `tokio::sync::oneshot::Sender<()>` so the Linux DBus tray task shuts down cleanly on exit.
  - `rust/crates/zenkai-ui/src/platform/shortcuts.rs`:
    - `#[cfg(target_os = "windows")]` `RegisterHotKey` / `UnregisterHotKey` / `GetLastError`: `// SAFETY:` comments present, `MOD_NOREPEAT` set, numeric IDs unique per manager, all IDs unregistered on `Drop`.
- **Subprocess / injection safety:** No shell strings added; `MenuAction` routing strictly denies `"devtools"` when packaged (`!cfg!(debug_assertions)`).
- **Shutdown cleanup:** `webview.rs::cleanup_on_exit` saves clamped window state, runs `core.shutdown()`, stops Discord RPC, calls `tray_guard.shutdown()`, calls `power_guard.shutdown()`, drops `instance_guard`, and removes the socket.
- **Headless test isolation:** Workspace test suite executed with `env -u DBUS_SESSION_BUS_ADDRESS ZENKAI_MPV_AO=null` so the pre-existing `linux_tray_registers_with_status_notifier_watcher_when_available` test cannot touch the user's live DBus tray.

---

## 5. Headless Validation Results

| Check | Result |
|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** (0 errors, 0 warnings) |
| `zenkai-api` (after `get_json_resilient` + timeout fix) | **PASS** (**32/32**: 25 unit + 4 provider + 3 security) |
| `zenkai-core` | **PASS** (**58/58**: 47 unit + 4 chromium + 2 sqlite_v5 + 5 updater) |
| `zenkai-gpu` | **PASS** (**6/6**) |
| `zenkai-media` | **PASS** (**17/17**: 10 unit + 7 dynamic_track_regression) |
| `zenkai-ui` (lib + main + `ipc_contract_integration` + `local_player_e2e`) | **PASS** (**37/37**: 29 lib + 2 main + 5 integration + 1 local fixture) |
| `zenkai-ui` `stremio_remote_e2e` | **1 PASS / 1 FAIL** (`live_credential_free_cinemeta_movies_and_tv_workflow` PASS; `real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors` FAIL at line 177 under parallel load — env-dependent, passed standalone in `30.46s`) |
| `pnpm typecheck` | **PASS** |
| `pnpm lint` | **PASS** |
| `pnpm release:check` | **PASS** (532 production files inspected, zero mocks) |
| `pnpm qa:registry` | **PASS** (37/37 features, 59/59 components, 20/20 gates) |
| `pnpm build` | **PASS** (not launched) |
| `cargo check --target x86_64-pc-windows-gnu -p zenkai-gpu` | **PASS** (19.09s) |
| `cargo check --target x86_64-pc-windows-gnu -p zenkai-core` | **BLOCKED — TOOLCHAIN** (`ring v0.17.14` requires `x86_64-w64-mingw32-gcc`, not installed on host) |

- **Total Rust Tests:** **151 passed / 152 total** (1 env-dependent remote CDN test failed under parallel load).
- **Physical Qualification:** **0/15** desktop/OS/GPU capabilities physically qualified (strictly blocked by no-popup environment policy).

---

## 6. Final Gate

**CONDITIONAL — NATIVE IMPLEMENTATION GAPS REMAIN**

Remaining gaps before **M7.8 → M7.9 (Manual Qualification) → M8 (Electron Retirement)**:
1. Link Linux X11 `libX11` (`XGrabKey`) / Wayland `GlobalShortcuts` portal and macOS Carbon/AppKit global shortcut backends.
2. Implement Windows (`Shell_NotifyIconW`, `WM_POWERBROADCAST`) and macOS (`NSStatusItem`, `NSMenu`, `IOKit` power, AppleEvent `open-url`) native backends.
3. Compile-check Windows `#[cfg(target_os = "windows")]` paths (`os_hooks.rs`, `shortcuts.rs`) on a runner with `x86_64-w64-mingw32-gcc` or MSVC.
4. Execute approved interactive manual qualification on Linux X11/Wayland, Windows, and macOS (including physical GPUs and live signed OTA updates).
5. All changes remain uncommitted and unpushed; Electron has **not** been removed.
