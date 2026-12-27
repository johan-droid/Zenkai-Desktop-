# Zenkai Desktop — Rust Migration Feature Parity Matrix (Phase 7)

> [!NOTE]
> **Historical / Superseded:** This Phase 7 matrix tracked the earlier Iced `0.13.1` PoC and is superseded by [RUST_FEATURE_PARITY_MATRIX.md](RUST_FEATURE_PARITY_MATRIX.md). Preserved for audit history.

Status vocabulary: `NOT STARTED` | `IN PROGRESS` | `BLOCKED` | `FAILED` | `VERIFIED` | `ACCEPTED`.

---

## 1. Core Subsystems & Functional Inventory

| ID | Subsystem | Electron Baseline | Rust Implementation | Parity & Evidence | Status |
|---|---|---|---|---|---|
| **RM-01** | Storage v5, Corrupt Recovery & Electron Import | `settings.ts`, `downloads/manager.ts`, `library.ts`, `reading.ts`, `chapter-cache.ts` | `zenkai-core::storage` (`v5`), `migration.rs` | Schema v5, `v1–v4->v5` `.bak` backups, full Electron JSON + `localStorage.json` (`zk:list`/`zk:history`/`zk:reading:v1`/`zk:last:*`) migration with `--dry-run`, duplicate/malformed/unsupported (`IndexedDB`) reporting, SHA-256 idempotency, `15/15` core tests | **ACCEPTED** |
| **RM-02** | Network SSRF, Redirects, Path Containment & SHA | `server/ssrf.js`, `open-file.ipc.ts` | `zenkai-core::security`, `zenkai-api`, `downloader.rs` | `validate_external_url`, async DNS + per-hop `send_ssrf_safe_get`, `read_response_bytes_bounded`, `safe_join_within`, `cargo audit` (`0` vulns across `599` crates) | **ACCEPTED** |
| **RM-03** | Auto-Updater, Ed25519 Signing & Rollback | `src/main/updater.ts` | `zenkai-core::updater`, `tests/updater_acceptance.rs` | Detached Ed25519 manifest verification (`ed25519-dalek 3.0`), platform/expiry/anti-replay/downgrade guards, SHA-256/512, `.part` recovery, `--probe` fail -> `.prev.bak` rollback, `quick_check` | **ACCEPTED** |
| **RM-04** | Resumable HTTP/HLS Downloads + Cancel/Retry | `downloads/hls-download.ts` | `zenkai-media::downloader`, `zenkai-ui` (`Downloads`) | HTTP 206 `.part` resume, HLS segment download, UI Cancel (via `watch::Sender`) + Retry + SSRF block UI check (`p7_e2e_08`) | **ACCEPTED** |
| **RM-05** | Subtitles & `libmpv 2.2` Native Playback | `CinePlayer.tsx`, `subtitles.ts` | `zenkai-media::mpv`, `subtitles.rs`, `zenkai-ui` (`Player`) | MP4, HLS, audio/sub track select, `.srt`/`.ass` parse/sanitize, sub-delay, vol/mute/speed, seek/resume, fullscreen, `vaapi-copy` + `hwdec=no` SW fallback, `90s` 720p soak | **ACCEPTED** |
| **RM-06** | Complete `wgpu` Anime4K Suite (All 6 Presets) | `src/renderer/src/lib/upscale.ts` | `zenkai-gpu` (`anime4k_presets.rs`, `anime4k_runner.rs`) | `Fast (CNNx2M)`, `Denoise`, `ModeA`, `ModeB`, `ModeC`, `ModeAA` (79 WGSL shaders) Chrome WebGPU reference-validated across 4 scenes (`SSIM 0.9907–0.9999`) | **ACCEPTED** |
| **RM-07** | OS Keyring, Deep Links & Platform Capabilities | `tray.ts`, `protocol.ts`, Electron `safeStorage` | `zenkai-core::keyring_store`, `platform.rs` | Verify-before-store AniList + Supabase OS Keyring (`org.freedesktop.secrets`), `zenkai://` deep link parser, `SignOut` secret deletion | **VERIFIED** |

---

## 2. All 39 React Pages Coverage Matrix

| Rust / Target Area | Electron React Pages (`39`) | Implementation & Runtime Behavior | Migration Status |
|---|---|---|---|
| **Discover, Search, Sort, Pagination, Continue Strip, Movies & Manga** | `HomePage`, `FindPage`, `CatalogPage`, `MangaHomePage`, `MangaBrowsePage`, `MoviesHomePage`, `MoviesBrowsePage` (`7`) | Live AniList GraphQL (`TRENDING_DESC` / `POPULARITY_DESC` / `SCORE_DESC`, Prev/Next pages), SQLite **Continue Watching & Reading** strip (Resume/Clear), `Anime-Only Mode` filter, Movies/Manga tabs, `home-data.json` offline snapshot, stale-seq cancellation (`p8_e2e_06`) | **ACCEPTED** |
| **Schedule** | `SchedulePage` (`1`) | Live AniList airing schedule with error handling | **VERIFIED** |
| **My List (Watchlist & Sync)** | `ListPage` (`1`) | SQLite `watchlist` CRUD + status dropdown (`WATCHING`/`PLANNING`/`COMPLETED`/`PAUSED`/`DROPPED`) + live AniList `SaveMediaListEntry` sync when authenticated (`p7_e2e_11`) | **ACCEPTED** |
| **Details (Anime, Manga, Movies)** | `DetailsPage`, `MangaDetailsPage`, `MovieDetailsPage` (`3`) | AniList metadata, live **`Next Airing` countdown**, **`Related & Adaptations` cross-media jump buttons**, bookmark toggle, episode launcher, MangaDex chapter list & stale-request cancellation (`p7_e2e_03`, `06`, `p8_e2e_01`) | **ACCEPTED** |
| **Manga Reader** | `MangaReaderPage` (`1`) | MangaDex@Home streaming, **`Single` / `Strip` / `Double` spread modes**, **`LTR` / `RTL` direction** (swaps Left/Right arrows), **Zoom `75%–200%`**, `J`/`K` shortcuts, Fit/Original & Dark/Paper toggles, Retry, SQLite `manga_progress` resume (`p7_e2e_05b`, `p8_e2e_04`) | **ACCEPTED** |
| **Novel Reader (Safe Local Scope)** | `NovelReaderPage` (`1` partial local scope; web scrapers `NovelHomePage`/`NovelDetailsPage` rejected on legal/SSRF grounds) | Native **`Route::NovelReader`** for local `.txt`/`.md`/adversarially stripped `.html` files (`validate_open_path`, symlink protection, `10 MiB` cap, UTF-8 lossy guard, state-machine HTML sanitizer), Font/Width/Line Spacing, Themes (`Dark`/`Sepia`/`Paper`), Bookmark + Dismiss + `novel_progress` persistence (`parses_markdown_and_adversarial_html_novels_safely`, `p81_e2e_02`) | **VERIFIED (Local Scope)** |
| **Media Player & Diagnostics** | `WatchPage`, `MovieWatchPage` (`2`) | Native `libmpv 2.2` dynamic `track-list` discovery (`aid`/`sid`/`vid`, lang/title/codec/selected/external + `"Off"` + external `.srt`/`.ass` + compatible pref restore) + `LiveGpuUpscaler` (6 Anime4K presets + deterministic `>720p` iGPU adaptive fallback + `"Force >720p AI"` override) + `Prev/Next Ep`, `Auto-Next`, `Mini PiP` (`720x440`) (`live_libmpv_discovers_dynamic_multitrack_audio_subtitles_and_no_audio`, `phase82_adaptive_upscale_guard_and_track_parsing`) | **ACCEPTED** |
| **Downloads & Settings** | `DownloadsPage`, `AppPage` (`2`) | Downloads Cancel/Retry/Remove + editable safe `download_dir`, **5 WCAG-AA Accent Presets** (`Cyan`, `Crimson`, `Gold`, `Violet`, `Sakura`) + Light/Dark, `Anime-Only Mode`, `Auto-Next`, GPU/hwdec toggles, AniList + Supabase OS Keyring auth, updates, Electron import & fallback button (`all_five_accents_and_surfaces_meet_wcag_aa_contrast`, `p81_e2e_03..04`) | **ACCEPTED** |
| **Community & Ascension** | `CommunityPage`, `AscensionPage` (`2`) | Paginated Supabase PostgREST feed + category filters + authenticated sanitized post composer (`create_community_post`); anti-farming `ascension_rewards` (`p7_e2e_09`, `12`) | **ACCEPTED** (signed-in live Post test requires user creds) |
| **Browser / WebRTC / Embed Workflows (Retained in Electron Fallback)** | `WatchPartyPage`, `CallPage`, `NovelHomePage`, `NovelDetailsPage`, `EmbedPage`, `AuthCallbackPage`, `AniListCallbackPage`, `ProfilePage`, `PublicProfilePage`, `MessagesPage`, `RankingPage` (`11`) | WebRTC audio/video rooms, external novel portals (unverified scrapers excluded by policy), third-party `<iframe>` embeds & browser OAuth callbacks stay isolated; Settings launches Electron v1.1.1 fallback cleanly | **INCOMPLETE (Fallback Retained)** |
| **Web / Marketing / Auxiliary Routes** | `LandingPage`, `DocsPage`, `SupportPage`, `SelfHostPage`, `ExtensionPage`, `ExtensionGuidePage`, `BustedPage`, `NotFoundPage` (`8`) | Owned by `johan-droid/Zenkai-web`; desktop parity out of scope | **OUT OF SCOPE (Web)** |
