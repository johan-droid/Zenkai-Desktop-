# Zenkai Desktop — UI Parity Results

**Date:** 2026-12-08  
**Target:** `rust/crates/zenkai-ui` (`iced 0.13`)  
**Authoritative References:** `nyyrox2/Zenkai@376c1bd`, `Nyyrox/Zenkai@7e504a8` (`screenshots/screenshot_01..05.png`), `Zenkai-Desktop-@ce68f2a`

---

## 1. Visual Design System & Shell Parity

| Area | Implemented Behavior | Verification |
|---|---|---|
| **Palette & Surfaces (`theme.rs`)** | Pitch-black `#050506` dark background, `#09090b` card, `#121215` elevated card-2, `#e8294c` crimson primary default, `#ffffff` / `#0b0b0e` light mode, `#000000` / `#f5f5f7` dynamic Movies monochrome theme | `theme::tests::all_five_accents_and_surfaces_meet_wcag_aa_contrast` (12 contrast checks pass) |
| **Grouped Collapsible Sidebar (`main.rs`)** | `212px` / `72px` toggleable rail (`sidebar_collapsed` persisted in SQLite), `MAIN` & `MORE` groups, `3px` active left indicator bar, live active download count badge, `Shortcuts (?)` button | `slice1_home_rails_carousel_and_sidebar_collapse_persist` |
| **Home / Discover (`ui_home.rs`)** | 5-slide Hero Carousel (`Prev`/`Next`/pagination dots, wide backdrop/cover artwork, `▶ Watch now` pill CTA, `Details`, `+ My List`), Continue Watching & Reading rail with progress bars, Trending/Seasonal/Top Rated/Upcoming horizontal rails + 4-col browse grid | `slice1_home_rails_carousel_and_sidebar_collapse_persist` |

---

## 2. Feature View Parity Across All Media Domains

| Domain | Implemented Views & Controls | Verification |
|---|---|---|
| **Anime (`ui_anime.rs`)** | Rich `Details` (cover/poster hero, studios, characters strip, related adaptations, episode list with streaming titles, `[FILLER]` tags, `▶ Play`, `⬇ Download`); `Player` HUD (SUB/DUB toggle, server picker, `Resolve Stream`, `Skip Intro`/`Skip Outro` overlay + `Tab`, Quick Episode Drawer, external sub loader + delay, Anime4K preset selector) | `slice2_stream_resolution_skip_intro_and_server_switch_work` |
| **Movies & TV (`ui_movies.rs`)** | Monochrome `#000000` `MoviesHome` (Featured/Movies/TV Series modes, genre & sort filters, Continue Watching Movies/TV shelf, Trending/Popular/Top Rated rails, Browse grid) & `MovieDetails` (season selector, episode list with Play/Download, cast, similar titles) | `slice3_movies_home_details_monochrome_and_progress_work` |
| **Manga (`ui_manga_novel.rs`)** | `MangaHome` (all 6 source tabs: `WeebCentral`, `Demonic Scans`, `ComicK`, `Manhua`, `Asura Scans`, `MangaDex`, search, Trending/Latest/New shelves); `MangaDetails` (provider switcher, `Read`, `⬇ Save Offline` SQLite cache); `MangaReader` (`single`/`strip`/`double`, RTL/LTR, zoom, `[`/`]` chapter shortcuts) | `slice4_multisource_manga_novel_and_offline_cache_work` |
| **Novels (`ui_manga_novel.rs`, `novel.rs`)** | `NovelHome` (4 online sources: `Lnori`, `NovelFire`, `NovelFull`, `WebNovel`, search, Rankings/Popular/Latest rails); `NovelDetails` (author, synopsis, chapter/volume list, `Read`, `⬇ Save Offline`); `NovelReader` (online + safe local `.txt/.md/.html`, Dark/Sepia/Paper themes, font/width/spacing, bookmarks) | `slice4_multisource_manga_novel_and_offline_cache_work` + `novel::tests` |
| **Search, Schedule, Watchlist, Profiles (`ui_discover_profile.rs`)** | `Find` unified 4-lane search (`Ctrl+K`), day-bucketed `Schedule` with countdowns, `Watchlist` status tabs + `+1` + AniList import, `Profile` editor + `PublicProfile` `@username` lookup | `slice5_and_6_search_watchlist_profile_ranking_and_dm_work` |
| **Social, Ascension, Ranking, DMs (`ui_social.rs`)** | `Community` (likes, nested comments, `@username` links), `Ascension` (Rank, XP bar, System Quests, cloud sync), `Ranking` Hall of Hunters leaderboard, `Messages` 1-on-1 DM inbox & thread | `slice5_and_6_search_watchlist_profile_ranking_and_dm_work` |
| **Shortcuts & Overlays (`main.rs`)** | `?` Shortcuts Help Modal, `Alt+←/→` Back/Forward history stack, `Ctrl+K` Find, `F11` Fullscreen, `Esc` dismiss, Toast banner | `slice7_shortcuts_history_modal_and_toast_work` |

---

## 3. Remaining Intentional Platform Exclusions

- WebView third-party HTML `<iframe>` embeds (`EmbedPage`) remain excluded in native Rust because `libmpv` plays resolved streams directly without insecure third-party webviews.
- WebRTC P2P voice calls (`CallPage`) and Android Jetpack Compose / APK packaging (`tmdb-cf-gateway`) remain `NOT_APPLICABLE` on native desktop.
- Live visual window screenshots of newly added routes were not captured in headless CI; UI correctness is verified by unit state/navigation tests, WCAG contrast assertions, and clean `iced 0.13` release compilation.
