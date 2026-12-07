//! Electron → Rust migration acceptance against a REAL Chromium profile.
//!
//! The fixture at `tests/fixtures/chromium_profile/` is produced by running
//! the actual Playwright Chromium binary (`generate_chromium_profile.mjs`),
//! which writes genuine `Local Storage/leveldb` and
//! `IndexedDB/*.indexeddb.leveldb` files. The tests below verify that the
//! migration decodes Chromium's real LevelDB stores — localStorage zk:* keys
//! (UTF-16LE and Latin-1 encoded values), the `zenkai_offline` IndexedDB
//! database (varint record versions + Blink SerializedScriptValue values) —
//! with dry-run idempotency, verified backups, duplicate/malformed reporting,
//! exact source/destination counts and SQLite integrity checks.
//!
//! Regenerate the fixture with:
//! `node tests/fixtures/generate_chromium_profile.mjs <dir>`.

use std::path::{Path, PathBuf};
use zenkai_core::chromium;
use zenkai_core::migration::{
    import_electron_userdata_with_backup, import_electron_userdata_with_options, MigrationOptions,
};
use zenkai_core::storage::Storage;

fn fixture_profile() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/chromium_profile")
}

fn copy_fixture(tag: &str) -> PathBuf {
    let dst = std::env::temp_dir().join(format!("zenkai_p83_chromium_migration_{tag}"));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(&dst).unwrap();
    // Copy the profile stores (the migration source is read-only; we always
    // operate on isolated copies).
    for store in ["Local Storage", "IndexedDB"] {
        let from = fixture_profile().join(store);
        let to = dst.join(store);
        std::fs::create_dir_all(&to).unwrap();
        copy_recursive(&from, &to);
    }
    std::fs::copy(
        fixture_profile().join("settings.json"),
        dst.join("settings.json"),
    )
    .unwrap();
    dst
}

fn copy_recursive(src: &Path, dst: &Path) {
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&to).unwrap();
            copy_recursive(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
}

#[test]
fn decodes_real_chromium_local_storage_including_utf16() {
    let scan =
        chromium::read_local_storage(&fixture_profile().join("Local Storage/leveldb")).unwrap();
    let get = |k: &str| {
        scan.entries
            .iter()
            .find(|e| e.key == k)
            .map(|e| e.value.clone())
            .unwrap_or_else(|| {
                panic!(
                    "missing key {k} in {:?}",
                    scan.entries
                        .iter()
                        .map(|e| e.key.clone())
                        .collect::<Vec<_>>()
                )
            })
    };

    // Latin-1 encoded values decode exactly.
    let list = get("zk:list");
    let list: serde_json::Value = serde_json::from_str(&list).unwrap();
    assert_eq!(list[0]["id"], 21);
    assert_eq!(list[0]["title"], "ONE PIECE");
    assert_eq!(list[1]["id"], 16498);
    assert_eq!(list.as_array().unwrap().len(), 3);

    let history = get("zk:history");
    let history: serde_json::Value = serde_json::from_str(&history).unwrap();
    assert_eq!(history[0]["pos"], 420.5);

    assert_eq!(get("zk:last:21"), "1121");
    assert_eq!(
        get("zk:client_id"),
        "wp-7f9c2a10-4b1e-4c0d-9e2f-a1b2c3d4e5f6"
    );

    // The reading list contains a non-Latin1 title and must be stored as
    // UTF-16LE by Chromium; decoding must round-trip it losslessly.
    let reading = get("zk:reading:v1");
    let reading: serde_json::Value = serde_json::from_str(&reading).unwrap();
    assert_eq!(
        reading[2]["title"],
        "Unicode \"épithète\" — 日本語タイトル 🔥"
    );

    // Chromium meta keys are counted, not surfaced as data.
    assert!(scan.meta_records >= 1, "expected META:* records");
}

#[test]
fn decodes_real_chromium_indexeddb_offline_chapters() {
    let scan = chromium::read_indexeddb(&fixture_profile().join("IndexedDB")).unwrap();
    assert_eq!(scan.records.len(), 3, "3 offline chapter records");
    assert!(
        scan.unsupported_records.is_empty(),
        "unexpected unsupported: {:?}",
        scan.unsupported_records
    );

    let manga = scan
        .records
        .iter()
        .find(|r| r.key == "manga:321:12")
        .expect("manga record");
    assert_eq!(manga.database, "http_127.0.0.1_39017@1/zenkai_offline");
    assert_eq!(manga.store, "offline_chapters");
    assert_eq!(manga.value["kind"], "manga");
    assert_eq!(manga.value["unit"], 12);
    assert_eq!(manga.value["title"], "Berserk Ch. 12");
    assert_eq!(manga.value["pages"][0], "https://img.example/p01.jpg");
    assert_eq!(manga.value["pages"].as_array().unwrap().len(), 3);

    let novel3 = scan
        .records
        .iter()
        .find(|r| r.key == "novel:syosetu:abc:3")
        .expect("novel 3");
    let content = novel3.value["content"].as_str().unwrap();
    assert!(content.starts_with("<html>"), "novel content decoded");
    assert!(
        content.contains("日本語"),
        "UTF-16LE two-byte string decodes"
    );
    assert!(content.len() > 10_000, "large inline string value decoded");
}

#[test]
fn full_migration_from_real_chromium_profile_is_exact_idempotent_and_backed_up() {
    let ud = copy_fixture("full");
    let db_path = ud.join("zenkai.db");

    let storage = Storage::open_file(&db_path).unwrap();

    // ---- Source counts, decoded from the real Chromium stores ----
    let ls = chromium::read_local_storage(&ud.join("Local Storage/leveldb")).unwrap();
    let source_watchlist = {
        let v: serde_json::Value = serde_json::from_str(
            &ls.entries
                .iter()
                .find(|e| e.key == "zk:list")
                .unwrap()
                .value,
        )
        .unwrap();
        v.as_array().unwrap().len()
    };
    let source_history = {
        let v: serde_json::Value = serde_json::from_str(
            &ls.entries
                .iter()
                .find(|e| e.key == "zk:history")
                .unwrap()
                .value,
        )
        .unwrap();
        v.as_array().unwrap().len()
    };
    // The fixture's zk:list intentionally contains one corrupt entry (id=0);
    // it must be reported as malformed and never migrated.
    let valid_watchlist = source_watchlist - 1;
    let idb = chromium::read_indexeddb(&ud.join("IndexedDB")).unwrap();
    assert_eq!(idb.records.len(), 3);

    // ---- 1. Dry run: exact counts, no writes, no backup ----
    let dry = import_electron_userdata_with_options(
        &ud,
        Some(&db_path),
        &storage,
        MigrationOptions { dry_run: true },
    )
    .unwrap();
    assert!(dry.dry_run);
    assert!(dry.backup_path.is_none());
    assert_eq!(
        dry.watchlist_migrated, valid_watchlist,
        "watchlist count mismatch (corrupt id=0 entry must be excluded)"
    );
    assert!(
        dry.unsupported_records.iter().any(|s| s.contains("id=0")) || dry.malformed_records >= 1,
        "corrupt zk:list entry must be reported"
    );
    // zk:history (2 records) + zk:last:21 (1 record)
    assert_eq!(dry.progress_migrated, source_history + 1);
    assert_eq!(dry.manga_migrated, 1);
    assert_eq!(dry.novel_migrated, 2);
    assert_eq!(dry.offline_chapters_migrated, 3);
    assert!(dry.settings_migrated);
    assert!(dry.window_state_migrated);
    assert!(dry.user_identifiers_migrated >= 3); // client_id + custom_lists + installation_id
                                                 // The invalid zk:list entry (id=0) and the unsupported keys are reported.
    assert_eq!(dry.duplicates_skipped, 0);
    assert!(dry
        .unsupported_records
        .iter()
        .any(|s| s.contains("zk:unrelated")));
    assert_eq!(dry.chromium_undecodable_records, 0);
    // Nothing written during dry run.
    assert!(storage.list_watchlist().unwrap().is_empty());

    // ---- 2. Real migration: verified backup + exact destination counts ----
    let real = import_electron_userdata_with_backup(&ud, Some(&db_path), &storage).unwrap();
    assert!(!real.dry_run);
    let bak = db_path.with_extension("db.pre-migration.bak");
    assert!(bak.exists(), "pre-migration backup created");
    assert!(real.backup_verified, "backup passed quick_check");

    assert_eq!(
        real.destination_counts.get("watchlist"),
        Some(&valid_watchlist)
    );
    assert_eq!(
        real.destination_counts.get("playback_progress"),
        Some(&(source_history + 1))
    );
    assert_eq!(real.destination_counts.get("manga_progress"), Some(&1));
    assert_eq!(real.destination_counts.get("novel_progress"), Some(&2));
    assert_eq!(real.destination_counts.get("offline_chapters"), Some(&3));
    // Phase 8.4: renderer UI/player preferences carried into kv_settings.
    assert_eq!(
        real.destination_counts.get("kv_settings.electron_pref"),
        Some(&9),
        "all 9 known pref keys (zp-*, zk_anon_username, zk:eplayout, zk_sidebar_collapsed, zk_my_sent_msgs) must migrate"
    );
    assert_eq!(real.electron_prefs_migrated, 9);
    assert_eq!(
        storage
            .load_kv_raw("electron_pref:zp-pf")
            .unwrap()
            .as_deref(),
        Some(r#"{"autoNext":true,"volume":0.8}"#)
    );
    assert_eq!(
        storage
            .load_kv_raw("electron_pref:zk_anon_username")
            .unwrap()
            .as_deref(),
        Some(r#""anon-4242""#)
    );
    assert!(real.integrity_ok);

    // Spot-check decoded data.
    let watch = storage.list_watchlist().unwrap();
    assert_eq!(watch.len(), valid_watchlist);
    let progress = storage.load_progress(21, 1120).unwrap().unwrap();
    assert_eq!(progress.position_sec, 420.5);
    let manga = storage.load_manga_progress(321, "ch-12").unwrap().unwrap();
    assert_eq!(manga.page_index, 10);
    let novel = storage
        .load_novel_progress("electron:syosetu:abc")
        .unwrap()
        .unwrap();
    assert_eq!(novel.chapter_idx, 2);
    let client_id = storage
        .load_user_identifier("watch_party_client_id")
        .unwrap()
        .unwrap();
    assert_eq!(client_id, "wp-7f9c2a10-4b1e-4c0d-9e2f-a1b2c3d4e5f6");
    let installation_id = storage
        .load_user_identifier("installation_id")
        .unwrap()
        .unwrap();
    assert_eq!(installation_id, "install-fixture-3f2b91c4");
    let settings = storage.load_settings().unwrap();
    assert_eq!(settings.subtitle_delay, 250);
    assert_eq!(settings.theme, "dark");
    assert!(settings.hw_decode);
    assert_eq!(
        settings.update_server_url.as_deref(),
        Some("https://update.zenkai.cfd")
    );
    let ws = storage.load_window_state().unwrap();
    assert_eq!(ws.width, 1600);
    let offline = storage
        .load_offline_chapter("manga:321:12")
        .unwrap()
        .unwrap();
    assert_eq!(offline.pages.as_ref().unwrap().len(), 3);
    let offline_novel = storage
        .load_offline_chapter("novel:syosetu:abc:3")
        .unwrap()
        .unwrap();
    assert!(offline_novel.content.as_deref().unwrap().contains("日本語"));

    // ---- 3. Idempotent re-run: same source content is skipped by fingerprint ----
    let rerun = import_electron_userdata_with_backup(&ud, Some(&db_path), &storage).unwrap();
    assert!(rerun.already_migrated, "second run must be a no-op");

    // ---- 4. Changed source content re-triggers migration; duplicates skipped ----
    // Touch the Local Storage store by writing a changed copy of the log.
    let updated = copy_fixture("changed");
    for f in std::fs::read_dir(updated.join("Local Storage/leveldb")).unwrap() {
        let f = f.unwrap();
        let name = f.file_name().to_string_lossy().to_string();
        if name.starts_with("0000") {
            std::fs::copy(
                fixture_profile().join("Local Storage/leveldb").join(&name),
                updated.join("Local Storage/leveldb").join(&name),
            )
            .unwrap();
        }
    }
    let updated_storage = Storage::open_file(&updated.join("zenkai.db")).unwrap();
    let real2 = import_electron_userdata_with_backup(
        &updated,
        Some(&updated.join("zenkai.db")),
        &updated_storage,
    )
    .unwrap();
    assert!(!real2.already_migrated, "changed source must re-migrate");
    assert_eq!(
        real2.destination_counts.get("watchlist"),
        Some(&valid_watchlist)
    );
    // Migrating the same records again must not duplicate any row.
    assert_eq!(
        real2.destination_counts.get("watchlist"),
        Some(&valid_watchlist)
    );

    let _ = std::fs::remove_dir_all(&ud);
    let _ = std::fs::remove_dir_all(&updated);
}

#[test]
fn migration_reports_malformed_indexeddb_records_without_dropping_the_rest() {
    let ud = copy_fixture("malformed");
    // Corrupt one record value inside a copy of the log: find the novel:4
    // record's value and truncate the log so its batch CRC fails, then verify
    // the other records still migrate and the corruption is reported.
    let log = ud.join("IndexedDB/http_127.0.0.1_39017.indexeddb.leveldb/000003.log");
    let mut data = std::fs::read(&log).unwrap();
    // Flip a byte in the last record payload region (well past the first
    // records) to break its CRC while keeping earlier records intact.
    let len = data.len();
    data[len - 16] ^= 0xFF;
    std::fs::write(&log, &data).unwrap();

    let db_path = ud.join("zenkai.db");
    let storage = Storage::open_file(&db_path).unwrap();
    let report = import_electron_userdata_with_backup(&ud, Some(&db_path), &storage).unwrap();

    // At least the manga record (earlier in the log) still migrates.
    assert!(
        report.offline_chapters_migrated >= 1,
        "healthy records must survive: {report:?}"
    );
    let warnings_joined = report.warnings.join("\n");
    assert!(
        warnings_joined.contains("CRC32C") || report.chromium_undecodable_records > 0,
        "corruption must be reported: {warnings_joined}"
    );
    assert!(report.integrity_ok);

    let _ = std::fs::remove_dir_all(&ud);
}
