# Zenkai Desktop — Phase 8.2 Electron-to-Rust Data Migration Specification & Audit

**Branch:** `feat/rust-poc` | **Protected Electron Baseline:** `v1.1.1` (`ce68f2a`, `main`) | **Date:** `2026-12-07`

---

## 1. Electron Persistence Architecture Audit

Inspected untouched Electron sources (`src/main/`, `src/renderer/src/lib/`):

| Electron Store / File | Source Implementation | Data Captured |
|---|---|---|
| `$USERDATA/settings.json` | `src/main/settings.ts`, `src/main/updater.ts` | `theme`, `hwDecode`, `gpuPreference`, `aiUpscale`, `downloadDir`, `channel`, `rpcEnabled`, `pauseOnClose`, `windowState` |
| `$USERDATA/downloads.json` | `src/main/downloads/manager.ts` | Download queue & progress (`id`, `name`, `status`, `bytes`, `total`, `url`, `anilistId`, `episode`, `audio`, `server`, `segmentsTotal`, `segmentsDone`, `path`, `error`) |
| `localStorage` (`zk:list`) | `src/renderer/src/lib/library.ts`, `sync.ts` | Watchlist (`ListItem[]`: `id`, `title`, `status`, `progress`, `addedAt`, `updatedAt`, `favorite`, `customLists`) |
| `localStorage` (`zk:history`, `zk:last:<id>`) | `src/renderer/src/lib/library.ts`, `progress.ts` | Continue-watching playback (`HistoryItem[]`: `id`, `ep`, `pos`, `dur`, `t`, `server`, `audio`) & legacy episode numbers |
| `localStorage` (`zk:reading:v1`) | `src/renderer/src/lib/reading.ts` | Continue-reading (`ReadingItem[]`: `kind: 'manga' \| 'novel'`, `id`, `title`, `label`, `resume`, `progress`, `t`) |
| `localStorage` (`zk:ascension:v1`, `zk:ach-counts`, `zk:custom_lists`, `zk:client_id`, `zk:tv`, `zk:ads:*`, `zk:changelog:*`) | `ascensionStore.ts`, `watchRooms.ts`, `keys.ts`, `ads.ts`, `changelog.ts` | Local XP/cosmetics, achievement counts, custom lists, WatchParty UUID, UI cache |
| `IndexedDB` (`zenkai_offline` v1 -> `offline_chapters`) | `src/renderer/src/lib/offline/chapter-cache.ts` | Offline cached manga image URLs & novel HTML/text blobs (`OfflineChapterRecord`) |
| Legacy JSON (`watchlist.json`, `history.json`) | Manual/exported Electron userData snapshots | Same watchlist and playback schemas mapped to SQLite |

---

## 2. Electron -> Rust SQLite v5 Mapping Specification

| Electron Input | Rust SQLite Target (`zenkai.db` v5) | Transformation / Conflict Rule |
|---|---|---|
| `settings.json` | `kv_settings` (`'app_settings'`, `'window_state'`) | Preserves existing native settings (`!has_saved_settings()`), never overwrites newer Rust edits |
| `downloads.json` | `downloads` | Deduplicates by `id`; skips empty `id`/`name` as malformed; preserves `bytes`/`total`/segments |
| `watchlist.json` / `zk:list` | `watchlist` | Normalizes `media_type`/`list_status` uppercase; deduplicates by `(media_id, media_type)` |
| `history.json` / `zk:history` / `zk:last:<id>` | `playback_progress` | Clamps finite `>= 0.0` `pos`/`dur`; converts ms -> s timestamps; deduplicates `(anilist_id, episode)` |
| `zk:reading:v1` (`kind="manga"`) | `manga_progress` | Maps numeric ID or deterministic FNV-1a ID + `resume` chapter ID + scaled page progress |
| `zk:reading:v1` (`kind="novel"`) | `novel_progress` | Namespaces `doc_id = "electron:<id>"`, extracts chapter index, clamps `scroll_pct` `[0.0, 1.0]` |
| `IndexedDB` (`zenkai_offline`), `Local Storage/leveldb` (unexported), `zk:custom_lists`, `zk:client_id`, `zk:ach-counts`, etc. | **Not migrated** | Explicitly recorded in `MigrationReport.unsupported_records` |

---

## 3. Safety & Recovery Guarantees (`zenkai-core::migration`)

1. **Non-Destructive & Dry-Run Capable**: `import_electron_userdata_with_options(..., MigrationOptions { dry_run: true })` validates JSON, counts duplicates/malformed/unsupported entries, and produces a full `MigrationReport` without mutating SQLite or creating backup files.
2. **Verified Pre-Migration Backups**: Live migration copies existing `zenkai.db` to `zenkai.db.pre-migration.bak` before any writes, and preserves corrupt `settings.json` to `settings.json.corrupt.bak`.
3. **Interrupted Migration Recovery & Idempotency**: `migration_history` records the SHA-256 fingerprint of all source JSON files **only after** `storage.quick_check()` succeeds with zero parse warnings; interrupted runs can be safely re-executed.
4. **Representative Fixture Verification**: Tested in `zenkai-core::migration::tests::electron_dry_run_migration_handles_duplicates_malformed_and_unsupported_idempotently` and `tests/sqlite_v5_migration.rs` (`Fresh`, `v1`, `v2`, `v3`, `v4` -> `v5`, interrupted `v3`, `.bak` backups, 2x idempotency).
