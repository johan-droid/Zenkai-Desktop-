# Zenkai Desktop — Native Rust System Architecture (Phase 7)

> [!NOTE]
> **Historical / Superseded:** This document records the earlier Phase 7 Iced `0.13.1` PoC (`feat/rust-poc`). Zenkai 2 now uses **Tao + Wry + React 19 + libmpv + wgpu** on `main`; see [OVERVIEW.md](OVERVIEW.md) and [docs/migration/README.md](../migration/README.md) for the current architecture.

**Status:** Historical architecture record for native Rust PoC (`feat/rust-poc`). Protected Electron baseline (`v1.1.1`, `main`, commit `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`) remains untouched (`0` lines modified in `src/` or `tests/`).

---

## 1. Five-Crate Workspace & Responsibilities

| Crate | Path | Responsibility | Key Modules |
|---|---|---|---|
| **`zenkai-core`** | `rust/crates/zenkai-core/` | Persistence, security primitives, migration, updater, OS keyring, platform caps | `storage.rs` (SQLite v5), `security.rs` (SSRF, bounded streams, `safe_join_within`, `validate_open_path`, SHA-256/512), `migration.rs`, `updater.rs` (staged swap + auto-rollback), `keyring_store.rs` (`keyring 3.6`), `platform.rs` |
| **`zenkai-api`** | `rust/crates/zenkai-api/` | External HTTPS API integrations & offline fallback snapshot | `lib.rs` (AniList GraphQL paged catalog/details with `nextAiringEpisode` + `relations`/search/schedule/`SaveMediaListEntry`, MangaDex chapters & `@Home` pages, Supabase PostgREST + Auth + `create_community_post`, `public/home-data.json`, per-hop SSRF `safe_http_client`) |
| **`zenkai-media`** | `rust/crates/zenkai-media/` | Live video decoding/playback, subtitle parsing, resumable downloads | `mpv.rs` (dynamic `libmpv 2.2` FFI, `vaapi-copy` + `hwdec=no` SW fallback, RGBA render), `downloader.rs` (SSRF-guarded `.part` HTTP 206 resume & HLS VOD, `MAX_MEDIA_BYTES`), `subtitles.rs` (SRT/ASS parser & tag sanitizer) |
| **`zenkai-gpu`** | `rust/crates/zenkai-gpu/` | `wgpu 23.0` Vulkan/DX12/Metal compute/render pipelines | `anime4k_cnn.rs` (`CNNx2M`), `anime4k_presets.rs` (79 WGSL shaders for `ClampHighlights`, `CNNVL`, `CNNSoftVL`, `CNNM`, `CNNx2VL`, `DenoiseCNNx2VL`), `anime4k_runner.rs` (`Anime4kPreset`, `Anime4kPresetPipeline`), `LiveGpuUpscaler` |
| **`zenkai-ui`** | `rust/crates/zenkai-ui/` | Native desktop shell & 13-route UI | `main.rs` (`ZenkaiApp` on Iced `0.13.1`, Continue Watching/Reading hub with dismiss controls, `Details` airing countdown + relation jumps, `MangaReader` `single`/`strip`/`double`/`RTL`/zoom, `NovelReader`, `Player` `Mini PiP` + `AlwaysOnTop` cleanup + `Auto-Next` `armed_for_eof` + throttled saves + stepper + shortcuts), `novel.rs` (state-machine HTML sanitizer & local chapter parser), `theme.rs` (WCAG AA Dark/Light + 5 accent presets + card/novel surfaces) |

---

## 2. Storage & Idempotent Migration Schema (SQLite v5)

Database location: `$XDG_DATA_HOME/zenkai-desktop/zenkai.db` (`WAL`, `foreign_keys = ON`, `PRAGMA quick_check` on open). Corrupt databases are automatically quarantined to `<name>.db.corrupt.bak`, and existing `v1`–`v4` databases checkpoint WAL and copy to `<name>.db.pre-v5-from-v{ver}.bak` before applying v5 migrations.

| Schema Version | Tables / Purpose |
|---|---|
| `v1` | `schema_migrations`, `kv_settings` (`app_settings` & `window_state`), `downloads`, `playback_progress` (`(anilist_id, episode)`) |
| `v2` | `watchlist` (`(media_id, media_type)`, status, progress, `updated_at`) |
| `v3` | `ascension_state` (`id=1`, `xp`, `episodes_watched`, `chapters_read`) |
| `v4` (Phase 7) | `ascension_rewards` (`PRIMARY KEY (media_type, media_id, unit)` — atomic anti-XP-farming lock), `migration_history` (`source_sha256` idempotency ledger), `manga_progress` (`(manga_id, chapter_id)`, `page_index`, `total_pages`) |
| `v5` (Nyyrox UX Audit Integration) | `novel_progress` (`doc_id TEXT PRIMARY KEY`, `title`, `chapter_idx`, `scroll_pct`, `bookmarked`, `updated_at`), plus backward-compatible `AppSettings` `#[serde(default)]` fields (`accent_preset`, `anime_only_mode`, `auto_next_episode`, `manga_reading_mode`, `manga_direction`, `manga_zoom_pct`, `novel_font_size`, `novel_line_height_pct`, `novel_width`, `novel_theme`) |

Electron migration (`import_electron_userdata_with_backup`) snapshots existing `zenkai.db` to `.db.pre-migration.bak`, hashes Electron JSON (`settings.json`, `downloads.json`, `watchlist.json`, `history.json`) with SHA-256, quarantines malformed `settings.json` to `.corrupt.bak` without wiping SQLite, skips previously migrated hashes idempotently, and never overwrites user edits saved in native SQLite.

---

## 3. Media, GPU & Electron Fallback Boundaries

- **Media Engine**: Dynamic `libloading` FFI over `libmpv.so.2` (`0x20002`). Decodes hardware (`vaapi-copy`) or software (`hwdec=no`) to capped RGBA (`<= 1920x1080`) for Iced software presentation or `LiveGpuUpscaler` (`2x` GPU upscale). Direct Vulkan/DMA-BUF zero-copy surface sharing is intentionally deferred because `libmpv 2.2` exposes only `opengl`/`sw` render APIs.
- **Anime4K Pipeline**: All 6 presets from `anime4k-webgpu` (`Fast/CNNx2M`, `Denoise/DenoiseCNNx2VL`, `ModeA`, `ModeB`, `ModeC`, `ModeAA`) execute on `wgpu` reusing cached compute/render pipelines and staging readback buffers (`LiveGpuUpscaler`). `AppSettings::default()` selects `"fast"` (`CNNx2M`, `~16.2 ms` 720p→1440p) for real-time 24–30+ FPS headroom on AMD RADV RENOIR, while heavier VL presets remain selectable for offline/high-end GPU workloads.
- **Retained Isolated Fallback**: Browser-coupled Electron v1.1.1 workflows (`WatchPartyPage`, `CallPage` WebRTC, `EmbedPage` third-party iframes, browser OAuth callbacks) remain explicitly outside Iced and launch cleanly through the preserved Electron v1.1.1 fallback when invoked from Settings. Safe local light novel reading (`.txt`/`.md`/script-stripped `.html` via `validate_open_path`) is now handled natively by `Route::NovelReader`.
- **Clean-Room Competitive Intelligence**: Design comparisons against `https://github.com/Nyyrox/Zenkai` (`license: None`) are documented in [NYROX_ZENKAI_LICENSE_AUDIT.md](../reference/NYROX_ZENKAI_LICENSE_AUDIT.md) and [NYROX_ZENKAI_UI_ANALYSIS.md](../reference/NYROX_ZENKAI_UI_ANALYSIS.md); zero source files or binary assets from that repo are present in Zenkai Desktop.
