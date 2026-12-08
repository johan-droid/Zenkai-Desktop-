use rusqlite::Connection;
use zenkai_core::storage::{NovelProgress, Storage};

fn seed_v1(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
         INSERT INTO schema_migrations VALUES (1, 1700000000);
         CREATE TABLE kv_settings (key TEXT PRIMARY KEY, json_value TEXT NOT NULL);
         INSERT INTO kv_settings VALUES ('app_settings', '{\"theme\":\"light\",\"hwDecode\":false,\"gpuPreference\":\"auto\",\"aiUpscale\":true,\"upscaleMode\":\"fast\",\"downloadDir\":\"/tmp/dl\",\"channel\":\"beta\",\"rpcEnabled\":true,\"pauseOnClose\":true,\"firstLaunchSeen\":true}');
         CREATE TABLE downloads (id TEXT PRIMARY KEY, name TEXT NOT NULL, status TEXT NOT NULL, bytes INTEGER NOT NULL DEFAULT 0, total INTEGER NOT NULL DEFAULT 0, source_url TEXT, anilist_id INTEGER, episode INTEGER, audio TEXT, server TEXT, segments_total INTEGER NOT NULL DEFAULT 0, segments_done INTEGER NOT NULL DEFAULT 0, output_path TEXT, error TEXT, updated_at INTEGER NOT NULL);
         CREATE TABLE playback_progress (anilist_id INTEGER NOT NULL, episode INTEGER NOT NULL, position_sec REAL NOT NULL, duration_sec REAL NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (anilist_id, episode));
         INSERT INTO playback_progress VALUES (21, 7, 320.5, 1440.0, 1700000000);"
    ).unwrap();
}

fn seed_v2(conn: &Connection) {
    seed_v1(conn);
    conn.execute_batch(
        "CREATE TABLE watchlist (media_id INTEGER NOT NULL, media_type TEXT NOT NULL, title TEXT NOT NULL, list_status TEXT NOT NULL DEFAULT 'PLANNING', progress INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL, PRIMARY KEY (media_id, media_type));
         INSERT INTO watchlist VALUES (21, 'ANIME', 'ONE PIECE', 'WATCHING', 7, 1700000000);
         INSERT INTO schema_migrations VALUES (2, 1700000010);"
    ).unwrap();
}

fn seed_v3(conn: &Connection) {
    seed_v2(conn);
    conn.execute_batch(
        "CREATE TABLE ascension_state (id INTEGER PRIMARY KEY CHECK (id = 1), xp INTEGER NOT NULL DEFAULT 0, episodes_watched INTEGER NOT NULL DEFAULT 0, chapters_read INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL DEFAULT (unixepoch()));
         INSERT INTO ascension_state VALUES (1, 950, 12, 8, 1700000020);
         INSERT INTO schema_migrations VALUES (3, 1700000020);"
    ).unwrap();
}

fn seed_v4(conn: &Connection) {
    seed_v3(conn);
    conn.execute_batch(
        "CREATE TABLE ascension_rewards (media_type TEXT NOT NULL, media_id INTEGER NOT NULL, unit INTEGER NOT NULL, xp_awarded INTEGER NOT NULL, awarded_at INTEGER NOT NULL DEFAULT (unixepoch()), PRIMARY KEY (media_type, media_id, unit));
         INSERT INTO ascension_rewards VALUES ('ANIME', 21, 7, 50, 1700000030);
         CREATE TABLE migration_history (id INTEGER PRIMARY KEY AUTOINCREMENT, source_dir TEXT NOT NULL, source_sha256 TEXT NOT NULL, report_json TEXT NOT NULL, migrated_at INTEGER NOT NULL DEFAULT (unixepoch()));
         INSERT INTO migration_history (source_dir, source_sha256, report_json) VALUES ('/old/cfg', 'abc123', '{}');
         CREATE TABLE manga_progress (manga_id INTEGER NOT NULL, chapter_id TEXT NOT NULL, page_index INTEGER NOT NULL, total_pages INTEGER NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (manga_id, chapter_id));
         INSERT INTO manga_progress VALUES (30013, 'ch-99', 14, 22, 1700000035);
         INSERT INTO schema_migrations VALUES (4, 1700000035);"
    ).unwrap();
}

#[test]
fn migrates_v1_v2_v3_v4_and_fresh_to_v5_preserving_all_records_idempotently() {
    let tmp = std::env::temp_dir().join("zenkai_p81_migrations");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Fresh -> v5
    let fresh_db = tmp.join("fresh.db");
    {
        let (st, rec) = Storage::open_file_with_recovery(&fresh_db).unwrap();
        assert!(!rec);
        assert_eq!(st.schema_version().unwrap(), 7);
    }

    // 2. Test v1 -> v5, v2 -> v5, v3 -> v5, v4 -> v5
    for ver in 1u32..=4 {
        let p = tmp.join(format!("from_v{ver}.db"));
        {
            let conn = Connection::open(&p).unwrap();
            match ver {
                1 => seed_v1(&conn),
                2 => seed_v2(&conn),
                3 => seed_v3(&conn),
                4 => seed_v4(&conn),
                _ => unreachable!(),
            }
        }
        // First open triggers backup + migration -> v5
        {
            let (st, rec) = Storage::open_file_with_recovery(&p).unwrap();
            assert!(
                !rec,
                "v{ver} must migrate cleanly without corrupt quarantine"
            );
            assert_eq!(st.schema_version().unwrap(), 7);
            assert!(
                p.with_extension(format!("db.pre-v5-from-v{ver}.bak"))
                    .exists(),
                "pre-upgrade backup missing for v{ver}"
            );

            // Legacy AppSettings v1-v4 JSON must preserve user values and populate defaults
            let s = st.load_settings().unwrap();
            assert_eq!(s.theme, "light");
            assert!(!s.hw_decode);
            assert_eq!(s.accent_preset, "cyan");
            assert!(s.auto_next_episode);
            assert_eq!(s.preferred_audio_track, "Auto (1)");
            assert_eq!(s.preferred_sub_track, "Track 1");

            // Legacy playback_progress preserved across v1..v4
            let pb = st.load_progress(21, 7).unwrap().unwrap();
            assert_eq!(pb.position_sec, 320.5);

            if ver >= 2 {
                let wl = st.list_watchlist().unwrap();
                assert_eq!(wl.len(), 1);
                assert_eq!(wl[0].title, "ONE PIECE");
            }
            if ver >= 3 {
                let asc = st.load_ascension().unwrap();
                assert_eq!(asc.xp, 950);
                assert_eq!(asc.episodes_watched, 12);
                assert_eq!(asc.chapters_read, 8);
            }
            if ver >= 4 {
                assert!(st.has_migration_hash("abc123").unwrap());
                let mp = st.load_manga_progress(30013, "ch-99").unwrap().unwrap();
                assert_eq!(mp.page_index, 14);
                let (_asc, awarded) = st
                    .record_unique_ascension_reward("ANIME", 21, 7, 50)
                    .unwrap();
                assert!(!awarded, "v4 ascension_rewards lock must remain intact");
            }

            // Write new v5 novel_progress row
            st.save_novel_progress(&NovelProgress {
                doc_id: "/tmp/doc.md".into(),
                title: "Doc".into(),
                chapter_idx: 3,
                scroll_pct: 0.5,
                bookmarked: true,
                updated_at: 1700000100,
            })
            .unwrap();
        }

        // Re-open twice (idempotency check) and assert zero data loss and quick_check == ok
        for _ in 0..2 {
            let (st_again, rec_again) = Storage::open_file_with_recovery(&p).unwrap();
            assert!(!rec_again);
            assert_eq!(st_again.schema_version().unwrap(), 7);
            assert_eq!(
                st_again.load_progress(21, 7).unwrap().unwrap().position_sec,
                320.5
            );
            assert_eq!(
                st_again
                    .load_novel_progress("/tmp/doc.md")
                    .unwrap()
                    .unwrap()
                    .chapter_idx,
                3
            );
        }
    }

    // 3. Interrupted migration simulation: v3 DB has an uncommitted/orphan v4 table created without version 4 marker
    let inter_db = tmp.join("interrupted_v3.db");
    {
        let conn = Connection::open(&inter_db).unwrap();
        seed_v3(&conn);
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS manga_progress (manga_id INTEGER NOT NULL, chapter_id TEXT NOT NULL, page_index INTEGER NOT NULL, total_pages INTEGER NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (manga_id, chapter_id));"
        ).unwrap();
    }
    let (st_rec, rec_flag) = Storage::open_file_with_recovery(&inter_db).unwrap();
    assert!(!rec_flag);
    assert_eq!(st_rec.schema_version().unwrap(), 7);
    assert_eq!(st_rec.load_ascension().unwrap().xp, 950);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn migrates_existing_v6_and_interrupted_v7_preserving_offline_chapters_and_identifiers() {
    let tmp = std::env::temp_dir().join("zenkai_v6_to_v7_audit");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let v6_db = tmp.join("v6.db");
    {
        let conn = Connection::open(&v6_db).unwrap();
        seed_v4(&conn);
        conn.execute_batch(
            "CREATE TABLE novel_progress (doc_id TEXT PRIMARY KEY, title TEXT NOT NULL, chapter_idx INTEGER NOT NULL DEFAULT 0, scroll_pct REAL NOT NULL DEFAULT 0.0, bookmarked INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL DEFAULT (unixepoch()));
             INSERT INTO novel_progress VALUES ('/tmp/n.md', 'Test Novel', 2, 0.25, 1, 1700000040);
             INSERT INTO schema_migrations VALUES (5, 1700000040);
             CREATE TABLE offline_chapters (id TEXT PRIMARY KEY, kind TEXT NOT NULL, media_id TEXT NOT NULL, unit INTEGER NOT NULL, title TEXT NOT NULL, pages_json TEXT, content TEXT, cached_at INTEGER NOT NULL DEFAULT 0, size_bytes INTEGER NOT NULL DEFAULT 0);
             INSERT INTO offline_chapters VALUES ('manga:weebcentral:ch1', 'manga', 'csm', 1, 'Ch 1', '[\"https://cdn.example.com/1.jpg\"]', NULL, 1700000050, 32);
             CREATE TABLE user_identifiers (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL DEFAULT (unixepoch()));
             INSERT INTO user_identifiers VALUES ('supabase_user_id', 'uid-42', 1700000050);
             INSERT INTO schema_migrations VALUES (6, 1700000050);",
        )
        .unwrap();
    }

    let (st, rec) = Storage::open_file_with_recovery(&v6_db).unwrap();
    assert!(!rec);
    assert_eq!(st.schema_version().unwrap(), 7);
    assert_eq!(
        st.load_user_identifier("supabase_user_id")
            .unwrap()
            .as_deref(),
        Some("uid-42")
    );
    let ch = st
        .load_offline_chapter("manga:weebcentral:ch1")
        .unwrap()
        .expect("v6 offline chapter must survive v7 upgrade");
    assert_eq!(ch.title, "Ch 1");
    assert_eq!(
        st.load_progress(21, 7).unwrap().unwrap().position_sec,
        320.5
    );

    // Interrupted v7: movie_progress created before version 7 marker recorded
    let inter_v7 = tmp.join("interrupted_v7.db");
    {
        let conn = Connection::open(&inter_v7).unwrap();
        seed_v4(&conn);
        conn.execute_batch(
            "CREATE TABLE novel_progress (doc_id TEXT PRIMARY KEY, title TEXT NOT NULL, chapter_idx INTEGER NOT NULL DEFAULT 0, scroll_pct REAL NOT NULL DEFAULT 0.0, bookmarked INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL DEFAULT (unixepoch()));
             INSERT INTO schema_migrations VALUES (5, 1700000040);
             CREATE TABLE offline_chapters (id TEXT PRIMARY KEY, kind TEXT NOT NULL, media_id TEXT NOT NULL, unit INTEGER NOT NULL, title TEXT NOT NULL, pages_json TEXT, content TEXT, cached_at INTEGER NOT NULL DEFAULT 0, size_bytes INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE user_identifiers (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL DEFAULT (unixepoch()));
             INSERT INTO schema_migrations VALUES (6, 1700000050);
             CREATE TABLE movie_progress (tmdb_id INTEGER NOT NULL, media_type TEXT NOT NULL, season INTEGER NOT NULL DEFAULT 0, episode INTEGER NOT NULL DEFAULT 0, title TEXT NOT NULL DEFAULT '', poster_url TEXT, position_sec REAL NOT NULL, duration_sec REAL NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (tmdb_id, media_type, season, episode));",
        )
        .unwrap();
    }
    let (st_i7, rec_i7) = Storage::open_file_with_recovery(&inter_v7).unwrap();
    assert!(!rec_i7);
    assert_eq!(st_i7.schema_version().unwrap(), 7);
    assert!(st_i7.quick_check().unwrap());

    // Extensions table is available and preserves records across reopen
    let ext = zenkai_core::InstalledExtensionRecord {
        id: "com.linvo.cinemeta".into(),
        name: "Cinemeta".into(),
        version: "3.0.13".into(),
        manifest_url: "https://v3-cinemeta.strem.io/manifest.json".into(),
        description: "Official catalog".into(),
        types_json: "[\"movie\"]".into(),
        catalogs_json: "[]".into(),
        enabled: true,
        installed_at: 1700000100,
    };
    st_i7.upsert_extension(&ext).unwrap();
    drop(st_i7);
    let (st_i7_reopen, rec2) = Storage::open_file_with_recovery(&inter_v7).unwrap();
    assert!(!rec2);
    assert_eq!(st_i7_reopen.list_extensions().unwrap().len(), 1);

    let _ = std::fs::remove_dir_all(&tmp);
}
