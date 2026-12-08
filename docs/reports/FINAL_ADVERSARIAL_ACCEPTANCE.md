# Zenkai Rust — Final Adversarial Acceptance Audit

**Date:** 2026-12-08  
**Final Decision:** **`PARTIAL_PARITY`** *(downgraded from prior reported `CONDITIONAL_PARITY`)*  
**Audited Target:** Native Rust Workspace (`rust/crates/*`) vs Electron Production Baseline (`src/`, `server/`, `v1.1.1`)

---

## 1. Exact Tested Commit & Environment

- **Git Branch:** `main`
- **HEAD Commit:** `ca6b03b2765b02d7c6aeb1183e825fc37b4efdbc` (`ca6b03b`)
- **Electron Baseline Version:** `1.1.1` (`package.json`)
- **Electron Production Diff (`git status --short src/ server/`):** Empty (0 modified/untracked files)
- **Working Tree State:** Uncommitted local Rust workspace modifications (9 tracked files modified under `rust/crates/`, new modules/tests under `rust/crates/{zenkai-api,zenkai-core,zenkai-ui}`, and reports under `docs/reports/`).
- **Host Environment:** Pop!_OS Linux (`x86_64`), Wayland (`WAYLAND_DISPLAY=wayland-1`) + X11 (`DISPLAY=:1`), `xvfb-run` + `ffmpeg`, `AMD Radeon Graphics (RADV RENOIR)` (Vulkan, `libmpv_available=true`). Missing on host: `zenity`, `kdialog`, `xdotool`, `grim`, `scrot`, `import`.

---

## 2. Full Electron-to-Rust Feature Matrix

| Feature | Electron Location | Rust Location | Backend / API Dependency | Persistence | Test Coverage | Runtime Verification | Actual Status |
|---|---|---|---|---|---|---|---|
| **Home / Hero / Rails / Continue Watching & Reading** | `src/renderer/src/pages/HomePage.tsx` | `rust/crates/zenkai-ui/src/ui_home.rs`, `main.rs` | AniList GraphQL (`HTTP 200`) / `public/home-data.json` | SQLite v7 (`playback_progress`, `manga_progress`, `novel_progress`, `movie_progress`) | `slice1_home_rails_carousel_and_sidebar_collapse_persist` | Live Xvfb GUI render captured & inspected | **VERIFIED** (minor hero/rail layout diffs) |
| **Theme & Accent System** | `src/renderer/src/index.css` | `rust/crates/zenkai-ui/src/theme.rs` | None | SQLite `settings` | `all_five_accents_and_surfaces_meet_wcag_aa_contrast` | Verified in live Xvfb frame (Crimson dark) | **VERIFIED** |
| **Anime Catalog, Details, Filler** | `DetailsPage.tsx`, `CatalogPage.tsx` | `ui_anime.rs`, `zenkai-api/src/lib.rs`, `anime_stream.rs` | AniList (`HTTP 200`), AnimeFillerList (`HTTP 200`), Jikan (`timed out`) | SQLite `media_metadata` | `parses_media_details_relations_and_next_airing`, `slice2_*` | Live AniList & AnimeFillerList `HTTP 200`; UI routes not screenshot-traversed | **VERIFIED** (Jikan fallback degraded) |
| **Anime Streaming & Downloads** | `WatchPage.tsx`, `server/handler.js` | `ui_anime.rs`, `anime_stream.rs`, `zenkai-media/src/{mpv,downloader}.rs` | `zenkaii.pages.dev/api/{servers,stream}` (**Shield `HTTP 401`**) | SQLite `playback_progress`, `downloads` | `anime_providers_*`, `live_libmpv_*` (12 tests) | `libmpv` verified on local fixtures; **live stream blocked by Shield 401** | **BLOCKED** |
| **Movies & TV (TMDB + MovieBox + OpenSubtitles)** | `MoviesHomePage.tsx`, `MovieDetailsPage.tsx`, `MovieWatchPage.tsx` | `ui_movies.rs`, `zenkai-api/src/movies.rs` | `zenkaii.pages.dev/api/movies/*` (**Shield `HTTP 401`**), OpenSubtitles (`HTTP 200`) | SQLite `movie_progress` | `movies_providers_tmdb_moviebox_and_opensubtitles_parse_and_filter`, `slice3_*` | OpenSubtitles `HTTP 200`; **TMDB/MovieBox blocked by Shield 401** | **BLOCKED** |
| **Manga (6 Sources + Reader + Offline Cache)** | `MangaHomePage.tsx`, `MangaDetailsPage.tsx`, `MangaReaderPage.tsx` | `ui_manga_novel.rs`, `zenkai-api/src/manga.rs` | MangaDex (`HTTP 200`); 5 sources via `zenkaii.pages.dev/api/manga/*` (**Shield `HTTP 401`**) | SQLite `manga_progress`, `offline_chapters` | `all_six_manga_providers_normalize_and_parse_chapters`, `slice4_*` | MangaDex `HTTP 200`; **5/6 sources blocked by Shield 401** | **PARTIAL** (MangaDex live; 5/6 blocked) |
| **Novels (4 Online Sources + Local Reader)** | `NovelHomePage.tsx`, `NovelDetailsPage.tsx`, `NovelReaderPage.tsx` | `ui_manga_novel.rs`, `novel.rs`, `zenkai-api/src/novel.rs` | `zenkaii.pages.dev/api/novel/*` (**Shield `HTTP 401`**); local files | SQLite `novel_progress`, `offline_chapters` | `all_four_novel_providers_normalize_and_parse_shelves`, `novel::tests::*` | Local reader tested; **all 4 online novel providers blocked by Shield 401** | **PARTIAL** (Local only; online blocked) |
| **Unified Search, Schedule, Watchlist** | `FindPage.tsx`, `SchedulePage.tsx`, `ListPage.tsx` | `ui_discover_profile.rs`, `main.rs` | AniList (`HTTP 200`); Movies/Manga/Novel search lanes (`HTTP 401`) | SQLite `watchlist` | `slice5_and_6_*` | AniList live; cross-media lanes degrade on 401 | **PARTIAL** |
| **Profile, Community, Ranking, DMs, Ascension** | `ProfilePage.tsx`, `CommunityPage.tsx`, `RankingPage.tsx`, `MessagesPage.tsx`, `AscensionPage.tsx` | `ui_social.rs`, `zenkai-api/src/social.rs` | Supabase REST (`HTTP 200` public read; token-gated writes) | SQLite `ascension_state`, OS Keyring | `social::tests::*`, `slice5_and_6_*` | Public read `HTTP 200`; authenticated writes not mutatively probed | **VERIFIED** (Read) / **NOT TESTED** (Auth write live) |
| **Signed Auto-Updater & Rollback** | `src/main/updater.ts` | `zenkai-core/src/updater.rs`, `main.rs` | GitHub Releases / manifest JSON | Staging dir + lock + `--self-check` | `updater_acceptance`, `embedded_key_tests` (11), `gui_updater_live_https_server_roundtrip_and_rollback` | Fail-closed release check + local HTTPS rollback verified | **VERIFIED** |
| **WatchParty / WebRTC Calls** | `WatchPartyPage.tsx`, `CallPage.tsx` | `Message::LaunchIsolatedWebFallback` in `Settings` | WebRTC / web origin | N/A | None | Delegates to external web fallback | **MISSING** (Native) |
| **System Tray Icon & Menu** | `src/main/tray.ts` | Only `desktop_tray_indicator_present` probe in `platform.rs` | `libayatana-appindicator3` | N/A | None | No tray icon instantiated in `zenkai-ui` | **MISSING** |

---

## 3. Provider Acceptance Results (Live Non-Bypassing Probes)

| Provider / Endpoint | Reachable | Auth Available | Catalog / Search | Detail / Chapters / Episodes | Media / Image Resolution | End-to-End Consumption | Classification |
|---|---|---|---|---|---|---|---|
| **AniList GraphQL** (`https://graphql.anilist.co`) | Yes (`HTTP 200`) | Public + optional OAuth Bearer | Yes (`ONE PIECE` returned) | Yes | N/A (metadata) | Consumed by Home/Catalog/Details | **PASS** |
| **MangaDex** (`https://api.mangadex.org`) | Yes (`HTTP 200`) | Public | Yes (`Chainsaw Man` returned) | Yes (Ch. 89 feed returned) | Yes (`at-home/server` schema) | Consumed by `MangaReader` | **PASS** |
| **Kitsu** (`https://kitsu.io/api/edge`) | Yes (`HTTP 200`) | Public | Yes (`anime/12` returned) | N/A (fallback metadata) | N/A | Fallback metadata mapper | **PASS** |
| **AnimeFillerList** (`https://www.animefillerlist.com/shows/one-piece`) | Yes (`HTTP 200`) | Public | N/A | Yes (HTML filler table) | N/A | `[FILLER]` tags in `ui_anime.rs` | **PASS** |
| **OpenSubtitles Stremio** (`https://opensubtitles-v3.strem.io`) | Yes (`HTTP 200`) | Public | N/A | Yes (`tt1375666` JSON) | Yes (`subs5.strem.io` URL) | Parsed & passed to `mpv` | **PASS** |
| **Supabase Public Read** (`community_posts`, `profiles`) | Yes (`HTTP 200`) | Bundled anon key | Yes | Yes | N/A | Community & Ranking | **PASS** |
| **Jikan v4** (`https://api.jikan.moe/v4/anime`) | **No** (`ERR timed out`) | Public | Timed out | Timed out | N/A | Degraded fallback | **BLOCKED** |
| **Zenkai Backend: Anime** (`/api/servers`, `/api/stream`) | `HTTP 401` | **No** (`SHIELD_VERIFICATION_REQUIRED`) | N/A | Blocked | Blocked | Cannot stream on default host | **BLOCKED** |
| **Zenkai Backend: Movies/TV** (`/api/movies/home`, etc.) | `HTTP 401` | **No** (`SHIELD_VERIFICATION_REQUIRED`) | Blocked | Blocked | Blocked | Cannot browse/stream on default host | **BLOCKED** |
| **Zenkai Backend: 5 Manga Sources** (`weebcentral`, `atsu`, `mangabuddy`, `comix`, `mangafire`) | `HTTP 401` | **No** (`SHIELD_VERIFICATION_REQUIRED`) | Blocked | Blocked | Blocked | Cannot read on default host | **BLOCKED** |
| **Zenkai Backend: 4 Novel Sources** (`lnori`, `novelfire`, `readnovelfull`, `lightnovelpub`) | `HTTP 401` | **No** (`SHIELD_VERIFICATION_REQUIRED`) | Blocked | Blocked | Blocked | Cannot read online on default host | **BLOCKED** |

*Note:* UI error handling surfaces HTTP errors non-silently in details/readers, except `unified_search_all` which swallows per-lane errors (`unwrap_or_default()`) so AniList results still appear. Alternative unshielded `ZENKAI_API_BASE` overrides remain supported by configuration, but no unshielded public instance was available to test end-to-end live media URLs.

---

## 4. OS Integration Results (Linux `x86_64` — Pop!_OS)

| # | OS Capability | Observed Evidence | Status |
|---|---|---|---|
| 1 | **Single-instance behavior** | Instance 1 bound `/run/user/1000/zenkai-desktop-instance.sock` in Xvfb; instance 2 exited cleanly (`exit 0`) after connecting. | **PASS** |
| 2 | **`zenkai://` registration & deep-link launch** | `register_linux_protocol_handler` wrote `~/.local/share/applications/zenkai-desktop.desktop`. However, `xdg-mime query default x-scheme-handler/zenkai` still points to pre-existing `zenkai.desktop` (Electron AppImage) when installed side-by-side. | **PARTIAL / PASS (Standalone)** |
| 3 | **Deep-link forwarding to existing process** | Live instance 2 invoked with `zenkai://open/anime/21?ep=12` forwarded payload over Unix socket and exited `0` (`INST2_EXIT=0`). | **PASS** |
| 4 | **Authentication callback dispatch** | `DeepLinkAction::AuthCallback` route/token dispatch verified in `tests::os_hooks_deep_link_sleep_pause_and_folder_picker_work`; not triggered from live browser OAuth redirect. | **NOT TESTED (Live OAuth)** |
| 5 | **OpenAnime dispatch** | Socket forwarding verified live (`INST2_EXIT=0`); UI navigation to `Route::Player` verified in unit test (`os_hooks_deep_link_sleep_pause_and_folder_picker_work`). | **PASS** |
| 6 | **Playback pause on system sleep** | `start_power_pause_listener` spawns `dbus-monitor` watching `PrepareForSleep`; `SystemSleepPause` verified in unit test. Physical machine suspend not triggered during audit. | **NOT TESTED (Physical Suspend)** |
| 7 | **Playback recovery after resume** | `PrepareForSleep(false)` is ignored; user must manually resume playback. Safe, no auto-resume bug, not tested across physical suspend. | **NOT TESTED (Physical Resume)** |
| 8 | **Native folder selection** | `zenity` and `kdialog` are **not installed** on this host; `Browse...` falls back gracefully to status message + manual text entry. | **BLOCKED (Host lacks `zenity`/`kdialog`)** |
| 9 | **Discord RPC activity create & clear** | IPC socket detected (`discord_ipc_socket_present: true`); `emit_presence` & `clear_presence` framing verified in `discord_rpc::tests`. Not visually inspected inside live Discord client. | **NOT TESTED (Live Discord Client)** |
| 10 | **Tray interaction** | No tray icon (`tray-icon` / `libayatana-appindicator3`) is instantiated in `zenkai-ui`; `platform.rs` only probes `XDG_CURRENT_DESKTOP`. | **NOT IMPLEMENTED** |

**Manual Acceptance Procedure (COSMIC / Wayland):** Install `zenity` (`sudo apt install zenity`), launch `cargo run --manifest-path rust/Cargo.toml -p zenkai-ui`, verify `Settings -> Browse...` opens native dialog, run `xdg-open "zenkai://open/anime/21?ep=12"` (after setting `xdg-mime default zenkai-desktop.desktop x-scheme-handler/zenkai`), and test `systemctl suspend` during active playback.

---

## 5. UI Screenshot Comparison (Electron vs Rust)

- **Captured Comparison:** Electron [`02-anime-home.png`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/qa/screenshots/02-anime-home.png) (`1440x900` dark Crimson) vs Rust live Xvfb capture (`1280x800` framebuffer, default ~1024px iced window, dark Crimson).
- **Observed Visual Differences (Home):**
  1. **Hero Layout:** Electron uses a full-bleed widescreen backdrop image with overlaid logo/CTA; Rust uses a bordered side-by-side card (`ZENKAI FEATURED` box + text column).
  2. **Responsive Clipping:** At Rust's default ~1024px window width, the rightmost `Trending Now` card clips horizontally and carousel pagination dots crowd the right border.
  3. **Typography & Chrome:** Electron uses `Plus Jakarta Sans` + SVG icons + top navigation history bar; Rust uses system `SansSerif` and text-only sidebar labels.
- **Unverified Routes (`NOT TESTED` visually in Rust):** Expanded/collapsed sidebar, Anime detail, Player, Movies/TV, Manga reader, Novel reader, and Settings could not be automatically captured because `xdotool`/`grim`/`scrot`/`import` are absent on this host and `zenkai-ui` has no headless `--route` screenshot flag.

---

## 6. Security & Data Integrity Results

All security and migration gates passed on workspace re-execution:
- **SSRF & Redirects:** `assert_safe_url`, `validate_external_url`, and `safe_http_client()` block unsafe schemes (`file://`, `javascript:`, `data:`), `localhost`, private IPv4/IPv6, `169.254.169.254`, and redirect hops (`security_regression` 3/3, `blocks_ssrf_redirect_hops`).
- **Path Traversal & Novel HTML:** `safe_join_within`, `sanitize_filename`, `validate_open_path` (`enforces_path_containment_and_blocks_executables`); novel parser strips scripts/entities (`novel::tests::*` 3/3).
- **Updater & Release Keys:** Ed25519 signature verification, anti-downgrade/anti-replay, lock-guarded atomic swap, and `--self-check` rollback verified (`updater_acceptance` 2/2, `embedded_key_tests` 11/11, `gui_updater_live_https_server_roundtrip_and_rollback`). Release build **fails closed** (`E0080`) without `ZENKAI_UPDATE_PUBLIC_KEY_B64` or `ZENKAI_UPDATE_ALLOW_DEV_KEY=1`.
- **SQLite v7 & Secrets:** v1–v4, v6->v7, interrupted v7, and corrupt DB quarantine recovery verified (`sqlite_v5_migration` 2/2, `electron_chromium_migration` 4/4). Tokens stored in OS Keyring (`os_keyring_roundtrip_when_secret_service_available`), redacted in deep-link logs.

---

## 7. Build, Regression & CI Evidence

| Check | Scope | Result |
|---|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | Local Rust workspace | **PASS** |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | Local Rust workspace | **PASS** (0 warnings) |
| `cargo test --manifest-path rust/Cargo.toml --workspace` | Local Rust workspace | **PASS** (96/96: `api` 17, `core` 36, `gpu` 4, `media` 12, `ui` 27) |
| `cargo check --manifest-path rust/Cargo.toml --release -p zenkai-ui` (no key env) | Local release fail-closed | **PASS** (failed closed `E0080` as required) |
| `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo check --manifest-path rust/Cargo.toml --release -p zenkai-ui` | Local release dev-key override | **PASS** |
| `pnpm typecheck && pnpm lint && pnpm test && pnpm release:check` | Local Electron baseline | **PASS** (`tsc`, `eslint`, 43 files / 298 tests, 509 zero-mock files) |
| **Linux Packaging (`package_linux.sh`), Windows CI, macOS CI** | Remote GitHub Actions for current working tree (`ca6b03b` + dirty edits) | **NOT TESTED** (uncommitted/unpushed; prior CI runs reflect earlier commits only) |

---

## 8. Remaining Defects, Blockers & Limitations

1. **Shield `HTTP 401` on `zenkaii.pages.dev` (Critical Blocker):** Blocks Anime streaming, Movies/TV, 5/6 Manga providers, and 4/4 Online Novel providers out of the box.
2. **Missing Features vs Electron:** Native System Tray (`tray.ts`), native WatchParty/WebRTC, and 7 uncaptured UI route comparisons.
3. **Host Tooling Gaps:** `zenity`/`kdialog` absent (native folder picker blocked on this host); `xdotool`/`grim`/`scrot`/`import` absent (multi-route GUI automation blocked); physical sleep/resume and cross-platform Windows/macOS runs not executed on current revision.

---

## 9. Reproduction Commands

```bash
# Rust formatting, clippy, and full workspace tests
cargo fmt --manifest-path rust/Cargo.toml --all --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace

# Release key fail-closed & dev-override checks
cargo check --manifest-path rust/Cargo.toml --release -p zenkai-ui
ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo check --manifest-path rust/Cargo.toml --release -p zenkai-ui

# Electron baseline & zero-mock gate
pnpm typecheck && pnpm lint && pnpm test && pnpm release:check
```

---

## 10. Final Decision: **`PARTIAL_PARITY`**

Per audit criteria, a blocked critical feature prevents `PRODUCTION_PARITY`, and the combination of Shield `HTTP 401` blocking core streaming/Movies/Manga/Novel providers on the default backend, missing System Tray & WatchParty, unverified multi-route Rust UI screenshots (7/8 routes), and unpushed Windows/macOS/Linux-packaging CI for the current revision establishes **`PARTIAL_PARITY`** rather than `CONDITIONAL_PARITY`.
