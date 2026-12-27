use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub hw_decode: bool,
    pub gpu_preference: String,
    pub ai_upscale: bool,
    pub upscale_mode: String,
    pub download_dir: String,
    pub channel: String,
    pub rpc_enabled: bool,
    pub pause_on_close: bool,
    pub first_launch_seen: bool,
    #[serde(default = "default_accent_preset")]
    pub accent_preset: String,
    #[serde(default)]
    pub anime_only_mode: bool,
    #[serde(default = "default_true")]
    pub auto_next_episode: bool,
    #[serde(default = "default_manga_reading_mode")]
    pub manga_reading_mode: String,
    #[serde(default = "default_manga_direction")]
    pub manga_direction: String,
    #[serde(default = "default_manga_zoom_pct")]
    pub manga_zoom_pct: u16,
    #[serde(default = "default_novel_font_size")]
    pub novel_font_size: u16,
    #[serde(default = "default_novel_line_height_pct")]
    pub novel_line_height_pct: u16,
    #[serde(default = "default_novel_width")]
    pub novel_width: u16,
    #[serde(default = "default_novel_theme")]
    pub novel_theme: String,
    #[serde(default = "default_audio_track")]
    pub preferred_audio_track: String,
    #[serde(default = "default_sub_track")]
    pub preferred_sub_track: String,
    /// Update control server URL carried over from the Electron `settings.json`.
    #[serde(default)]
    pub update_server_url: Option<String>,
    /// Subtitle delay in milliseconds (Electron settings.json `subtitleDelay`).
    #[serde(default)]
    pub subtitle_delay: i64,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default)]
    pub spoiler_free: bool,
}

fn default_audio_track() -> String {
    "Auto (1)".to_string()
}

/// Offline cached chapter record (Electron IndexedDB `zenkai_offline.offline_chapters`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OfflineChapterRecord {
    pub id: String,
    pub kind: String,
    pub media_id: String,
    pub unit: u32,
    pub title: String,
    pub pages: Option<Vec<String>>,
    pub content: Option<String>,
    pub cached_at: u64,
    pub size_bytes: u64,
}

fn default_sub_track() -> String {
    "Track 1".to_string()
}

fn default_accent_preset() -> String {
    "cyan".to_string()
}

fn default_true() -> bool {
    true
}

fn default_manga_reading_mode() -> String {
    "single".to_string()
}

fn default_manga_direction() -> String {
    "ltr".to_string()
}

fn default_manga_zoom_pct() -> u16 {
    100
}

fn default_novel_font_size() -> u16 {
    18
}

fn default_novel_line_height_pct() -> u16 {
    160
}

fn default_novel_width() -> u16 {
    760
}

fn default_novel_theme() -> String {
    "dark".to_string()
}

pub fn default_download_dir() -> String {
    if let Ok(xdg) = std::env::var("XDG_DOWNLOAD_DIR") {
        let p = PathBuf::from(xdg.trim());
        if p.is_absolute() {
            return p.join("Zenkai").to_string_lossy().into_owned();
        }
    }
    #[cfg(windows)]
    let home_env = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"));
    #[cfg(not(windows))]
    let home_env = std::env::var("HOME");
    if let Ok(home) = home_env {
        let p = PathBuf::from(home.trim());
        if p.is_absolute() {
            return p
                .join("Downloads")
                .join("Zenkai")
                .to_string_lossy()
                .into_owned();
        }
    }
    let data_parent = Storage::default_db_path()
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| std::env::temp_dir().join("zenkai-desktop"));
    data_parent.join("downloads").to_string_lossy().into_owned()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            hw_decode: true,
            gpu_preference: "high-performance".to_string(),
            ai_upscale: false,
            upscale_mode: "fast".to_string(),
            download_dir: default_download_dir(),
            channel: "stable".to_string(),
            rpc_enabled: true,
            pause_on_close: true,
            first_launch_seen: false,
            accent_preset: "crimson".to_string(),
            anime_only_mode: false,
            auto_next_episode: true,
            manga_reading_mode: default_manga_reading_mode(),
            manga_direction: default_manga_direction(),
            manga_zoom_pct: default_manga_zoom_pct(),
            novel_font_size: default_novel_font_size(),
            novel_line_height_pct: default_novel_line_height_pct(),
            novel_width: default_novel_width(),
            novel_theme: default_novel_theme(),
            preferred_audio_track: default_audio_track(),
            preferred_sub_track: default_sub_track(),
            subtitle_delay: 0,
            update_server_url: None,
            sidebar_collapsed: false,
            spoiler_free: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MovieProgress {
    pub tmdb_id: u64,
    pub media_type: String,
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub poster_url: Option<String>,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MediaMetadataCache {
    pub media_key: String,
    pub title: String,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: 80,
            y: 60,
            width: 1280,
            height: 800,
            maximized: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadMetadata {
    pub title: Option<String>,
    pub format: Option<String>,
    pub thumbnail: Option<String>,
    pub media_type: Option<String>,
    pub season: Option<u32>,
    pub overview: Option<String>,
    pub provider: Option<String>,
    pub media_id: Option<String>,
}

fn sanitize_meta_text(raw: Option<&str>, max_chars: usize) -> Option<String> {
    let s: String = raw?
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max_chars)
        .collect();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn sanitize_meta_thumbnail(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return None;
    }
    Some(trimmed.to_string())
}

impl DownloadMetadata {
    pub fn sanitized(&self) -> Self {
        let media_type = self.media_type.as_deref().and_then(|mt| match mt {
            "anime" | "movie" | "tv" => Some(mt.to_string()),
            _ => None,
        });
        let season = self.season.filter(|&s| s <= 1000);
        Self {
            title: sanitize_meta_text(self.title.as_deref(), 512),
            format: sanitize_meta_text(self.format.as_deref(), 64),
            thumbnail: sanitize_meta_thumbnail(self.thumbnail.as_deref()),
            media_type,
            season,
            overview: sanitize_meta_text(self.overview.as_deref(), 2000),
            provider: sanitize_meta_text(self.provider.as_deref(), 64),
            media_id: sanitize_meta_text(self.media_id.as_deref(), 128),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.format.is_none()
            && self.thumbnail.is_none()
            && self.media_type.is_none()
            && self.season.is_none()
            && self.overview.is_none()
            && self.provider.is_none()
            && self.media_id.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    pub id: String,
    pub name: String,
    pub status: String,
    pub bytes: u64,
    pub total: u64,
    #[serde(skip_serializing)]
    pub source_url: Option<String>,
    pub anilist_id: Option<u64>,
    pub episode: Option<u32>,
    pub audio: Option<String>,
    pub server: Option<String>,
    pub segments_total: u32,
    pub segments_done: u32,
    pub output_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackProgress {
    pub anilist_id: u64,
    pub episode: u32,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WatchlistItem {
    pub media_id: u64,
    pub media_type: String,
    pub title: String,
    pub list_status: String,
    pub progress: u32,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MangaProgress {
    pub manga_id: u64,
    pub chapter_id: String,
    pub page_index: u32,
    pub total_pages: u32,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NovelProgress {
    pub doc_id: String,
    pub title: String,
    pub chapter_idx: u32,
    pub scroll_pct: f32,
    pub bookmarked: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AscensionState {
    pub xp: u64,
    pub level: u32,
    pub rank_name: String,
    pub episodes_watched: u32,
    pub chapters_read: u32,
}

impl AscensionState {
    pub fn level_for_xp(xp: u64) -> u32 {
        ((xp / 250) + 1) as u32
    }

    pub fn rank_for_xp(xp: u64) -> &'static str {
        match xp {
            0..=499 => "E-Rank",
            500..=1_499 => "D-Rank",
            1_500..=3_499 => "C-Rank",
            3_500..=6_999 => "B-Rank",
            7_000..=14_999 => "A-Rank",
            15_000..=29_999 => "S-Rank",
            _ => "Shadow Monarch",
        }
    }
}

pub struct Storage {
    conn: Connection,
}

impl Storage {
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let s = Self { conn };
        s.migrate()?;
        Ok(s)
    }

    pub fn open_file(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let qc: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .context("SQLite quick_check execution failed")?;
        if qc != "ok" {
            anyhow::bail!("SQLite quick_check failed: {qc}");
        }
        let s = Self { conn };
        let ver = s.schema_version()?;
        if ver > 0 && ver < 5 {
            let bak = path.with_extension(format!("db.pre-v5-from-v{ver}.bak"));
            if !bak.exists() {
                let _ = s.conn.pragma_update(None, "wal_checkpoint", "TRUNCATE");
                let _ = std::fs::copy(path, &bak);
            }
        }
        s.migrate()?;
        Ok(s)
    }

    /// Returns true only when `err` represents confirmed SQLite file corruption
    /// (never transient I/O, permission, locking, or schema errors).
    pub fn is_sqlite_corruption_error(err: &anyhow::Error) -> bool {
        for cause in err.chain() {
            if let Some(rusqlite::Error::SqliteFailure(ffi, _)) =
                cause.downcast_ref::<rusqlite::Error>()
            {
                if matches!(
                    ffi.code,
                    rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
                ) {
                    return true;
                }
            }
            let msg = cause.to_string().to_ascii_lowercase();
            if msg.contains("file is not a database")
                || msg.contains("database disk image is malformed")
                || msg.contains("sqlite quick_check failed")
            {
                return true;
            }
        }
        false
    }

    fn collision_safe_corrupt_backup_path(path: &Path) -> PathBuf {
        let base = path.with_extension("db.corrupt.bak");
        if !base.exists() {
            return base;
        }
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        for n in 0..1000u32 {
            let candidate = path.with_extension(format!("db.corrupt.{ts}.{n}.bak"));
            if !candidate.exists() {
                return candidate;
            }
        }
        path.with_extension(format!("db.corrupt.{ts}.bak"))
    }

    /// Creates a consistent, WAL-safe SQLite snapshot at `dest` using `VACUUM INTO`.
    pub fn backup_to_path(&self, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = dest.with_extension("bak.tmp");
        let _ = std::fs::remove_file(&tmp);
        let escaped = tmp.to_string_lossy().replace('\'', "''");
        self.conn
            .execute(&format!("VACUUM INTO '{escaped}'"), [])
            .with_context(|| format!("SQLite VACUUM INTO {}", tmp.display()))?;
        std::fs::rename(&tmp, dest)
            .with_context(|| format!("renaming backup to {}", dest.display()))?;
        Ok(())
    }

    /// Opens SQLite file and quarantines confirmed-corrupt database files to a collision-safe
    /// `<name>.corrupt.bak` before reinitializing. Non-corruption errors (permissions, locking,
    /// transient I/O) are returned untouched without renaming or deleting WAL/SHM files.
    /// Opens an existing SQLite file strictly read-only without creating directories,
    /// changing journal mode, migrating schemas, quarantining files, or mutating data.
    pub fn open_file_readonly(path: &Path) -> Result<Self> {
        let flags =
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(path, flags)
            .with_context(|| format!("opening SQLite database read-only at {}", path.display()))?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        let qc: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .with_context(|| {
                format!("SQLite read-only quick_check failed at {}", path.display())
            })?;
        if !qc.eq_ignore_ascii_case("ok") {
            anyhow::bail!("SQLite quick_check failed: {qc}");
        }
        Ok(Self { conn })
    }

    pub fn open_file_with_recovery(path: &Path) -> Result<(Self, bool)> {
        match Self::open_file(path) {
            Ok(s) => Ok((s, false)),
            Err(e) if path.exists() && Self::is_sqlite_corruption_error(&e) => {
                let bak = Self::collision_safe_corrupt_backup_path(path);
                std::fs::rename(path, &bak).with_context(|| {
                    format!(
                        "quarantining corrupt database {} -> {}",
                        path.display(),
                        bak.display()
                    )
                })?;
                // Move sidecar WAL/SHM files alongside the backup only after main DB rename succeeded.
                for (ext, bak_suffix) in [("db-wal", "wal"), ("db-shm", "shm")] {
                    let sidecar = path.with_extension(ext);
                    if sidecar.exists() {
                        let sidecar_bak = bak.with_extension(format!("bak-{bak_suffix}"));
                        if std::fs::rename(&sidecar, &sidecar_bak).is_err() {
                            let _ = std::fs::remove_file(&sidecar);
                        }
                    }
                }
                Ok((Self::open_file(path)?, true))
            }
            Err(e) => Err(e),
        }
    }

    pub fn default_db_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|p| PathBuf::from(p).join("AppData").join("Local"))
            })
            .unwrap_or_else(|| PathBuf::from("."));

        #[cfg(target_os = "macos")]
        let base = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library").join("Application Support"))
            .unwrap_or_else(|| PathBuf::from("."));

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .map(|h| PathBuf::from(h).join(".local").join("share"))
                    .unwrap_or_else(|| PathBuf::from("."))
            });

        base.join("zenkai-desktop").join("zenkai.db")
    }

    pub fn schema_version(&self) -> Result<u32> {
        let has_table: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |r| r.get(0),
        )?;
        if has_table == 0 {
            return Ok(0);
        }
        let ver: u32 = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?;
        Ok(ver)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );",
        )?;
        let current = self.schema_version()?;
        if current < 1 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS kv_settings (
                    key TEXT PRIMARY KEY,
                    json_value TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS downloads (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    status TEXT NOT NULL,
                    bytes INTEGER NOT NULL DEFAULT 0,
                    total INTEGER NOT NULL DEFAULT 0,
                    source_url TEXT,
                    anilist_id INTEGER,
                    episode INTEGER,
                    audio TEXT,
                    server TEXT,
                    segments_total INTEGER NOT NULL DEFAULT 0,
                    segments_done INTEGER NOT NULL DEFAULT 0,
                    output_path TEXT,
                    error TEXT,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS playback_progress (
                    anilist_id INTEGER NOT NULL,
                    episode INTEGER NOT NULL,
                    position_sec REAL NOT NULL,
                    duration_sec REAL NOT NULL,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (anilist_id, episode)
                );",
            )?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, unixepoch())",
                [],
            )?;
            tx.commit()?;
        }
        if current < 2 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS watchlist (
                    media_id INTEGER NOT NULL,
                    media_type TEXT NOT NULL,
                    title TEXT NOT NULL,
                    list_status TEXT NOT NULL DEFAULT 'PLANNING',
                    progress INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (media_id, media_type)
                );",
            )?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (2, unixepoch())",
                [],
            )?;
            tx.commit()?;
        }
        if current < 3 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS ascension_state (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    xp INTEGER NOT NULL DEFAULT 0,
                    episodes_watched INTEGER NOT NULL DEFAULT 0,
                    chapters_read INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
                );
                INSERT OR IGNORE INTO ascension_state (id, xp, episodes_watched, chapters_read)
                VALUES (1, 0, 0, 0);",
            )?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (3, unixepoch())",
                [],
            )?;
            tx.commit()?;
        }
        if current < 4 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS ascension_rewards (
                    media_type TEXT NOT NULL,
                    media_id INTEGER NOT NULL,
                    unit INTEGER NOT NULL,
                    xp_awarded INTEGER NOT NULL,
                    awarded_at INTEGER NOT NULL DEFAULT (unixepoch()),
                    PRIMARY KEY (media_type, media_id, unit)
                );
                CREATE TABLE IF NOT EXISTS migration_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    source_dir TEXT NOT NULL,
                    source_sha256 TEXT NOT NULL,
                    report_json TEXT NOT NULL,
                    migrated_at INTEGER NOT NULL DEFAULT (unixepoch())
                );
                CREATE TABLE IF NOT EXISTS manga_progress (
                    manga_id INTEGER NOT NULL,
                    chapter_id TEXT NOT NULL,
                    page_index INTEGER NOT NULL,
                    total_pages INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (manga_id, chapter_id)
                );",
            )?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (4, unixepoch())",
                [],
            )?;
            tx.commit()?;
        }
        if current < 5 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS novel_progress (
                    doc_id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    chapter_idx INTEGER NOT NULL DEFAULT 0,
                    scroll_pct REAL NOT NULL DEFAULT 0.0,
                    bookmarked INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
                );",
            )?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (5, unixepoch())",
                [],
            )?;
            tx.commit()?;
        }
        if current < 6 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS offline_chapters (
                    id TEXT PRIMARY KEY,
                    kind TEXT NOT NULL,
                    media_id TEXT NOT NULL,
                    unit INTEGER NOT NULL,
                    title TEXT NOT NULL,
                    pages_json TEXT,
                    content TEXT,
                    cached_at INTEGER NOT NULL DEFAULT 0,
                    size_bytes INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS idx_offline_chapters_media
                    ON offline_chapters (kind, media_id);
                CREATE TABLE IF NOT EXISTS user_identifiers (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL,
                    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
                );",
            )?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (6, unixepoch())",
                [],
            )?;
            tx.commit()?;
        }
        if current < 7 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS movie_progress (
                    tmdb_id INTEGER NOT NULL,
                    media_type TEXT NOT NULL,
                    season INTEGER NOT NULL DEFAULT 0,
                    episode INTEGER NOT NULL DEFAULT 0,
                    title TEXT NOT NULL DEFAULT '',
                    poster_url TEXT,
                    position_sec REAL NOT NULL,
                    duration_sec REAL NOT NULL,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (tmdb_id, media_type, season, episode)
                );
                CREATE TABLE IF NOT EXISTS media_metadata_cache (
                    media_key TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    cover_url TEXT,
                    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
                );",
            )?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (7, unixepoch())",
                [],
            )?;
            tx.commit()?;
        }
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS installed_extensions (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                version TEXT NOT NULL,
                manifest_url TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                types_json TEXT NOT NULL DEFAULT '[]',
                catalogs_json TEXT NOT NULL DEFAULT '[]',
                enabled INTEGER NOT NULL DEFAULT 1,
                installed_at INTEGER NOT NULL DEFAULT (unixepoch())
            );",
        )?;
        Ok(())
    }

    pub fn load_settings(&self) -> Result<AppSettings> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT json_value FROM kv_settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .ok();
        match raw {
            Some(s) => {
                let mut settings: AppSettings =
                    serde_json::from_str(&s).context("corrupt app_settings JSON")?;
                if settings.upscale_mode == "anime4k_cnn_x2_m" {
                    // Legacy alias: same algorithm as the "fast" (CNNx2M) preset.
                    settings.upscale_mode = "fast".to_string();
                }
                if settings.download_dir == "Downloads/Zenkai"
                    || settings.download_dir.trim().is_empty()
                {
                    settings.download_dir = default_download_dir();
                }
                Ok(settings)
            }
            None => Ok(AppSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let json = serde_json::to_string(settings)?;
        self.conn.execute(
            "INSERT INTO kv_settings (key, json_value) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET json_value = excluded.json_value",
            params![json],
        )?;
        Ok(())
    }

    pub fn load_window_state(&self) -> Result<WindowState> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT json_value FROM kv_settings WHERE key = 'window_state'",
                [],
                |r| r.get(0),
            )
            .ok();
        match raw {
            Some(s) => Ok(serde_json::from_str(&s)?),
            None => Ok(WindowState::default()),
        }
    }

    pub fn save_window_state(&self, state: &WindowState) -> Result<()> {
        let json = serde_json::to_string(state)?;
        self.conn.execute(
            "INSERT INTO kv_settings (key, json_value) VALUES ('window_state', ?1)
             ON CONFLICT(key) DO UPDATE SET json_value = excluded.json_value",
            params![json],
        )?;
        Ok(())
    }

    /// Saves an arbitrary JSON value under a namespaced key in `kv_settings`
    /// (used e.g. for Electron-migrated UI/player preferences
    /// `electron_pref:<original localStorage key>`).
    pub fn save_kv_raw(&self, key: &str, json_value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO kv_settings (key, json_value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET json_value = excluded.json_value",
            params![key, json_value],
        )?;
        Ok(())
    }

    pub fn load_kv_raw(&self, key: &str) -> Result<Option<String>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT json_value FROM kv_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .ok();
        Ok(raw)
    }

    /// Counts `kv_settings` rows whose key starts with `prefix`.
    pub fn count_kv_by_prefix(&self, prefix: &str) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(1) FROM kv_settings WHERE key LIKE ?1 || '%'",
            params![prefix],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    pub fn upsert_download(&self, d: &DownloadRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO downloads (
                id, name, status, bytes, total, source_url, anilist_id, episode, audio,
                server, segments_total, segments_done, output_path, error, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, unixepoch())
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                status = excluded.status,
                bytes = excluded.bytes,
                total = excluded.total,
                source_url = COALESCE(excluded.source_url, downloads.source_url),
                segments_total = excluded.segments_total,
                segments_done = excluded.segments_done,
                output_path = excluded.output_path,
                error = excluded.error,
                updated_at = unixepoch()",
            params![
                d.id,
                d.name,
                d.status,
                d.bytes as i64,
                d.total as i64,
                d.source_url,
                d.anilist_id.map(|v| v as i64),
                d.episode.map(|v| v as i64),
                d.audio,
                d.server,
                d.segments_total as i64,
                d.segments_done as i64,
                d.output_path,
                d.error
            ],
        )?;
        Ok(())
    }

    pub fn list_downloads(&self) -> Result<Vec<DownloadRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, status, bytes, total, source_url, anilist_id, episode, audio, server, segments_total, segments_done, output_path, error
             FROM downloads ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DownloadRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                status: r.get(2)?,
                bytes: r.get::<_, i64>(3)?.max(0) as u64,
                total: r.get::<_, i64>(4)?.max(0) as u64,
                source_url: r.get(5)?,
                anilist_id: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
                episode: r.get::<_, Option<i64>>(7)?.map(|v| v as u32),
                audio: r.get(8)?,
                server: r.get(9)?,
                segments_total: r.get::<_, i64>(10)?.max(0) as u32,
                segments_done: r.get::<_, i64>(11)?.max(0) as u32,
                output_path: r.get(12)?,
                error: r.get(13)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn get_download(&self, id: &str) -> Result<Option<DownloadRecord>> {
        let row = self.conn.query_row(
            "SELECT id, name, status, bytes, total, source_url, anilist_id, episode, audio, server, segments_total, segments_done, output_path, error
             FROM downloads WHERE id = ?1",
            params![id],
            |r| {
                Ok(DownloadRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    status: r.get(2)?,
                    bytes: r.get::<_, i64>(3)?.max(0) as u64,
                    total: r.get::<_, i64>(4)?.max(0) as u64,
                    source_url: r.get(5)?,
                    anilist_id: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
                    episode: r.get::<_, Option<i64>>(7)?.map(|v| v as u32),
                    audio: r.get(8)?,
                    server: r.get(9)?,
                    segments_total: r.get::<_, i64>(10)?.max(0) as u32,
                    segments_done: r.get::<_, i64>(11)?.max(0) as u32,
                    output_path: r.get(12)?,
                    error: r.get(13)?,
                })
            },
        );
        match row {
            Ok(rec) => Ok(Some(rec)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Updates progress counters for a single download without scanning the entire table.
    pub fn update_download_progress(
        &self,
        id: &str,
        bytes: u64,
        total: u64,
        segments_done: u32,
        segments_total: u32,
    ) -> Result<usize> {
        let updated = self.conn.execute(
            "UPDATE downloads
             SET bytes = ?2, total = ?3, segments_done = ?4, segments_total = ?5, updated_at = unixepoch()
             WHERE id = ?1",
            params![
                id,
                bytes as i64,
                total as i64,
                segments_done as i64,
                segments_total as i64
            ],
        )?;
        Ok(updated)
    }

    /// Marks stale `active`/`queued` downloads as `paused` on startup after an abrupt exit.
    pub fn recover_interrupted_downloads(&self) -> Result<usize> {
        let updated = self.conn.execute(
            "UPDATE downloads
             SET status = 'paused', error = COALESCE(error, 'Interrupted before completion'), updated_at = unixepoch()
             WHERE status IN ('active', 'queued')",
            [],
        )?;
        Ok(updated)
    }

    pub fn remove_download(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        let _ = self.delete_download_metadata(id);
        Ok(())
    }

    pub fn save_download_metadata(&self, id: &str, meta: &DownloadMetadata) -> Result<()> {
        let clean = meta.sanitized();
        if clean.is_empty() {
            return Ok(());
        }
        let key = format!("download_meta:{id}");
        let json = serde_json::to_string(&clean)?;
        self.save_kv_raw(&key, &json)?;
        Ok(())
    }

    pub fn load_download_metadata(&self, id: &str) -> Option<DownloadMetadata> {
        let key = format!("download_meta:{id}");
        let raw = self.load_kv_raw(&key).ok()??;
        let parsed: DownloadMetadata = serde_json::from_str(&raw).ok()?;
        let clean = parsed.sanitized();
        if clean.is_empty() {
            None
        } else {
            Some(clean)
        }
    }

    pub fn delete_download_metadata(&self, id: &str) -> Result<()> {
        let key = format!("download_meta:{id}");
        self.conn
            .execute("DELETE FROM kv_settings WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub fn save_progress(&self, p: &PlaybackProgress) -> Result<()> {
        self.conn.execute(
            "INSERT INTO playback_progress (anilist_id, episode, position_sec, duration_sec, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(anilist_id, episode) DO UPDATE SET
                position_sec = excluded.position_sec,
                duration_sec = excluded.duration_sec,
                updated_at = excluded.updated_at",
            params![p.anilist_id as i64, p.episode as i64, p.position_sec, p.duration_sec, p.updated_at],
        )?;
        Ok(())
    }

    pub fn load_progress(&self, anilist_id: u64, episode: u32) -> Result<Option<PlaybackProgress>> {
        let res = self.conn.query_row(
            "SELECT position_sec, duration_sec, updated_at FROM playback_progress WHERE anilist_id = ?1 AND episode = ?2",
            params![anilist_id as i64, episode as i64],
            |r| {
                Ok(PlaybackProgress {
                    anilist_id,
                    episode,
                    position_sec: r.get(0)?,
                    duration_sec: r.get(1)?,
                    updated_at: r.get(2)?,
                })
            },
        );
        match res {
            Ok(row) => Ok(Some(row)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn list_recent_playback_progress(&self, limit: usize) -> Result<Vec<PlaybackProgress>> {
        let mut stmt = self.conn.prepare(
            "SELECT anilist_id, episode, position_sec, duration_sec, updated_at
             FROM playback_progress ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.max(1) as i64], |r| {
            Ok(PlaybackProgress {
                anilist_id: r.get::<_, i64>(0)?.max(0) as u64,
                episode: r.get::<_, i64>(1)?.max(0) as u32,
                position_sec: r.get(2)?,
                duration_sec: r.get(3)?,
                updated_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn clear_playback_progress(&self, anilist_id: u64, episode: u32) -> Result<()> {
        self.conn.execute(
            "DELETE FROM playback_progress WHERE anilist_id = ?1 AND episode = ?2",
            params![anilist_id as i64, episode as i64],
        )?;
        Ok(())
    }

    pub fn upsert_watchlist(&self, item: &WatchlistItem) -> Result<()> {
        self.conn.execute(
            "INSERT INTO watchlist (media_id, media_type, title, list_status, progress, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(media_id, media_type) DO UPDATE SET
                title = excluded.title,
                list_status = excluded.list_status,
                progress = excluded.progress,
                updated_at = excluded.updated_at",
            params![
                item.media_id as i64,
                item.media_type,
                item.title,
                item.list_status,
                item.progress as i64,
                item.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn list_watchlist(&self) -> Result<Vec<WatchlistItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT media_id, media_type, title, list_status, progress, updated_at
             FROM watchlist ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(WatchlistItem {
                media_id: r.get::<_, i64>(0)?.max(0) as u64,
                media_type: r.get(1)?,
                title: r.get(2)?,
                list_status: r.get(3)?,
                progress: r.get::<_, i64>(4)?.max(0) as u32,
                updated_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn remove_watchlist(&self, media_id: u64, media_type: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM watchlist WHERE media_id = ?1 AND media_type = ?2",
            params![media_id as i64, media_type],
        )?;
        Ok(())
    }

    pub fn load_ascension(&self) -> Result<AscensionState> {
        let (xp, episodes_watched, chapters_read): (i64, i64, i64) = self.conn.query_row(
            "SELECT xp, episodes_watched, chapters_read FROM ascension_state WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let xp_u = xp.max(0) as u64;
        Ok(AscensionState {
            xp: xp_u,
            level: AscensionState::level_for_xp(xp_u),
            rank_name: AscensionState::rank_for_xp(xp_u).to_string(),
            episodes_watched: episodes_watched.max(0) as u32,
            chapters_read: chapters_read.max(0) as u32,
        })
    }

    pub fn record_ascension_activity(
        &self,
        xp_delta: u64,
        episodes_delta: u32,
        chapters_delta: u32,
    ) -> Result<AscensionState> {
        self.conn.execute(
            "UPDATE ascension_state
             SET xp = xp + ?1,
                 episodes_watched = episodes_watched + ?2,
                 chapters_read = chapters_read + ?3,
                 updated_at = unixepoch()
             WHERE id = 1",
            params![
                xp_delta as i64,
                episodes_delta as i64,
                chapters_delta as i64
            ],
        )?;
        self.load_ascension()
    }

    /// Awards XP and episode/chapter completion once per `(media_type, media_id, unit)`.
    /// Returns `(current_state, true)` on first claim, or `(current_state, false)` if already awarded.
    pub fn record_unique_ascension_reward(
        &self,
        media_type: &str,
        media_id: u64,
        unit: u32,
        xp_amount: u64,
    ) -> Result<(AscensionState, bool)> {
        let tx = self.conn.unchecked_transaction()?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO ascension_rewards (media_type, media_id, unit, xp_awarded, awarded_at)
             VALUES (?1, ?2, ?3, ?4, unixepoch())",
            params![media_type, media_id as i64, unit as i64, xp_amount as i64],
        )?;
        if inserted > 0 {
            let (ep_delta, ch_delta) = match media_type {
                "ANIME" => (1i64, 0i64),
                "MANGA" => (0i64, 1i64),
                _ => (0i64, 0i64),
            };
            tx.execute(
                "UPDATE ascension_state
                 SET xp = xp + ?1,
                     episodes_watched = episodes_watched + ?2,
                     chapters_read = chapters_read + ?3,
                     updated_at = unixepoch()
                 WHERE id = 1",
                params![xp_amount as i64, ep_delta, ch_delta],
            )?;
        }
        tx.commit()?;
        Ok((self.load_ascension()?, inserted > 0))
    }

    pub fn save_manga_progress(&self, p: &MangaProgress) -> Result<()> {
        self.conn.execute(
            "INSERT INTO manga_progress (manga_id, chapter_id, page_index, total_pages, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(manga_id, chapter_id) DO UPDATE SET
                page_index = excluded.page_index,
                total_pages = excluded.total_pages,
                updated_at = excluded.updated_at",
            params![
                p.manga_id as i64,
                p.chapter_id,
                p.page_index as i64,
                p.total_pages as i64,
                p.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn load_manga_progress(
        &self,
        manga_id: u64,
        chapter_id: &str,
    ) -> Result<Option<MangaProgress>> {
        let res = self.conn.query_row(
            "SELECT page_index, total_pages, updated_at FROM manga_progress WHERE manga_id = ?1 AND chapter_id = ?2",
            params![manga_id as i64, chapter_id],
            |r| {
                Ok(MangaProgress {
                    manga_id,
                    chapter_id: chapter_id.to_string(),
                    page_index: r.get::<_, i64>(0)?.max(0) as u32,
                    total_pages: r.get::<_, i64>(1)?.max(0) as u32,
                    updated_at: r.get(2)?,
                })
            },
        );
        match res {
            Ok(row) => Ok(Some(row)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn list_recent_manga_progress(&self, limit: usize) -> Result<Vec<MangaProgress>> {
        let mut stmt = self.conn.prepare(
            "SELECT manga_id, chapter_id, page_index, total_pages, updated_at
             FROM manga_progress ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.max(1) as i64], |r| {
            Ok(MangaProgress {
                manga_id: r.get::<_, i64>(0)?.max(0) as u64,
                chapter_id: r.get(1)?,
                page_index: r.get::<_, i64>(2)?.max(0) as u32,
                total_pages: r.get::<_, i64>(3)?.max(0) as u32,
                updated_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn clear_manga_progress(&self, manga_id: u64, chapter_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM manga_progress WHERE manga_id = ?1 AND chapter_id = ?2",
            params![manga_id as i64, chapter_id],
        )?;
        Ok(())
    }

    pub fn save_novel_progress(&self, p: &NovelProgress) -> Result<()> {
        self.conn.execute(
            "INSERT INTO novel_progress (doc_id, title, chapter_idx, scroll_pct, bookmarked, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(doc_id) DO UPDATE SET
                title = excluded.title,
                chapter_idx = excluded.chapter_idx,
                scroll_pct = excluded.scroll_pct,
                bookmarked = excluded.bookmarked,
                updated_at = excluded.updated_at",
            params![
                p.doc_id,
                p.title,
                p.chapter_idx as i64,
                p.scroll_pct as f64,
                i64::from(p.bookmarked),
                p.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn load_novel_progress(&self, doc_id: &str) -> Result<Option<NovelProgress>> {
        let res = self.conn.query_row(
            "SELECT title, chapter_idx, scroll_pct, bookmarked, updated_at FROM novel_progress WHERE doc_id = ?1",
            params![doc_id],
            |r| {
                Ok(NovelProgress {
                    doc_id: doc_id.to_string(),
                    title: r.get(0)?,
                    chapter_idx: r.get::<_, i64>(1)?.max(0) as u32,
                    scroll_pct: r.get::<_, f64>(2)? as f32,
                    bookmarked: r.get::<_, i64>(3)? != 0,
                    updated_at: r.get(4)?,
                })
            },
        );
        match res {
            Ok(row) => Ok(Some(row)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn list_novel_progress(&self, limit: usize) -> Result<Vec<NovelProgress>> {
        let mut stmt = self.conn.prepare(
            "SELECT doc_id, title, chapter_idx, scroll_pct, bookmarked, updated_at
             FROM novel_progress ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.max(1) as i64], |r| {
            Ok(NovelProgress {
                doc_id: r.get(0)?,
                title: r.get(1)?,
                chapter_idx: r.get::<_, i64>(2)?.max(0) as u32,
                scroll_pct: r.get::<_, f64>(3)? as f32,
                bookmarked: r.get::<_, i64>(4)? != 0,
                updated_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn remove_novel_progress(&self, doc_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM novel_progress WHERE doc_id = ?1",
            params![doc_id],
        )?;
        Ok(())
    }

    pub fn has_migration_hash(&self, source_sha256: &str) -> Result<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(1) FROM migration_history WHERE source_sha256 = ?1",
            params![source_sha256],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn record_migration_history(
        &self,
        source_dir: &str,
        source_sha256: &str,
        report_json: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO migration_history (source_dir, source_sha256, report_json, migrated_at)
             VALUES (?1, ?2, ?3, unixepoch())",
            params![source_dir, source_sha256, report_json],
        )?;
        Ok(())
    }

    pub fn has_saved_settings(&self) -> Result<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(1) FROM kv_settings WHERE key = 'app_settings'",
            [],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn save_user_identifier(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO user_identifiers (key, value, updated_at) VALUES (?1, ?2, unixepoch())
             ON CONFLICT(key) DO UPDATE SET value = ?2, updated_at = unixepoch()",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn load_user_identifier(&self, key: &str) -> Result<Option<String>> {
        let value = self.conn.query_row(
            "SELECT value FROM user_identifiers WHERE key = ?1",
            params![key],
            |r| r.get(0),
        );
        match value {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn count_offline_chapters(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(1) FROM offline_chapters", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn save_offline_chapter(&self, r: &OfflineChapterRecord) -> Result<()> {
        let pages_json = match &r.pages {
            Some(pages) => Some(serde_json::to_string(pages)?),
            None => None,
        };
        self.conn.execute(
            "INSERT INTO offline_chapters (id, kind, media_id, unit, title, pages_json, content, cached_at, size_bytes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                kind = ?2, media_id = ?3, unit = ?4, title = ?5,
                pages_json = ?6, content = ?7, cached_at = ?8, size_bytes = ?9",
            params![
                r.id,
                r.kind,
                r.media_id,
                r.unit,
                r.title,
                pages_json,
                r.content,
                r.cached_at as i64,
                r.size_bytes as i64
            ],
        )?;
        Ok(())
    }

    pub fn load_offline_chapter(&self, id: &str) -> Result<Option<OfflineChapterRecord>> {
        let row = self.conn.query_row(
            "SELECT id, kind, media_id, unit, title, pages_json, content, cached_at, size_bytes
             FROM offline_chapters WHERE id = ?1",
            params![id],
            |r| {
                let pages_json: Option<String> = r.get(5)?;
                Ok(OfflineChapterRecord {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    media_id: r.get(2)?,
                    unit: r.get::<_, i64>(3)?.max(0) as u32,
                    title: r.get(4)?,
                    pages: pages_json.and_then(|j| serde_json::from_str(&j).ok()),
                    content: r.get(6)?,
                    cached_at: r.get::<_, i64>(7)?.max(0) as u64,
                    size_bytes: r.get::<_, i64>(8)?.max(0) as u64,
                })
            },
        );
        match row {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn quick_check(&self) -> Result<bool> {
        let status: String = self
            .conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        Ok(status.eq_ignore_ascii_case("ok"))
    }

    #[cfg(test)]
    pub(crate) fn execute_raw_for_test(&self, sql: &str) {
        self.conn.execute_batch(sql).unwrap();
    }

    pub fn upsert_media_metadata(
        &self,
        key: &str,
        title: &str,
        cover_url: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO media_metadata_cache (media_key, title, cover_url, updated_at)
             VALUES (?1, ?2, ?3, unixepoch())
             ON CONFLICT(media_key) DO UPDATE SET
                title = excluded.title,
                cover_url = COALESCE(excluded.cover_url, media_metadata_cache.cover_url),
                updated_at = unixepoch()",
            params![key, title, cover_url],
        )?;
        Ok(())
    }

    pub fn load_media_metadata_all(&self) -> Result<Vec<MediaMetadataCache>> {
        let mut stmt = self.conn.prepare(
            "SELECT media_key, title, cover_url FROM media_metadata_cache ORDER BY updated_at DESC LIMIT 200",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(MediaMetadataCache {
                media_key: r.get(0)?,
                title: r.get(1)?,
                cover_url: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn save_movie_progress(&self, p: &MovieProgress) -> Result<()> {
        self.conn.execute(
            "INSERT INTO movie_progress (tmdb_id, media_type, season, episode, title, poster_url, position_sec, duration_sec, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(tmdb_id, media_type, season, episode) DO UPDATE SET
                title = CASE WHEN length(excluded.title) > 0 THEN excluded.title ELSE movie_progress.title END,
                poster_url = COALESCE(excluded.poster_url, movie_progress.poster_url),
                position_sec = excluded.position_sec,
                duration_sec = excluded.duration_sec,
                updated_at = excluded.updated_at",
            params![
                p.tmdb_id as i64,
                p.media_type,
                p.season as i64,
                p.episode as i64,
                p.title,
                p.poster_url,
                p.position_sec,
                p.duration_sec,
                p.updated_at
            ],
        )?;
        Ok(())
    }

    pub fn list_recent_movie_progress(&self, limit: usize) -> Result<Vec<MovieProgress>> {
        let mut stmt = self.conn.prepare(
            "SELECT tmdb_id, media_type, season, episode, title, poster_url, position_sec, duration_sec, updated_at
             FROM movie_progress ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit.max(1) as i64], |r| {
            Ok(MovieProgress {
                tmdb_id: r.get::<_, i64>(0)?.max(0) as u64,
                media_type: r.get(1)?,
                season: r.get::<_, i64>(2)?.max(0) as u32,
                episode: r.get::<_, i64>(3)?.max(0) as u32,
                title: r.get(4)?,
                poster_url: r.get(5)?,
                position_sec: r.get(6)?,
                duration_sec: r.get(7)?,
                updated_at: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn clear_movie_progress(
        &self,
        tmdb_id: u64,
        media_type: &str,
        season: u32,
        episode: u32,
    ) -> Result<()> {
        self.conn.execute(
            "DELETE FROM movie_progress WHERE tmdb_id = ?1 AND media_type = ?2 AND season = ?3 AND episode = ?4",
            params![tmdb_id as i64, media_type, season as i64, episode as i64],
        )?;
        Ok(())
    }

    pub fn list_extensions(&self) -> Result<Vec<InstalledExtensionRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, version, manifest_url, description, types_json, catalogs_json, enabled, installed_at
             FROM installed_extensions ORDER BY installed_at DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(InstalledExtensionRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                version: r.get(2)?,
                manifest_url: r.get(3)?,
                description: r.get(4)?,
                types_json: r.get(5)?,
                catalogs_json: r.get(6)?,
                enabled: r.get::<_, i64>(7)? != 0,
                installed_at: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn upsert_extension(&self, ext: &InstalledExtensionRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO installed_extensions (id, name, version, manifest_url, description, types_json, catalogs_json, enabled, installed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                version = excluded.version,
                manifest_url = excluded.manifest_url,
                description = excluded.description,
                types_json = excluded.types_json,
                catalogs_json = excluded.catalogs_json,
                enabled = excluded.enabled",
            params![
                ext.id,
                ext.name,
                ext.version,
                ext.manifest_url,
                ext.description,
                ext.types_json,
                ext.catalogs_json,
                if ext.enabled { 1 } else { 0 },
                ext.installed_at
            ],
        )?;
        Ok(())
    }

    pub fn set_extension_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE installed_extensions SET enabled = ?2 WHERE id = ?1",
            params![id, if enabled { 1 } else { 0 }],
        )?;
        Ok(())
    }

    pub fn delete_extension(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM installed_extensions WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InstalledExtensionRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub manifest_url: String,
    pub description: String,
    pub types_json: String,
    pub catalogs_json: String,
    pub enabled: bool,
    pub installed_at: i64,
}

#[cfg(test)]
mod download_metadata_tests {
    use super::*;

    #[test]
    fn download_metadata_persists_in_kv_without_schema_bump() {
        let storage = Storage::open_in_memory().expect("open in-memory db");
        assert_eq!(storage.schema_version().unwrap(), 7);

        let rec = DownloadRecord {
            id: "dl-100".into(),
            name: "Frieren_E01.mp4".into(),
            status: "done".into(),
            bytes: 1024,
            total: 1024,
            source_url: Some("https://secret.example.com/stream.m3u8".into()),
            anilist_id: Some(154587),
            episode: Some(1),
            audio: Some("sub".into()),
            server: Some("megaplay".into()),
            segments_total: 10,
            segments_done: 10,
            output_path: Some("/tmp/Frieren_E01.mp4".into()),
            error: None,
        };
        storage.upsert_download(&rec).unwrap();

        let meta = DownloadMetadata {
            title: Some("Frieren".into()),
            format: Some("TV".into()),
            thumbnail: Some("https://cdn.example.com/frieren.jpg".into()),
            media_type: Some("anime".into()),
            season: Some(1),
            overview: Some("Journey begins".into()),
            provider: Some("megaplay".into()),
            media_id: Some("154587".into()),
        };
        storage.save_download_metadata("dl-100", &meta).unwrap();

        let loaded = storage
            .load_download_metadata("dl-100")
            .expect("meta loaded");
        assert_eq!(loaded.title.as_deref(), Some("Frieren"));
        assert_eq!(
            loaded.thumbnail.as_deref(),
            Some("https://cdn.example.com/frieren.jpg")
        );
        assert_eq!(loaded.media_type.as_deref(), Some("anime"));
        assert_eq!(loaded.season, Some(1));

        let unsafe_meta = DownloadMetadata {
            thumbnail: Some("javascript:alert(1)".into()),
            media_type: Some("bad".into()),
            season: Some(9999),
            ..Default::default()
        };
        assert_eq!(unsafe_meta.sanitized(), DownloadMetadata::default());

        storage
            .save_kv_raw("download_meta:corrupt", "{not-json")
            .unwrap();
        assert!(storage.load_download_metadata("corrupt").is_none());

        storage.remove_download("dl-100").unwrap();
        assert!(storage.load_download_metadata("dl-100").is_none());
    }

    #[test]
    fn app_settings_parity_defaults_and_roundtrip() {
        let storage = Storage::open_in_memory().expect("open in-memory db");
        let defaults = storage.load_settings().unwrap();
        assert!(!defaults.spoiler_free);
        assert_eq!(defaults.theme, "dark");
        assert!(defaults.pause_on_close);
        assert!(defaults.rpc_enabled);
        assert_eq!(defaults.subtitle_delay, 0);

        let mut updated = defaults;
        updated.spoiler_free = true;
        updated.theme = "light".into();
        updated.pause_on_close = false;
        updated.rpc_enabled = false;
        updated.subtitle_delay = -250;
        storage.save_settings(&updated).unwrap();

        let reloaded = storage.load_settings().unwrap();
        assert!(reloaded.spoiler_free);
        assert_eq!(reloaded.theme, "light");
        assert!(!reloaded.pause_on_close);
        assert!(!reloaded.rpc_enabled);
        assert_eq!(reloaded.subtitle_delay, -250);
    }

    #[test]
    fn default_download_dir_is_absolute_and_custom_paths_persist() {
        let defaults = AppSettings::default();
        assert!(
            Path::new(&defaults.download_dir).is_absolute(),
            "default download_dir must be absolute, got {}",
            defaults.download_dir
        );

        let storage = Storage::open_in_memory().expect("open in-memory db");
        let custom = std::env::temp_dir().join("zenkai_custom_downloads");
        let mut s = storage.load_settings().unwrap();
        s.download_dir = custom.to_string_lossy().into_owned();
        storage.save_settings(&s).unwrap();
        assert_eq!(
            storage.load_settings().unwrap().download_dir,
            custom.to_string_lossy()
        );

        // Legacy relative default saved in DB upgrades cleanly to an absolute path.
        s.download_dir = "Downloads/Zenkai".to_string();
        storage.save_settings(&s).unwrap();
        assert!(Path::new(&storage.load_settings().unwrap().download_dir).is_absolute());
    }

    #[test]
    fn targeted_download_progress_and_interrupted_recovery_work() {
        let storage = Storage::open_in_memory().unwrap();
        let rec = DownloadRecord {
            id: "dl-rec-1".into(),
            name: "Ep1".into(),
            status: "active".into(),
            bytes: 100,
            total: 1000,
            source_url: None,
            anilist_id: Some(21),
            episode: Some(1),
            audio: Some("sub".into()),
            server: Some("megaplay".into()),
            segments_total: 10,
            segments_done: 1,
            output_path: None,
            error: None,
        };
        storage.upsert_download(&rec).unwrap();
        let done_rec = DownloadRecord {
            id: "dl-done-1".into(),
            status: "done".into(),
            ..rec.clone()
        };
        storage.upsert_download(&done_rec).unwrap();

        let updated = storage
            .update_download_progress("dl-rec-1", 500, 1000, 5, 10)
            .unwrap();
        assert_eq!(updated, 1);
        let fetched = storage.get_download("dl-rec-1").unwrap().unwrap();
        assert_eq!(fetched.bytes, 500);
        assert_eq!(fetched.segments_done, 5);
        assert!(storage.get_download("missing").unwrap().is_none());

        let recovered = storage.recover_interrupted_downloads().unwrap();
        assert_eq!(recovered, 1);
        assert_eq!(
            storage.get_download("dl-rec-1").unwrap().unwrap().status,
            "paused"
        );
        assert_eq!(
            storage.get_download("dl-done-1").unwrap().unwrap().status,
            "done"
        );
    }
}
