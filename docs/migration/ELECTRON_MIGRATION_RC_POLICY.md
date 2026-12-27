# Electron → Rust Data Migration — RC Compatibility Policy

**Status:** **Explicit RC Restriction (Automatic Migration Deferred)**  
**Baseline:** `main` @ `6fbef862c42b7c1e63c54391450239deb5420b2f`  
**Decision Date:** 2026-12-27

---

## 1. Release-Candidate Decision

Automatic Electron-to-Rust profile migration is **intentionally NOT wired** in Zenkai 2 RC.

- **Zero production callers** invoke `zenkai_core::migration::import_electron_userdata*` at startup or via IPC (verified across `rust/crates/` and `src/`).
- The offline library and CLI dry-run harness (`rust/crates/zenkai-core/examples/migrate_dry_run.rs`) remain intact and unit-tested.
- **In-app notice:** The Rust RC displays an accessible `role="dialog"` onboarding notice (`src/renderer/src/components/RustMigrationNotice.tsx`, gated on `window.zenkai.isRust`) before entry explaining that automatic migration is unavailable, Electron data stays untouched, Rust uses a separate profile, and Electron remains usable side by side.
- **Linux package coexistence:** The Rust Linux `.deb` uses a distinct installation identity (`Package: zenkai-desktop-rust`, `/usr/bin/zenkai-desktop-rust`, `/usr/share/zenkai-desktop-rust/renderer`, `zenkai-desktop-rust.desktop`, `zenkai-desktop-rust.png`, `zenkai-desktop-rust-instance.sock`) so installing or uninstalling Rust never overwrites or removes Electron's `zenkai-desktop` package.
- **Old Electron profiles are left completely untouched.** Installing or running Zenkai 2 Rust RC never deletes, modifies, renames, or overwrites Electron's `userData` directory, Chromium LevelDB, or IndexedDB stores.
- Users relying on complete profile continuity (playback timestamps, offline chapters, auth sessions, theme/UI preferences) should continue using the preserved **Electron fallback** until post-RC migration wiring and WebView `localStorage` rehydration are physically qualified.

## 2. Why Full Automatic Migration Is Deferred for RC

1. **Web origin mismatch:** Electron stores renderer state in Chromium LevelDB/IndexedDB under `file://`, whereas Tao/Wry uses `zenkai-app://`. There is currently **no** `electron_pref:*` → WebView `localStorage` rehydration bridge.
2. **Unmapped dynamic keys & IndexedDB:** Key renderer state lives in dynamic `localStorage` keys and `IndexedDB` outside the current importer's scope.
3. **Qualification boundary:** Wiring destructive or partial auto-migration without live desktop qualification on a populated Electron profile risks silent loss, duplication, or stale preference overrides.

## 3. Exact Migration Coverage Matrix

### Supported by Offline Importer (`zenkai_core::migration::import_electron_userdata_with_options`)
*Available via library API / `cargo run --example migrate_dry_run`; NOT invoked automatically by the desktop binary.*

| Electron Source | Rust SQLite Destination | Notes |
|---|---|---|
| `settings.json`, `downloads.json`, `watchlist.json`, `history.json` | `kv_settings`, `downloads`, `watchlist`, `playback_progress` | Uses WAL-safe `VACUUM INTO` backup (`backup_to_path`) and SHA-256 `migration_history` idempotency. |
| `localStorage.json` / `zk_export.json`: `zk:list` | `watchlist` | Parsed into watchlist rows. |
| `zk:history` | `playback_progress` | History entries. |
| `zk:reading:v1` | `manga_progress` | Manga reading progress. |
| `zk:last:<id>` | `playback_progress` | Last watched episode per title. |
| `zk:client_id`, `zk:custom_lists`, `zk:ach-counts`, `zk:ascension:v1`/`v2` | `user_identifiers` / `kv_settings` / `ascension_state` | Stored in SQLite (not automatically pushed back to React `localStorage`). |
| `zp-ar`, `zp-cap`, `zp-pf`, `zp-upm`, `zp-vfx`, `zk_anon_username`, `zk_my_sent_msgs`, `zk:eplayout`, `zk_sidebar_collapsed` | `kv_settings` as `electron_pref:<key>` | Stored verbatim in SQLite; **no renderer rehydration bridge yet**. |

### NOT Migrated (Explicitly Excluded in RC)

| Electron Source / Key Family | Reason |
|---|---|
| `zk:pos:<animeId>:<episode>` | Dynamic per-episode playback timestamps are not imported. |
| `zk:username_chosen:<userId>` | Dynamic per-user flag is not imported. |
| `zp-q`, `CinePlayer` audio lang pref, `ThemeContext`, `useFlag`, `useFiller`, `WelcomeNotes`, `Tour` | Not in `KNOWN_PREF_KEYS` / no renderer rehydration. |
| `IndexedDB` (`chapter-cache.ts` offline manga chapters) | Browser IndexedDB store is not imported. |
| Electron `safeStorage` / Supabase auth sessions | Re-authenticate via Supabase Google OAuth (`zenkai://auth/callback`) on Rust desktop; OS keyring is separate. |
| `electron_pref:*` → WebView `localStorage` | Rehydration bridge not implemented. |

## 4. Compatibility Guarantee

- Installing/launching Zenkai 2 Rust RC **does not touch** Electron profile files.
- Electron remains preserved side by side as the fallback runtime (`v*` releases).
- **URL scheme ownership (`zenkai://`):** On Linux startup, Rust registers `zenkai-desktop-rust.desktop` independently and **preserves** any existing `x-scheme-handler/zenkai` default handler (failing safely if `xdg-mime query default` fails). To switch the default handler explicitly:

```bash
# Set Rust RC as default zenkai:// handler
xdg-mime default zenkai-desktop-rust.desktop x-scheme-handler/zenkai

# Restore Electron as default zenkai:// handler
xdg-mime default zenkai.desktop x-scheme-handler/zenkai
```
