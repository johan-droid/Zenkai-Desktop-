# Nyyrox/Zenkai — Product, UI/UX & Engineering Intelligence Analysis

**Reference Project:** `https://github.com/Nyyrox/Zenkai`
**Inspected Evidence:** GitHub repository tree, `README.md`, `CHANGELOG.md`, 33 releases (`v1.0.0` .. `v1.7.6` and `v1.0.4/1.0.5/1.1.1-windows`), Issues `#1`–`#6`, and `screenshots/screenshot_01.png` .. `screenshot_05.png`.
**Target Codebase:** `johan-droid/Zenkai-Desktop-` (`feat/rust-poc` native Rust Iced + `libmpv` + `wgpu` application).

---

## 1. Visual & UX Teardown (`screenshot_01..05.png`)

1. **`screenshot_01.png` — Edge-to-Edge OTT Hero & Continue Watching Strip**
   - Full-bleed poster/backdrop with dark gradient fade into `#000000` canvas, condensed uppercase hero title, compact pipe-delimited metadata (`RELEASED | ★ 8.0 | Movie | 2026 | Genre`), pill primary CTA (`Watch now`) paired with circular utility actions (`Bookmark`, `Info`), and a horizontal `Continue Watching` card rail with `×` quick-dismiss controls.
   - Bottom floating capsule navigation bar separates primary media categories (`Anime | Movies | Manga | Novel`) from an independent circular `Search` action.
   - **Desktop Adaptation:** Our Iced desktop shell uses a persistent left navigation rail suited to 1280×800+ desktop ergonomics, and adopts a **Continue Watching / Reading** SQLite-backed quick-resume strip on `Discover` with direct **Resume** and **Clear** (`×`) controls.

2. **`screenshot_02.png` — Novel Discovery & Multi-Source Filter Pills**
   - Consistent top-bar utility cluster (`Downloads`, `Community`, `Notifications`, `Profile`) and clean pill selectors (`All / Source / Genre`) above a crisp portrait grid.
   - **Desktop Adaptation:** Instead of unverified third-party scraped novel sites, we ship a first-class native **`NovelReader`** (`Route::NovelReader`) backed by validated local `.txt` / `.md` / stripped `.html` files, chapter heading segmentation, reading themes (`Dark` / `Sepia` / `Paper`), font-size/line-spacing/column-width sliders, bookmarking, and SQLite `novel_progress` persistence.

3. **`screenshot_03.png` — Anime Details, Airing Countdown & Key-Value Specs**
   - Prominent hero play pill (`Play Ep N`), quick watchlist + share controls, live **airing countdown badge** (`Episode N airs in Xd Yh`), and a two-column key-value `DETAILS` grid (`Status`, `Format`, `Episodes`, `Duration`, `Score`).
   - **Desktop Adaptation:** Enrich `MediaDetails` in `zenkai-api` with `nextAiringEpisode { episode airingAt }` from AniList GraphQL and render a clean airing countdown chip + structured metadata cards on `Details`.

4. **`screenshot_04.png` — Integrated Player & Rich Episode List**
   - 16:9 canvas above episode metadata, audio/filler badges, and explicit episode rows featuring episode numbers, duration, and per-episode download buttons.
   - **Critical Issue #2 & #3 Lesson:** `Nyyrox/Zenkai` Issues `#2` and `#3` report wrong episodes launching after manual selection, auto-next skipping multiple episodes, unreleased episodes appearing playable, and auto-next/skip preferences resetting on restart.
   - **Desktop Fix by Design:** Zenkai Desktop binds explicit `episode_num` state directly on play/step, persists `auto_next_episode` inside SQLite `AppSettings` (`#[serde(default)]`), caps auto-advance cleanly at valid bounds, and exposes explicit `Prev Ep` / `Next Ep` controls plus keyboard shortcuts (`Space`, `Left`/`Right`, `Up`/`Down`, `M`, `F`) and a **Compact Mini-Window / Always-on-Top** toggle (`PiP-style` desktop mode).

5. **`screenshot_05.png` — Cross-Media Adaptation Jump & Manga Reader UX**
   - `Manga` details screens surface a direct **Watch Anime Adaptation** cross-link button and clear `Start Reading` / `Latest Ch. N` CTAs.
   - **Desktop Adaptation:** Query AniList `relations { edges { relationType node { id type format title { english romaji } } } }` in `zenkai-api` so `Details` renders one-click adaptation/sequel pills (`Watch Anime` / `Read Manga` / `Sequel`), alongside an upgraded `MangaReader` supporting **Reading Mode (`Single` / `Strip` / `Double`)**, **Reading Direction (`LTR` / `RTL`)**, **Zoom (`75%`–`200%`)**, and directional keyboard shortcuts (`ArrowLeft`/`ArrowRight`/`J`/`K`).

---

## 2. Architecture & Parity Comparison Matrix

| Capability | `Nyyrox/Zenkai` (Observed via README / Releases / Issues) | Zenkai Desktop `feat/rust-poc` (Baseline Before Audit) | Decision & Status After Selective Integration |
|---|---|---|---|
| Runtime & UI | Jetpack Compose (Android `.apk`) + Electron binary shell on Windows | Pure Native Rust (`iced 0.14` + `wgpu 23` + `libmpv 2.2` + `rusqlite 0.43`) | **Keep Rust Native** — ~48 MiB RSS, 0 Node/Chromium overhead |
| GPU Video Upscaling | ExoPlayer / basic native playback (no Anime4K CNN documented) | 6-preset `wgpu` **Anime4K** (`Fast/CNNx2M`, `Denoise`, `ModeA`, `ModeB`, `ModeC`, `ModeAA`) | **Zenkai Lead Retained** — verified PSNR/SSIM parity |
| Dual-Color & Accent Themes | 14+ dark/dual-color theme presets (`v1.7.0`+) | Fixed Dark/Light Cyan theme only (`theme.rs`) | **Implemented** — 5 curated accents (`Cyan`, `Crimson`, `Gold`, `Violet`, `Sakura`) + Dark/Light in SQLite |
| `Anime-Only` Clean Mode | `v1.7.2` toggle hiding non-anime clutter | Mixed Anime/Manga navigation always shown | **Implemented** — `Anime-Only Mode` toggle persisted in `AppSettings` |
| Continue Watching / Reading | Top home strip with quick resume & dismiss | Progress saved in SQLite (`playback_progress`, `manga_progress`), hidden until opening title | **Implemented** — `Discover` Continue Watching / Reading strip with Resume & Clear |
| Cross-Media Adaptation Link | `Watch Anime Adaptation` on Manga details (`screenshot_05.png`) | Separate Discover search required | **Implemented** — AniList `relations` chips & `Next Airing` countdown on `Details` |
| Player Mini-Mode & Auto-Next | Android PiP (`v1.5.2`) + Auto-Next (broken persistence in Issue `#3`) | Full-window player only; manual episode selection | **Implemented** — `Prev/Next Ep`, persisted `Auto-Next`, `Mini PiP` (`720×440` + Always-on-Top), keyboard shortcuts |
| Manga Reader Modes | Horizontal/Vertical/Double/RTL + zoom | Single page only + Fit/Original + Dark/Paper | **Implemented** — `Single` / `Strip` / `Double`, `LTR` / `RTL`, Zoom (`75%–200%`), keyboard nav |
| Novel Reader | Third-party scraped web sources (broken in Issue `#6`) | Missing (`0` implementation) | **Implemented (Safe Local Scope)** — Local `.txt`/`.md`/`.html` reader (`validate_open_path`), chapter parser, `Dark`/`Sepia`/`Paper`, typography sliders, bookmarking, SQLite `novel_progress` |
| Community / Ascension / Telemetry | Supabase DM/Inbox/Quests/XP (`Nyyrox`) | Local SQLite Ascension XP + Supabase community feed + SSRF-safe HTTP (`rustls`) | **Keep & Expand Cleanly** |
| `.cs3` / QuickJS Scrapers & Anti-DevTools | Supported in Android `.apk` & triggered false positives (`#4`) | Rejected on security/legal grounds | **Explicitly Excluded** |
