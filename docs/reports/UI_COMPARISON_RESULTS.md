# Zenkai Desktop — UI Comparison Results

**Date:** 2026-12-08  
**References:** `nyyrox2/Zenkai@376c1bd`, `Nyyrox/Zenkai@7e504a8` (`screenshots/screenshot_01..05.png`), `Zenkai-Desktop-@ce68f2a`

---

## 1. Visual & Interaction Comparison

| Surface / Route | Reference UX | Native Rust (`zenkai-ui`) Implementation | Meaningful Deviations / Gaps |
|---|---|---|---|
| **Theme & Colors** | `#050506` dark bg, `#09090b`/`#121215` cards, `#e8294c` crimson, Movies `#000000` monochrome | `theme.rs` implements `#050506`, `#09090b`, `#121215`, crimson default (`"crimson"`), `#ffffff` light, `#000000` Movies monochrome | Uses Iced default system `SansSerif` font rather than bundled `Plus Jakarta Sans` / `Sora` / `JetBrains Mono` fonts. |
| **Sidebar** | `224px`/`68px` collapsible rail, `MAIN` / `MORE` groups, `3px` active bar, download badge | `212px`/`72px` collapsible rail (`sidebar_collapsed` persisted), `MAIN`/`MORE`, `3px` active bar, download badge, `Shortcuts (?)` | Compact text abbreviations (`HM`, `MV`, etc.) used in collapsed mode instead of vector SVG icons. |
| **Home / Discover** | Full-bleed hero backdrop carousel, Continue Watching, horizontal shelves | 5-slide Hero Carousel (`Prev`/`Next`/dots), Continue Watching & Reading rail, Trending/Seasonal/Top/Upcoming rails + 4-col grid | Hero uses side-by-side artwork + info card rather than full-bleed overlaid text over backdrop image. |
| **Anime Details & Player** | Backdrop hero, episode thumbnails + filler tags, Sub/Dub & server switcher, `Tab` skip, episode drawer | `ui_anime.rs` implements studios, characters, relations, episode list + `[FILLER]` + `⬇ Download`, Sub/Dub & server switcher, `Tab` skip, episode drawer, Anime4K selector | Episode thumbnails from `streamingEpisodes` are not yet rendered per episode row; live streaming blocked by Shield 401 on `zenkaii.pages.dev`. |
| **Movies & TV** | Monochrome `#000000` home/details, seasons/episodes, MovieBox + OpenSubtitles | `ui_movies.rs` renders monochrome `#000000` `MoviesHome` + `MovieDetails` + season/episode picker | Blocked against live `zenkaii.pages.dev` (`HTTP 401 SHIELD_VERIFICATION_REQUIRED`). |
| **Manga & Novels** | 6 Manga providers, 4 Novel providers, reader modes, offline chapters | `ui_manga_novel.rs` implements all 6 Manga source tabs, 4 Novel source tabs, `MangaReader` (`single`/`strip`/`double`, RTL/LTR, zoom), `NovelReader` (online + local), SQLite `offline_chapters` | Only `MangaDex` and local novel files work live without an unshielded `ZENKAI_API_BASE`. |
| **Search, Schedule, Watchlist, Profile, Community, Ranking, Messages, Settings** | `Find`, `Schedule`, `List`, `Profile`/`PublicProfile`, `Community`, `Ranking`, `Messages`, `Settings` | All routes exist in `ui_discover_profile.rs`, `ui_social.rs`, and `main.rs` | `Settings` download directory uses text input instead of native OS folder picker dialog. |

---

## 2. Live Screenshot Capture Note

- `rust/target/release/zenkai-ui --self-check` ran and exited `0` (`self-check ok version=1.1.1 ... recovered=false`).
- Multi-route automated screenshot capture (`Home`, `Sidebar`, `Details`, `Player`, `Movies`, `Manga`, `Novel`, `Search`, `Schedule`, `Watchlist`, `Profile`, `Community`, `Messages`, `Settings`) was **not possible** on this host because `grim`/`scrot`/`import`/`xdotool` are not installed and `zenkai-ui` exposes no headless route-dump CLI flag.
