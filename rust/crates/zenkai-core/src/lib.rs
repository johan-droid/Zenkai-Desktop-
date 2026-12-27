pub mod chromium;
pub mod discord_rpc;
pub mod keyring_store;
pub mod leveldb;
pub mod migration;
pub mod os_hooks;
pub mod platform;
pub mod security;
pub mod storage;
pub mod updater;
#[cfg(feature = "test-local-fixtures")]
pub use security::test_hooks;

pub use security::{
    assert_safe_url, build_ssrf_safe_client, filter_safe_resolved_addrs, generate_oauth_state,
    is_private_ip, read_response_bytes_bounded, redact_secrets, safe_join_within,
    sanitize_filename, send_ssrf_safe_get, send_ssrf_safe_get_with_headers, sha256_hex,
    validate_api_path, validate_external_launch_uri, validate_external_url,
    validate_oauth_authorize_url, validate_open_path, verify_sha256_hex, verify_sha512_base64,
    SecurityError, SsrfSafeDnsResolver, DEFAULT_SUPABASE_ORIGIN, DESKTOP_OAUTH_REDIRECT_URI,
    MAX_MEDIA_BYTES, MAX_UPDATE_BYTES,
};
pub use storage::{
    AppSettings, AscensionState, DownloadRecord, InstalledExtensionRecord, MangaProgress,
    MediaMetadataCache, MovieProgress, NovelProgress, OfflineChapterRecord, PlaybackProgress,
    Storage, WatchlistItem, WindowState,
};

pub fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use migration::import_electron_userdata;
    use platform::{parse_deep_link, DeepLinkAction};
    use sha2::{Digest, Sha256, Sha512};
    use std::path::Path;
    use updater::{can_install_update_now, is_newer_version, parse_sha256sums};

    #[test]
    fn blocks_ssrf_and_unsafe_schemes() {
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("http://anilist.co").is_err());
        assert!(validate_external_url("https://localhost/admin").is_err());
        assert!(validate_external_url("https://127.0.0.1/admin").is_err());
        assert!(validate_external_url("https://169.254.169.254/latest").is_err());
        assert!(validate_external_url("https://10.0.0.1/internal").is_err());
        assert!(validate_external_url("https://100.64.0.1/cgnat").is_err());
        assert!(validate_external_url("https://[fc00::1]/ula").is_err());
        assert!(validate_external_url("https://[::ffff:127.0.0.1]/mapped").is_err());
        assert!(validate_external_url("https://graphql.anilist.co").is_ok());
        assert!(validate_external_url("zenkai://auth?token=abc").is_ok());
    }

    #[test]
    fn enforces_path_containment_and_blocks_executables() {
        let tmp = std::env::temp_dir().join("zenkai_sec_test");
        let _ = std::fs::create_dir_all(&tmp);
        let safe_file = tmp.join("episode.mp4");
        let exe_file = tmp.join("payload.sh");
        std::fs::write(&safe_file, b"mp4").unwrap();
        std::fs::write(&exe_file, b"#!/bin/sh").unwrap();

        assert!(validate_open_path(&safe_file, std::slice::from_ref(&tmp)).is_ok());
        assert!(validate_open_path(&exe_file, std::slice::from_ref(&tmp)).is_err());
        assert!(validate_open_path(Path::new("/etc/hosts"), std::slice::from_ref(&tmp)).is_err());
        assert_eq!(sanitize_filename("../bad:name?.mp4"), "_bad_name_.mp4");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn verifies_sha256_and_sha512() {
        let payload = b"zenkai-desktop-v1.1.1";
        let sha256 = format!("{:x}", Sha256::digest(payload));
        assert!(verify_sha256_hex(payload, &sha256).is_ok());
        assert!(verify_sha256_hex(payload, &"0".repeat(64)).is_err());

        use base64::Engine;
        let sha512 = base64::engine::general_purpose::STANDARD.encode(Sha512::digest(payload));
        assert!(verify_sha512_base64(payload, &sha512).is_ok());
        assert!(verify_sha512_base64(payload, "invalid==").is_err());
    }

    #[test]
    fn migrates_electron_userdata_and_handles_corrupt_json() {
        let tmp = std::env::temp_dir().join("zenkai_mig_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        std::fs::write(
            tmp.join("settings.json"),
            r#"{"theme":"light","hwDecode":false,"gpuPreference":"power-saving","aiUpscale":true,"downloadDir":"/tmp/zk","channel":"beta","windowState":{"x":10,"y":20,"width":1440,"height":900,"maximized":true}}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("downloads.json"),
            r#"[{"id":"dl-1","name":"Ep1.mp4","status":"done","bytes":1024,"total":1024,"url":"https://cdn.example.com/1.mp4","anilistId":21,"episode":1}]"#,
        )
        .unwrap();

        let storage = Storage::open_in_memory().unwrap();
        assert_eq!(storage.schema_version().unwrap(), 7);
        let rep = import_electron_userdata(&tmp, &storage).unwrap();
        assert!(rep.settings_migrated);
        assert!(rep.window_state_migrated);
        assert_eq!(rep.downloads_migrated, 1);

        storage
            .upsert_watchlist(&WatchlistItem {
                media_id: 21,
                media_type: "ANIME".into(),
                title: "One Piece".into(),
                list_status: "WATCHING".into(),
                progress: 5,
                updated_at: 1700000000,
            })
            .unwrap();
        assert_eq!(storage.list_watchlist().unwrap().len(), 1);
        storage
            .save_progress(&PlaybackProgress {
                anilist_id: 21,
                episode: 5,
                position_sec: 412.5,
                duration_sec: 1420.0,
                updated_at: 1700000000,
            })
            .unwrap();
        assert_eq!(
            storage.load_progress(21, 5).unwrap().unwrap().position_sec,
            412.5
        );

        let loaded = storage.load_settings().unwrap();
        assert_eq!(loaded.theme, "light");
        assert!(!loaded.hw_decode);
        assert!(loaded.ai_upscale);
        assert_eq!(storage.load_window_state().unwrap().width, 1440);
        assert_eq!(storage.list_downloads().unwrap().len(), 1);

        // Corrupt settings.json must NOT wipe previously saved settings in SQLite
        std::fs::write(tmp.join("settings.json"), "{corrupt").unwrap();
        let rep2 = import_electron_userdata(&tmp, &storage).unwrap();
        assert!(!rep2.warnings.is_empty());
        assert!(tmp.join("settings.json.corrupt.bak").exists());
        assert_eq!(storage.load_settings().unwrap().theme, "light");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn updater_semver_and_playback_deferral_work() {
        assert!(is_newer_version("v1.2.0", "1.1.1"));
        assert!(is_newer_version("rust-v2.0.0", "1.3.0"));
        assert!(!is_newer_version("1.1.1", "v1.1.1"));
        assert!(!is_newer_version("rust-v1.3.0", "1.3.0"));
        assert!(updater::is_rust_release_tag("rust-v2.0.0"));
        assert!(updater::is_rust_release_tag("rust-v2.0.0-beta.1"));
        assert!(!updater::is_rust_release_tag("v2.0.0"));
        assert!(!updater::is_rust_release_tag("vv2.0.0"));
        assert!(!updater::is_rust_release_tag("rust-vv2.0.0"));
        assert!(!updater::is_rust_release_tag("rust-vrust-v2.0.0"));
        assert!(!updater::is_rust_release_tag("rust-v-2.0.0"));
        assert!(!updater::is_rust_release_tag("rust-v"));
        assert!(can_install_update_now(false).is_ok());
        assert!(can_install_update_now(true).is_err());

        let sums = parse_sha256sums(
            "e031a98c45fea822904a974b89f3fff2de2c51fb91ea6258e3e0dfa25d8a6adc  Zenkai-Desktop-1.1.1-x86_64.AppImage\n",
        );
        assert_eq!(sums.len(), 1);
    }

    #[test]
    fn validates_deep_links() {
        assert_eq!(
            parse_deep_link("zenkai://auth?token=tok_123"),
            Some(DeepLinkAction::AuthCallback {
                token: "tok_123".into()
            })
        );
        assert_eq!(
            parse_deep_link("zenkai://anime/21?ep=5"),
            Some(DeepLinkAction::OpenAnime {
                id: 21,
                episode: Some(5)
            })
        );
        assert_eq!(parse_deep_link("https://evil.com/auth"), None);
    }

    #[test]
    fn recovers_corrupt_sqlite_and_tracks_ascension() {
        let tmp = std::env::temp_dir().join("zenkai_sqlite_recover_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let db = tmp.join("zenkai.db");
        std::fs::write(&db, b"NOT A VALID SQLITE DATABASE HEADER!!!").unwrap();

        let (storage, recovered) = Storage::open_file_with_recovery(&db).unwrap();
        assert!(
            recovered,
            "corrupt SQLite file must trigger recovery backup"
        );
        assert!(db.with_extension("db.corrupt.bak").exists());
        assert_eq!(storage.schema_version().unwrap(), 7);

        let st0 = storage.load_ascension().unwrap();
        assert_eq!(st0.xp, 0);
        assert_eq!(st0.rank_name, "E-Rank");
        let st1 = storage.record_ascension_activity(600, 3, 2).unwrap();
        assert_eq!(st1.xp, 600);
        assert_eq!(st1.level, 3);
        assert_eq!(st1.rank_name, "D-Rank");
        assert_eq!(st1.episodes_watched, 3);
        assert_eq!(st1.chapters_read, 2);

        // Collision-safe backup: a second corrupt DB must NOT overwrite the first `.corrupt.bak`
        let bak1 = db.with_extension("db.corrupt.bak");
        let original_bak = std::fs::read(&bak1).unwrap();
        drop(storage);
        std::fs::write(&db, b"SECOND CORRUPT FILE").unwrap();
        let (_storage2, recovered2) = Storage::open_file_with_recovery(&db).unwrap();
        assert!(recovered2);
        assert_eq!(std::fs::read(&bak1).unwrap(), original_bak);

        // Non-corruption errors must NOT be classified as corruption
        assert!(!Storage::is_sqlite_corruption_error(&anyhow::anyhow!(
            "permission denied opening database"
        )));
        assert!(Storage::is_sqlite_corruption_error(&anyhow::anyhow!(
            "file is not a database"
        )));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn os_keyring_roundtrip_when_secret_service_available() {
        let acct = "zenkai_unit_test_secret";
        match keyring_store::store_secret(acct, "test_tok_12345") {
            Ok(()) => {
                assert_eq!(
                    keyring_store::load_secret(acct).unwrap().as_deref(),
                    Some("test_tok_12345")
                );
                keyring_store::delete_secret(acct).unwrap();
                assert_eq!(keyring_store::load_secret(acct).unwrap(), None);
            }
            Err(e) => {
                // In headless containers without Secret Service, report explicitly without panicking
                eprintln!("OS keyring unavailable in this session: {e}");
            }
        }
    }

    #[test]
    fn unique_ascension_reward_prevents_xp_farming_and_saves_manga_progress() {
        let storage = Storage::open_in_memory().unwrap();
        let (st1, awarded1) = storage
            .record_unique_ascension_reward("ANIME", 21, 1, 50)
            .unwrap();
        assert!(awarded1);
        assert_eq!(st1.xp, 50);
        assert_eq!(st1.episodes_watched, 1);

        // Re-selecting same episode must not award XP or increment episodes_watched
        let (st2, awarded2) = storage
            .record_unique_ascension_reward("ANIME", 21, 1, 50)
            .unwrap();
        assert!(!awarded2);
        assert_eq!(st2.xp, 50);
        assert_eq!(st2.episodes_watched, 1);

        // First manga chapter awards XP once; second click does not
        let (st3, ma1) = storage
            .record_unique_ascension_reward("MANGA", 30013, 1, 25)
            .unwrap();
        assert!(ma1);
        assert_eq!(st3.xp, 75);
        assert_eq!(st3.chapters_read, 1);
        let (st4, ma2) = storage
            .record_unique_ascension_reward("MANGA", 30013, 1, 25)
            .unwrap();
        assert!(!ma2);
        assert_eq!(st4.xp, 75);
        assert_eq!(st4.chapters_read, 1);

        storage
            .save_manga_progress(&MangaProgress {
                manga_id: 30013,
                chapter_id: "ch-1".into(),
                page_index: 7,
                total_pages: 24,
                updated_at: 1700000123,
            })
            .unwrap();
        let mp = storage.load_manga_progress(30013, "ch-1").unwrap().unwrap();
        assert_eq!(mp.page_index, 7);
        assert_eq!(mp.total_pages, 24);
    }

    #[test]
    fn migration_creates_backup_and_is_idempotent_across_restarts() {
        let tmp = std::env::temp_dir().join("zenkai_mig_idempotent_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let db_path = tmp.join("zenkai.db");

        std::fs::write(
            tmp.join("settings.json"),
            r#"{"theme":"light","hwDecode":true}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("watchlist.json"),
            r#"[{"mediaId":16498,"mediaType":"ANIME","title":"Attack on Titan","status":"COMPLETED","progress":25,"updatedAt":1700000000}]"#,
        )
        .unwrap();
        std::fs::write(
            tmp.join("history.json"),
            r#"[{"anilistId":16498,"episode":4,"positionSec":310.0,"durationSec":1440.0,"updatedAt":1700000000}]"#,
        )
        .unwrap();

        let storage = Storage::open_file(&db_path).unwrap();
        let r1 = migration::import_electron_userdata_with_backup(&tmp, Some(&db_path), &storage)
            .unwrap();
        assert!(r1.settings_migrated);
        assert_eq!(r1.watchlist_migrated, 1);
        assert_eq!(r1.progress_migrated, 1);
        assert!(db_path.with_extension("db.pre-migration.bak").exists());

        // User switches theme to dark in Rust SQLite
        let mut modified = storage.load_settings().unwrap();
        modified.theme = "dark".into();
        storage.save_settings(&modified).unwrap();

        // Re-running migration must be a no-op and must preserve dark theme
        let r2 = migration::import_electron_userdata_with_backup(&tmp, Some(&db_path), &storage)
            .unwrap();
        assert!(r2.already_migrated);
        assert_eq!(storage.load_settings().unwrap().theme, "dark");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn updater_staged_activation_and_auto_rollback_work() {
        let tmp = std::env::temp_dir().join("zenkai_updater_stage_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let target = tmp.join("zenkai-desktop");
        let staged_bad = tmp.join("zenkai-desktop.bad.new");
        let staged_good = tmp.join("zenkai-desktop.good.new");
        std::fs::write(&target, b"v1.1.1-stable-bin").unwrap();
        std::fs::write(&staged_bad, b"v1.2.0-broken-bin").unwrap();
        std::fs::write(&staged_good, b"v1.2.1-healthy-bin").unwrap();

        // Failed health check must roll back to v1.1.1-stable-bin
        let ok1 =
            updater::run_staged_update_with_health_check(&staged_bad, &target, "1.2.0", |_| false)
                .unwrap();
        assert!(!ok1);
        assert_eq!(std::fs::read(&target).unwrap(), b"v1.1.1-stable-bin");

        // Passing health check keeps v1.2.1-healthy-bin and cleans up backup
        let ok2 =
            updater::run_staged_update_with_health_check(&staged_good, &target, "1.2.1", |bin| {
                std::fs::read(bin)
                    .map(|b| b == b"v1.2.1-healthy-bin")
                    .unwrap_or(false)
            })
            .unwrap();
        assert!(ok2);
        assert_eq!(std::fs::read(&target).unwrap(), b"v1.2.1-healthy-bin");
        assert!(!target.with_extension("prev.bak").exists());

        // Safe join enforces containment
        let safe = safe_join_within(&tmp, "../../evil:file?.mp4").unwrap();
        assert!(safe.starts_with(tmp.canonicalize().unwrap()));

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            // Unverified digest rejected before network I/O
            assert!(updater::download_and_verify_update(
                "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/v1.1.1/app",
                &tmp.join("out.bin"),
                None,
                None
            )
            .await
            .is_err());
            // SSRF target rejected before network I/O
            assert!(updater::download_and_verify_update(
                "https://127.0.0.1/malicious.bin",
                &tmp.join("out2.bin"),
                Some(&"0".repeat(64)),
                None
            )
            .await
            .is_err());
        });

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn schema_v5_novel_recent_progress_and_legacy_settings_compat() {
        let storage = Storage::open_in_memory().unwrap();
        assert_eq!(storage.schema_version().unwrap(), 7);

        // Legacy v4 settings JSON (missing new fields) must deserialize cleanly with defaults
        let legacy: AppSettings = serde_json::from_str(
            r#"{"theme":"dark","hwDecode":true,"gpuPreference":"auto","aiUpscale":false,"upscaleMode":"fast","downloadDir":"Downloads","channel":"stable","rpcEnabled":true,"pauseOnClose":true,"firstLaunchSeen":true}"#,
        )
        .unwrap();
        assert_eq!(legacy.accent_preset, "cyan");
        assert!(legacy.auto_next_episode);
        assert_eq!(legacy.manga_reading_mode, "single");
        assert_eq!(legacy.manga_direction, "ltr");
        assert_eq!(legacy.manga_zoom_pct, 100);
        assert_eq!(legacy.novel_font_size, 18);

        storage
            .save_novel_progress(&NovelProgress {
                doc_id: "/tmp/novel.md".into(),
                title: "Web Novel Test".into(),
                chapter_idx: 2,
                scroll_pct: 0.42,
                bookmarked: true,
                updated_at: 1_796_100_000,
            })
            .unwrap();
        let loaded = storage
            .load_novel_progress("/tmp/novel.md")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.chapter_idx, 2);
        assert!(loaded.bookmarked);
        assert_eq!(storage.list_novel_progress(10).unwrap().len(), 1);
        storage.remove_novel_progress("/tmp/novel.md").unwrap();
        assert!(storage
            .load_novel_progress("/tmp/novel.md")
            .unwrap()
            .is_none());

        storage
            .save_progress(&PlaybackProgress {
                anilist_id: 21,
                episode: 3,
                position_sec: 120.0,
                duration_sec: 1400.0,
                updated_at: 1_796_200_000,
            })
            .unwrap();
        assert_eq!(storage.list_recent_playback_progress(5).unwrap().len(), 1);
        storage.clear_playback_progress(21, 3).unwrap();
        assert!(storage.list_recent_playback_progress(5).unwrap().is_empty());

        storage
            .save_manga_progress(&MangaProgress {
                manga_id: 30013,
                chapter_id: "ch-10".into(),
                page_index: 4,
                total_pages: 18,
                updated_at: 1_796_200_100,
            })
            .unwrap();
        assert_eq!(storage.list_recent_manga_progress(5).unwrap().len(), 1);
        storage.clear_manga_progress(30013, "ch-10").unwrap();
        assert!(storage.list_recent_manga_progress(5).unwrap().is_empty());
    }

    #[test]
    fn schema_version_propagates_sqlite_errors_and_readonly_preserves_corrupt_db() {
        let dir = std::env::temp_dir().join(format!("zenkai_ro_schema_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Read-only open fails on corrupt DB without renaming or creating backups.
        let corrupt = dir.join("corrupt.db");
        let raw = b"corrupt-bytes-do-not-touch".to_vec();
        std::fs::write(&corrupt, &raw).unwrap();
        assert!(Storage::open_file_readonly(&corrupt).is_err());
        assert_eq!(std::fs::read(&corrupt).unwrap(), raw);
        assert!(!corrupt.with_extension("db.corrupt.bak").exists());

        // Valid DB schema_version() returns current schema version and propagates SQL errors
        // if schema_migrations is replaced with an unreadable/incompatible schema.
        let valid = dir.join("valid.db");
        let st = Storage::open_file(&valid).unwrap();
        assert!(st.schema_version().unwrap() >= 7);
        drop(st);
        let ro = Storage::open_file_readonly(&valid).unwrap();
        assert!(ro.schema_version().unwrap() >= 7);
        drop(ro);

        let mem = Storage::open_in_memory().unwrap();
        mem.execute_raw_for_test("DROP TABLE schema_migrations; CREATE TABLE schema_migrations (version TEXT); INSERT INTO schema_migrations VALUES ('bad');");
        assert!(
            mem.schema_version().is_err(),
            "incompatible schema_migrations query error must propagate, not coerce to 0"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
