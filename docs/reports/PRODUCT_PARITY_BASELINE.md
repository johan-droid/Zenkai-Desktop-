# Zenkai Desktop — Phase 0 Product Parity Baseline Audit

**Date:** 2026-12-08  
**Target Workspace Commit (`main`):** `ca6b03b2765b02d7c6aeb1183e825fc37b4efdbc` (Protected Electron production baseline tag/commit `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`, v1.1.1)  
**Scope:** Independent source audit of upstream Zenkai Web, `Nyyrox/Zenkai`, `Zenkai-Desktop-` (Electron), and `Zenkai-Desktop-` (Native Rust) prior to implementation slices.

---

## 1. Repository Discovery & Authoritative Source Verification

Every reference repository, branch, and release identifier was inspected directly rather than assumed to be identical:

| Reference Target | Verified URL / Location | Verified Commit / Tag / Branch | Role & Reality Check |
|---|---|---|---|
| `johan-droid/Zenkai-web` | `https://github.com/johan-droid/Zenkai-web` | **HTTP 404 — Repository Not Found** | Referenced in task brief, but unreachable at that slug. Per `docs/upstream/sync-manifest.json`, canonical Zenkai Web lives at `nyyrox2/Zenkai`. |
| `johan-droid/Zenkai` | `https://github.com/johan-droid/Zenkai` | `2afe72f` (`main`) | Unrelated/legacy repo (Discord bot / Zenkai-Vault / Zenkai-MCP); not the Zenkai media web client. |
| **Zenkai Web (Canonical)** | `https://github.com/nyyrox2/Zenkai` | **`376c1bd`** (`main`) | Canonical web frontend (React 19 + Vite + Tailwind, 38 pages under `src/pages/`, 12 service modules under `src/services/`). Directly mirrors `Zenkai-Desktop-` renderer + backend contracts. |
| **`Nyyrox/Zenkai` (`main`)** | `https://github.com/Nyyrox/Zenkai` | **`7e504a8`** (`main`), releases `v1.7.6`, `v1.7.5-beta.*`, `v1.7.4`, **`v1.1.1-windows`** | Primary Android app documentation/releases + visual showcase (`screenshots/screenshot_01..05.png`) + **`zenkai-release-windows/`** Windows Electron fork extending `Zenkai-Desktop-` with 43 pages, CloudStream (`cs3-runtime`), DoH DNS, local HTTP server (`48912–48920`), and MovieBox/TMDB subs. |
| **`Nyyrox/Zenkai` (`tmdb-cf-gateway`)** | `https://github.com/Nyyrox/Zenkai` (`tmdb-cf-gateway`) | Branch `tmdb-cf-gateway` | Android/Capacitor/Jetpack Compose client & Gradle source + `zenkai-helper` Cloudflare TMDB gateway integration (out-of-scope Android build plumbing, useful as mobile parity reference). |
| **Zenkai Desktop (Electron)** | `johan-droid/Zenkai-Desktop-` (`src/`, `server/`) | `ce68f2a` (v1.1.1 Electron baseline), repo `ca6b03b` | Protected production Electron app: 39 renderer pages, 16 `server/*.js` API/stream resolvers & SSRF proxy, 9-namespace IPC preload bridge, tray, global shortcut, Discord RPC, signed updater, WebGPU/Anime4K live player. |
| **Zenkai Desktop (Native Rust)** | `johan-droid/Zenkai-Desktop-` (`rust/crates/*`) | `ca6b03b` + working-tree UI preview edits (`lib.rs`, `main.rs`, `theme.rs`) | Native Rust workspace (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui` on `iced 0.13`): SQLite v6 + Electron migration + OS keyring + `libmpv` + `wgpu` Anime4K + Ed25519 signed updater, **currently missing major UI, streaming resolver, Movies/TV, multi-source Manga/Novel, social, and OS-integration parity**. |

---

## 2. Divergence & Conflict Resolution Between Sources

Where `nyyrox2/Zenkai`, `Nyyrox/Zenkai`, and `Zenkai-Desktop-` (Electron) diverge, the table below records the verified difference and authoritative desktop source of truth:

| Domain | `nyyrox2/Zenkai` (`376c1bd`) | `Nyyrox/Zenkai` (`7e504a8`) | `Zenkai-Desktop-` Electron (`ce68f2a`) | Selected Source of Truth for Native Rust Desktop |
|---|---|---|---|---|
| **Core Web/Desktop UI & Design Tokens** | 38 React pages (`#050506` pitch-black dark, `#e8294c` crimson, Movies `#000000` monochrome) | Adds 4 extra pages in `zenkai-release-windows/`: `UnifiedHomePage`, `DiscoverPage`, `ExtensionDetailsPage`, `ExtensionWatchPage` + `ExtensionHubPanel` | 39 React pages (38 web + `DownloadsPage`) + `DesktopSidebar` (`224px`/`68px` rail) | **UI/Tokens**: `Zenkai-Desktop-` Electron + `nyyrox2/Zenkai` tokens (`#050506`, `#09090b`, `#121215`, `#e8294c`, Movies `#000000`); adopt `UnifiedHome` + Extension Hub cleanly where applicable. |
| **Downloads & Offline Engine** | Web IndexedDB offline manga/novel cache (`zenkai_offline`) | Inherits Electron download UI + local cache | Electron IPC `downloads:*` (HLS VOD + MP4 downloader, pause/resume/retry/storage quota, `zenkai_offline`) | **`Zenkai-Desktop-` Electron + `zenkai-media` downloader** (real local disk + SQLite persistence). |
| **Desktop Shell & Security** | Browser SPA only (`SelfHostPage`, Web App) | Adds local HTTP server `48912..48920` + DoH DNS + CS3 JVM/JS extension runtime (`zenkai-release-windows`) | Strict Electron contextIsolation + sandbox + tray + powerMonitor + `zenkai://` deep link + Discord RPC + Ed25519 updater | **`Zenkai-Desktop-` Electron desktop security & OS contracts** (no nodeIntegration, strict SSRF, Ed25519 verification). CS3/Extensions documented as `Nyyrox/Zenkai` Windows extension parity track. |
| **Anime Stream Resolution** | `/api/servers`, `/api/stream`, `/api/subtitles` (`server/*.js`: AnimeSalt, ACDN, FlixCloud/Reanime, DirectStream/Anikoto, MegaPlay) | Adds CS3 extension extractors + `moviebox-resolver.ts` fallback | Identical `server/handler.js` + `server/*.js` SSRF-guarded resolvers & `/proxy` | **`server/handler.js` & `server/*.js` endpoints ported into native `zenkai-api` Rust resolver + SSRF check**. |
| **Movies & TV** | TMDB via `/api/movies/*`, `/api/movies/search`, `/api/movies/stream`, OpenSubtitles | Dedicated TMDB CF Gateway (`tmdb-cf-gateway`) + local `moviebox-resolver.ts` + `tmdb-subs.ts` | `server/tmdb.js` + `server/moviebox.js` + `src/renderer/src/services/movies.ts` + `tmdbDirect.ts` + monochrome `#000000` UI | **TMDB (`api.themoviedb.org` / `/api/movies/*`) + `server/moviebox.js` + OpenSubtitles Stremio addon** in monochrome Movies & TV mode. |
| **Manga Providers** | 6 sources (`MANGA_SOURCES`): `weebcentral`, `demonicscans`, `comick`, `manhua`, `asura`, `mangadex` (`server/manga.js`) | Same + extension search/browse hooks | Identical 6 sources (`src/renderer/src/lib/mangaModels.ts`, `server/manga.js`, `server/mangadex.js`, `server/demonicscans.js`) | **Multi-provider `zenkai-api` manga module** supporting all 6 sources (Rust currently only implements `mangadex`). |
| **Novel Providers** | 4 sources (`NOVEL_SOURCES`): `novelfire`, `novelfull`, `webnovel`, `lnori` (`server/novel.js`) | Same (`screenshot_02.png` confirms `Lnori \| NovelFull \| NovelFire`) | Identical 4 online sources + `NovelHomePage`, `NovelDetailsPage`, `NovelReaderPage` | **Online multi-source `zenkai-api` novel module + safe local `.txt/.md/.html` reader** (Rust currently only supports local files). |
| **Out-of-Scope / Platform-Excluded** | — | Android Jetpack Compose / APK (`tmdb-cf-gateway` Android build, mobile banner, Touch gestures) | `mobileAppBanner` explicitly hidden in `src/preload/index.ts:76` | **Android/APK builds & mobile-only UI are NOT_APPLICABLE** on desktop Rust; third-party HTML embed iframes stay external/native-player resolved. |

---

## 3. Authoritative Inventory by Layer

### 3.1 UI Pages & Routes Inventory

#### A. Electron / Canonical Web (`39` pages in `src/renderer/src/pages/` + `4` Windows Nyyrox extensions)
1. **Discovery & Home:** `LandingPage` (`/`), `HomePage` (`/home` - hero carousel, Continue Watching, trending/seasonal/top-rated rails), `CatalogPage` (`/catalog`, `/browse`), `FindPage` (`/find` - unified cross-media search), `SchedulePage` (`/schedule` - weekly airing grid).
2. **Anime:** `DetailsPage` (`/anime/:id` - backdrop hero, episodes w/ thumbnails, filler flags, server/sub/dub selector, characters, relations, watchlist), `WatchPage` (`/watch/:id/:ep` - player, intro/outro skip, server switch, episode drawer, comments, auto-next), `EmbedPage` (`/embed`).
3. **Movies & TV:** `MoviesHomePage` (`/movies`), `MoviesBrowsePage` (`/movies/browse`), `MovieDetailsPage` (`/movies/:type/:id`), `MovieWatchPage` (`/movies/watch/:type/:id`).
4. **Manga:** `MangaHomePage` (`/manga`), `MangaBrowsePage` (`/manga/browse`), `MangaDetailsPage` (`/manga/:id`), `MangaReaderPage` (`/manga/read/:id/:chapter`) (single/strip/double, RTL/LTR, zoom, offline cache).
5. **Novels:** `NovelHomePage` (`/novels`), `NovelDetailsPage` (`/novels/:id`), `NovelReaderPage` (`/novels/read/:id/:chapter`) (typography, themes, bookmarks, offline).
6. **Lists, Gamification & Social:** `ListPage` (`/list`, AniList/local watchlist + custom statuses), `RankingPage` (`/ranking`), `AscensionPage` (`/ascension` - Solo-Leveling Rank/XP/Quests/Badges/Titles/Frames + `SystemLevelUpModal`), `CommunityPage` (`/community`), `MessagesPage` (`/messages`), `WatchPartyPage` (`/watch-party`), `CallPage` (`/call`), `ProfilePage` (`/profile`), `PublicProfilePage` (`/u/:username`), `AuthCallbackPage`, `AniListCallbackPage`.
7. **System, Offline & Support:** `DownloadsPage` (`/downloads`), `AppPage` (`/app`), `ExtensionPage`, `ExtensionGuidePage`, `DocsPage`, `SelfHostPage`, `SupportPage`, `BustedPage`, `NotFoundPage`.
8. **`Nyyrox/Zenkai` Windows Extensions (`zenkai-release-windows/`):** `UnifiedHomePage`, `DiscoverPage`, `ExtensionDetailsPage`, `ExtensionWatchPage`, plus modals `ExtensionHubPanel`, `PlayerStreamTools`, `UnifiedSearchModal`.

#### B. Current Rust `zenkai-ui` (`13` routes in `rust/crates/zenkai-ui/src/main.rs`)
- `Route::Discover` (Hero spotlight card + 4-col poster grid working-tree edit, Anime/Movies/Manga tabs, sort dropdown, paging)
- `Route::Schedule` (plain text list with raw Unix timestamp `entry.airing_at`)
- `Route::Watchlist` (SQLite + basic AniList status update)
- `Route::Details` (title/description/episodes/manga chapters; no character gallery, no Watch Anime / related links, no rich hero backdrop layout)
- `Route::MangaReader` (MangaDex only, single/strip/double, RTL/LTR, zoom)
- `Route::NovelReader` (local `.txt/.md/.html` files only — zero online `novelfire`/`novelfull`/`webnovel`/`lnori` browsing/reading!)
- `Route::Player` (embedded `libmpv` + `wgpu` Anime4K, manual URL/local file, missing resolved `/api/stream` server/sub/dub pipeline, missing skip intro/outro buttons wired from API, missing episode drawer)
- `Route::Downloads` (manual URL paste + SQLite progress; not integrated as "Download Episode/Chapter" action from Details/Manga/Novel)
- `Route::Community` (Supabase feed text list; note in UI explicitly defers WatchParty/Call/NovelReader/Embed)
- `Route::Ascension` (XP/level/episodes/chapters counters; lacks quests, milestones, frames/titles, cloud sync)
- `Route::Diagnostics` (GPU/VA-API/Vulkan/Anime4K adapter benchmark)
- `Route::Updates` (GitHub release check + Phase 8.5 Ed25519 signed update server UI)
- `Route::Settings` (AppSettings toggles, Electron migration trigger, AniList/Supabase auth)

---

### 3.2 Visual & Design Token Comparison (`src/renderer/src/index.css` vs `rust/crates/zenkai-ui/src/theme.rs`)

| Token / Layout Property | Electron / Zenkai Web (`index.css` & `DesktopSidebar.tsx`) | `Nyyrox/Zenkai` (`screenshots/screenshot_01..05.png`) | Current Rust `zenkai-ui` (`theme.rs`) | Gap |
|---|---|---|---|---|
| **Dark Surface Background** | `--background: #050506`, `--card: #09090b`, `--card-2: #121215` | Pitch black `#050506` + elevated dark glass cards | `#090b11` (slate-navy) in `theme.rs` (earlier `main` dark surface `#0B0E17`) | Surface hue mismatch (`#090b11` vs true `#050506`) |
| **Monochrome Movies Theme** | `#000000` bg, `#0a0a0a` card, `--accent: #f5f5f7`, `--accent-fg: #0b0b0e` | Monochrome white CTA pills & badges on Movies (`screenshot_01`) | None (single accent everywhere) | Movies section & monochrome theme missing |
| **Primary Brand Accent** | `--accent: #e8294c` (Crimson), light `--accent: #dc143c` | Crimson/Red on Anime, White on Movies/Novels/Manga | Defaults to `"cyan"` (`#38BDF8`) in `storage.rs:73`; supports `cyan/violet/emerald/crimson` | Default preset is Cyan instead of Crimson `#e8294c` |
| **Typography & Fonts** | `Plus Jakarta Sans`, `Sora` / `Outfit` / `Syne` display, `JetBrains Mono` | Display bold hero titles, crisp clean muted metadata | Default Iced `SansSerif` (`16px`) | No bundled brand fonts loaded in `zenkai-ui` |
| **Sidebar Navigation** | Collapsible `224px`/`68px`, grouped (`MAIN` / `MORE`), `3px` active left indicator bar, download count badge | Left rail or bottom/header nav + search trigger | Flat 13 grey buttons stacked on `180px` solid panel | Missing grouped rail, collapse toggle, badge, profile pill |
| **Media Cards & Hero** | Full-bleed backdrop carousel w/ gradient scrim, white pill CTA (`Watch now`), horizontal scrollable rails, 2:3 poster grid with hover elevation & score/episode chips | Verified in `screenshot_01..05.png` (Hero + Continue Watching + 2:3 cards + source tabs + episode thumbnails) | Working-tree adds basic 1 HeroCard + 4-col grid on Discover; all other pages remain plain text lists | Still lacks carousel, Continue Watching rail, provider tabs, episode thumbnails, circular cast cards |

---

### 3.3 Backend & External API Inventory

| API / Service | Endpoints / Hosts Verified in `server/` & `src/renderer/src/services/` | Electron Status | `zenkai-api` Rust Status |
|---|---|---|---|
| **AniList GraphQL** | `https://graphql.anilist.co` (Trending, Seasonal, Top, Search, Details, AiringSchedule, Viewer, SaveMediaListEntry) | Implemented | **Implemented** (`zenkai-api`: 9 functions) |
| **Bundled Fallback Snapshot** | `public/home-data.json`, `public/anime-mapping.json` | Implemented | Partial (`load_bundled_home_snapshot` in `zenkai-api`; `anime-mapping.json` unused) |
| **Jikan & Kitsu Fallbacks** | `https://api.jikan.moe/v4`, `https://kitsu.io/api/edge/*` | Implemented (`jikan.ts`, `kitsuFallback.ts`) | **Missing** |
| **Anime Stream Resolvers** | `/api/servers`, `/api/stream`, `/api/subtitles`, `/api/filler` (`animesalt.js`, `acdn.js`, `flixcloud.js`, `direct-stream.js`, `handler.js`, `anibridge.eliasbenb.dev`, `arm.haglund.dev`, `animefillerlist.com`, `megaplay.buzz`) | Implemented | **Missing** |
| **TMDB & Movies/TV Streams** | `/api/movies/*`, `/api/tmdb/*`, `https://api.themoviedb.org/3/*`, `https://image.tmdb.org/t/p/*`, `server/moviebox.js` (`moviebox.ph`, `123moviesfree.club`), `opensubtitles-v3.strem.io` | Implemented | **Missing** |
| **Manga Multi-Source** | `server/manga.js`, `server/mangadex.js`, `server/demonicscans.js` (`weebcentral.com`, `demonicscans.org`, `comick.art`, `asuracomic.net`, `mangadex.org`) | Implemented (6 sources) | **Partial** (MangaDex chapters + pages only; no home/search per source or other 5 sources) |
| **Novel Multi-Source** | `server/novel.js` (`novelfire.net`, `novelfull.com`, `webnovel.com`, `lnori.com` + `/proxy`) | Implemented (4 online sources) | **Missing** (local `.txt/.md/.html` files only) |
| **Supabase Auth & Social** | Supabase REST/Auth/Realtime (Community posts, Ranking, Ascension cloud sync, Direct Messages, Profiles, WatchParty rooms) | Implemented (`supabase.ts`, `community.ts`, `messages.ts`, `ranking.ts`, `watchRooms.ts`) | **Partial** (Auth email sign-in + read/create Community posts only; no likes/comments/DMs/ranking/profile/cloud sync/rooms) |
| **Extension / CS3 Local Runtime (`Nyyrox/Zenkai`)** | `http://127.0.0.1:48912..48920`, `cs3-runtime.ts`, `doh-dns.ts`, `extension-registry.ts`, `extension-browse.ts` | Only in `Nyyrox/Zenkai` (`zenkai-release-windows`) | **Missing** |
| **GitHub & Signed Updater** | `api.github.com/repos/*`, signed manifest + Ed25519 + SHA-256 + rollback (`updater.rs`) | Implemented (electron-updater + manifest verifier) | **Implemented** (`updater.rs`, `check_github_latest_release`, signed update flow in `Updates` route) |

---

### 3.4 Storage, Migration, Media & OS Subsystems Baseline

- **SQLite (`rust/crates/zenkai-core/src/storage.rs` schema v6):** `schema_migrations`, `kv_settings`, `downloads`, `playback_progress`, `watchlist`, `ascension_state`, `ascension_rewards`, `migration_history`, `manga_progress`, `novel_progress`, `offline_chapters`, `user_identifiers`.
- **Electron Migration (`rust/crates/zenkai-core/src/{chromium,leveldb,migration}.rs`):** Imports `settings.json`, Chromium LevelDB `localStorage`, and IndexedDB (`zenkai_offline.offline_chapters`) safely with SHA-256 history tracking.
- **Credentials (`keyring_store.rs`):** OS Keyring storage for AniList/Supabase tokens (`TokenSecret`).
- **Media (`rust/crates/zenkai-media`):** `MpvEngine` dynamic `libmpv` FFI (`validate_media_url` + SSRF protection), track selection, external subtitle sanitizer (`subtitles.rs`), HLS/MP4 resumable downloader (`downloader.rs`).
- **GPU (`rust/crates/zenkai-gpu`):** `wgpu` Vulkan/DX12/Metal/GL adapter enumeration, `Anime4kPreset` (`fast`, `denoise`, `modeA`, `modeB`, `modeC`, `modeAA`), `CNNx2M`, WGSL Sobel compute shaders, benchmarks.
- **Electron OS Integrations (`src/main/*.ts`):** `createTray()` (Show, Play/Pause, Check Updates, Quit), `buildMenu()`, `registerPower()` (suspend/lock-screen -> pause), `registerProtocol()` (`zenkai://` single-instance auth callback), `globalShortcut` (`CommandOrControl+Shift+Z` quick-summon), `discord-rpc.ts` (`@xhayper/discord-rpc` via `rpc:set`/`rpc:clear`). All OS shell integrations except window state and `validate_external_url` SSRF are currently **missing** in `zenkai-ui`.

---

## 4. Key Gaps Summary & Architecture Comparison

| Architectural Aspect | Electron (`src/main` + `src/preload` + `src/renderer`) | Native Rust (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`) |
|---|---|---|
| **Process Model** | Multi-process Chromium + Node main + preload `contextBridge` + local/edge Node/Worker resolvers (`server/*.js`) | Single native Rust process + `tokio` async worker tasks + `iced 0.13` reactive Elm-style state/message loop |
| **Rendering & Player** | HTML5 `<video>` / HLS.js / WebGPU canvas shader pipeline | `iced_wgpu` GPU UI + `libmpv` native frame decode + `wgpu` Anime4K compute shaders |
| **Persistence** | Scattered (`settings.json` + Chromium `localStorage` + IndexedDB `zenkai_offline`) | Unified SQLite v6 + OS Keyring + migration importer (`zenkai-core`) |
| **Primary Parity Deficit** | Production reference (39 pages, full resolvers, rich UX) | Backend engines (`core`, `media`, `gpu`, `updater`) are largely **ahead** in safety/native perf, whereas `zenkai-api` resolvers & `zenkai-ui` views are ~70% behind in features, media endpoints, and visual polish. |

---

## 5. High-Level Parity Readiness Before Vertical Slices

- **Electron Baseline Integrity:** `src/` and `server/` remain untouched against `ce68f2a`.
- **Safe to Build Upon:** `zenkai-core` (SQLite v6, keyring, SSRF, updater), `zenkai-media` (libmpv + HLS downloader), `zenkai-gpu` (wgpu Anime4K).
- **Primary Work Needed:** Expand `zenkai-api` with authentic Anime stream resolvers, TMDB + MovieBox, Jikan/Kitsu fallbacks, 6-source Manga, 4-source Novels, and full Supabase social/sync endpoints; rebuild `zenkai-ui` screens, visual tokens, keyboard shortcuts, and desktop OS integrations (tray, power, Discord RPC, deep-link protocol) cleanly in vertical slices.
