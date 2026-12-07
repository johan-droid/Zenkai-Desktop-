# Zenkai Desktop — Phase 9.0 Electron-to-Rust Migration Audit

**Tool:** `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo run --manifest-path rust/Cargo.toml --release -q -p zenkai-core --example migrate_dry_run` + `electron_chromium_migration` (`4/4` PASS)  
**Target:** Disposable copy of `~/.config/zenkai-desktop` (`/tmp/zenkai_p9_profile_copy`, source untouched) + generated Playwright Chromium fixture (`chromium_profile`).

## 1. Real User-Profile Dry-Run Reconciliation (Phase 9 Measured Counts)

| Category | Measured Source | Dry-Run Destination Mutated | Unsupported / Reported | Status |
|---|---:|---:|---|---|
| `settings.json` + window state | `1` + `1` | `0` (dry-run non-mutating) | `0` | **PASS** (`settings_migrated: true`, `window_state_migrated: true`) |
| `downloads.json` | `0` entries | `0` | `0` | **PASS** |
| LocalStorage LevelDB (`18` keys decoded) | `user_id` (`1`) + `ascension` (`1`) | `0` | `17` keys explicitly listed (`zenkai_desktop_release_cache_v2`, `zk:act:daily_login:*`, `zk:showcase:v1`, `zk:tmdb:v2:*`) | **PASS** (cache/ephemeral keys never silently dropped) |
| Watchlist / History / Manga / Novel | `0` (genuinely absent in profile) | `0` | `0` | Covered via `chromium_profile` fixture (`4/4` PASS) |
| IndexedDB (`zenkai_offline`) | `0` (absent in profile) | `0` | `0` | Covered via `chromium_profile` fixture (`3/3` chapter records) |

- **LevelDB Warnings**: `8` historical compaction index-block warnings surfaced transparently in `warnings`; `chromium_undecodable_records = 0`; `integrity_ok = true`.

## 2. Fixture-Backed Chromium & SQLite Migration Verification
- `tests/electron_chromium_migration.rs`: **4/4 PASS** (real Chromium UTF-16LE + Latin-1 `Local Storage/leveldb`, real Chromium `IndexedDB` varint + Blink `SerializedScriptValue`, exact backup `.db.pre-migration.bak`, duplicate/malformed reporting, 2x idempotency, `zenkai_core::migration` dry-run non-mutation check for `electron_pref:*`).
- `tests/sqlite_v5_migration.rs`: **1/1 PASS** (`Fresh`, `v1`, `v2`, `v3`, `v4` -> `v6` cleanly with pre-v5 `.bak` snapshots, interrupted recovery, and idempotency).
