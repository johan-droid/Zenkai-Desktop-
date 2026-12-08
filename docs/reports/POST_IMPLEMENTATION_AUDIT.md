# Zenkai Desktop — Post-Implementation Adversarial Audit

**Date:** 2026-12-08  
**Audited Target:** Native Rust Workspace (`rust/crates/*`) vs `nyyrox2/Zenkai`, `Nyyrox/Zenkai`, and `Zenkai-Desktop-` Electron baseline (`src/`, `server/`)  
**Final Verdict:** **`PARTIAL_IMPLEMENTATION`**

---

## 1. Scope Freeze & Git Diff Audit

- **Electron Source Integrity:** `git diff -- src/ server/` produced **0 lines** — Electron production source and `server/*.js` remain completely untouched.
- **Modified Tracked Files (9):** `rust/crates/zenkai-api/Cargo.toml`, `rust/crates/zenkai-api/src/lib.rs`, `rust/crates/zenkai-core/src/lib.rs`, `rust/crates/zenkai-core/src/storage.rs`, `rust/crates/zenkai-core/tests/sqlite_v5_migration.rs`, `rust/crates/zenkai-core/tests/updater_acceptance.rs`, `rust/crates/zenkai-media/src/mpv.rs`, `rust/crates/zenkai-ui/src/main.rs`, `rust/crates/zenkai-ui/src/theme.rs`.
- **New Source Files (7):** `rust/crates/zenkai-api/src/{anime_stream,manga,movies,novel,social}.rs`, `rust/crates/zenkai-core/src/discord_rpc.rs`, `rust/crates/zenkai-ui/src/{ui_home,ui_anime,ui_movies,ui_manga_novel,ui_discover_profile,ui_social}.rs` (12 new `.rs` files total).
- **One Security Fix Applied During Audit:** `resolve_api_relative_url` in `rust/crates/zenkai-api/src/anime_stream.rs` previously rewrote explicit non-HTTP(S) schemes like `file:///etc/passwd` into `https://zenkaii.pages.dev/file:///etc/passwd` instead of rejecting them; fixed and locked down with `rejects_ssrf_and_unsafe_urls_in_stream_and_subtitle_payloads`.

---

## 2. Slice-by-Slice Adversarial Verification

| Slice | Audited Scope | Classification | Evidence & Findings |
|---|---|---|---|
| **Slice 1** | Design system (`#050506`, `#e8294c` crimson, monochrome), collapsible sidebar w/ download badge, Hero Carousel, Continue Watching/Reading, Home rails, SQLite v7 | **Fully implemented and verified** (code + unit/migration tests); **UI unverified visually via live screenshot** | `theme.rs` passes 12 WCAG AA/AAA checks; `storage.rs` v6->v7 & interrupted v7 migration tests pass; `ui_home.rs` + `main.rs` persistence verified in `slice1_*`. |
| **Slice 2** | Anime catalog/details, stream resolvers, SUB/DUB & server switch preserving position, `Tab` Skip Intro/Outro, subtitles, episode downloads | **Partially implemented / Blocked on default live API** | AniList catalog/details/filler (`AnimeFillerList` HTTP 200) & `libmpv` + `set_stream_referer` + `SkipRange` + download wiring work locally; **HOWEVER**, live `https://zenkaii.pages.dev/api/servers` and `/api/stream` return `HTTP 401 SHIELD_VERIFICATION_REQUIRED` (`server/shield.js`), and `api.jikan.moe` timed out during probe. |
| **Slice 3** | TMDB catalog/details/episodes, MovieBox resolution, OpenSubtitles, `movie_progress` persistence | **Partially implemented / Blocked on default live API** | `movies.rs` parsers, `ui_movies.rs`, `#000000` monochrome theme, `OpenSubtitles` (`HTTP 200`), and `movie_progress` SQLite v7 persistence are verified; **HOWEVER**, live `https://zenkaii.pages.dev/api/movies/*` & `/api/movies/stream` return `HTTP 401 SHIELD_VERIFICATION_REQUIRED`. |
| **Slice 4** | 6 Manga providers, 4 Novel providers, chapter discovery, page extraction, reader navigation, offline chapter caching | **Partially implemented / Blocked on 9 of 10 external providers** | **MangaDex** (`api.mangadex.org` HTTP 200), local `.txt/.md/.html` reader, and SQLite `offline_chapters` caching work; **HOWEVER**, `weebcentral`, `demonicscans`, `comick`, `manhua`, `asura`, `lnori`, `novelfire`, `novelfull`, and `webnovel` route through `zenkaii.pages.dev/api/{manga,novel}/*` which returned `HTTP 401 SHIELD_VERIFICATION_REQUIRED`. |
| **Slice 5** | Unified search, day-bucketed Schedule, Watchlist `+1` & AniList import, Profile & PublicProfile | **Implemented & unit-verified** (AniList/Supabase live 200; TMDB/Manga/Novel lanes blocked by Shield 401) | `AniList` (HTTP 200) and `Supabase profiles` (HTTP 200) verified; `slice5_and_6_*` passes locally; `UnifiedSearchResults` Movies/Manga/Novel lanes fail silently (`unwrap_or_default()`) when `zenkaii.pages.dev` returns 401. |
| **Slice 6** | Community likes/comments, Ascension quests & XP sync, Ranking, Direct Messages | **Implemented & unit-verified** (Public read HTTP 200; authenticated write/DM requires user sign-in) | `Supabase community_posts` & `profiles` return HTTP 200; likes, comments, XP sync, and DMs correctly require authenticated Supabase user token in OS Keyring. |
| **Slice 7** | Keyboard shortcuts (`?`, `Ctrl+K`, `Alt+←/→`, `Tab`, `F11`), Navigation history, Toasts, Discord RPC (`discord-ipc-0`), OS hooks | **Partially implemented** | Shortcuts modal, `Alt+←/→` history stack, Toast UI, and `discord_rpc.rs` IPC framing are implemented & tested; **MISSING** vs Electron baseline: OS System Tray (`tray-icon`), PowerMonitor suspend/lock auto-pause, native OS folder/file chooser (`rfd`), and single-instance `zenkai://` IPC socket forwarder. |

---

## 3. Root Defects Blocking `FULL_PARITY_VERIFIED`

1. **Zenkai Shield (`HTTP 401 SHIELD_VERIFICATION_REQUIRED`) on `zenkaii.pages.dev`:** Rust `zenkai-api` calls `zenkaii.pages.dev/api/{servers,stream,movies,manga,novel}` without a Shield session token and without native Rust/local stream/scraper fallback (`server/*.js`), blocking Anime stream playback, Movies & TV, 5 Manga providers, and all 4 Online Novel providers out of the box against the default production host.
2. **Missing Desktop OS Shell Hooks:** Unlike `src/main/{tray,power,protocol}.ts` and `settings:pickDownloadDir`, `zenkai-ui` lacks a native system tray icon, suspend/lock-screen playback pause, native OS file/folder picker dialog, and single-instance `zenkai://` listener.
3. **Unverified Live Visual Rendering Across New Routes:** Host lacks `grim`/`scrot`/`xdotool`, so multi-route live UI screenshots were not captured after Slices 1–7.
