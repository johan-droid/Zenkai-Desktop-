# Zenkai Desktop — Post-v1.1.1 Integration Preparation Plan

**Date**: 2026-12-14  
**Status**: **PREPARATION ONLY — NO IMPLEMENTATION** (v1.1.1 release candidate `061c8c3` remains frozen)  
**Prerequisite**: Explicit user authorization on a post-v1.1.1 branch/worktree after v1.1.1 release gates close.

---

## 1. Verified Upstream Source References & SHAs
- **Canonical Web Repository**: `https://github.com/nyyrox2/Zenkai`
  - Last synchronized desktop baseline: `376c1bd` (`2026-12-01`)
  - New commits inspected: `d2cccb1` (`2026-12-10`, touches `src/pages/WatchPage.tsx`, `src/components/EpisodeList.tsx`, `src/pages/MoviesHomePage.tsx`, `src/pages/MoviesBrowsePage.tsx`), `a787930`, `2c03453`, `9676acb`, `9d3bd23`
- **Release / Windows Repository**: `https://github.com/Nyyrox/Zenkai`
  - `v1.7.7` (`2026-12-09`): Player Watch Order & Next Season + Spoiler-Free Mode, Downloads metadata/thumbnail fix, Coming Soon unreleased movie filter.

---

## 2. Desktop Architecture Mapping & Reusable Components
- **Watch History, Season Navigation & Episode UI**:
  - `src/renderer/src/pages/WatchPage.tsx` (line 813 already resolves `sequel` via `a?.relations.edges.find(e => e.relationType === 'SEQUEL' && e.node.type === 'ANIME')`).
  - `src/renderer/src/components/EpisodeList.tsx` (renders episode thumbnails, `KIND` filler/mixed/recap badges, and episode titles).
  - `src/renderer/src/lib/progress.ts` (watch progress persistence).
- **Downloads & Persistence**:
  - Electron: `src/main/downloads/manager.ts` (`DownloadEntry` already stores `title`, `format`, `anilistId`, `episode`, `audio`, `server`), `src/shared/ipc-contract.ts` (`DownloadItem`), `src/renderer/src/pages/DownloadsPage.tsx`.
  - Rust: `rust/crates/zenkai-core/src/lib.rs` (SQLite `schema_version = 7`, `downloads` table + `import_electron_userdata`), `rust/crates/zenkai-media/src/downloader.rs`, `rust/crates/zenkai-ui/src/bridge.rs` (`downloads:start`, `downloads:list`).
- **Movies Shelves**:
  - `src/renderer/src/pages/MoviesHomePage.tsx` (line 18 already defines `{ type: 'movie', shelf: 'upcoming', eyebrow: 'Soon', title: 'Upcoming' }`) and `src/renderer/src/pages/MoviesBrowsePage.tsx`.

---

## 3. Feature 1 — Unified Watch Order & Spoiler-Free Mode Plan
- **Architecture**:
  - **Spoiler-Free Mode**: Add `spoilerFree: boolean` (default `false`) to `Settings` (`src/shared/settings.schema.ts` + Rust `zenkai-core` settings struct with `#[serde(default)]`) AND/OR per-session toggle in `WatchPage.tsx` (`EyeOff` icon already imported). When active, `EpisodeList.tsx` blurs episode thumbnails (`blur-md scale-105`) and masks episode titles for episodes `> lastWatchedEpisode` (keeping episode numbers & canon/filler badges visible).
  - **Watch Order & Next Season**: Extract a pure helper `src/renderer/src/lib/watchOrder.ts` from AniList `relations.edges` (`PREQUEL`, `SEQUEL`, `SIDE_STORY`, `SUMMARY`) to render a unified Watch Order drawer/rail in `WatchPage.tsx` and `DetailsPage.tsx`, plus a one-click "Next Season" CTA reusing the existing `sequel` relation when playback reaches the final episode.
- **Target Files**: `src/shared/settings.schema.ts`, `src/renderer/src/lib/watchOrder.ts` (new), `src/renderer/src/components/EpisodeList.tsx`, `src/renderer/src/pages/WatchPage.tsx`, `rust/crates/zenkai-core/src/lib.rs`.
- **Regression Tests**: Unit tests for `watchOrder.ts` relation sorting + spoiler masking predicate; Playwright E2E verifying `EyeOff` toggle blurs unwatched episode titles/thumbnails and persists across reload.

---

## 4. Feature 2 — Download Metadata Persistence Plan
- **Architecture**:
  - Extend `DownloadItem` (`src/shared/ipc-contract.ts`) and `downloads:start` payload with optional backward-compatible fields: `title?: string`, `thumbnail?: string`, `mediaType?: "anime" | "movie" | "tv"`, `season?: number`, `overview?: string`.
  - Persist these fields in `src/main/downloads/manager.ts` (`downloads.json`) and add SQLite schema migration v7 → v8 in `rust/crates/zenkai-core/src/lib.rs` (`ALTER TABLE downloads ADD COLUMN ...` with nullable defaults so existing v1–v7 DBs and Electron `downloads.json` records migrate cleanly).
  - Update `rust/crates/zenkai-ui/src/bridge.rs` (`downloads:start`, `downloads:list`) and `src/renderer/src/pages/DownloadsPage.tsx` to render saved thumbnails/titles/season badges with safe fallback when `thumbnail` is absent or offline.
- **Potential Conflicts**: Must preserve `PublicDownload = Omit<DownloadEntry, "url">` so internal CDN URLs never leak over IPC, and ensure `thumbnail` URLs pass `isSafeUrl` / `/__proxy` validation (never bypassing SSRF checks).
- **Regression Tests**: `tests/unit/downloads.test.ts` (metadata round-trip + missing fields backward compat), `rust/crates/zenkai-core/tests/sqlite_v5_migration.rs` (add v7 → v8 upgrade assertion), `bridge.rs` test.

---

## 5. Feature 3 — Coming Soon Unreleased Movie Filter Plan
- **Architecture**:
  - Add a pure helper `src/renderer/src/lib/movieFilters.ts` (`isUnreleasedMovie(item, now = new Date())` checking `release_date` / `first_air_date > todayIso`).
  - Filter unreleased titles out of main discovery/trending/popular shelves in `MoviesHomePage.tsx` and `MoviesBrowsePage.tsx`, while routing them exclusively to the dedicated `Upcoming` / `Coming Soon` shelf.
- **Target Files**: `src/renderer/src/lib/movieFilters.ts` (new), `src/renderer/src/pages/MoviesHomePage.tsx`, `src/renderer/src/pages/MoviesBrowsePage.tsx`.
- **Regression Tests**: `tests/unit/movie-providers.test.ts` (date boundary tests: today, past, future, missing `release_date`).

---

## 6. Dependency & Licensing Review
- **New npm Dependencies**: **0** (`lucide-react`, `react`, `zod` already installed).
- **New Cargo Crates**: **0** (`rusqlite`, `serde`, `serde_json` already in workspace).
- **License Impact**: None (`UNLICENSED` desktop repo; pure internal adaptation of `Nyyrox/Zenkai` features).

---

## 7. Recommended Sequence & Complexity Estimate
1. **Phase A (Low Risk, ~1–2h)**: Coming Soon unreleased movie filter (`movieFilters.ts` + `MoviesHomePage`/`MoviesBrowsePage` + unit tests).
2. **Phase B (Low–Medium Risk, ~2–3h)**: Unified Watch Order & Spoiler-Free Mode (`watchOrder.ts` + `EpisodeList.tsx` + `WatchPage.tsx` + `settings.schema.ts` + unit/E2E tests).
3. **Phase C (Medium Risk, ~3–4h)**: Download Metadata Persistence across Electron `manager.ts`, `ipc-contract.ts`, Rust `zenkai-core` v8 migration, `bridge.rs`, and `DownloadsPage.tsx` + migration/unit tests.

**Awaiting explicit implementation authorization on a post-v1.1.1 branch/worktree.**
