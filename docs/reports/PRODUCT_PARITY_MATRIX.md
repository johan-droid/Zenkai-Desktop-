# Zenkai Desktop — Phase 1 Complete Product Parity Matrix & Roadmap

**Date:** 2026-12-08  
**Authoritative Baseline:** [PRODUCT_PARITY_BASELINE.md](./PRODUCT_PARITY_BASELINE.md) (`nyyrox2/Zenkai@376c1bd`, `Nyyrox/Zenkai@7e504a8` + `zenkai-release-windows/`, `Zenkai-Desktop-@ce68f2a`/`ca6b03b`)

---

## Status Legend

- **`IMPLEMENTED_AND_VERIFIED`**: Feature has real backend + UI/OS parity AND verified runtime/unit execution evidence in current Rust crates.
- **`IMPLEMENTED_BUT_UNVERIFIED`**: Implemented in Rust code/UI (including recent working-tree UI additions) without full parity E2E verification or missing edge-case coverage.
- **`PARTIALLY_IMPLEMENTED`**: Core backend or stub UI exists, but key providers, actions, persistence, or layouts from Zenkai Web / Electron / Nyyrox are missing.
- **`MISSING`**: Absent from `zenkai-api` / `zenkai-ui` / `zenkai-core`.
- **`BLOCKED`**: Depends on unprovided runtime secrets or external third-party constraints (explicitly documented per row).
- **`NOT_APPLICABLE`**: Intentionally excluded platform-specific functionality (e.g., Android APK Jetpack Compose UI, Chromium mobile banner, third-party insecure HTML iframes where native players replace them).

---

## Section 1 — Application Shell & Navigation

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Grouped Collapsible Sidebar (`224px` / `68px`) | Electron `DesktopSidebar.tsx` | Collapsible left rail with `Main` + `More` sections, 3px left white active bar, download badge, user chip | Flat 180px panel with 13 grey buttons (`Discover`..`Settings`) | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs`, `theme.rs` | `zenkai-core/src/storage.rs` | Rebuild sidebar groups, collapse state, active pill bar, live download count badge, profile pill | UI layout + toggle persistence test |
| Global Search Shortcut / Modal (`/` / `Ctrl+K`) | `App.tsx`, `keys.ts` | Opens unified search modal across Anime/Manga/Movies/Novels from any route | Top search box only on `Route::Discover` (AniList Anime/Manga only) | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/lib.rs` | Global `Ctrl+K` / `/` search overlay querying AniList + TMDB + Manga + Novels | Keyboard event + multi-lane search test |
| Window State & Navigation History (`Alt+←/→`, Mouse4/5) | `window.ts`, `keys.ts` | Restores bounds/maximized state; back/forward route stack | Window bounds persisted in `zenkai-core`; single `back_route` only, no forward stack | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core/src/storage.rs` | Full history stack (Back + Forward + `Alt+ArrowLeft/Right`) | Navigation stack unit test |
| 404 / Error Recovery Pages (`NotFoundPage`, `BustedPage`) | `App.tsx` | Dedicated fallback UI with navigation recovery | Inline error string on current view | `PARTIALLY_IMPLEMENTED` | P2 | `zenkai-ui/src/main.rs` | — | Clean structured error/empty state cards with retry/home actions | Route/error state unit test |

---

## Section 2 — Dashboard & Home Experience

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Landing / Hero Carousel (`HomePage` / `UnifiedHomePage`) | `HomePage.tsx`, `UnifiedHomePage.tsx`, `screenshot_01..03` | Multi-slide full-bleed backdrop carousel, white pill CTA (`Watch now`), genre pills, dot indicators | Single static `HeroCard` in working-tree `Discover` (`main.rs`), no carousel/dots/animations | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs`, `theme.rs` | `zenkai-api/src/lib.rs` | Multi-slide hero carousel (prev/next/dots/auto-advance) + Unified category tabs (`All`, `Anime`, `Movies`, `Series`, `Manga`, `Novel`) | Hero state cycling + tab filter tests |
| Horizontal Content Rails & 2:3 Poster Cards | `HomePage.tsx`, `screenshot_01/05` | Trending Now, Continue Watching, Popular This Season, Top Rated, Upcoming rails with poster hover & chips | 4-col Trending/Popular grid only (`Discover`), no Continue Watching rail | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api`, `zenkai-core` | Build Trending, Season Popular, Top Rated, Continue Watching, Upcoming horizontal rails | Rail rendering & card click tests |
| Bundled Offline Snapshot Fallback (`home-data.json`) | `home-data.json`, `zenkai-api/src/lib.rs` | Instant startup & offline fallback using bundled authentic snapshot | `load_bundled_home_snapshot` exists in `zenkai-api` | `IMPLEMENTED_AND_VERIFIED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-api/src/lib.rs` | Wire `load_bundled_home_snapshot` automatically when offline or AniList fails | Offline fallback unit test |
| Landing / App Marketing & Docs (`LandingPage`, `AppPage`, `DocsPage`, `SelfHostPage`) | `nyyrox2/Zenkai` | Web onboarding & docs pages | First-launch welcome banner in `Discover`; static desktop app needs no web install pitch | `NOT_APPLICABLE` | — | — | — | Keep concise native Welcome/About dialog in Settings/Updates | N/A |

---

## Section 3 — Anime

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| AniList Catalog, Trending, Seasonal, Schedule | `anilist.ts`, `SchedulePage.tsx` | Full browse, season/year/genre/format filters, weekly airing day grouping | Catalog (1 query) + flat Schedule w/ raw Unix epoch string | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/lib.rs` | Rich catalog filters (Genre/Year/Format/Status/Sort) + formatted day-grouped Schedule + Countdown timers | AniList filter query + time-format unit tests |
| Anime Details (Characters, Relations, Filler, Trailer, Watchlist) | `DetailsPage.tsx`, `screenshot_03` | Hero banner, synopsis, genres, episode thumbnails grid, filler badges, circular character cast, related/recommended anime, Watchlist dropdown | Basic text title, description, numbered episode button list, Watchlist button; lacks banner layout, thumbs, cast, relations, filler flags | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/lib.rs`, `server/handler.js` | Port `DetailsPage` layout: banner + poster, episode thumbnails/titles/filler badges (`/api/filler`), cast & relations, in-app Download Episode buttons | `animesalt`/`filler`/AniList details tests |
| Episode Stream & Server Resolution (`/api/servers`, `/api/stream`, Sub/Dub) | `server/handler.js`, `animesalt.js`, `flixcloud.js`, `direct-stream.js` | Resolves MegaPlay, AnimeSalt/ACDN, FlixCloud/Reanime, Anikoto HLS/MP4 + Referer proxy + intro/outro skip timestamps + VTT subtitles | **Missing** — Player requires manual/local URL input (`episode_input` only changes number, no resolver!) | `MISSING` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/` (new `anime_stream.rs`) | Implement SSRF-checked native resolvers for servers (`animesalt`, `flixcloud`, `megaplay`, `direct-stream`) + local HTTP header-rewriting HLS proxy for `libmpv` headers (`Referer`/`Origin`) | Live + mocked resolver parsing tests + local proxy SSRF tests |
| Jikan & Kitsu Metadata Fallbacks | `jikan.ts`, `kitsuFallback.ts`, `mapping.js` | Fallback when AniList rate-limits (429) or lacks episode thumbs/MAL cross-IDs (`anibridge`, `arm`) | **Missing** | `MISSING` | P1 | — | `zenkai-api/src/` | Implement `jikan` + `kitsu` + `arm`/`anibridge` mapping fallback in `zenkai-api` | Contract & rate-limit fallback unit tests |
| Web Embed Frames (`EmbedPage`, `/api/embed/*`) | `EmbedPage.tsx` | Third-party iframe embed | **Excluded in native Rust** (Desktop Rust uses `libmpv` direct stream resolution without insecure webview iframes) | `NOT_APPLICABLE` | — | — | — | Native `libmpv` replaces iframe embeds cleanly | N/A |

---

## Section 4 — Manga

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Multi-Source Manga Home, Browse & Search (6 Providers) | `mangaModels.ts`, `MangaHomePage.tsx`, `server/manga.js` | Supports `weebcentral`, `demonicscans`, `comick`, `manhua`, `asura`, `mangadex` with provider tabs (`screenshot_05`) | **Partial** — `mangadex` chapters/pages only via AniList search; no `MangaHome`, no `MangaBrowse`, 5 sources missing | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/` (new `manga.rs`) | Add `MangaHome` & `MangaBrowse` routes + all 6 source adapters (`weebcentral`, `demonicscans`, `comick`, `manhua`, `asura`, `mangadex`) with provider tabs | Parser unit tests per source + `MangaSource` normalization tests |
| Manga Details & Provider Switcher + "Watch Anime Adaptation" | `MangaDetailsPage.tsx`, `screenshot_05` | Multi-source provider pills, chapter list, jump to anime adaptation, offline chapter download button | Only shows MangaDex chapters inside `Route::Details` | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/manga.rs`, `zenkai-core` | Rich Manga Details view with provider switcher, chapter sort, offline cache button, anime adaptation link | Details UI + chapter caching tests |
| Manga Reader (Single / Strip / Double, RTL/LTR, Zoom, Offline) | `MangaReaderPage.tsx` | Single/Long-strip/Double-page, RTL/LTR flip, zoom %, `Arrow`/`Space`/`[ ]` shortcuts, offline cached pages | Single/strip/double, RTL/LTR, zoom, `Retry`, `manga_progress` SQLite persistence work; offline chapter reading & keyboard shortcuts incomplete | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core/src/storage.rs` | Wire `offline_chapters` cache fallback + `[/]` chapter & arrow page keyboard shortcuts + floating reader HUD | Offline chapter read + shortcut unit tests |

---

## Section 5 — Movies & TV

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Movies & TV Home, Browse, Monochrome Theme (`#000000`) | `MoviesHomePage.tsx`, `MoviesBrowsePage.tsx`, `screenshot_01` | Dedicated Movies & TV section with pitch-black `#000000` / crisp white `#f5f5f7` monochrome palette, Trending/Popular/Top Rated Movies & Series | `Discover` has a `"Movies"` pill that only queries AniList `ANIME` format `MOVIE`! Zero TMDB catalog | `MISSING` | P0 | `zenkai-ui/src/main.rs`, `theme.rs` | `zenkai-api/src/` (new `tmdb.rs`, `movies.rs`) | Build `MoviesHome` & `MoviesBrowse` with monochrome theme override + real TMDB trending/popular/genre endpoints | TMDB parser + monochrome contrast tests |
| Movie & TV Series Details (Seasons, Episodes, Cast, Trailers) | `MovieDetailsPage.tsx`, `tmdbDirect.ts` | Backdrop hero, season selector, episode list with stills, runtime/certification, cast, similar titles | **Missing** | `MISSING` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/tmdb.rs` | Build `MovieDetails` route with season/episode picker and cast/recommendations | Season/episode fetch tests |
| Movie & TV Stream Resolution + OpenSubtitles | `server/moviebox.js`, `MovieWatchPage.tsx`, `opensubtitles-v3.strem.io` | Multi-server stream resolution (`moviebox`, fallback sources) + automatic OpenSubtitles Stremio subtitle tracks | **Missing** | `MISSING` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/movies.rs`, `zenkai-media` | Port `moviebox` native stream resolver + OpenSubtitles fetch directly into `Player` with server picker | MovieBox signature/URL parser + subtitle load tests |

---

## Section 6 — Novel & Reading

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Online Novel Home, Search & Details (`Lnori`, `NovelFire`, `NovelFull`, `WebNovel`) | `NovelHomePage.tsx`, `NovelDetailsPage.tsx`, `server/novel.js`, `screenshot_02` | Browse/search 4 online sources with rankings/popular/latest shelves, volume covers, chapter lists, offline download | **Missing** (`Route::NovelReader` only opens local `.txt/.md/.html` files from disk) | `MISSING` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/` (new `novel.rs`), `zenkai-core` | Add `NovelHome` & `NovelDetails` routes + port all 4 `server/novel.js` source scrapers/APIs + Referer image fetch | Novel HTML/JSON parser unit tests + E2E browse/read flow |
| Online + Local Novel Reader (Typography, Themes, Offline Cache, Shortcuts) | `NovelReaderPage.tsx` | Font size, width, line-height, Dark/Sepia/Paper themes, chapter drawer, bookmarks, offline chapter cache, `←/→/[ ]` | Local `.txt/.md/.html` parser with XSS strip, font/width/line-height/theme/bookmarks + SQLite `novel_progress` work | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs`, `novel_parser.rs` | `zenkai-core/src/storage.rs` | Connect online `NovelChapter` text + `offline_chapters` cache + chapter drawer + `←/→/[ ]` shortcuts | Online + offline chapter state + sanitizer fuzz tests |

---

## Section 7 — Search & Discovery

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Unified Cross-Media Search (`FindPage` / `UnifiedSearchModal`) | `FindPage.tsx`, `UnifiedSearchModal.tsx` | Simultaneous search lanes: Anime (AniList), Movies & TV (TMDB), Manga (all 6 providers), Novels (all 4 providers) | `Discover` search searches AniList only (Anime OR Manga depending on tab) | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/` | Implement `Find` route / Unified Search modal fanning out async queries across AniList, TMDB, Manga, and Novels | Multi-source aggregation & debounced cancellation tests |
| Advanced Catalog Filtering (`CatalogPage` / `MoviesBrowsePage` / `MangaBrowsePage`) | `CatalogPage.tsx` | Filter by Genre, Year, Season, Format, Status, Sort | Sort dropdown (`TRENDING_DESC`, etc.) + simple Media/Format tab only | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-api/src/lib.rs` | Add Genre/Year/Season/Status filter bar and multi-tag filter chips | GraphQL filter variable construction tests |

---

## Section 8 — Media Player

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Native Playback (`libmpv` + Software/GPU Fallback) | `WatchPage.tsx`, `MovieWatchPage.tsx` | HTML5 + hls.js + WebGPU upscaling | `MpvEngine` dynamic `libmpv` load, play/pause/seek/volume/fullscreen/PiP-mini, software fallback if GPU fails | `IMPLEMENTED_AND_VERIFIED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-media/src/mpv.rs` | Integrate directly with resolved Anime/Movie episode streams & local downloads | Existing `mpv` + PiP tests |
| Audio (Sub/Dub) & Multi-Server Switching + Proxy | `WatchPage.tsx`, `server/handler.js` | Switch Sub/Dub audio and server (`MegaPlay`, `AnimeSalt`, `FlixCloud`, `MovieBox`) seamlessly preserving timestamp | **Missing** (no resolved stream servers; single `audio_track` / manual URL) | `MISSING` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/`, `zenkai-media` | Server selector + Sub/Dub switcher in Player HUD that re-resolves stream and seeks to preserved timestamp | Timestamp preservation & failover test |
| Subtitles (Embedded + External VTT/SRT/ASS + Delay + Styling) | `WatchPage.tsx`, `subtitles.rs` | Track selector, OpenSubtitles / API subtitle tracks, subtitle delay offset, font scale | `subtitles.rs` parser/sanitizer + `preferred_sub_track` + `subtitle_delay` field | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-media/src/{mpv,subtitles}.rs` | Load remote VTT/SRT tracks from `/api/subtitles` & OpenSubtitles into `libmpv` (`sub-add`) and expose delay control in Player HUD | External VTT load + delay command tests |
| Skip Intro / Outro (`Tab`) & Auto-Next Episode Countdown | `WatchPage.tsx`, `keys.ts` | Fetches intro/outro timestamps, shows "Skip Intro" / "Skip Outro" overlay button (`Tab`), 5s auto-next countdown at EOF | `auto_next_episode` toggle in `AppSettings`, no intro/outro timestamps or overlay skip button wired | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api/src/` | Wire intro/outro window display + `Tab` skip seek + EOF auto-next countdown overlay | Skip window bounds + EOF next-episode test |
| In-Player Episode Drawer & Comments Panel | `WatchPage.tsx`, `screenshot_04` | Quick episode switcher inside player + episode comments | Simple Prev/Next Ep buttons only | `PARTIALLY_IMPLEMENTED` | P2 | `zenkai-ui/src/main.rs` | `zenkai-api` | Collapsible side drawer in Player for quick episode selection | Drawer toggle & selection test |
| WatchParty & Voice Call (`WatchPartyPage`, `CallPage`) | `WatchPartyPage.tsx`, `CallPage.tsx`, `watchRooms.ts` | Supabase Realtime room sync + WebRTC P2P voice/video sync | Explicitly stubbed out ("stay isolated in Electron fallback") | `MISSING` | P3 | `zenkai-ui/src/main.rs` | `zenkai-api/src/` | Phase 8+: Supabase Realtime room polling/WS sync + playback sync state (or cleanly mark WebRTC P2P voice deferred if unimplementable without WebRTC native crate) | Room sync state unit test |

---

## Section 9 — Playback History

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Playback Progress Persistence (`playback_progress`) | `storage.ts`, `WatchPage.tsx` | Saves position & duration per AniList ID + episode every few seconds, marks watched at >=85–90% | `save_playback_progress` & SQLite table `playback_progress` implemented and tested | `IMPLEMENTED_AND_VERIFIED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-core/src/storage.rs` | Also support TMDB Movie/Series progress (`t:<type>:<id>:s<s>e<e>`) cleanly | Add movie/series progress schema/tests |
| Local & Remote History Timeline | `ProfilePage.tsx`, `ListPage.tsx` | Recent watched/read timeline + AniList episode progress sync + Ascension XP grant on watch completion | Saves local SQLite progress & awards Ascension XP (`ascension_rewards`); missing dedicated Recent History timeline UI & automatic AniList progress increment | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core`, `zenkai-api` | Auto-sync episode progress to AniList when authenticated + History view on Profile | History query & auto-sync mock test |

---

## Section 10 — Continue Watching

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Home "Continue Watching" & "Continue Reading" Shelf | `HomePage.tsx`, `MangaHomePage.tsx`, `NovelHomePage.tsx`, `screenshot_01..02` | Dedicated rail at top of Home showing active anime/movies (progress bar + "Ep X • N min left") and active manga/novels with 1-click resume | Only "Resume Last" inside `Details` (requires remembering which title you watched) + recent list inside `NovelReader` | `MISSING` | P0 | `zenkai-ui/src/main.rs` | `zenkai-core/src/storage.rs` | Add `list_continue_watching()` / `list_continue_reading()` in `zenkai-core` and render 1-click Resume cards rail on Home, Manga Home, Novel Home | Continue Watching query + Resume navigation tests |

---

## Section 11 — Watchlists & Favourites

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Watchlist CRUD & Statuses (`WATCHING`, `PLANNING`, `COMPLETED`, `PAUSED`, `DROPPED`) | `ListPage.tsx`, `anilist.ts` | Tabs by status, Anime/Manga/Movies split, progress `+1` button, score edit, AniList two-way sync | Basic list in `Route::Watchlist` with status picker & Remove; lacks status filter tabs, Movies list, cover grid, `+1` progress, full AniList import sync | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core`, `zenkai-api` | Add status tabs, cover grid cards, `+1` episode/chapter quick button, Movie watchlist support, full AniList MediaListCollection fetch/merge | List filter & AniList merge unit tests |

---

## Section 12 — User Settings

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Full Parity `AppSettings` Schema & Controls | `settings.schema.ts`, `ProfilePage.tsx`, `storage.rs` | Desktop hardware decode, GPU preference, AI upscale + preset, subtitle delay, download dir picker, Discord RPC, pause on close, theme, update channel, update server URL, reader prefs, anime-only mode | 19 fields in `AppSettings` (`storage.rs`) + UI in `Route::Settings`; lacks native OS folder picker button (`rfd`/portal) & subtle/readable grouped cards | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core/src/storage.rs` | Reorganize Settings into clean sections matching Zenkai UI + add folder picker for `download_dir` + expose all reader/player/account prefs cleanly | Settings round-trip + migration parity tests |
| AniList OAuth & Supabase Account Login/Profile | `AniListCallbackPage.tsx`, `AuthCallbackPage.tsx`, `ProfilePage.tsx`, `PublicProfilePage.tsx` | OAuth callback (`zenkai://` or localhost) + Supabase profile, avatar, banner, username selection, public profile `/u/:username` | Token paste for AniList + email/password for Supabase in `Settings`; no OAuth PKCE/deep-link auto-login UI, no `Profile` or `PublicProfile` routes | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | `zenkai-api`, `zenkai-core` | Build `Profile` & `PublicProfile` views, avatar/banner editor, AniList OAuth browser flow via `zenkai://` / local loopback | Token keyring + profile load tests |

---

## Section 13 — Themes & Appearance

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Exact Pitch-Black (`#050506`) + Crimson (`#e8294c`) + Light (`#ffffff`) + Movies Monochrome (`#000000`) | `index.css` | Dark `#050506` + `#09090b` + `#121215` + crimson `#e8294c`; Light `#ffffff` + `#dc143c`; Movies `#000000` + `#f5f5f7` | Default surface `#090b11` and default `accent_preset: "cyan"` (`#38BDF8`) in `storage.rs` | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/theme.rs`, `zenkai-core/src/storage.rs` | — | Switch default dark background to `#050506`, card `#09090b`, card-2 `#121215`; default new profiles to `crimson` (`#e8294c`); add dynamic Movies Monochrome palette; add bundled fonts (`Plus Jakarta Sans` / `Sora`) | WCAG contrast tests (`theme.rs`) across dark/light/monochrome |
| Novel Reader Themes (`dark`, `sepia`, `paper`) | `NovelReaderPage.tsx` | Dark, Warm Sepia, Paper Light surfaces | `novel_surface_style` supports `"dark"`, `"sepia"`, `"paper"` | `IMPLEMENTED_AND_VERIFIED` | P2 | `zenkai-ui/src/theme.rs` | — | Keep & refine spacing/typography | Existing theme tests |

---

## Section 14 — Downloads & Download Management

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Resumable HLS VOD & MP4 Downloader (`zenkai-media`) | `src/main/downloads/*` | Concurrent download manager, HLS segment merge, pause/resume/cancel/retry, storage usage check | SQLite `downloads` + `downloader.rs` HLS VOD/MP4 download, cancel/retry/remove implemented & tested | `IMPLEMENTED_AND_VERIFIED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-media/src/downloader.rs`, `zenkai-core` | Add Pause button alongside Cancel/Retry, free-space calculation, and "Open File / Reveal Folder" action | Existing downloader tests + Pause/Resume test |
| Context-Triggered Video/Manga/Novel Downloads | `DetailsPage.tsx`, `MangaDetailsPage.tsx`, `NovelDetailsPage.tsx` | Click "Download" directly on episode rows, manga chapters, or novel volumes/chapters; "Play Offline" from Downloads | Only manual URL paste input in `Route::Downloads`; zero integration from Anime/Manga/Novel detail pages! | `PARTIALLY_IMPLEMENTED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-api`, `zenkai-media`, `zenkai-core` | Add Download button to every Episode row (resolves stream -> queues download) and Manga/Novel chapters (caches in `offline_chapters`), plus "Play Offline" button in `Downloads` | End-to-end mocked Episode & Chapter offline cache tests |

---

## Section 15 — External Integrations (AniList, Supabase, Discord RPC, CS3 Extensions)

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Community Feed (Likes, Comments, Categories, Author Profiles) | `CommunityPage.tsx`, `community.ts` | Categories (`All`, `General`, `Episode Talk`, etc.), rich post cards, likes, comment threads, delete/edit, clickable `@username` -> `PublicProfile` | Basic flat list + title/body post publish (`General`/`Episode Talk`/`All`) without likes, comments, media attachments, or author profiles | `PARTIALLY_IMPLEMENTED` | P2 | `zenkai-ui/src/main.rs` | `zenkai-api/src/lib.rs` | Add likes, nested comment thread view/reply, delete own post, author link to `PublicProfile` | Community CRUD & comment unit tests |
| Ascension Gamification (`AscensionPage` + Level-Up Modal + Cloud Sync) | `AscensionPage.tsx`, `SystemLevelUpModal.tsx`, `ascension.ts` | Rank tiers (`E`..`Monarch`), XP bars, Daily Quests, Milestones, Unlockable Frames/Titles/Badges, System Level-Up popup, Supabase cloud sync | Basic SQLite `xp`, `episodes_watched`, `chapters_read`, rank text (`E-Rank`..`S-Rank`) | `PARTIALLY_IMPLEMENTED` | P2 | `zenkai-ui/src/main.rs` | `zenkai-core`, `zenkai-api` | Add Rank/XP progress bar, Quest/Achievement tracker, Cosmetic Titles/Frames selector, Level-Up modal notification, Supabase cloud sync | Ascension XP/quest calculation & cloud sync tests |
| Ranking Leaderboard (`RankingPage`) & Direct Messages (`MessagesPage`) | `RankingPage.tsx`, `MessagesPage.tsx`, `ranking.ts`, `messages.ts` | Global XP/watch-hours leaderboard + 1-on-1 DM inbox & chat | **Missing** | `MISSING` | P2 | `zenkai-ui/src/main.rs` | `zenkai-api/src/` | Add `Ranking` route (Supabase leaderboard) and `Messages` route (DM conversations & send/poll) | API response deserialization + state tests |
| Discord Rich Presence (`ZENKAI_DISCORD_APP_ID` IPC) | `src/main/discord-rpc.ts`, `src/shared/ipc-contract.ts` | Native local Discord IPC socket (`discord-ipc-0..9`) setting `"Watching <Title> - Ep X"` / `"Reading <Title>"` with `rpcEnabled` toggle & retry | `rpc_enabled` boolean stored in `AppSettings` only — **zero IPC emission** | `MISSING` | P1 | — | `zenkai-core/src/` (new `discord_rpc.rs`) | Implement pure-Rust Discord local IPC socket (`discord-ipc-0`) gated by `rpc_enabled` & `ZENKAI_DISCORD_APP_ID`, firing on Play/Read/Idle | IPC framing packet serialization unit test |
| `Nyyrox/Zenkai` Extension Hub / Local CS3 Server (`zenkai-release-windows/`) | `Nyyrox/Zenkai` (`zenkai-release-windows/`) | Extension repo catalog, plugin enable/disable, CS3 provider browse/search | **Missing** | `MISSING` (Post-core Phase) | P3 | `zenkai-ui` | `zenkai-api` | Evaluate native plugin/extension JSON manifest catalog compatibility after core parity completes | Manifest parser unit tests |

---

## Section 16 — Keyboard Shortcuts

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Player, Reader & Global Shortcuts + `?` Help Overlay | `keys.ts`, `ShortcutsHelp.tsx` | `?` help modal; `/` & `Ctrl+K` search; `Alt+←/→` history; `F11` fullscreen; Player (`Space`/`K`, `←/→`, `J/L`, `↑/↓`, `0-9`, `M`, `C`, `F`, `I`, `Tab` skip, `N/P`); Manga (`←/→`, `Space`, `[/]`, `Home/End`, `F`); Novel (`←/→`, `[/]`, `Esc`) | Minimal (`Space`/`F`/etc. partial in Player); no `?` Shortcuts Help dialog; Manga/Novel keyboard shortcuts incomplete | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | — | Add global `iced::keyboard::on_key_press` subscription mapping all `SHORTCUT_GROUPS` cleanly (respecting `isTyping` when text input focused!) + `?` modal | Keyboard shortcut handler unit tests |

---

## Section 17 — Notifications & Dialogs

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| In-App Toasts, Confirm Dialogs & Update/Level-Up Modals | `App.tsx`, `UpdatePrompt.tsx`, `SystemLevelUpModal.tsx` | Dismissible toast queue, confirmation modals (remove download/clear data), non-blocking Update banner/modal, Level-Up banner | Inline status strings only (`download_status_msg`, `watchlist_sync_msg`, etc.) | `PARTIALLY_IMPLEMENTED` | P1 | `zenkai-ui/src/main.rs` | — | Add global Toast stack (auto-dismiss + action button) + modal overlay layer (Confirm, ShortcutsHelp, LevelUp, UpdatePrompt) | Toast queue & modal lifecycle unit tests |
| Desktop OS Notifications (`notify-rust` / libnotify / WinRT / macOS) | `ipc-contract.ts` (`notify:click`) | Native OS notification when download finishes or episode airs/update ready | **Missing** | `MISSING` | P2 | `zenkai-ui/src/main.rs` | `zenkai-core/src/platform.rs` | Emit native OS desktop notification on download complete / update ready (graceful no-op in headless CI) | Headless safety test |

---

## Section 18 — Update Mechanism

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| Ed25519 Signed Update Manifest + Digest Verify + Atomic Swap + Self-Health Rollback | `src/main/updater.ts`, `zenkai-core/src/updater.rs` | Checks update server + GitHub releases, verifies Ed25519 + SHA-256, downloads, swaps, rolls back on failure | Implemented in `zenkai-core/src/updater.rs` & wired into `Route::Updates` | `IMPLEMENTED_AND_VERIFIED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-core/src/updater.rs`, `zenkai-api` | Surface startup non-blocking update check banner/toast (respecting `ZENKAI_DISABLE_STARTUP_UPDATE_CHECK=1`) | Existing `updater` tests + startup check flag test |

---

## Section 19 — Storage & Migration

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| SQLite v6 Schema + Electron LevelDB/IndexedDB/Settings Importer + OS Keyring | `zenkai-core/src/{storage,migration,chromium,leveldb,keyring_store}.rs` | Stores data in `settings.json`, Chromium LevelDB, IndexedDB (`zenkai_offline`) | Full SQLite v6 persistence + verified Electron migrator + SHA-256 audit log + OS keyring secrets | `IMPLEMENTED_AND_VERIFIED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-core/src/` | Extend SQLite schema v7 for TMDB Movie/Series playback progress, Continue Watching/Reading composite index, and user profile/UI prefs (`sidebar_collapsed`) | Migration v6->v7 + query unit tests |

---

## Section 20 — GPU Processing & Video Enhancement

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| `wgpu` Adapter Enumeration, Anime4K WGSL Presets, CNNx2M & Live Fail-Safe | `src/main/gpu.ts`, `src/renderer/src/shaders/*`, `zenkai-gpu/src/*` | WebGPU live shader pipeline + software canvas fallback | `wgpu` adapter probe + `fast`, `denoise`, `modeA`, `modeB`, `modeC`, `modeAA` + `CNNx2M` + `Diagnostics` benchmark + fail-safe software fallback | `IMPLEMENTED_AND_VERIFIED` | P0 | `zenkai-ui/src/main.rs` | `zenkai-gpu/src/*` | Ensure `ai_upscale` + `upscale_mode` preset selector is accessible directly inside Player HUD as well as Settings/Diagnostics | Existing GPU preset + fail-safe tests |

---

## Section 21 — OS Integration

| Feature | Auth Source | Electron / Web Behavior | Current Rust Behavior | Status | Priority | UI Files | Backend Files | Required Work | Test Needed |
|---|---|---|---|---|---|---|---|---|---|
| System Tray Icon & Context Menu (`Show`, `Play/Pause`, `Updates`, `Quit`) | `src/main/tray.ts` | Tray icon w/ Show, Play/Pause, Check Updates, Quit; graceful skip if desktop lacks AppIndicator | **Missing** | `MISSING` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core/src/platform.rs` | Add `tray-icon` integration with Show / Play-Pause / Check Updates / Quit + graceful skip under headless Wayland/Xvfb | Headless no-panic test |
| Power Monitor (Suspend / Lock-Screen -> Auto-Pause Playback) | `src/main/power.ts` | `powerMonitor` pauses playback on OS suspend/screen-lock | **Missing** | `MISSING` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core/src/platform.rs` | Listen for Linux D-Bus `PrepareForSleep`/`Lock` (or platform power hooks) and dispatch playback pause | Power event -> pause message test |
| Custom Protocol Deep Link (`zenkai://`) & Single-Instance Focus | `src/main/protocol.ts` | `zenkai://auth?token=...` single-instance IPC handoff + token redaction in logs | **Missing** | `MISSING` | P1 | `zenkai-ui/src/main.rs` | `zenkai-core/src/platform.rs` | CLI argv `zenkai://` parsing + local single-instance socket forwarding to focus window & pass auth token securely | Deep-link URL parser & redaction unit tests |
| Native File / Folder Dialogs (`pickDownloadDir`, Local Novel/Video) | `src/main/ipc/settings.ipc.ts` | Native OS file/folder chooser dialog | Manual text input only for novel path / download dir! | `MISSING` | P1 | `zenkai-ui/src/main.rs` | `zenkai-ui` (`rfd` crate) | Add native file/folder picker (`rfd::AsyncFileDialog`) for Download Directory, Local Video, and Local Novel | Dialog wrapper check |

---

## Vertical-Slice Implementation Roadmap (Phases 2–8)

Each slice delivers **real backend logic (`zenkai-api` / `zenkai-core` / `zenkai-media`) + native UI (`zenkai-ui`) + unit/integration tests**, compiled and verified before advancing.

1. **Slice 1 — Design System, Navigation Shell & Home/Continue Watching Parity (Phase 2)**
   - Unify `theme.rs` & `AppSettings` to authentic Zenkai tokens (`#050506` dark bg, `#09090b` card, `#121215` card-2, `#e8294c` crimson default, `#ffffff` light, `#000000` Movies monochrome), bundle typography, and rebuild collapsible grouped `DesktopSidebar` with live badge & profile pill.
   - Add SQLite schema v7 `continue_watching` / `continue_reading` queries (`zenkai-core`) and rebuild `Home` (`HomePage` / `UnifiedHome`) with multi-slide Hero Carousel, Continue Watching/Reading rail, Trending/Season/Top/Upcoming horizontal rails, and instant snapshot fallback.
2. **Slice 2 — Anime Stream Resolution, Player HUD Parity & Episode Downloads (Phase 3)**
   - Implement authentic SSRF-guarded Anime stream resolvers (`animesalt`/`acdn`, `flixcloud`, `megaplay`, `direct-stream`), local header-rewriting HLS proxy for `libmpv`, `/api/filler` & Jikan/Kitsu fallback (`zenkai-api`).
   - Rebuild `Details` page (backdrop hero, episode grid w/ thumbnails & filler tags, Download Episode button, characters, relations) and `Player` HUD (Server & Sub/Dub switcher preserving position, external VTT/SRT subtitle loader + delay, Skip Intro/Outro `Tab` + auto-next countdown, episode drawer, in-player Anime4K preset selector).
3. **Slice 3 — Movies & TV Full Section (TMDB + MovieBox + Monochrome Theme) (Phase 4)**
   - Add `zenkai-api::tmdb` & `zenkai-api::movies` (`moviebox` resolver + OpenSubtitles Stremio tracks) and SQLite movie/series playback progress.
   - Build `MoviesHome`, `MoviesBrowse`, and `MovieDetails` routes under automatic monochrome `#000000`/`#f5f5f7` theme, wired straight into `Player`.
4. **Slice 4 — Multi-Source Manga & Online Novels Complete Parity (Phase 5)**
   - Expand `zenkai-api` to all 6 Manga sources (`weebcentral`, `demonicscans`, `comick`, `manhua`, `asura`, `mangadex`) and all 4 Online Novel sources (`novelfire`, `novelfull`, `webnovel`, `lnori` + Referer image fetch).
   - Build `MangaHome`, `MangaBrowse`, `MangaDetails` (provider switcher, chapter download into `offline_chapters`, Watch Anime Adaptation link), `NovelHome`, `NovelDetails`, and upgrade `MangaReader` + `NovelReader` for online + offline reading + shortcuts.
5. **Slice 5 — Unified Search, Rich Watchlists, Schedule & Profiles/Account Auth (Phase 6)**
   - Build `Find` (`Ctrl+K`/`/`) multi-lane cross-media search modal/page, full Catalog filters, day-grouped formatted `Schedule`, richer `Watchlist` tabs & `+1` sync, `Profile` & `PublicProfile` views, and AniList OAuth loopback/`zenkai://` flow.
6. **Slice 6 — Community Social, Ascension Gamification, Ranking & Direct Messages (Phase 7)**
   - Upgrade `Community` (likes, comments, delete, author links), `Ascension` (XP bars, quests, milestones, frames/titles, Level-Up modal, Supabase cloud sync), and add `Ranking` leaderboard + `Messages` 1-on-1 DM inbox.
7. **Slice 7 — Keyboard Shortcuts Modal, Notifications, Native File Pickers & OS Integrations + Final Acceptance (Phase 8)**
   - Implement global shortcut routing & `?` `ShortcutsHelp` modal, Toast/Confirm overlays, native `rfd` file/folder pickers, Discord Rich Presence (`discord-ipc-0`), Tray icon, Suspend/Lock power pause, `zenkai://` single-instance IPC, optional Extension Hub evaluation, and complete final verification reports (`UI_PARITY_RESULTS.md`, `RUST_BACKEND_PARITY.md`, `IMPLEMENTATION_PROGRESS.md`, `FINAL_PRODUCT_ACCEPTANCE.md`).
