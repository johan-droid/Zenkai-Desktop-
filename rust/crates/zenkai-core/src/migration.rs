use crate::storage::{
    AppSettings, DownloadRecord, MangaProgress, NovelProgress, OfflineChapterRecord,
    PlaybackProgress, Storage, WatchlistItem, WindowState,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Copy, Default)]
pub struct MigrationOptions {
    pub dry_run: bool,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationReport {
    pub dry_run: bool,
    pub settings_migrated: bool,
    pub downloads_migrated: usize,
    pub watchlist_migrated: usize,
    pub progress_migrated: usize,
    pub manga_migrated: usize,
    pub novel_migrated: usize,
    pub window_state_migrated: bool,
    pub duplicates_skipped: usize,
    pub malformed_records: usize,
    pub unsupported_records: Vec<String>,
    pub already_migrated: bool,
    pub backup_path: Option<String>,
    pub integrity_ok: bool,
    pub warnings: Vec<String>,
    /// Local Storage keys decoded directly from Chromium `Local Storage/leveldb`.
    pub localstorage_leveldb_keys: usize,
    /// Offline chapter records decoded from Chromium IndexedDB `zenkai_offline`.
    pub offline_chapters_migrated: usize,
    /// User identifiers migrated (e.g. WatchParty client id from `zk:client_id`).
    pub user_identifiers_migrated: usize,
    /// Records present in Chromium stores that could not be decoded, with reasons.
    pub chromium_undecodable_records: usize,
    /// Exact destination row counts after import (or at dry-run time).
    pub destination_counts: std::collections::BTreeMap<String, usize>,
    /// Whether the pre-migration backup passed `PRAGMA quick_check`.
    pub backup_verified: bool,
    /// Whether Ascension XP was migrated from `zk:ascension:v2`/`v1`.
    pub ascension_migrated: bool,
    /// UI/player preference keys (`zp-*`, `zk_anon_username`, `zk:eplayout`,
    /// `zk_sidebar_collapsed`, `zk_my_sent_msgs`) migrated into
    /// `kv_settings` as `electron_pref:<key>` entries.
    pub electron_prefs_migrated: usize,
}

fn compute_source_fingerprint(user_data_dir: &Path) -> Option<String> {
    let candidates = [
        "settings.json",
        "downloads.json",
        "watchlist.json",
        "history.json",
        "localStorage.json",
        "zk_export.json",
    ];
    let mut hasher = Sha256::new();
    let mut any = false;
    for name in candidates {
        let p = user_data_dir.join(name);
        if let Ok(bytes) = std::fs::read(&p) {
            any = true;
            hasher.update(name.as_bytes());
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
        }
    }
    // Chromium-owned stores participate in the fingerprint so that a changed
    // LevelDB store re-triggers migration instead of being silently skipped.
    // Local Storage: one flat leveldb directory.
    let ls_dir = user_data_dir.join("Local Storage/leveldb");
    let mut ls_files: Vec<std::path::PathBuf> = std::fs::read_dir(&ls_dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| is_leveldb_file(p))
        .collect();
    ls_files.sort();
    for f in ls_files {
        if let Ok(bytes) = std::fs::read(&f) {
            any = true;
            hasher.update(b"ls");
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
        }
    }
    // IndexedDB: one `*_0.indexeddb.leveldb` subdirectory per origin.
    let idb_root = user_data_dir.join("IndexedDB");
    let mut idb_dirs: Vec<std::path::PathBuf> = std::fs::read_dir(&idb_root)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.to_string_lossy().ends_with(".indexeddb.leveldb"))
        .collect();
    idb_dirs.sort();
    for d in idb_dirs {
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&d)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| is_leveldb_file(p))
            .collect();
        files.sort();
        for f in files {
            if let Ok(bytes) = std::fs::read(&f) {
                any = true;
                hasher.update(b"idb");
                hasher.update((bytes.len() as u64).to_le_bytes());
                hasher.update(&bytes);
            }
        }
    }
    if any {
        Some(format!("{:x}", hasher.finalize()))
    } else {
        None
    }
}

fn is_leveldb_file(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .map(|n| {
            let l = n.to_ascii_lowercase();
            l.ends_with(".log") || l.ends_with(".ldb") || l.ends_with(".sst")
        })
        .unwrap_or(false)
}

/// Verifies a copied SQLite backup with `PRAGMA quick_check` in read-only mode.
fn verify_sqlite_backup(path: &Path) -> bool {
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|conn| conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)))
        .map(|status| status.eq_ignore_ascii_case("ok"))
        .unwrap_or(false)
}

/// Exact destination row counts across all migrated tables.
fn destination_counts(storage: &Storage) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    counts.insert(
        "downloads".into(),
        storage.list_downloads().map(|v| v.len()).unwrap_or(0),
    );
    counts.insert(
        "watchlist".into(),
        storage.list_watchlist().map(|v| v.len()).unwrap_or(0),
    );
    counts.insert(
        "playback_progress".into(),
        storage
            .list_recent_playback_progress(1_000_000_000)
            .map(|v| v.len())
            .unwrap_or(0),
    );
    counts.insert(
        "manga_progress".into(),
        storage
            .list_recent_manga_progress(1_000_000_000)
            .map(|v| v.len())
            .unwrap_or(0),
    );
    counts.insert(
        "novel_progress".into(),
        storage
            .list_novel_progress(1_000_000_000)
            .map(|v| v.len())
            .unwrap_or(0),
    );
    counts.insert(
        "offline_chapters".into(),
        storage.count_offline_chapters().unwrap_or(0),
    );
    counts.insert(
        "kv_settings.electron_pref".into(),
        storage.count_kv_by_prefix("electron_pref:").unwrap_or(0),
    );
    counts
}

/// Imports Electron `userData` JSON files non-destructively into SQLite `Storage`.
/// Original Electron JSON files are never deleted; malformed files are flagged without wiping existing SQLite state.
pub fn import_electron_userdata(
    user_data_dir: &Path,
    storage: &Storage,
) -> Result<MigrationReport> {
    import_electron_userdata_with_backup(user_data_dir, None, storage)
}

/// Idempotent Electron `userData` importer that creates a pre-migration `.pre-migration.bak` snapshot
/// when `db_path` is provided and records migrated source SHA-256 digests in `migration_history`.
pub fn import_electron_userdata_with_backup(
    user_data_dir: &Path,
    db_path: Option<&Path>,
    storage: &Storage,
) -> Result<MigrationReport> {
    import_electron_userdata_with_options(
        user_data_dir,
        db_path,
        storage,
        MigrationOptions { dry_run: false },
    )
}

/// Full Electron-to-Rust migration supporting dry-run inspection, duplicate/malformed detection,
/// unsupported Chromium store/key reporting, pre-migration backups, and SQLite integrity validation.
pub fn import_electron_userdata_with_options(
    user_data_dir: &Path,
    db_path: Option<&Path>,
    storage: &Storage,
    options: MigrationOptions,
) -> Result<MigrationReport> {
    let mut report = MigrationReport {
        dry_run: options.dry_run,
        integrity_ok: storage.quick_check().unwrap_or(false),
        ..Default::default()
    };

    // Flag Chromium binary directories only when their content cannot be decoded.
    if user_data_dir.join("IndexedDB").exists() {
        let idb_scan = crate::chromium::read_indexeddb(&user_data_dir.join("IndexedDB"))?;
        for w in idb_scan.warnings {
            report.warnings.push(format!("IndexedDB: {w}"));
        }
    }
    let ls_leveldb = user_data_dir.join("Local Storage").join("leveldb");
    if ls_leveldb.exists() {
        let ls_scan = crate::chromium::read_local_storage(&ls_leveldb)?;
        for w in ls_scan.warnings {
            report.warnings.push(format!("Local Storage: {w}"));
        }
    }

    let source_hash = compute_source_fingerprint(user_data_dir);
    if let Some(ref hash) = source_hash {
        if storage.has_migration_hash(hash)? {
            report.already_migrated = true;
            return Ok(report);
        }
    }

    if !options.dry_run {
        if let Some(db) = db_path {
            if db.exists() {
                let bak = db.with_extension("db.pre-migration.bak");
                // Use SQLite VACUUM INTO for a complete, WAL-safe snapshot rather than raw file copy.
                storage.backup_to_path(&bak).with_context(|| {
                    format!(
                        "creating WAL-safe pre-migration backup at {}",
                        bak.display()
                    )
                })?;
                // Verify the backup is a readable, integral SQLite database.
                report.backup_verified = verify_sqlite_backup(&bak);
                if !report.backup_verified {
                    report.warnings.push(format!(
                        "pre-migration backup {} failed integrity verification",
                        bak.display()
                    ));
                }
                report.backup_path = Some(bak.display().to_string());
            }
        }
    }

    let settings_path = user_data_dir.join("settings.json");
    if settings_path.exists() {
        let raw = std::fs::read_to_string(&settings_path)
            .with_context(|| format!("reading {}", settings_path.display()))?;
        match serde_json::from_str::<Value>(&raw) {
            Ok(v) => {
                let mut next = storage.load_settings().unwrap_or_default();
                if let Some(theme) = v.get("theme").and_then(|x| x.as_str()) {
                    next.theme = theme.to_string();
                }
                if let Some(hw) = v.get("hwDecode").and_then(|x| x.as_bool()) {
                    next.hw_decode = hw;
                }
                if let Some(pref) = v.get("gpuPreference").and_then(|x| x.as_str()) {
                    next.gpu_preference = pref.to_string();
                }
                if let Some(ai) = v.get("aiUpscale").and_then(|x| x.as_bool()) {
                    next.ai_upscale = ai;
                }
                if let Some(dir) = v.get("downloadDir").and_then(|x| x.as_str()) {
                    next.download_dir = dir.to_string();
                }
                if let Some(ch) = v.get("channel").and_then(|x| x.as_str()) {
                    next.channel = ch.to_string();
                }
                if let Some(rpc) = v.get("rpcEnabled").and_then(|x| x.as_bool()) {
                    next.rpc_enabled = rpc;
                }
                if let Some(poc) = v.get("pauseOnClose").and_then(|x| x.as_bool()) {
                    next.pause_on_close = poc;
                }
                if let Some(delay) = v.get("subtitleDelay").and_then(|x| x.as_i64()) {
                    next.subtitle_delay = delay;
                }
                if let Some(url) = v.get("updateServerUrl").and_then(|x| x.as_str()) {
                    next.update_server_url = Some(url.to_string());
                }
                if let Some(installation_id) = v
                    .get("installationId")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty())
                {
                    if !options.dry_run {
                        storage.save_user_identifier("installation_id", installation_id)?;
                    }
                    report.user_identifiers_migrated += 1;
                }
                if !storage.has_saved_settings()? {
                    if !options.dry_run {
                        storage.save_settings(&next)?;
                    }
                    report.settings_migrated = true;
                } else {
                    report.duplicates_skipped += 1;
                }

                if let Some(ws) = v.get("windowState") {
                    if let Ok(parsed_ws) = serde_json::from_value::<WindowState>(ws.clone()) {
                        if !options.dry_run {
                            storage.save_window_state(&parsed_ws)?;
                        }
                        report.window_state_migrated = true;
                    } else {
                        report.malformed_records += 1;
                        report
                            .warnings
                            .push("malformed windowState in settings.json skipped".into());
                    }
                }
            }
            Err(e) => {
                if !options.dry_run {
                    let backup = user_data_dir.join("settings.json.corrupt.bak");
                    if !backup.exists() {
                        let _ = std::fs::copy(&settings_path, &backup);
                    }
                }
                report.malformed_records += 1;
                report
                    .warnings
                    .push(format!("malformed settings.json preserved (err: {e})"));
                let _: AppSettings = storage.load_settings()?;
            }
        }
    }

    let mut seen_downloads: HashSet<String> = storage
        .list_downloads()?
        .into_iter()
        .map(|d| d.id)
        .collect();
    let downloads_path = user_data_dir.join("downloads.json");
    if downloads_path.exists() {
        let raw = std::fs::read_to_string(&downloads_path)
            .with_context(|| format!("reading {}", downloads_path.display()))?;
        match serde_json::from_str::<Vec<Value>>(&raw) {
            Ok(arr) => {
                for item in arr {
                    let Some(id) = item
                        .get("id")
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.is_empty())
                    else {
                        report.malformed_records += 1;
                        continue;
                    };
                    let Some(name) = item
                        .get("name")
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.is_empty())
                    else {
                        report.malformed_records += 1;
                        continue;
                    };
                    if !seen_downloads.insert(id.to_string()) {
                        report.duplicates_skipped += 1;
                        continue;
                    }
                    let rec = DownloadRecord {
                        id: id.to_string(),
                        name: name.to_string(),
                        status: item
                            .get("status")
                            .and_then(|x| x.as_str())
                            .unwrap_or("paused")
                            .to_string(),
                        bytes: item.get("bytes").and_then(|x| x.as_u64()).unwrap_or(0),
                        total: item.get("total").and_then(|x| x.as_u64()).unwrap_or(0),
                        source_url: item
                            .get("url")
                            .and_then(|x| x.as_str())
                            .map(ToString::to_string),
                        anilist_id: item.get("anilistId").and_then(|x| x.as_u64()),
                        episode: item
                            .get("episode")
                            .and_then(|x| x.as_u64())
                            .map(|v| v as u32),
                        audio: item
                            .get("audio")
                            .and_then(|x| x.as_str())
                            .map(ToString::to_string),
                        server: item
                            .get("server")
                            .and_then(|x| x.as_str())
                            .map(ToString::to_string),
                        segments_total: item
                            .get("segmentsTotal")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0) as u32,
                        segments_done: item
                            .get("segmentsDone")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0) as u32,
                        output_path: item
                            .get("path")
                            .and_then(|x| x.as_str())
                            .map(ToString::to_string),
                        error: item
                            .get("error")
                            .and_then(|x| x.as_str())
                            .map(ToString::to_string),
                    };
                    if !options.dry_run {
                        storage.upsert_download(&rec)?;
                    }
                    report.downloads_migrated += 1;
                }
            }
            Err(e) => {
                report.malformed_records += 1;
                report
                    .warnings
                    .push(format!("malformed downloads.json skipped (err: {e})"));
            }
        }
    }

    let mut seen_watchlist: HashSet<(u64, String)> = storage
        .list_watchlist()?
        .into_iter()
        .map(|w| (w.media_id, w.media_type))
        .collect();
    let watchlist_path = user_data_dir.join("watchlist.json");
    if watchlist_path.exists() {
        let raw = std::fs::read_to_string(&watchlist_path)
            .with_context(|| format!("reading {}", watchlist_path.display()))?;
        match serde_json::from_str::<Vec<Value>>(&raw) {
            Ok(arr) => {
                for item in arr {
                    let Some(media_id) = item
                        .get("mediaId")
                        .or_else(|| item.get("id"))
                        .and_then(|x| x.as_u64())
                        .filter(|&v| v > 0)
                    else {
                        report.malformed_records += 1;
                        continue;
                    };
                    let media_type = item
                        .get("mediaType")
                        .and_then(|x| x.as_str())
                        .unwrap_or("ANIME")
                        .to_uppercase();
                    if !seen_watchlist.insert((media_id, media_type.clone())) {
                        report.duplicates_skipped += 1;
                        continue;
                    }
                    let title = item
                        .get("title")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Untitled")
                        .to_string();
                    let list_status = item
                        .get("listStatus")
                        .or_else(|| item.get("status"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("PLANNING")
                        .to_uppercase();
                    let progress =
                        item.get("progress").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    let updated_at = item.get("updatedAt").and_then(|x| x.as_i64()).unwrap_or(0);
                    if !options.dry_run {
                        storage.upsert_watchlist(&WatchlistItem {
                            media_id,
                            media_type,
                            title,
                            list_status,
                            progress,
                            updated_at,
                        })?;
                    }
                    report.watchlist_migrated += 1;
                }
            }
            Err(e) => {
                report.malformed_records += 1;
                report
                    .warnings
                    .push(format!("malformed watchlist.json skipped (err: {e})"));
            }
        }
    }

    let mut seen_progress: HashSet<(u64, u32)> = HashSet::new();
    let history_path = user_data_dir.join("history.json");
    if history_path.exists() {
        let raw = std::fs::read_to_string(&history_path)
            .with_context(|| format!("reading {}", history_path.display()))?;
        match serde_json::from_str::<Vec<Value>>(&raw) {
            Ok(arr) => {
                for item in arr {
                    let Some(anilist_id) = item
                        .get("anilistId")
                        .or_else(|| item.get("id"))
                        .and_then(|x| x.as_u64())
                        .filter(|&v| v > 0)
                    else {
                        report.malformed_records += 1;
                        continue;
                    };
                    let episode = item
                        .get("episode")
                        .or_else(|| item.get("ep"))
                        .and_then(|x| x.as_u64())
                        .unwrap_or(1)
                        .max(1) as u32;
                    if !seen_progress.insert((anilist_id, episode))
                        || storage.load_progress(anilist_id, episode)?.is_some()
                    {
                        report.duplicates_skipped += 1;
                        continue;
                    }
                    let position_sec = item
                        .get("positionSec")
                        .or_else(|| item.get("position"))
                        .or_else(|| item.get("pos"))
                        .and_then(|x| x.as_f64())
                        .filter(|x| x.is_finite() && *x >= 0.0)
                        .unwrap_or(0.0);
                    let duration_sec = item
                        .get("durationSec")
                        .or_else(|| item.get("duration"))
                        .or_else(|| item.get("dur"))
                        .and_then(|x| x.as_f64())
                        .filter(|x| x.is_finite() && *x >= 0.0)
                        .unwrap_or(0.0);
                    let updated_at = item
                        .get("updatedAt")
                        .or_else(|| item.get("t"))
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0);
                    if !options.dry_run {
                        storage.save_progress(&PlaybackProgress {
                            anilist_id,
                            episode,
                            position_sec,
                            duration_sec,
                            updated_at,
                        })?;
                    }
                    report.progress_migrated += 1;
                }
            }
            Err(e) => {
                report.malformed_records += 1;
                report
                    .warnings
                    .push(format!("malformed history.json skipped (err: {e})"));
            }
        }
    }

    // Renderer localStorage: prefer explicit JSON exports, then decode the
    // Chromium `Local Storage/leveldb` store directly (read-only).
    let mut renderer_sources: Vec<(String, BTreeMap<String, String>)> = Vec::new();
    for ls_name in ["localStorage.json", "zk_export.json"] {
        let ls_path = user_data_dir.join(ls_name);
        if !ls_path.exists() {
            continue;
        }
        let raw = std::fs::read_to_string(&ls_path)
            .with_context(|| format!("reading {}", ls_path.display()))?;
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => {
                let mut strings = BTreeMap::new();
                for (k, v) in map {
                    let s = match v {
                        Value::String(s) => s,
                        other => other.to_string(),
                    };
                    strings.insert(k, s);
                }
                renderer_sources.push((ls_name.to_string(), strings));
            }
            _ => {
                report.malformed_records += 1;
                report.warnings.push(format!(
                    "malformed {ls_name} skipped (expected JSON object)"
                ));
            }
        }
    }
    if renderer_sources.is_empty() {
        let ls_leveldb = user_data_dir.join("Local Storage").join("leveldb");
        if ls_leveldb.exists() {
            let ls_scan = crate::chromium::read_local_storage(&ls_leveldb)?;
            report.localstorage_leveldb_keys = ls_scan.entries.len();
            report.chromium_undecodable_records += ls_scan.malformed_records;
            for w in ls_scan.warnings {
                report.warnings.push(format!("Local Storage: {w}"));
            }
            let mut strings = BTreeMap::new();
            for e in ls_scan.entries {
                strings.insert(e.key, e.value);
            }
            renderer_sources.push(("Local Storage/leveldb".to_string(), strings));
        }
    }

    for (_ls_name, map) in renderer_sources {
        for (key, val) in map {
            let parsed_inner: Value =
                serde_json::from_str::<Value>(&val).unwrap_or(Value::String(val.clone()));
            match key.as_str() {
                "zk:list" => {
                    let Some(arr) = parsed_inner.as_array() else {
                        report.malformed_records += 1;
                        continue;
                    };
                    for item in arr {
                        let Some(media_id) =
                            item.get("id").and_then(|x| x.as_u64()).filter(|&v| v > 0)
                        else {
                            report.malformed_records += 1;
                            continue;
                        };
                        let media_type = "ANIME".to_string();
                        if !seen_watchlist.insert((media_id, media_type.clone())) {
                            report.duplicates_skipped += 1;
                            continue;
                        }
                        let title = item
                            .get("title")
                            .and_then(|x| x.as_str())
                            .unwrap_or("Untitled")
                            .to_string();
                        let list_status = item
                            .get("status")
                            .and_then(|x| x.as_str())
                            .unwrap_or("PLANNING")
                            .to_uppercase();
                        let progress =
                            item.get("progress").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                        let updated_at = item
                            .get("updatedAt")
                            .or_else(|| item.get("addedAt"))
                            .and_then(|x| x.as_i64())
                            .unwrap_or(0)
                            / 1000;
                        if !options.dry_run {
                            storage.upsert_watchlist(&WatchlistItem {
                                media_id,
                                media_type,
                                title,
                                list_status,
                                progress,
                                updated_at,
                            })?;
                        }
                        report.watchlist_migrated += 1;
                    }
                }
                "zk:history" => {
                    let Some(arr) = parsed_inner.as_array() else {
                        report.malformed_records += 1;
                        continue;
                    };
                    for item in arr {
                        let Some(anilist_id) =
                            item.get("id").and_then(|x| x.as_u64()).filter(|&v| v > 0)
                        else {
                            report.malformed_records += 1;
                            continue;
                        };
                        let ep = item.get("ep").and_then(|x| x.as_u64()).unwrap_or(1).max(1) as u32;
                        if !seen_progress.insert((anilist_id, ep))
                            || storage.load_progress(anilist_id, ep)?.is_some()
                        {
                            report.duplicates_skipped += 1;
                            continue;
                        }
                        let pos = item
                            .get("pos")
                            .and_then(|x| x.as_f64())
                            .filter(|x| x.is_finite() && *x >= 0.0)
                            .unwrap_or(0.0);
                        let dur = item
                            .get("dur")
                            .and_then(|x| x.as_f64())
                            .filter(|x| x.is_finite() && *x >= 0.0)
                            .unwrap_or(0.0);
                        let updated_at = item.get("t").and_then(|x| x.as_i64()).unwrap_or(0) / 1000;
                        if !options.dry_run {
                            storage.save_progress(&PlaybackProgress {
                                anilist_id,
                                episode: ep,
                                position_sec: pos,
                                duration_sec: dur,
                                updated_at,
                            })?;
                        }
                        report.progress_migrated += 1;
                    }
                }
                "zk:reading:v1" => {
                    let Some(arr) = parsed_inner.as_array() else {
                        report.malformed_records += 1;
                        continue;
                    };
                    let mut seen_manga: HashSet<(u64, String)> = HashSet::new();
                    let mut seen_novel: HashSet<String> = HashSet::new();
                    for item in arr {
                        let kind = item.get("kind").and_then(|x| x.as_str()).unwrap_or("");
                        let id_str = item.get("id").and_then(|x| x.as_str()).unwrap_or("").trim();
                        if id_str.is_empty() {
                            report.malformed_records += 1;
                            continue;
                        }
                        let title = item
                            .get("title")
                            .and_then(|x| x.as_str())
                            .unwrap_or(id_str)
                            .to_string();
                        let label = item
                            .get("label")
                            .and_then(|x| x.as_str())
                            .unwrap_or("1")
                            .to_string();
                        let progress = item
                            .get("progress")
                            .and_then(|x| x.as_f64())
                            .filter(|x| x.is_finite() && *x >= 0.0)
                            .unwrap_or(0.0);
                        let updated_at = item.get("t").and_then(|x| x.as_i64()).unwrap_or(0) / 1000;
                        match kind {
                            "manga" => {
                                let manga_id = id_str.parse::<u64>().unwrap_or_else(|_| {
                                    // Preserve non-numeric Electron worker slug deterministically
                                    let mut h = 0xcbf29ce484222325u64;
                                    for b in id_str.as_bytes() {
                                        h ^= u64::from(*b);
                                        h = h.wrapping_mul(0x100000001b3);
                                    }
                                    h.max(1)
                                });
                                let ch_id = item
                                    .get("resume")
                                    .and_then(|x| x.as_str())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(&label)
                                    .to_string();
                                if !seen_manga.insert((manga_id, ch_id.clone()))
                                    || storage.load_manga_progress(manga_id, &ch_id)?.is_some()
                                {
                                    report.duplicates_skipped += 1;
                                    continue;
                                }
                                if !options.dry_run {
                                    storage.save_manga_progress(&MangaProgress {
                                        manga_id,
                                        chapter_id: ch_id,
                                        page_index: (progress * 20.0).round() as u32,
                                        total_pages: 20,
                                        updated_at,
                                    })?;
                                }
                                report.manga_migrated += 1;
                            }
                            "novel" => {
                                let doc_id = format!("electron:{id_str}");
                                if !seen_novel.insert(doc_id.clone())
                                    || storage.load_novel_progress(&doc_id)?.is_some()
                                {
                                    report.duplicates_skipped += 1;
                                    continue;
                                }
                                let ch_num = label
                                    .split(|c: char| !c.is_ascii_digit())
                                    .find(|s| !s.is_empty())
                                    .and_then(|s| s.parse::<u32>().ok())
                                    .map(|n| n.saturating_sub(1))
                                    .unwrap_or(0);
                                if !options.dry_run {
                                    storage.save_novel_progress(&NovelProgress {
                                        doc_id,
                                        title,
                                        chapter_idx: ch_num,
                                        scroll_pct: progress.clamp(0.0, 1.0) as f32,
                                        bookmarked: false,
                                        updated_at,
                                    })?;
                                }
                                report.novel_migrated += 1;
                            }
                            _ => {
                                report.malformed_records += 1;
                            }
                        }
                    }
                }
                other if other.starts_with("zk:last:") => {
                    let Some(anilist_id) = other
                        .strip_prefix("zk:last:")
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|&v| v > 0)
                    else {
                        report.malformed_records += 1;
                        continue;
                    };
                    let ep = parsed_inner
                        .as_u64()
                        .or_else(|| parsed_inner.as_str().and_then(|s| s.parse::<u64>().ok()))
                        .unwrap_or(0) as u32;
                    if ep == 0 {
                        report.malformed_records += 1;
                        continue;
                    }
                    if !seen_progress.insert((anilist_id, ep))
                        || storage.load_progress(anilist_id, ep)?.is_some()
                    {
                        report.duplicates_skipped += 1;
                        continue;
                    }
                    if !options.dry_run {
                        storage.save_progress(&PlaybackProgress {
                            anilist_id,
                            episode: ep,
                            position_sec: 0.0,
                            duration_sec: 0.0,
                            updated_at: 0,
                        })?;
                    }
                    report.progress_migrated += 1;
                }
                "zk:client_id" => {
                    let cid = parsed_inner
                        .as_str()
                        .unwrap_or(val.as_str())
                        .trim()
                        .to_string();
                    if cid.is_empty() {
                        report.malformed_records += 1;
                        continue;
                    }
                    if !options.dry_run {
                        storage.save_user_identifier("watch_party_client_id", &cid)?;
                    }
                    report.user_identifiers_migrated += 1;
                }
                "zk:custom_lists" => match serde_json::to_string(&parsed_inner) {
                    Ok(list) => {
                        if !options.dry_run {
                            storage.save_user_identifier("custom_lists", &list)?;
                        }
                        report.user_identifiers_migrated += 1;
                    }
                    Err(_) => report.malformed_records += 1,
                },
                "zk:ach-counts" => match serde_json::to_string(&parsed_inner) {
                    Ok(counts) => {
                        if !options.dry_run {
                            storage.save_user_identifier("achievement_counts", &counts)?;
                        }
                        report.user_identifiers_migrated += 1;
                    }
                    Err(_) => report.malformed_records += 1,
                },
                "zk:ascension:v2" | "zk:ascension:v1" => {
                    match parsed_inner.get("totalXp").and_then(|x| x.as_u64()) {
                        Some(xp) => {
                            let current = storage.load_ascension()?;
                            if current.xp == 0 {
                                if !options.dry_run {
                                    storage.record_ascension_activity(xp, 0, 0)?;
                                }
                                report.ascension_migrated = true;
                            } else {
                                report.duplicates_skipped += 1;
                            }
                        }
                        None => report.malformed_records += 1,
                    }
                }
                other => {
                    // Known renderer UI/player preferences are carried over
                    // verbatim into `kv_settings` as `electron_pref:<key>`
                    // so no user setting is silently discarded.
                    const KNOWN_PREF_KEYS: &[&str] = &[
                        "zp-ar",
                        "zp-cap",
                        "zp-pf",
                        "zp-upm",
                        "zp-vfx",
                        "zk_anon_username",
                        "zk_my_sent_msgs",
                        "zk:eplayout",
                        "zk_sidebar_collapsed",
                    ];
                    if KNOWN_PREF_KEYS.contains(&other) {
                        match serde_json::to_string(&parsed_inner) {
                            Ok(json) => {
                                // Dry-run must report the same counts as a real
                                // run WITHOUT writing anything to the
                                // destination database (Phase 8.5 fix: the
                                // electron_pref branch previously persisted
                                // unconditionally, mutating the user's DB
                                // during a preview).
                                if options.dry_run {
                                    report.electron_prefs_migrated += 1;
                                } else {
                                    match storage
                                        .save_kv_raw(&format!("electron_pref:{other}"), &json)
                                    {
                                        Ok(()) => report.electron_prefs_migrated += 1,
                                        Err(e) => {
                                            report.malformed_records += 1;
                                            report
                                                .warnings
                                                .push(format!("pref '{other}' save failed: {e}"));
                                        }
                                    }
                                }
                            }
                            Err(_) => report.malformed_records += 1,
                        }
                    } else {
                        report
                            .unsupported_records
                            .push(format!("localStorage key '{other}'"));
                    }
                }
            }
        }
    }

    // Chromium IndexedDB offline chapter cache (`zenkai_offline.offline_chapters`).
    let idb_root = user_data_dir.join("IndexedDB");
    if idb_root.exists() {
        let idb_scan = crate::chromium::read_indexeddb(&idb_root)?;
        report.chromium_undecodable_records += idb_scan.unsupported_records.len();
        for r in idb_scan.unsupported_records {
            report.unsupported_records.push(format!("IndexedDB: {r}"));
        }
        let mut seen_offline: HashSet<String> = HashSet::new();
        for record in &idb_scan.records {
            let is_target =
                record.database.ends_with("/zenkai_offline") && record.store == "offline_chapters";
            if !is_target {
                report.unsupported_records.push(format!(
                    "IndexedDB: non-Zenkai database/store '{}/{}' not migrated",
                    record.database, record.store
                ));
                continue;
            }
            let obj = match record.value.as_object() {
                Some(o) => o,
                None => {
                    report.malformed_records += 1;
                    report.warnings.push(format!(
                        "IndexedDB offline_chapters key {}: value is not an object",
                        record.key
                    ));
                    continue;
                }
            };
            let Some(id) = obj
                .get("id")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
            else {
                report.malformed_records += 1;
                report
                    .warnings
                    .push("IndexedDB offline_chapters record missing 'id'".into());
                continue;
            };
            let kind = obj
                .get("kind")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if kind != "manga" && kind != "novel" {
                report.malformed_records += 1;
                report.warnings.push(format!(
                    "IndexedDB offline_chapters '{id}': unknown kind '{kind}'"
                ));
                continue;
            }
            let media_id = obj
                .get("mediaId")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let unit = obj.get("unit").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let title = obj
                .get("title")
                .and_then(|x| x.as_str())
                .unwrap_or(id)
                .to_string();
            let pages: Option<Vec<String>> = obj.get("pages").and_then(|x| {
                x.as_array().map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(ToString::to_string))
                        .collect()
                })
            });
            let content = obj
                .get("content")
                .and_then(|x| x.as_str())
                .map(ToString::to_string);
            let cached_at = obj.get("cachedAt").and_then(|x| x.as_u64()).unwrap_or(0);
            let size_bytes = obj.get("sizeBytes").and_then(|x| x.as_u64()).unwrap_or(0);
            if !seen_offline.insert(id.to_string()) || storage.load_offline_chapter(id)?.is_some() {
                report.duplicates_skipped += 1;
                continue;
            }
            if !options.dry_run {
                storage.save_offline_chapter(&OfflineChapterRecord {
                    id: id.to_string(),
                    kind: kind.clone(),
                    media_id,
                    unit,
                    title,
                    pages,
                    content,
                    cached_at,
                    size_bytes,
                })?;
            }
            report.offline_chapters_migrated += 1;
        }
    }

    // Exact destination record counts (post-import, or at dry-run time).
    report.destination_counts = destination_counts(storage);

    report.integrity_ok = storage.quick_check()?;
    if !options.dry_run && report.integrity_ok {
        if let Some(ref hash) = source_hash {
            if report.warnings.is_empty() {
                let report_json = serde_json::to_string(&report)?;
                storage.record_migration_history(
                    &user_data_dir.display().to_string(),
                    hash,
                    &report_json,
                )?;
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn electron_dry_run_migration_handles_duplicates_malformed_and_unsupported_idempotently() {
        let root = std::env::temp_dir().join("zenkai_p82_migration_full_test");
        let _ = std::fs::remove_dir_all(&root);
        let ud = root.join("electron_userData");
        std::fs::create_dir_all(ud.join("IndexedDB")).unwrap();
        let db_path = root.join("zenkai.db");

        std::fs::write(
            ud.join("settings.json"),
            r#"{"theme":"light","hwDecode":false,"channel":"beta","windowState":{"x":10,"y":20,"width":1366,"height":768,"maximized":false}}"#,
        )
        .unwrap();
        std::fs::write(
            ud.join("downloads.json"),
            r#"[
              {"id":"dl-1","name":"Ep 1.mp4","status":"completed","bytes":100,"total":100},
              {"id":"dl-1","name":"Duplicate","status":"paused"},
              {"id":"","name":"Bad"}
            ]"#,
        )
        .unwrap();
        std::fs::write(
            ud.join("localStorage.json"),
            serde_json::json!({
                "zk:list": serde_json::to_string(&serde_json::json!([
                    {"id": 21, "title": "ONE PIECE", "status": "watching", "progress": 100, "addedAt": 1700000000000i64},
                    {"id": 0, "title": "Bad"}
                ])).unwrap(),
                "zk:history": serde_json::to_string(&serde_json::json!([
                    {"id": 21, "ep": 100, "pos": 420.5, "dur": 1420.0, "t": 1700000005000i64}
                ])).unwrap(),
                "zk:reading:v1": serde_json::to_string(&serde_json::json!([
                    {"kind": "manga", "id": "321", "title": "Berserk", "label": "Ch. 12", "resume": "ch-12", "progress": 0.5, "t": 1700000010000i64},
                    {"kind": "novel", "id": "syosetu:abc", "title": "ReZero", "label": "Chapter 3", "progress": 0.75, "t": 1700000020000i64},
                    {"kind": "unknown", "id": "x"}
                ])).unwrap(),
                "zk:last:99": "4",
                "zk:custom_lists": "[]",
                "zp-ar": serde_json::to_string(&serde_json::json!({"enabled": true, "level": 2})).unwrap()
            })
            .to_string(),
        )
        .unwrap();

        let storage = Storage::open_file(&db_path).unwrap();

        // 1. Dry-run: computes exact counts without mutating SQLite or creating backup
        let dry = import_electron_userdata_with_options(
            &ud,
            Some(&db_path),
            &storage,
            MigrationOptions { dry_run: true },
        )
        .unwrap();
        assert!(dry.dry_run);
        assert!(dry.settings_migrated);
        assert_eq!(dry.downloads_migrated, 1);
        assert_eq!(dry.watchlist_migrated, 1);
        assert_eq!(dry.progress_migrated, 2); // zk:history + zk:last:99
        assert_eq!(dry.manga_migrated, 1);
        assert_eq!(dry.novel_migrated, 1);
        assert_eq!(dry.duplicates_skipped, 1); // duplicate dl-1
        assert_eq!(dry.malformed_records, 3); // empty dl id, id=0 watchlist, unknown reading kind
        assert!(dry.backup_path.is_none());
        // An empty IndexedDB directory yields no decodable records and no errors.
        assert_eq!(dry.offline_chapters_migrated, 0);
        // zk:custom_lists is now a supported user-identifier migration source.
        assert_eq!(dry.user_identifiers_migrated, 1);
        // Dry-run must report the electron_pref count WITHOUT writing it.
        assert_eq!(dry.electron_prefs_migrated, 1);
        assert_eq!(
            storage.load_kv_raw("electron_pref:zp-ar").unwrap(),
            None,
            "dry-run must not persist electron_pref rows"
        );
        assert!(storage.list_watchlist().unwrap().is_empty());

        // 2. Real migration: creates backup, migrates all supported data, checks integrity
        let real = import_electron_userdata_with_backup(&ud, Some(&db_path), &storage).unwrap();
        assert!(!real.dry_run);
        assert!(real.integrity_ok);
        assert_eq!(real.electron_prefs_migrated, 1);
        assert!(storage.load_kv_raw("electron_pref:zp-ar").is_ok());
        assert!(db_path.with_extension("db.pre-migration.bak").exists());
        assert_eq!(storage.load_settings().unwrap().theme, "light");
        assert_eq!(storage.list_downloads().unwrap().len(), 1);
        assert_eq!(storage.list_watchlist().unwrap().len(), 1);
        assert_eq!(
            storage
                .load_progress(21, 100)
                .unwrap()
                .unwrap()
                .position_sec,
            420.5
        );
        assert_eq!(storage.load_progress(99, 4).unwrap().unwrap().episode, 4);
        assert_eq!(
            storage
                .load_manga_progress(321, "ch-12")
                .unwrap()
                .unwrap()
                .page_index,
            10
        );
        assert_eq!(
            storage
                .load_novel_progress("electron:syosetu:abc")
                .unwrap()
                .unwrap()
                .chapter_idx,
            2
        );

        // 3. Re-run: idempotent skip via migration_history SHA-256
        let rerun = import_electron_userdata_with_backup(&ud, Some(&db_path), &storage).unwrap();
        assert!(rerun.already_migrated);

        let _ = std::fs::remove_dir_all(&root);
    }
}
