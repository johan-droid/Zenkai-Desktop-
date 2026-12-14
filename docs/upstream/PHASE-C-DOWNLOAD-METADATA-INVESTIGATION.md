# Phase C Read-Only Architecture Investigation: Offline Download Metadata Persistence

**Date:** 2026-12-14
**Repository / Worktree:** `/tmp/zenkai-post-v1.1.1-integration`
**Branch / HEAD:** `post-v1.1.1-integration` @ `3f076bf1ad9e95157546455b35c5d1683a5e8804`
**Scope:** Read-only architecture investigation (no source, schema, IPC, or Rust changes made)

---

## 1. Current Download Architecture & Data Flow

Zenkai Desktop currently has two backend download implementations behind the shared `window.zenkai.downloads` contract (`src/shared/ipc-contract.ts`):

1. **Renderer (`src/renderer/src/pages/WatchPage.tsx`, `DownloadsPage.tsx`, `DesktopHeader.tsx`, `DesktopSidebar.tsx`)**:
   - **Creation**: `WatchPage.tsx` (`handleDownloadCurrentEpisode`) invokes:
     ```ts
     window.zenkai.downloads.start({
       id: `dl-${id}-${ep}-${audio}`,
       anilistId: id,
       episode: ep,
       audio,
       server: server.id,
       withSubtitles: true,
       name: `${title || 'Anime'} - Episode ${ep} [${audio.toUpperCase()}]`,
     })
     ```
     `title`, `format`, `thumbnail`, `mediaType`, `season`, and `overview` are **not** passed by `WatchPage.tsx`.
   - **Queue / Progress / Controls**: `DownloadsPage.tsx` polls `window.zenkai.downloads.list()` and `downloads.storage()` every 2s while `active` or `queued` items exist, and invokes `pause`, `resume`, `retry`, and `remove`. `DesktopHeader.tsx` and `DesktopSidebar.tsx` poll `downloads.list()` every 3s for active/queued badge counts.
   - **Offline Playback**:
     - `DownloadsPage.tsx` (`handlePlayFile`, `handleOpenFolder`) calls `window.zenkai.app.openFile(target)` (`src/main/ipc/open-file.ipc.ts`), which validates paths against `downloadDir` / `videos` / `downloads` / `userData` and blocks executable extensions.
     - `WatchPage.tsx` checks `downloads.list()` for `{ anilistId === id, episode === ep, status === 'done', path }` to populate `offlineFile`.

2. **Electron Main Process (`src/main/ipc/downloads.ipc.ts` + `src/main/downloads/manager.ts`)**:
   - **IPC Validation**: `downloads.ipc.ts` validates `downloads:start` via Zod (`StartV3Input` / `StartLegacyInput`) and delegates to `manager.ts`.
   - **Queue & Lifecycle**: `MAX_ACTIVE = 3`, FIFO `pump()`, `AbortController` per active task, `pausingIds` set to distinguish pause from error, `.part` file byte-size sync (`syncBytesFromPart`), disk-space guard (`canFitDownload`), integrity check (`verifyMediaFileIntegrity`), atomic rename to final path, optional subtitle download (`downloadSubtitles`), and OS notification (`showNotification`).
   - **Restart & Recovery**: `app.whenReady().then(() => resumeDownloads())` calls `loadIndex()`, converts interrupted `"active"` entries to `"queued"`, preserves `"paused"`, `"done"`, and `"error"` statuses, and pumps queued items.

3. **Rust / Wry Desktop Shell (`rust/crates/zenkai-ui/src/bridge.rs` + `rust/crates/zenkai-core/src/storage.rs`)**:
   - `bridge.rs` implements `"downloads:start"`, `"downloads:list"`, `"downloads:storage"`, `"downloads:pause"`, `"downloads:resume"`, `"downloads:retry"`, `"downloads:remove"`, and `"downloads:resolve"`.
   - `spawn_download_task` resolves the stream, downloads HLS VOD or resumable HTTP files, updates `DownloadRecord` in SQLite via `state.storage`, and marks `"done"` or `"error"`.

---

## 2. Existing Persistence Mechanism

- **Electron**: Atomic JSON file at `app.getPath("userData")/downloads.json` (`persist()` writes `downloads.json.tmp` and `fs.renameSync`s it). Corrupt or non-array files are safely ignored (`loadIndex()`).
- **Rust (`zenkai-core/src/storage.rs`)**: SQLite database currently at **schema version 7**, containing:
  - `downloads` (v1): `id`, `name`, `status`, `bytes`, `total`, `source_url`, `anilist_id`, `episode`, `audio`, `server`, `segments_total`, `segments_done`, `output_path`, `error`, `updated_at`.
  - `kv_settings` (v1): `(key TEXT PRIMARY KEY, json_value TEXT NOT NULL)` with existing `set_kv(key, json_value)` and `get_kv(key)` helpers.
  - `media_metadata_cache` (v7): `(media_key TEXT PRIMARY KEY, title TEXT NOT NULL, cover_url TEXT, updated_at INTEGER)` with `upsert_media_metadata` and `load_media_metadata_all`.
  - `rust/crates/zenkai-core/src/migration.rs` (`import_electron_userdata`) imports `userData/downloads.json` into the SQLite `downloads` table.

---

## 3. Existing Metadata Coverage

| Field | `ipc-contract.ts` (`DownloadItem`) | Electron `manager.ts` (`DownloadEntry` / `listDownloads`) | Rust `storage.rs` (`DownloadRecord`) |
|---|---|---|---|
| `id`, `name`, `status`, `bytes`, `total`, `path` | Yes | Yes (`url` stripped in `PublicDownload`) | Yes (`output_path`, `source_url` skipped in serde) |
| `anilistId`, `episode`, `audio`, `server` | Yes | Yes | Yes |
| `segmentsTotal`, `segmentsDone`, `error` | Yes | Yes | Yes |
| `title`, `format` | Input only (`downloads:start`), **missing on `DownloadItem`** | Stored in `downloads.json`, **dropped in `listDownloads()`** | No |
| `thumbnail` (poster/still URL) | No | No | `media_metadata_cache.cover_url` exists separately in v7 |
| `mediaType` (`anime`/`movie`/`tv`) | No | No | No |
| `season`, `overview`, `provider`, `mediaId` | No | No | No |

---

## 4. Missing Fields & Why They Matter

- **Essential for Queue & Offline Playback** (already present): `id`, `name`, `status`, `bytes`, `total`, `path`/`output_path`, `url`/`source_url` (internal only), `anilistId`, `episode`, `audio`, `server`.
- **Optional Display & Library Metadata** (missing from `DownloadItem` / `DownloadsPage.tsx` / `DownloadRecord`):
  - `title`: Clean series/movie title separate from the sanitized filename (`e.name`).
  - `thumbnail`: Poster/cover/still URL so `DownloadsPage.tsx` can render rich offline library cards instead of generic `<Film />` icons.
  - `mediaType` (`"anime" | "movie" | "tv"`): Distinguishes anime episodes from movies/TV shows.
  - `season`: Needed for TV/multi-season disambiguation.
  - `overview`: Optional episode/media summary for offline browsing.
  - `provider` / `mediaId`: Stable provider/source identity and non-AniList ID (e.g., TMDB ID) for movies/TV.

---

## 5. SQLite Migration Necessity Evaluation (Alternatives A, B, C)

| Criterion | Alternative A: Extend records without migration | Alternative B: Use existing serialization (`downloads.json` + SQLite `kv_settings` / `media_metadata_cache`) | Alternative C: SQLite v7 → v8 `ALTER TABLE downloads ADD COLUMN ...` |
|---|---|---|---|
| **Existing installation compatibility** | Electron `downloads.json` works immediately; Rust `downloads` table cannot hold extra fields alone | **100% compatible** with v1–v7 DBs and `downloads.json` | Requires DDL upgrade on every v1–v7 DB |
| **Data preservation & rollback** | N/A for Rust | **Zero DDL risk**; rolling back to v1.1.1 still opens v7 DB cleanly (`kv_settings` keys ignored) | v8 DB cannot cleanly downgrade to v1.1.1 if incompatible changes occur |
| **Corrupted / incomplete records** | Safe in JSON | Missing/corrupt `download_meta:<id>` JSON falls back to `DownloadRecord.name` | `NULL` defaults work, but failed migration blocks DB open |
| **Duplicate downloads & offline playback** | Unchanged | Unchanged (`id` PK + `output_path`); `remove_download` deletes `download_meta:<id>` | Unchanged |
| **Cross-platform behavior** | Electron-only | Identical across Electron (`downloads.json`) and Rust/Wry (`kv_settings`) | Rust/Wry only |
| **Testing complexity** | Low | Low–Medium (unit + bridge round-trip, no migration matrix needed) | High (`migration.rs` + `sqlite_v5_migration.rs` v7→v8 tests) |

**Assessment**: Because `DownloadsPage.tsx` loads the full list via `downloads:list` (no SQL `WHERE media_type = ...` query is needed) and SQLite v1 already provides `kv_settings` (`set_kv` / `get_kv`) alongside v7's `media_metadata_cache`, a SQLite schema migration is **not** justified.

---

## 6. Recommended Implementation Architecture

1. **Electron (`downloads.json` — Alternative A/B)**:
   - Extend `DownloadEntry` and `DownloadItem` (`src/shared/ipc-contract.ts`) with optional fields: `title`, `thumbnail`, `mediaType`, `season`, `overview`, `provider`, `mediaId`.
   - Fix `listDownloads()` in `src/main/downloads/manager.ts` to return `title`, `format`, and the optional metadata fields (while strictly keeping `url` excluded via `PublicDownload`).
   - Validate `thumbnail` URLs (`http:` / `https:` only) in `downloads.ipc.ts` Zod schema and route/render safely in the renderer.
2. **Rust / Wry (`kv_settings` sidecar — Alternative B, no SQLite v8 migration)**:
   - Store optional metadata as JSON in `kv_settings` under `download_meta:<id>` using existing `set_kv` / `get_kv` in `storage.rs` (and optionally populate `media_metadata_cache` for `(media_key, title, cover_url)`).
   - In `bridge.rs`, enrich `"downloads:list"` responses by merging `download_meta:<id>` in memory, and clean up `download_meta:<id>` in `"downloads:remove"`.
   - In `migration.rs` (`import_electron_userdata`), optionally import the metadata fields from `downloads.json` into `download_meta:<id>` without changing the `downloads` table schema.
3. **Renderer (`WatchPage.tsx`, `DownloadsPage.tsx`)**:
   - Pass `title`, `thumbnail`, `mediaType`, `season`, `overview`, `provider`, `mediaId` from `WatchPage.tsx` (and any movie/TV download triggers) into `window.zenkai.downloads.start(...)`.
   - Render thumbnail with safe fallback (`<Film />` icon on missing/offline/error image) and season/mediaType/title metadata in `DownloadsPage.tsx`.

---

## 7. Exact Files Likely to Change (When Authorized)

- `src/shared/ipc-contract.ts`
- `src/main/ipc/downloads.ipc.ts`
- `src/main/downloads/manager.ts`
- `src/renderer/src/pages/WatchPage.tsx`
- `src/renderer/src/pages/DownloadsPage.tsx`
- `rust/crates/zenkai-core/src/storage.rs` (sidecar `kv_settings` helper only, **no schema bump**)
- `rust/crates/zenkai-core/src/migration.rs` (optional `download_meta:<id>` import)
- `rust/crates/zenkai-ui/src/bridge.rs`
- `tests/unit/downloads.test.ts` and `tests/unit/downloads-page-and-rpc.test.ts`

---

## 8. Upstream Comparison (`Nyyrox/Zenkai` v1.7.7)

- **Upstream Web Behavior**: `src/lib/download.ts` triggers browser `<a download>` or `Zenkai Companion` Chrome extension downloads via `/proxy?url=...&dl=1&fn=...` with no persistent desktop download index. Upstream `v1.7.7` fixed metadata/thumbnail display for downloads.
- **Portable**: Metadata fields (`title`, `thumbnail`, `mediaType`, `season`, `overview`) and `DownloadsPage.tsx` card presentation.
- **Web-Only / Unsafe to Copy**: `<a download>`, `zenkai:extension-download`, and `/proxy?...&dl=1` browser attachment triggers; raw unvalidated thumbnail URLs must not bypass Electron/Wry SSRF/CSP rules, and `url` / `source_url` must never be exposed over IPC.

---

## 9. Risks, Edge Cases & Complexity

- **Offline Thumbnails**: Remote `thumbnail` URLs will fail to load when genuinely offline unless cached locally or handled with an `onError` fallback to `<Film />`.
- **Corrupt / Legacy Records**: Missing metadata fields on pre-existing `downloads.json` or `downloads` rows must fall back cleanly to `item.name`.
- **Complexity**: **Low–Medium** (~2–3 hours), with **zero** SQLite DDL/migration risk.

---

## 10. Final Decision

**NO MIGRATION REQUIRED**
