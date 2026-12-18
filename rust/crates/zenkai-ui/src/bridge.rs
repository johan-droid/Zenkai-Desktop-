use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use zenkai_api::{
    browse_movies, browse_stremio_catalog, check_github_release_for_channel,
    clear_tmdb_credentials, fetch_community_posts_paged, fetch_leaderboard,
    fetch_manga_chapters_source, fetch_manga_home_source, fetch_manga_pages_source,
    fetch_movie_details, fetch_movies_home, fetch_novel_chapter_content_source,
    fetch_novel_chapters_source, fetch_novel_detail_source, fetch_novel_home_source,
    fetch_opensubtitles, fetch_stremio_manifest, fetch_stremio_meta, fetch_stremio_streams,
    fetch_tv_season_episodes, forward_zenkai_api_json, has_tmdb_credentials, resolve_anime_stream,
    search_manga_source, search_movies_tmdb, search_novels_source, set_tmdb_credentials,
    MovieDetails, MovieEpisode, MovieItem,
};
use zenkai_core::{
    discord_rpc::{clear_presence, emit_presence},
    keyring_store, os_hooks,
    updater::{
        can_install_update_now, current_self_update_capability,
        download_and_verify_update_with_progress, fetch_url_bounded,
        verify_signed_manifest_with_keys, SignedReleaseManifest,
    },
    validate_external_url, validate_open_path, DownloadRecord, Storage,
};
use zenkai_gpu::{probe_gpu, Anime4kPreset, LiveGpuUpscaler, UpscaleKind};
use zenkai_media::downloader::{
    download_file_resumable_with_progress, download_hls_vod_with_progress,
};
use zenkai_media::mpv::MpvEngine;
use zenkai_media::MediaEngine;

#[derive(Debug, Clone, Deserialize)]
pub struct BridgeRequest {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct BridgeResponse {
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl BridgeResponse {
    pub fn ok(id: u64, result: Value) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: u64, msg: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(msg.into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct UpdaterRuntimeState {
    pub last_check_time: Option<String>,
    pub update_available: bool,
    pub available_version: Option<String>,
    pub download_state: String,
    pub downloaded_version: Option<String>,
    pub downloaded_file: Option<String>,
    pub verification_state: String,
    pub computed_hash: Option<String>,
    pub expected_hash: Option<String>,
    pub installation_state: String,
    pub last_failure_reason: Option<String>,
    pub last_successful_update: Option<String>,
    pub manifest_url: Option<String>,
    pub signature_url: Option<String>,
    pub verified_manifest: Option<SignedReleaseManifest>,
    pub staged_file: Option<PathBuf>,
}

impl Default for UpdaterRuntimeState {
    fn default() -> Self {
        Self {
            last_check_time: None,
            update_available: false,
            available_version: None,
            download_state: "idle".into(),
            downloaded_version: None,
            downloaded_file: None,
            verification_state: "none".into(),
            computed_hash: None,
            expected_hash: None,
            installation_state: "ready".into(),
            last_failure_reason: None,
            last_successful_update: None,
            manifest_url: None,
            signature_url: None,
            verified_manifest: None,
            staged_file: None,
        }
    }
}

fn lock_or_err<'a, T>(m: &'a Mutex<T>, name: &str) -> anyhow::Result<std::sync::MutexGuard<'a, T>> {
    m.lock()
        .map_err(|_| anyhow::anyhow!("internal lock poisoned: {name}"))
}

fn now_iso_unix() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

async fn fetch_and_verify_manifest(
    manifest_url: &str,
    signature_url: &str,
    data_dir: &std::path::Path,
    channel: &str,
) -> anyhow::Result<SignedReleaseManifest> {
    let manifest_bytes = fetch_url_bounded(manifest_url, 256 * 1024).await?;
    let sig_bytes = fetch_url_bounded(signature_url, 8 * 1024).await?;
    let sig_text = String::from_utf8(sig_bytes)
        .map_err(|_| anyhow::anyhow!("update signature is not valid UTF-8"))?;
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    std::fs::create_dir_all(data_dir)?;
    let last_seq = crate::read_update_state_seq(data_dir)?;
    let manifest = verify_signed_manifest_with_keys(
        &manifest_bytes,
        sig_text.trim(),
        &crate::update_trust_keyring(),
        crate::APP_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        now_unix,
        last_seq,
    )?;
    if !zenkai_core::updater::is_version_allowed_for_channel(&manifest.version, channel) {
        anyhow::bail!(
            "Update version {} is rejected on '{}' update channel",
            manifest.version,
            channel
        );
    }
    Ok(manifest)
}

pub struct BridgeState {
    pub storage: Mutex<Storage>,
    pub mpv: Mutex<Option<MpvEngine>>,
    pub pending_seek_after_load: Mutex<Option<f64>>,
    pub upscaler: Mutex<Option<LiveGpuUpscaler>>,
    pub ai_upscale_enabled: AtomicBool,
    pub gpu_preference: Mutex<String>,
    pub gpu_init_failed_until: Mutex<Option<std::time::Instant>>,
    pub player_generation: AtomicU64,
    pub download_cancels: Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
    pub is_playing: Mutex<bool>,
    pub fullscreen: AtomicBool,
    pub updater: Mutex<UpdaterRuntimeState>,
    pub event_tx: Mutex<Option<tokio::sync::mpsc::UnboundedSender<(String, Value)>>>,
    pub data_dir: PathBuf,
}

/// Rendered video frame shared by the JSON `player:renderFrame` bridge
/// method and the binary `/__player-frame` custom-protocol endpoint.
#[derive(Debug)]
pub struct RenderedFrame {
    pub width: u32,
    pub height: u32,
    pub upscaled: bool,
    pub gpu_ms: Option<f64>,
    pub rgba: Vec<u8>,
}

impl BridgeState {
    pub fn new_with_data_dir(data_dir_override: Option<PathBuf>) -> anyhow::Result<Arc<Self>> {
        let db_path = match data_dir_override {
            Some(dir) => {
                std::fs::create_dir_all(&dir)?;
                dir.join("zenkai.db")
            }
            None => Storage::default_db_path(),
        };
        let data_dir = db_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let (storage, recovered) = Storage::open_file_with_recovery(&db_path)?;
        if recovered {
            tracing::warn!(
                "Recovered corrupted SQLite database at {} (quarantined .corrupt.bak)",
                db_path.display()
            );
        }
        let initial_settings = storage.load_settings().unwrap_or_default();

        // Hydrate TMDB credentials from OS keyring into zenkai-api runtime store (never sent to JS).
        let k = keyring_store::load_secret("tmdb_api_key").ok().flatten();
        let b = keyring_store::load_secret("tmdb_bearer_token")
            .ok()
            .flatten();
        if k.is_some() || b.is_some() {
            set_tmdb_credentials(k.as_deref(), b.as_deref());
        }

        Ok(Arc::new(Self {
            storage: Mutex::new(storage),
            mpv: Mutex::new(None),
            pending_seek_after_load: Mutex::new(None),
            upscaler: Mutex::new(None),
            ai_upscale_enabled: AtomicBool::new(initial_settings.ai_upscale),
            gpu_preference: Mutex::new(initial_settings.gpu_preference),
            gpu_init_failed_until: Mutex::new(None),
            player_generation: AtomicU64::new(0),
            download_cancels: Mutex::new(HashMap::new()),
            is_playing: Mutex::new(false),
            fullscreen: AtomicBool::new(false),
            updater: Mutex::new(UpdaterRuntimeState::default()),
            event_tx: Mutex::new(None),
            data_dir,
        }))
    }

    #[cfg(test)]
    pub fn new_in_memory() -> anyhow::Result<Arc<Self>> {
        let storage = Storage::open_in_memory()?;
        let initial_settings = storage.load_settings().unwrap_or_default();
        Ok(Arc::new(Self {
            storage: Mutex::new(storage),
            mpv: Mutex::new(None),
            pending_seek_after_load: Mutex::new(None),
            upscaler: Mutex::new(None),
            ai_upscale_enabled: AtomicBool::new(initial_settings.ai_upscale),
            gpu_preference: Mutex::new(initial_settings.gpu_preference),
            gpu_init_failed_until: Mutex::new(None),
            player_generation: AtomicU64::new(0),
            download_cancels: Mutex::new(HashMap::new()),
            is_playing: Mutex::new(false),
            fullscreen: AtomicBool::new(false),
            updater: Mutex::new(UpdaterRuntimeState::default()),
            event_tx: Mutex::new(None),
            data_dir: std::env::temp_dir().join("zenkai_bridge_test"),
        }))
    }

    pub fn set_event_sender(&self, tx: tokio::sync::mpsc::UnboundedSender<(String, Value)>) {
        if let Ok(mut guard) = self.event_tx.lock() {
            *guard = Some(tx);
        }
    }

    pub fn emit_ui_event(&self, name: &str, payload: Value) {
        if let Ok(guard) = self.event_tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send((name.to_string(), payload));
            }
        }
    }

    pub fn pause_active_mpv(&self) {
        if let Ok(mut guard) = self.mpv.lock() {
            if let Some(mpv) = guard.as_mut() {
                let _ = mpv.pause();
            }
        }
        if let Ok(mut p) = self.is_playing.lock() {
            *p = false;
        }
    }

    /// Rendered video frame shared by the JSON `player:renderFrame` bridge
    /// method and the binary `/__player-frame` custom-protocol endpoint.
    pub fn render_player_frame(&self, width: u32, height: u32) -> anyhow::Result<RenderedFrame> {
        let width = width.clamp(16, 3840);
        let height = height.clamp(16, 2160);
        let (rgba, frame_gen) = {
            let mut guard = lock_or_err(&self.mpv, "mpv")?;
            let gen = self.player_generation.load(Ordering::Acquire);
            let mpv = guard
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("player not loaded"))?;
            mpv.poll_events(0.01);
            (mpv.render_rgba_frame(width, height)?, gen)
        };
        if !self.ai_upscale_enabled.load(Ordering::Acquire) {
            return Ok(RenderedFrame {
                width,
                height,
                upscaled: false,
                gpu_ms: None,
                rgba,
            });
        }
        let mut up_guard = lock_or_err(&self.upscaler, "upscaler")?;
        if up_guard.is_none() {
            let in_backoff = self
                .gpu_init_failed_until
                .lock()
                .ok()
                .and_then(|g| *g)
                .is_some_and(|until| std::time::Instant::now() < until);
            if !in_backoff {
                let gpu_pref = self
                    .gpu_preference
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| "auto".into());
                match LiveGpuUpscaler::init_sync_with_preference(&gpu_pref) {
                    Ok(up) => {
                        if self.player_generation.load(Ordering::Acquire) == frame_gen
                            && self.ai_upscale_enabled.load(Ordering::Acquire)
                        {
                            *up_guard = Some(up);
                        }
                    }
                    Err(_) => {
                        if let Ok(mut fail_guard) = self.gpu_init_failed_until.lock() {
                            *fail_guard = Some(
                                std::time::Instant::now() + std::time::Duration::from_secs(30),
                            );
                        }
                    }
                }
            }
        }
        if self.player_generation.load(Ordering::Acquire) == frame_gen
            && self.ai_upscale_enabled.load(Ordering::Acquire)
        {
            if let Some(upscaler) = up_guard.as_mut() {
                if let Ok((out_rgba, ow, oh, timings)) = upscaler.process_rgba(
                    UpscaleKind::Anime4k(Anime4kPreset::Fast),
                    &rgba,
                    width,
                    height,
                ) {
                    return Ok(RenderedFrame {
                        width: ow,
                        height: oh,
                        upscaled: true,
                        gpu_ms: Some(timings.upload_and_shader_ms),
                        rgba: out_rgba,
                    });
                }
            }
        }
        Ok(RenderedFrame {
            width,
            height,
            upscaled: false,
            gpu_ms: None,
            rgba,
        })
    }

    /// Polls libmpv events and returns live player state when MpvEngine is active.
    pub fn snapshot_player_state(&self) -> Option<Value> {
        let mut guard = self.mpv.lock().ok()?;
        let mpv = guard.as_mut()?;
        mpv.poll_events(0.01);
        let loaded = mpv.is_file_loaded();
        if loaded {
            if let Ok(mut pending) = self.pending_seek_after_load.lock() {
                if let Some(seek_pos) = pending.take() {
                    let _ = mpv.seek_seconds(seek_pos);
                    mpv.poll_events(0.02);
                }
            }
        }
        let paused = mpv.get_prop("pause").as_deref() == Some("yes");
        let loading = matches!(mpv.state(), zenkai_media::PlaybackState::Loading);
        let ended = matches!(mpv.state(), zenkai_media::PlaybackState::Ended)
            || mpv.get_prop("eof-reached").as_deref() == Some("yes");
        let playback_error = match mpv.state() {
            zenkai_media::PlaybackState::Error(msg) => Value::String(msg.clone()),
            _ => Value::Null,
        };
        let hwdec = mpv.hwdec_current();
        let muted = mpv.get_prop("mute").as_deref() == Some("yes");
        let volume = mpv
            .get_prop("volume")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| v.round().clamp(0.0, 150.0) as u8)
            .unwrap_or(100);
        let fullscreen = self.fullscreen.load(Ordering::Relaxed);
        if let Ok(mut p) = self.is_playing.lock() {
            *p = loaded && !paused && !ended;
        }
        Some(json!({
            "loaded": loaded,
            "paused": paused,
            "ended": ended,
            "error": playback_error,
            "position": mpv.time_pos().unwrap_or(0.0),
            "duration": mpv.duration().unwrap_or(0.0),
            "buffering": mpv.is_buffering() || loading,
            "muted": muted,
            "volume": volume,
            "fullscreen": fullscreen,
            "hwdec": hwdec,
            "audioTracks": mpv.audio_tracks(),
            "subtitleTracks": mpv.subtitle_tracks(),
            "videoTracks": mpv.video_tracks(),
        }))
    }
}

#[cfg(any(unix, test))]
fn parse_posix_df_avail_bytes(stdout: &str) -> u64 {
    let Some(line) = stdout.lines().rfind(|l| !l.trim().is_empty()) else {
        return 0;
    };
    let cols: Vec<&str> = line.split_whitespace().collect();
    if let Some(pct_idx) = cols.iter().position(|c| c.ends_with('%')) {
        if pct_idx >= 1 {
            if let Ok(kb) = cols[pct_idx - 1].parse::<u64>() {
                return kb.saturating_mul(1024);
            }
        }
    }
    0
}

fn fs_free_bytes(dir: &Path) -> u64 {
    #[cfg(unix)]
    {
        if let Ok(out) = std::process::Command::new("df")
            .arg("-Pk")
            .arg(dir)
            .output()
        {
            if out.status.success() {
                return parse_posix_df_avail_bytes(&String::from_utf8_lossy(&out.stdout));
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(out) = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "$p = (Resolve-Path -LiteralPath $env:ZENKAI_DISK_PATH).Path; [System.IO.DriveInfo]::new([System.IO.Path]::GetPathRoot($p)).AvailableFreeSpace",
            ])
            .env("ZENKAI_DISK_PATH", dir)
            .output()
        {
            if out.status.success() {
                if let Ok(n) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                    return n;
                }
            }
        }
    }
    0
}

#[allow(clippy::too_many_arguments)]
fn spawn_download_task(
    state: Arc<BridgeState>,
    dl_id: String,
    name: String,
    aid: u64,
    ep: u32,
    audio: String,
    server: String,
    dl_dir: PathBuf,
) {
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    if let Ok(mut guard) = state.download_cancels.lock() {
        guard.insert(dl_id.clone(), cancel_tx);
    }

    tokio::spawn(async move {
        let dir_res = std::fs::create_dir_all(&dl_dir);
        let res: anyhow::Result<u64> = match dir_res {
            Err(e) => Err(anyhow::anyhow!("Cannot create download directory: {e}")),
            Ok(()) => {
                let safe_name: String = name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let out_path = dl_dir.join(format!("{safe_name}_ep{ep}.mp4"));
                async {
                    let stream =
                        resolve_anime_stream(aid, ep, &server, &audio, &name, None).await?;
                    let target = stream
                        .raw_stream_url
                        .as_deref()
                        .unwrap_or(&stream.stream_url);
                    let st_prog = Arc::clone(&state);
                    let id_prog = dl_id.clone();
                    if target.contains(".m3u8") {
                        let (_segs, bytes) = download_hls_vod_with_progress(
                            target,
                            &out_path,
                            cancel_rx,
                            |b, sd, stot| {
                                if let Ok(st) = st_prog.storage.lock() {
                                    if let Ok(list) = st.list_downloads() {
                                        if let Some(mut rec) =
                                            list.into_iter().find(|d| d.id == id_prog)
                                        {
                                            rec.bytes = b;
                                            rec.segments_done = sd;
                                            rec.segments_total = stot;
                                            let _ = st.upsert_download(&rec);
                                        }
                                    }
                                }
                            },
                        )
                        .await?;
                        Ok::<u64, anyhow::Error>(bytes)
                    } else {
                        download_file_resumable_with_progress(
                            target,
                            &out_path,
                            cancel_rx,
                            |b, tot| {
                                if let Ok(st) = st_prog.storage.lock() {
                                    if let Ok(list) = st.list_downloads() {
                                        if let Some(mut rec) =
                                            list.into_iter().find(|d| d.id == id_prog)
                                        {
                                            rec.bytes = b;
                                            rec.total = tot;
                                            let _ = st.upsert_download(&rec);
                                        }
                                    }
                                }
                            },
                        )
                        .await
                    }
                }
                .await
            }
        };

        if let Ok(mut cancels) = state.download_cancels.lock() {
            cancels.remove(&dl_id);
        }
        let Ok(st) = state.storage.lock() else {
            return;
        };
        let list = st.list_downloads().unwrap_or_default();
        if let Some(mut rec) = list.into_iter().find(|d| d.id == dl_id) {
            match res {
                Ok(bytes) => {
                    rec.status = "done".into();
                    rec.bytes = bytes;
                    rec.total = bytes;
                    let safe_name: String = name
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                                c
                            } else {
                                '_'
                            }
                        })
                        .collect();
                    rec.output_path = Some(
                        dl_dir
                            .join(format!("{safe_name}_ep{ep}.mp4"))
                            .to_string_lossy()
                            .to_string(),
                    );
                }
                Err(e) => {
                    let msg = e.to_string();
                    if msg.contains("cancelled") {
                        rec.status = "paused".into();
                    } else {
                        rec.status = "error".into();
                        rec.error = Some(msg);
                    }
                }
            }
            let _ = st.upsert_download(&rec);
        }
    });
}

fn resolve_canonical_dir(path: &Path) -> anyhow::Result<PathBuf> {
    if path.exists() {
        return std::fs::canonicalize(path)
            .map_err(|e| anyhow::anyhow!("Cannot resolve downloadDir {}: {e}", path.display()));
    }
    let mut existing = path;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            anyhow::bail!("downloadDir has no existing root ancestor");
        };
        tail.push(name.to_os_string());
        existing = existing
            .parent()
            .ok_or_else(|| anyhow::anyhow!("downloadDir has no existing parent directory"))?;
    }
    let mut out = std::fs::canonicalize(existing)
        .map_err(|e| anyhow::anyhow!("Cannot resolve downloadDir ancestor: {e}"))?;
    for part in tail.into_iter().rev() {
        out.push(part);
    }
    Ok(out)
}

fn validate_download_dir(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("downloadDir cannot be empty");
    }
    if trimmed.contains('\0') || trimmed.starts_with("\\\\") {
        anyhow::bail!("downloadDir contains invalid characters or UNC prefix");
    }
    let pb = PathBuf::from(trimmed);
    if !pb.is_absolute() {
        anyhow::bail!("downloadDir must be an absolute path");
    }
    for comp in pb.components() {
        if matches!(comp, Component::ParentDir) {
            anyhow::bail!("downloadDir must not contain '..' path traversal segments");
        }
    }
    let resolved = resolve_canonical_dir(&pb)?;
    if resolved.parent().is_none() {
        anyhow::bail!("downloadDir cannot be a filesystem root");
    }

    #[cfg(unix)]
    {
        for blocked in [
            "/bin",
            "/sbin",
            "/usr",
            "/etc",
            "/private/etc",
            "/lib",
            "/lib64",
            "/boot",
            "/dev",
            "/proc",
            "/sys",
            "/run",
            "/root",
            "/System",
            "/Library",
            "/Applications",
        ] {
            let bp = Path::new(blocked);
            if resolved == bp || resolved.starts_with(bp) {
                anyhow::bail!(
                    "downloadDir cannot target system directory {}",
                    bp.display()
                );
            }
        }
        // Reject /var and macOS /private/var except /var/folders, /private/var/folders, /var/tmp, /private/var/tmp
        if ((resolved == Path::new("/var") || resolved.starts_with("/var"))
            && !resolved.starts_with("/var/folders")
            && !resolved.starts_with("/var/tmp"))
            || ((resolved == Path::new("/private/var") || resolved.starts_with("/private/var"))
                && !resolved.starts_with("/private/var/folders")
                && !resolved.starts_with("/private/var/tmp"))
        {
            anyhow::bail!("downloadDir cannot target system /var directory");
        }
        if let Ok(home) = std::env::var("HOME") {
            let home_p = PathBuf::from(home);
            for sens in [".ssh", ".gnupg", ".aws", ".kube"] {
                let sp = home_p.join(sens);
                if resolved == sp || resolved.starts_with(&sp) {
                    anyhow::bail!(
                        "downloadDir cannot target sensitive directory {}",
                        sp.display()
                    );
                }
            }
        }
    }

    #[cfg(windows)]
    {
        let lower = resolved
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_ascii_lowercase();
        for blocked in [
            "c:\\windows",
            "c:\\program files",
            "c:\\program files (x86)",
            "c:\\programdata",
        ] {
            if lower == blocked || lower.starts_with(&format!("{blocked}\\")) {
                anyhow::bail!("downloadDir cannot target Windows system directory");
            }
        }
    }

    Ok(trimmed.to_string())
}

fn open_with_os_launcher(target: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(target);
        cmd.spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg(target);
        cmd.spawn()?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let op: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file: Vec<u16> = std::ffi::OsStr::new(target)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if rc <= 32 {
            anyhow::bail!("ShellExecuteW failed with code {rc}");
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = target;
        anyhow::bail!("unsupported OS launcher");
    }
}

fn ensure_mpv(guard: &mut Option<MpvEngine>, hw_decode: bool) -> anyhow::Result<&mut MpvEngine> {
    if guard.is_none() {
        *guard = Some(MpvEngine::open(hw_decode)?);
    }
    Ok(guard.as_mut().expect("mpv initialized"))
}

pub async fn dispatch_bridge(state: Arc<BridgeState>, req: BridgeRequest) -> BridgeResponse {
    let id = req.id;
    match dispatch_inner(state, req).await {
        Ok(val) => BridgeResponse::ok(id, val),
        Err(e) => BridgeResponse::err(id, e.to_string()),
    }
}

async fn dispatch_inner(state: Arc<BridgeState>, req: BridgeRequest) -> anyhow::Result<Value> {
    let p = &req.params;
    match req.method.as_str() {
        "app:version" => Ok(json!(crate::APP_VERSION)),
        "debug:log" => {
            if let Some(msg) = p.get("msg").and_then(|v| v.as_str()) {
                tracing::warn!("[webview] {msg}");
            }
            Ok(Value::Null)
        }
        "settings:get" => {
            let st = lock_or_err(&state.storage, "storage")?;
            let s = st.load_settings()?;
            let dl_dir = if s.download_dir.trim().is_empty() {
                state
                    .data_dir
                    .join("downloads")
                    .to_string_lossy()
                    .to_string()
            } else {
                s.download_dir.clone()
            };
            Ok(json!({
                "pauseOnClose": s.pause_on_close,
                "hwDecode": s.hw_decode,
                "aiUpscale": s.ai_upscale,
                "gpuPreference": s.gpu_preference,
                "spoilerFree": s.spoiler_free,
                "subtitleDelay": s.subtitle_delay,
                "downloadDir": dl_dir,
                "rpcEnabled": s.rpc_enabled,
                "theme": s.theme,
                "autoNextEpisode": s.auto_next_episode,
                "accentPreset": s.accent_preset,
                "channel": s.channel,
                "animeOnlyMode": s.anime_only_mode,
                "installationId": "zenkai-rust-client",
                "updateServerUrl": s.update_server_url.unwrap_or_else(|| "https://update.zenkai.cfd".into()),
                "tmdbConfigured": has_tmdb_credentials(),
            }))
        }
        "settings:set" => {
            let st = lock_or_err(&state.storage, "storage")?;
            let mut s = st.load_settings()?;
            if let Some(v) = p.get("pauseOnClose").and_then(|v| v.as_bool()) {
                s.pause_on_close = v;
            }
            if let Some(v) = p.get("hwDecode").and_then(|v| v.as_bool()) {
                s.hw_decode = v;
            }
            if let Some(v) = p.get("aiUpscale").and_then(|v| v.as_bool()) {
                s.ai_upscale = v;
            }
            if let Some(v) = p.get("spoilerFree").and_then(|v| v.as_bool()) {
                s.spoiler_free = v;
            }
            if let Some(v) = p.get("rpcEnabled").and_then(|v| v.as_bool()) {
                s.rpc_enabled = v;
            }
            if let Some(v) = p.get("theme").and_then(|v| v.as_str()) {
                if matches!(v, "system" | "dark" | "light") {
                    s.theme = v.to_string();
                } else {
                    anyhow::bail!("invalid theme: {v}");
                }
            }
            if let Some(val) = p.get("subtitleDelay") {
                if let Some(n) = val.as_i64() {
                    s.subtitle_delay = n.clamp(-60_000, 60_000);
                } else if let Some(f) = val.as_f64().filter(|f| f.is_finite()) {
                    s.subtitle_delay = (f.round() as i64).clamp(-60_000, 60_000);
                } else if !val.is_null() {
                    anyhow::bail!("invalid subtitleDelay");
                }
            }
            let mut gpu_pref_changed = false;
            if let Some(v) = p.get("gpuPreference").and_then(|v| v.as_str()) {
                if matches!(v, "auto" | "high-performance" | "power-saving") {
                    if s.gpu_preference != v {
                        gpu_pref_changed = true;
                    }
                    s.gpu_preference = v.to_string();
                } else {
                    anyhow::bail!("invalid gpuPreference: {v}");
                }
            }
            if let Some(v) = p.get("downloadDir").and_then(|v| v.as_str()) {
                s.download_dir = validate_download_dir(v)?;
            }
            if let Some(v) = p.get("autoNextEpisode").and_then(|v| v.as_bool()) {
                s.auto_next_episode = v;
            }
            if let Some(v) = p.get("accentPreset").and_then(|v| v.as_str()) {
                s.accent_preset = v.chars().take(32).collect();
            }
            if let Some(v) = p.get("channel").and_then(|v| v.as_str()) {
                if matches!(v, "stable" | "beta" | "internal") {
                    s.channel = v.to_string();
                } else {
                    anyhow::bail!("invalid channel: {v}");
                }
            }
            if let Some(v) = p.get("animeOnlyMode").and_then(|v| v.as_bool()) {
                s.anime_only_mode = v;
            }
            st.save_settings(&s)?;
            drop(st);
            state
                .ai_upscale_enabled
                .store(s.ai_upscale, Ordering::Release);
            if let Ok(mut gp) = state.gpu_preference.lock() {
                *gp = s.gpu_preference.clone();
            }
            if !s.ai_upscale || gpu_pref_changed {
                if let Ok(mut up) = state.upscaler.lock() {
                    *up = None;
                }
                if let Ok(mut fail) = state.gpu_init_failed_until.lock() {
                    *fail = None;
                }
            }
            let dl_dir = if s.download_dir.trim().is_empty() {
                state
                    .data_dir
                    .join("downloads")
                    .to_string_lossy()
                    .to_string()
            } else {
                s.download_dir.clone()
            };
            Ok(json!({
                "pauseOnClose": s.pause_on_close,
                "hwDecode": s.hw_decode,
                "aiUpscale": s.ai_upscale,
                "gpuPreference": s.gpu_preference,
                "spoilerFree": s.spoiler_free,
                "subtitleDelay": s.subtitle_delay,
                "downloadDir": dl_dir,
                "rpcEnabled": s.rpc_enabled,
                "theme": s.theme,
                "autoNextEpisode": s.auto_next_episode,
                "accentPreset": s.accent_preset,
                "channel": s.channel,
                "animeOnlyMode": s.anime_only_mode,
                "installationId": "zenkai-rust-client",
                "updateServerUrl": s.update_server_url.unwrap_or_else(|| "https://update.zenkai.cfd".into()),
                "tmdbConfigured": has_tmdb_credentials(),
            }))
        }
        "settings:pickDownloadDir" => {
            let picked = os_hooks::pick_folder_native().await;
            match picked {
                Some(path) => Ok(json!({ "canceled": false, "path": path })),
                None => Ok(json!({ "canceled": true })),
            }
        }
        "downloads:list" => {
            let st = lock_or_err(&state.storage, "storage")?;
            let list = st.list_downloads()?;
            let mut out = Vec::with_capacity(list.len());
            for rec in list {
                let mut val = serde_json::to_value(&rec)?;
                if let Some(obj) = val.as_object_mut() {
                    if let Some(ref out_path) = rec.output_path {
                        obj.insert("path".into(), json!(out_path));
                    }
                    if let Some(meta) = st.load_download_metadata(&rec.id) {
                        if let Some(t) = meta.title {
                            obj.insert("title".into(), json!(t));
                        }
                        if let Some(f) = meta.format {
                            obj.insert("format".into(), json!(f));
                        }
                        if let Some(th) = meta.thumbnail {
                            obj.insert("thumbnail".into(), json!(th));
                        }
                        if let Some(mt) = meta.media_type {
                            obj.insert("mediaType".into(), json!(mt));
                        }
                        if let Some(s) = meta.season {
                            obj.insert("season".into(), json!(s));
                        }
                        if let Some(ov) = meta.overview {
                            obj.insert("overview".into(), json!(ov));
                        }
                        if let Some(pr) = meta.provider {
                            obj.insert("provider".into(), json!(pr));
                        }
                        if let Some(mid) = meta.media_id {
                            obj.insert("mediaId".into(), json!(mid));
                        }
                    }
                }
                out.push(val);
            }
            Ok(Value::Array(out))
        }
        "downloads:storage" => {
            let dl_dir = {
                let st = lock_or_err(&state.storage, "storage")?;
                let s = st.load_settings()?;
                if s.download_dir.trim().is_empty() {
                    state.data_dir.join("downloads")
                } else {
                    PathBuf::from(s.download_dir)
                }
            };
            let _ = std::fs::create_dir_all(&dl_dir);
            let mut used = 0u64;
            if let Ok(rd) = std::fs::read_dir(&dl_dir) {
                for entry in rd.flatten() {
                    if let Ok(meta) = entry.metadata() {
                        if meta.is_file() {
                            used = used.saturating_add(meta.len());
                        }
                    }
                }
            }
            let free_bytes = fs_free_bytes(&dl_dir);
            Ok(json!({ "usedBytes": used, "freeBytes": free_bytes }))
        }
        "downloads:remove" => {
            let dl_id = p
                .get("id")
                .or(p.as_str().map(|_| p))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            if let Some(tx) =
                lock_or_err(&state.download_cancels, "download_cancels")?.remove(&dl_id)
            {
                let _ = tx.send(true);
            }
            let st = lock_or_err(&state.storage, "storage")?;
            st.remove_download(&dl_id)?;
            Ok(Value::Null)
        }
        "downloads:pause" | "downloads:resume" | "downloads:retry" => {
            let dl_id = p
                .get("id")
                .or(p.as_str().map(|_| p))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            if req.method == "downloads:pause" {
                if let Some(tx) =
                    lock_or_err(&state.download_cancels, "download_cancels")?.remove(&dl_id)
                {
                    let _ = tx.send(true);
                }
                let st = lock_or_err(&state.storage, "storage")?;
                let list = st.list_downloads()?;
                if let Some(mut item) = list.into_iter().find(|d| d.id == dl_id) {
                    item.status = "paused".to_string();
                    st.upsert_download(&item)?;
                }
                return Ok(Value::Null);
            }
            let (rec_opt, dl_dir) = {
                let st = lock_or_err(&state.storage, "storage")?;
                let s = st.load_settings()?;
                let base_dir = if s.download_dir.trim().is_empty() {
                    state.data_dir.join("downloads")
                } else {
                    PathBuf::from(&s.download_dir)
                };
                let list = st.list_downloads()?;
                (list.into_iter().find(|d| d.id == dl_id), base_dir)
            };
            if let Some(mut item) = rec_opt {
                if lock_or_err(&state.download_cancels, "download_cancels")?.contains_key(&dl_id) {
                    anyhow::bail!("Download already active");
                }
                item.status = "active".to_string();
                item.error = None;
                lock_or_err(&state.storage, "storage")?.upsert_download(&item)?;
                if let Some(aid) = item.anilist_id.filter(|&a| a > 0) {
                    spawn_download_task(
                        Arc::clone(&state),
                        dl_id,
                        item.name,
                        aid,
                        item.episode.unwrap_or(1),
                        item.audio.unwrap_or_else(|| "sub".into()),
                        item.server.unwrap_or_else(|| "megaplay".into()),
                        dl_dir,
                    );
                }
            }
            Ok(Value::Null)
        }
        "downloads:start" => {
            let dl_id = p
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("dl")
                .to_string();
            if lock_or_err(&state.download_cancels, "download_cancels")?.contains_key(&dl_id) {
                anyhow::bail!("Download already in progress: {dl_id}");
            }
            let name = p
                .get("name")
                .or_else(|| p.get("title"))
                .and_then(|v| v.as_str())
                .unwrap_or(&dl_id)
                .to_string();
            let aid = p.get("anilistId").and_then(|v| v.as_u64()).unwrap_or(0);
            let ep = p.get("episode").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
            let audio = p
                .get("audio")
                .and_then(|v| v.as_str())
                .unwrap_or("sub")
                .to_string();
            let server = p
                .get("server")
                .and_then(|v| v.as_str())
                .unwrap_or("megaplay")
                .to_string();

            let dl_dir = {
                let st = lock_or_err(&state.storage, "storage")?;
                let existing = st.list_downloads()?;
                if existing
                    .iter()
                    .any(|d| d.id == dl_id && (d.status == "active" || d.status == "queued"))
                {
                    anyhow::bail!("Duplicate download task prevented: {dl_id}");
                }
                let s = st.load_settings()?;
                let base_dir = if s.download_dir.trim().is_empty() {
                    state.data_dir.join("downloads")
                } else {
                    PathBuf::from(&s.download_dir)
                };
                let rec = DownloadRecord {
                    id: dl_id.clone(),
                    name: name.clone(),
                    status: "active".to_string(),
                    bytes: 0,
                    total: 0,
                    source_url: None,
                    anilist_id: Some(aid),
                    episode: Some(ep),
                    audio: Some(audio.clone()),
                    server: Some(server.clone()),
                    segments_total: 0,
                    segments_done: 0,
                    output_path: None,
                    error: None,
                };
                st.upsert_download(&rec)?;
                let meta = zenkai_core::storage::DownloadMetadata {
                    title: p
                        .get("title")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    format: p
                        .get("format")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    thumbnail: p
                        .get("thumbnail")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    media_type: p
                        .get("mediaType")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    season: p.get("season").and_then(|v| v.as_u64()).map(|n| n as u32),
                    overview: p
                        .get("overview")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    provider: p
                        .get("provider")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                    media_id: p
                        .get("mediaId")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string),
                };
                st.save_download_metadata(&dl_id, &meta)?;
                base_dir
            };

            if aid > 0 {
                spawn_download_task(
                    Arc::clone(&state),
                    dl_id,
                    name,
                    aid,
                    ep,
                    audio,
                    server,
                    dl_dir,
                );
            }
            Ok(Value::Null)
        }
        "downloads:resolve" => {
            let aid = p.get("anilistId").and_then(|v| v.as_u64()).unwrap_or(0);
            let ep = p.get("episode").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
            let audio = p.get("audio").and_then(|v| v.as_str()).unwrap_or("sub");
            let server = p
                .get("server")
                .and_then(|v| v.as_str())
                .unwrap_or("megaplay");
            let title = p.get("title").and_then(|v| v.as_str()).unwrap_or("");
            match resolve_anime_stream(aid, ep, server, audio, title, None).await {
                Ok(r) => Ok(json!({
                    "playable": true,
                    "streamUrl": r.stream_url,
                    "rawUrl": r.raw_stream_url,
                    "subtitles": r.subtitles,
                    "referer": r.referer,
                })),
                Err(e) => Ok(json!({
                    "playable": false,
                    "reason": e.to_string(),
                })),
            }
        }
        "rpc:set" => {
            let title = p
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Zenkai Desktop");
            let details = p.get("details").and_then(|v| v.as_str());
            emit_presence(true, title, details);
            Ok(Value::Null)
        }
        "rpc:clear" => {
            clear_presence(true);
            Ok(Value::Null)
        }
        "app:checkUpdate" => {
            let cap = current_self_update_capability();
            let channel = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| s.channel)
                    .unwrap_or_else(|_| "stable".into())
            };
            let current = crate::APP_VERSION;
            let manifest_override = std::env::var("ZENKAI_UPDATE_MANIFEST_URL")
                .ok()
                .filter(|s| !s.trim().is_empty());
            let sig_override = std::env::var("ZENKAI_UPDATE_SIGNATURE_URL")
                .ok()
                .filter(|s| !s.trim().is_empty());

            if let (Some(m_url), Some(s_url)) = (manifest_override, sig_override) {
                {
                    let mut up = lock_or_err(&state.updater, "updater")?;
                    up.manifest_url = Some(m_url.clone());
                    up.signature_url = Some(s_url.clone());
                    up.last_check_time = Some(now_iso_unix());
                }
                match fetch_and_verify_manifest(&m_url, &s_url, &state.data_dir, &channel).await {
                    Ok(manifest) => {
                        let mut up = lock_or_err(&state.updater, "updater")?;
                        up.update_available = true;
                        up.available_version = Some(manifest.version.clone());
                        up.expected_hash = Some(manifest.sha256.clone());
                        up.verification_state = "verified".into();
                        up.last_failure_reason = None;
                        up.verified_manifest = Some(manifest.clone());
                        drop(up);
                        state.emit_ui_event(
                            "updater:status",
                            json!({
                                "status": "available",
                                "version": manifest.version,
                                "currentVersion": current,
                                "selfUpdateSupported": cap.supported,
                                "installKind": cap.install_kind,
                                "selfUpdateReason": cap.reason,
                                "manualUpgradeHint": cap.manual_upgrade_hint,
                            }),
                        );
                        return Ok(json!({
                            "updateAvailable": true,
                            "version": manifest.version,
                            "currentVersion": current,
                            "channel": channel,
                            "assetUrl": manifest.asset_url,
                            "selfUpdateSupported": cap.supported,
                            "installKind": cap.install_kind,
                            "selfUpdateReason": cap.reason,
                            "manualUpgradeHint": cap.manual_upgrade_hint,
                        }));
                    }
                    Err(e) => {
                        let mut up = lock_or_err(&state.updater, "updater")?;
                        up.update_available = false;
                        up.verification_state = "failed".into();
                        up.last_failure_reason = Some(e.to_string());
                        drop(up);
                        state.emit_ui_event(
                            "updater:status",
                            json!({
                                "status": "error",
                                "error": e.to_string(),
                                "currentVersion": current,
                            }),
                        );
                        return Ok(json!({
                            "updateAvailable": false,
                            "currentVersion": current,
                            "reason": e.to_string(),
                            "selfUpdateSupported": cap.supported,
                            "installKind": cap.install_kind,
                        }));
                    }
                }
            }

            match check_github_release_for_channel(
                current,
                &channel,
                std::env::consts::OS,
                std::env::consts::ARCH,
            )
            .await
            {
                Ok(info) => {
                    if info.update_available {
                        if let (Some(m_url), Some(s_url)) =
                            (info.manifest_url.clone(), info.signature_url.clone())
                        {
                            match fetch_and_verify_manifest(
                                &m_url,
                                &s_url,
                                &state.data_dir,
                                &channel,
                            )
                            .await
                            {
                                Ok(manifest) => {
                                    let mut up = lock_or_err(&state.updater, "updater")?;
                                    up.last_check_time = Some(now_iso_unix());
                                    up.manifest_url = Some(m_url);
                                    up.signature_url = Some(s_url);
                                    up.update_available = true;
                                    up.available_version = Some(manifest.version.clone());
                                    up.expected_hash = Some(manifest.sha256.clone());
                                    up.verification_state = "verified".into();
                                    up.last_failure_reason = None;
                                    up.verified_manifest = Some(manifest.clone());
                                    drop(up);
                                    state.emit_ui_event(
                                        "updater:status",
                                        json!({
                                            "status": "available",
                                            "version": manifest.version,
                                            "currentVersion": current,
                                            "notes": info.notes,
                                            "releaseUrl": info.release_url,
                                            "selfUpdateSupported": cap.supported,
                                            "installKind": cap.install_kind,
                                            "selfUpdateReason": cap.reason,
                                            "manualUpgradeHint": cap.manual_upgrade_hint,
                                        }),
                                    );
                                    return Ok(json!({
                                        "updateAvailable": true,
                                        "version": manifest.version,
                                        "currentVersion": current,
                                        "channel": channel,
                                        "notes": info.notes,
                                        "releaseUrl": info.release_url,
                                        "assetUrl": manifest.asset_url,
                                        "selfUpdateSupported": cap.supported,
                                        "installKind": cap.install_kind,
                                        "selfUpdateReason": cap.reason,
                                        "manualUpgradeHint": cap.manual_upgrade_hint,
                                    }));
                                }
                                Err(e) => {
                                    let mut up = lock_or_err(&state.updater, "updater")?;
                                    up.last_check_time = Some(now_iso_unix());
                                    up.update_available = false;
                                    up.verification_state = "failed".into();
                                    up.verified_manifest = None;
                                    up.last_failure_reason = Some(e.to_string());
                                    drop(up);
                                    state.emit_ui_event(
                                        "updater:status",
                                        json!({
                                            "status": "error",
                                            "error": e.to_string(),
                                            "currentVersion": current,
                                        }),
                                    );
                                    return Ok(json!({
                                        "updateAvailable": false,
                                        "currentVersion": current,
                                        "channel": channel,
                                        "reason": e.to_string(),
                                        "selfUpdateSupported": cap.supported,
                                        "installKind": cap.install_kind,
                                    }));
                                }
                            }
                        }
                    }

                    let mut up = lock_or_err(&state.updater, "updater")?;
                    up.last_check_time = Some(now_iso_unix());
                    up.update_available = info.update_available;
                    up.available_version = info.available_version.clone();
                    up.manifest_url = None;
                    up.signature_url = None;
                    up.verified_manifest = None;
                    up.verification_state = "none".into();
                    up.last_failure_reason = if info.update_available {
                        Some("No signed Rust release manifest attached to release".into())
                    } else {
                        None
                    };
                    if info.update_available {
                        state.emit_ui_event(
                            "updater:status",
                            json!({
                                "status": "available",
                                "version": info.available_version,
                                "currentVersion": current,
                                "notes": info.notes,
                                "releaseUrl": info.release_url,
                                "selfUpdateSupported": cap.supported,
                                "installKind": cap.install_kind,
                                "selfUpdateReason": cap.reason,
                                "manualUpgradeHint": cap.manual_upgrade_hint,
                            }),
                        );
                    } else {
                        state.emit_ui_event(
                            "updater:status",
                            json!({ "status": "not-available", "currentVersion": current }),
                        );
                    }
                    Ok(json!({
                        "updateAvailable": info.update_available,
                        "version": info.available_version,
                        "currentVersion": current,
                        "channel": channel,
                        "notes": info.notes,
                        "releaseUrl": info.release_url,
                        "selfUpdateSupported": cap.supported,
                        "installKind": cap.install_kind,
                        "selfUpdateReason": cap.reason,
                        "manualUpgradeHint": cap.manual_upgrade_hint,
                    }))
                }
                Err(e) => {
                    if let Ok(mut up) = state.updater.lock() {
                        up.last_check_time = Some(now_iso_unix());
                        up.last_failure_reason = Some(e.to_string());
                    }
                    Ok(json!({
                        "updateAvailable": false,
                        "currentVersion": current,
                        "channel": channel,
                        "reason": e.to_string(),
                        "selfUpdateSupported": cap.supported,
                        "installKind": cap.install_kind,
                    }))
                }
            }
        }
        "app:startUpdateDownload" => {
            let cap = current_self_update_capability();
            if !cap.supported {
                let reason = cap.reason.unwrap_or_else(|| {
                    "Self-update is not supported for this install package".into()
                });
                let hint = cap.manual_upgrade_hint.unwrap_or_default();
                let msg = if hint.is_empty() {
                    reason
                } else {
                    format!("{reason} {hint}")
                };
                if let Ok(mut up) = state.updater.lock() {
                    up.download_state = "failed".into();
                    up.last_failure_reason = Some(msg.clone());
                }
                state.emit_ui_event(
                    "updater:status",
                    json!({
                        "status": "error",
                        "error": msg,
                        "currentVersion": crate::APP_VERSION,
                    }),
                );
                return Ok(json!({ "success": false, "message": msg }));
            }
            let (m_url_opt, s_url_opt, existing_manifest, channel) = {
                let channel = {
                    let st = lock_or_err(&state.storage, "storage")?;
                    st.load_settings()
                        .map(|s| s.channel)
                        .unwrap_or_else(|_| "stable".into())
                };
                let up = lock_or_err(&state.updater, "updater")?;
                (
                    p.get("manifestUrl")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string)
                        .or_else(|| up.manifest_url.clone())
                        .or_else(|| {
                            std::env::var("ZENKAI_UPDATE_MANIFEST_URL")
                                .ok()
                                .filter(|s| !s.trim().is_empty())
                        }),
                    p.get("signatureUrl")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string)
                        .or_else(|| up.signature_url.clone())
                        .or_else(|| {
                            std::env::var("ZENKAI_UPDATE_SIGNATURE_URL")
                                .ok()
                                .filter(|s| !s.trim().is_empty())
                        }),
                    up.verified_manifest.clone(),
                    channel,
                )
            };

            let manifest = if let Some(m) = existing_manifest {
                if !zenkai_core::updater::is_version_allowed_for_channel(&m.version, &channel) {
                    let msg = format!(
                        "Update version {} is rejected on '{}' update channel",
                        m.version, channel
                    );
                    if let Ok(mut up) = state.updater.lock() {
                        up.download_state = "failed".into();
                        up.verification_state = "failed".into();
                        up.last_failure_reason = Some(msg.clone());
                    }
                    return Ok(json!({ "success": false, "message": msg }));
                }
                m
            } else if let (Some(m_url), Some(s_url)) = (m_url_opt, s_url_opt) {
                match fetch_and_verify_manifest(&m_url, &s_url, &state.data_dir, &channel).await {
                    Ok(m) => m,
                    Err(e) => {
                        let msg = e.to_string();
                        if let Ok(mut up) = state.updater.lock() {
                            up.download_state = "failed".into();
                            up.verification_state = "failed".into();
                            up.last_failure_reason = Some(msg.clone());
                        }
                        state.emit_ui_event(
                            "updater:status",
                            json!({ "status": "error", "error": msg }),
                        );
                        return Ok(json!({ "success": false, "message": msg }));
                    }
                }
            } else {
                let msg = "No signed release manifest available for download".to_string();
                if let Ok(mut up) = state.updater.lock() {
                    up.download_state = "failed".into();
                    up.last_failure_reason = Some(msg.clone());
                }
                return Ok(json!({ "success": false, "message": msg }));
            };

            let safe_asset_name = PathBuf::from(&manifest.asset_name)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|n| !n.is_empty() && n != "." && n != "..")
                .ok_or_else(|| anyhow::anyhow!("invalid update asset name"))?;

            let updates_dir = state.data_dir.join("updates");
            std::fs::create_dir_all(&updates_dir)?;
            let free_bytes = fs_free_bytes(&updates_dir);
            if free_bytes > 0 && free_bytes < 16 * 1024 * 1024 {
                let msg = format!(
                    "Insufficient disk space for update ({} bytes free)",
                    free_bytes
                );
                if let Ok(mut up) = state.updater.lock() {
                    up.download_state = "failed".into();
                    up.last_failure_reason = Some(msg.clone());
                }
                return Ok(json!({ "success": false, "message": msg }));
            }

            {
                let mut up = lock_or_err(&state.updater, "updater")?;
                up.download_state = "downloading".into();
                up.verification_state = "pending".into();
                up.expected_hash = Some(manifest.sha256.clone());
                up.last_failure_reason = None;
            }
            state.emit_ui_event(
                "updater:status",
                json!({
                    "status": "downloading",
                    "version": manifest.version,
                    "currentVersion": crate::APP_VERSION,
                    "progress": 0,
                }),
            );

            let staged_path = updates_dir.join(&safe_asset_name);
            let last_pct = std::sync::atomic::AtomicU8::new(0);
            let state_dl = Arc::clone(&state);
            let ver_dl = manifest.version.clone();
            let download_res = download_and_verify_update_with_progress(
                &manifest.asset_url,
                &staged_path,
                Some(&manifest.sha256),
                None,
                Some(move |received: u64, total: Option<u64>| {
                    if let Some(tot) = total.filter(|&t| t > 0) {
                        let pct = ((received.saturating_mul(100)) / tot).min(100) as u8;
                        let prev = last_pct.load(Ordering::Relaxed);
                        if pct >= prev.saturating_add(2) || pct == 100 {
                            last_pct.store(pct, Ordering::Relaxed);
                            state_dl.emit_ui_event(
                                "updater:status",
                                json!({
                                    "status": "downloading",
                                    "version": ver_dl,
                                    "currentVersion": crate::APP_VERSION,
                                    "progress": pct,
                                }),
                            );
                        }
                    }
                }),
            )
            .await;

            match download_res {
                Ok(()) => {
                    let mut up = lock_or_err(&state.updater, "updater")?;
                    up.download_state = "downloaded".into();
                    up.verification_state = "verified".into();
                    up.installation_state = "ready".into();
                    up.downloaded_version = Some(manifest.version.clone());
                    up.downloaded_file = Some(staged_path.to_string_lossy().to_string());
                    up.computed_hash = Some(manifest.sha256.clone());
                    up.expected_hash = Some(manifest.sha256.clone());
                    up.verified_manifest = Some(manifest.clone());
                    up.staged_file = Some(staged_path);
                    up.last_failure_reason = None;
                    state.emit_ui_event(
                        "updater:status",
                        json!({
                            "status": "downloaded",
                            "version": manifest.version,
                            "currentVersion": crate::APP_VERSION,
                        }),
                    );
                    Ok(json!({ "success": true }))
                }
                Err(e) => {
                    let msg = e.to_string();
                    if let Ok(mut up) = state.updater.lock() {
                        up.download_state = "failed".into();
                        up.verification_state = "failed".into();
                        up.last_failure_reason = Some(msg.clone());
                    }
                    state.emit_ui_event(
                        "updater:status",
                        json!({
                            "status": "error",
                            "error": msg,
                            "currentVersion": crate::APP_VERSION,
                        }),
                    );
                    Ok(json!({ "success": false, "message": msg }))
                }
            }
        }
        "app:installUpdate" => {
            let playing = *lock_or_err(&state.is_playing, "is_playing")?;
            if let Err(reason) = can_install_update_now(playing) {
                anyhow::bail!("{reason}");
            }
            if p.get("targetPath").is_some() {
                anyhow::bail!("Caller-supplied targetPath is disallowed for app:installUpdate");
            }
            let cap = current_self_update_capability();
            if !cap.supported {
                let reason = cap.reason.unwrap_or_else(|| {
                    "Self-update is not supported for this install package".into()
                });
                let hint = cap.manual_upgrade_hint.unwrap_or_default();
                let msg = if hint.is_empty() {
                    reason
                } else {
                    format!("{reason} {hint}")
                };
                if let Ok(mut up) = state.updater.lock() {
                    up.installation_state = "failed".into();
                    up.last_failure_reason = Some(msg.clone());
                }
                anyhow::bail!("{msg}");
            }
            let channel = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| s.channel)
                    .unwrap_or_else(|_| "stable".into())
            };
            let (manifest, staged_file) = {
                let mut up = lock_or_err(&state.updater, "updater")?;
                let m = up
                    .verified_manifest
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("No verified update manifest staged"))?;
                let s = up
                    .staged_file
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("No staged update artifact ready"))?;
                up.installation_state = "in_progress".into();
                (m, s)
            };
            if !zenkai_core::updater::is_version_allowed_for_channel(&manifest.version, &channel) {
                let msg = format!(
                    "Update version {} is rejected on '{}' update channel",
                    manifest.version, channel
                );
                if let Ok(mut up) = state.updater.lock() {
                    up.installation_state = "failed".into();
                    up.last_failure_reason = Some(msg.clone());
                }
                anyhow::bail!("{msg}");
            }

            let target = std::env::current_exe()
                .map_err(|e| anyhow::anyhow!("Cannot resolve current executable path: {e}"))?;

            match crate::install_verified_update_to_target(
                &manifest,
                &staged_file,
                &state.data_dir,
                &target,
            ) {
                Ok(crate::SignedUpdateInstallOutcome::Installed { version }) => {
                    let mut up = lock_or_err(&state.updater, "updater")?;
                    up.installation_state = "ready".into();
                    up.last_successful_update = Some(now_iso_unix());
                    up.last_failure_reason = None;
                    state.emit_ui_event(
                        "updater:status",
                        json!({
                            "status": "restarting",
                            "version": version,
                            "currentVersion": version,
                        }),
                    );
                    state.emit_ui_event(
                        "__internal:restartApp",
                        json!({ "exe": target.to_string_lossy() }),
                    );
                    Ok(json!({ "installed": true, "version": version, "restarting": true }))
                }
                Ok(crate::SignedUpdateInstallOutcome::RolledBack { version }) => {
                    let msg =
                        format!("Update {version} failed health check and rolled back safely");
                    if let Ok(mut up) = state.updater.lock() {
                        up.installation_state = "failed".into();
                        up.last_failure_reason = Some(msg.clone());
                    }
                    anyhow::bail!("{msg}");
                }
                Err(e) => {
                    if let Ok(mut up) = state.updater.lock() {
                        up.installation_state = "failed".into();
                        up.last_failure_reason = Some(e.to_string());
                    }
                    Err(e)
                }
            }
        }
        "app:updateDiagnostics" => {
            let cap = current_self_update_capability();
            let channel = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| s.channel)
                    .unwrap_or_else(|_| "stable".into())
            };
            let up = lock_or_err(&state.updater, "updater")?;
            Ok(json!({
                "currentVersion": crate::APP_VERSION,
                "channel": channel,
                "lastCheckTime": up.last_check_time,
                "updateAvailable": up.update_available,
                "availableVersion": up.available_version,
                "downloadState": up.download_state,
                "downloadedVersion": up.downloaded_version,
                "downloadedFile": up.downloaded_file,
                "verificationState": up.verification_state,
                "computedHash": up.computed_hash,
                "expectedHash": up.expected_hash,
                "installationState": up.installation_state,
                "lastFailureReason": up.last_failure_reason,
                "lastSuccessfulUpdate": up.last_successful_update,
                "selfUpdateSupported": cap.supported,
                "installKind": cap.install_kind,
                "selfUpdateReason": cap.reason,
                "manualUpgradeHint": cap.manual_upgrade_hint,
            }))
        }
        "app:openFile" => {
            let path = p
                .as_str()
                .or_else(|| p.get("path").and_then(|v| v.as_str()))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("missing file path"))?;
            let pb = PathBuf::from(path);
            let mut allowed_roots = vec![state.data_dir.clone()];
            if let Ok(st) = lock_or_err(&state.storage, "storage") {
                if let Ok(s) = st.load_settings() {
                    if !s.download_dir.trim().is_empty() {
                        allowed_roots.push(PathBuf::from(s.download_dir));
                    }
                }
            }
            let canonical = validate_open_path(&pb, &allowed_roots)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let meta = std::fs::metadata(&canonical)?;
                if meta.is_file() && (meta.permissions().mode() & 0o111) != 0 {
                    anyhow::bail!("blocked executable file: {}", canonical.display());
                }
            }
            open_with_os_launcher(canonical.to_string_lossy().as_ref())?;
            Ok(Value::Null)
        }
        "system:openExternal" => {
            let target = p
                .as_str()
                .or_else(|| p.get("url").and_then(|v| v.as_str()))
                .ok_or_else(|| anyhow::anyhow!("missing external url"))?;
            validate_external_url(target)?;
            open_with_os_launcher(target)?;
            Ok(Value::Null)
        }
        "gpu:getDiagnostics" => {
            let adapters = probe_gpu().await.unwrap_or_default();
            let (hw, pref) = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| (s.hw_decode, s.gpu_preference))
                    .unwrap_or((true, "auto".into()))
            };
            let devices: Vec<Value> = adapters
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    let v = match a.vendor {
                        0x10de => "nvidia",
                        0x1002 => "amd",
                        0x8086 => "intel",
                        0x106b => "apple",
                        _ => "unknown",
                    };
                    let dt = match a.device_type.to_lowercase().as_str() {
                        s if s.contains("discrete") => "dedicated",
                        s if s.contains("integrated") => "integrated",
                        s if s.contains("virtual") || s.contains("cpu") => "virtual",
                        _ => "unknown",
                    };
                    json!({
                        "id": format!("gpu-{i}"),
                        "vendor": v,
                        "model": a.name,
                        "deviceId": format!("0x{:04x}", a.device),
                        "type": dt,
                        "isPrimary": i == 0,
                    })
                })
                .collect();
            let primary = devices.first().cloned();
            let backend = adapters
                .first()
                .map(|a| match a.backend.to_lowercase().as_str() {
                    s if s.contains("vulkan") => "vulkan",
                    s if s.contains("dx12") || s.contains("d3d12") => "d3d12",
                    s if s.contains("metal") => "metal",
                    s if s.contains("gl") => "opengl",
                    _ => "software",
                })
                .unwrap_or("software");
            let upscaler_active = state
                .upscaler
                .lock()
                .ok()
                .is_some_and(|guard| guard.is_some());
            let webgpu_state = if upscaler_active {
                "ACTIVE"
            } else if adapters.iter().any(|a| a.wgsl_compiled) {
                "AVAILABLE"
            } else {
                "FALLBACK"
            };
            let (video_decode_status, active_decoder) = {
                let mpv_guard = lock_or_err(&state.mpv, "mpv")?;
                if let Some(mpv) = mpv_guard.as_ref() {
                    match mpv.hwdec_current() {
                        Some(dec) if dec != "no" => ("ACTIVE", dec),
                        _ => ("FALLBACK", "software".to_string()),
                    }
                } else if hw {
                    ("AVAILABLE", "auto-safe".to_string())
                } else {
                    ("FALLBACK", "software".to_string())
                }
            };
            let details: Vec<String> = adapters
                .iter()
                .map(|a| format!("{} ({}, wgsl={})", a.name, a.backend, a.wgsl_compiled))
                .collect();
            Ok(json!({
                "timestamp": std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
                "platform": match std::env::consts::OS {
                    "windows" => "win32",
                    "macos" => "darwin",
                    _ => "linux",
                },
                "gpuPreference": pref,
                "devices": devices,
                "primaryDevice": primary,
                "webGpuStatus": webgpu_state,
                "videoDecodeStatus": video_decode_status,
                "activeDecoder": active_decoder,
                "backend": backend,
                "details": details,
            }))
        }
        "tmdb:status" => Ok(json!({ "configured": has_tmdb_credentials() })),
        "tmdb:setCredentials" => {
            let val = p
                .get("credential")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("empty TMDB credential"))?;
            let is_bearer = val.contains('.') || val.len() > 40;
            if is_bearer {
                let _ = keyring_store::delete_secret("tmdb_api_key");
                let _ = keyring_store::store_secret("tmdb_bearer_token", val);
                set_tmdb_credentials(None, Some(val));
            } else {
                let _ = keyring_store::delete_secret("tmdb_bearer_token");
                let _ = keyring_store::store_secret("tmdb_api_key", val);
                set_tmdb_credentials(Some(val), None);
            }
            Ok(json!({ "configured": has_tmdb_credentials() }))
        }
        "tmdb:clearCredentials" => {
            let _ = keyring_store::delete_secret("tmdb_api_key");
            let _ = keyring_store::delete_secret("tmdb_bearer_token");
            clear_tmdb_credentials();
            Ok(json!({ "configured": has_tmdb_credentials() }))
        }
        "player:load" => {
            let url = p
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing stream url"))?;
            let referer = p.get("referer").and_then(|v| v.as_str());
            let preserve_pos = p
                .get("preservePosition")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let explicit_start = p.get("startPosition").and_then(|v| v.as_f64());
            let hw = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings().map(|s| s.hw_decode).unwrap_or(true)
            };
            let mut guard = lock_or_err(&state.mpv, "mpv")?;
            let mpv = ensure_mpv(&mut guard, hw)?;
            let seek_target = explicit_start.or_else(|| {
                if preserve_pos {
                    mpv.time_pos().filter(|&pos| pos > 0.5)
                } else {
                    None
                }
            });
            *lock_or_err(&state.pending_seek_after_load, "pending_seek_after_load")? = seek_target;
            mpv.set_stream_referer(referer)?;
            mpv.load(url)?;
            Ok(json!({ "loaded": true, "pendingSeek": seek_target }))
        }
        "player:play" => {
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.play()?;
            }
            if let Ok(mut guard) = state.is_playing.lock() {
                *guard = true;
            }
            Ok(Value::Null)
        }
        "player:pause" => {
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.pause()?;
            }
            if let Ok(mut guard) = state.is_playing.lock() {
                *guard = false;
            }
            Ok(Value::Null)
        }
        "player:close" => {
            state.player_generation.fetch_add(1, Ordering::AcqRel);
            if let Ok(mut guard) = state.mpv.lock() {
                *guard = None;
            }
            if let Ok(mut guard) = state.pending_seek_after_load.lock() {
                *guard = None;
            }
            if let Ok(mut guard) = state.upscaler.lock() {
                *guard = None;
            }
            if let Ok(mut guard) = state.gpu_init_failed_until.lock() {
                *guard = None;
            }
            if let Ok(mut guard) = state.is_playing.lock() {
                *guard = false;
            }
            Ok(Value::Null)
        }
        "player:setUpscale" => {
            let enabled = p.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            let st = lock_or_err(&state.storage, "storage")?;
            let mut s = st.load_settings()?;
            s.ai_upscale = enabled;
            let gpu_pref = s.gpu_preference.clone();
            st.save_settings(&s)?;
            drop(st);
            state.ai_upscale_enabled.store(enabled, Ordering::Release);
            if let Ok(mut gp) = state.gpu_preference.lock() {
                *gp = gpu_pref.clone();
            }
            let mut gpu_ready = false;
            if enabled {
                if let Ok(mut fail) = state.gpu_init_failed_until.lock() {
                    *fail = None;
                }
                let mut u_guard = lock_or_err(&state.upscaler, "upscaler")?;
                if u_guard.is_none() {
                    match LiveGpuUpscaler::init_sync_with_preference(&gpu_pref) {
                        Ok(up) => {
                            *u_guard = Some(up);
                            gpu_ready = true;
                        }
                        Err(_) => {
                            if let Ok(mut fail) = state.gpu_init_failed_until.lock() {
                                *fail = Some(
                                    std::time::Instant::now() + std::time::Duration::from_secs(30),
                                );
                            }
                        }
                    }
                } else {
                    gpu_ready = true;
                }
            } else {
                *lock_or_err(&state.upscaler, "upscaler")? = None;
                if let Ok(mut fail) = state.gpu_init_failed_until.lock() {
                    *fail = None;
                }
            }
            Ok(json!({ "aiUpscale": enabled, "gpuInitialized": gpu_ready }))
        }
        "player:renderFrame" => {
            let w = (p.get("width").and_then(|v| v.as_u64()).unwrap_or(320) as u32).clamp(16, 3840);
            let h =
                (p.get("height").and_then(|v| v.as_u64()).unwrap_or(180) as u32).clamp(16, 2160);
            let frame = state.render_player_frame(w, h)?;
            if frame.upscaled {
                return Ok(json!({
                    "width": frame.width,
                    "height": frame.height,
                    "bytes": frame.rgba.len(),
                    "upscaled": true,
                    "gpuMs": frame.gpu_ms,
                }));
            }
            Ok(json!({
                "width": frame.width,
                "height": frame.height,
                "bytes": frame.rgba.len(),
                "upscaled": false,
            }))
        }
        "player:seek" => {
            let raw_pos = p.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let pos = if raw_pos.is_finite() {
                raw_pos.max(0.0)
            } else {
                0.0
            };
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.seek_seconds(pos)?;
            }
            Ok(Value::Null)
        }
        "player:setMuted" => {
            let muted = p.get("muted").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.set_mute(muted)?;
            }
            Ok(Value::Null)
        }
        "player:setVolume" => {
            let vol = p
                .get("volume")
                .and_then(|v| v.as_f64())
                .map(|v| v.round().clamp(0.0, 150.0) as u8)
                .unwrap_or(100);
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.set_volume(vol)?;
            }
            Ok(json!({ "volume": vol }))
        }
        "player:setFullscreen" => {
            let fs = p
                .get("fullscreen")
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| !state.fullscreen.load(Ordering::Relaxed));
            state.fullscreen.store(fs, Ordering::Relaxed);
            state.emit_ui_event("__internal:setFullscreen", json!({ "fullscreen": fs }));
            Ok(json!({ "fullscreen": fs }))
        }
        "player:setSpeed" => {
            let speed = p.get("speed").and_then(|v| v.as_f64()).unwrap_or(1.0);
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.set_speed(speed)?;
            }
            Ok(Value::Null)
        }
        "player:addSubtitle" => {
            let url = p
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing subtitle url"))?;
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.add_external_subtitle(url)?;
            }
            Ok(Value::Null)
        }
        "player:selectTrack" => {
            let kind = p.get("kind").and_then(|v| v.as_str()).unwrap_or("sub");
            let pref = p.get("pref").and_then(|v| v.as_str()).unwrap_or("Off");
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                let picked = mpv.select_compatible_track_preference(kind, pref);
                return Ok(json!({ "selected": picked }));
            }
            Ok(json!({ "selected": pref }))
        }
        "player:state" => {
            if let Some(snap) = state.snapshot_player_state() {
                Ok(snap)
            } else {
                Ok(json!({
                    "loaded": false,
                    "paused": true,
                    "ended": false,
                    "position": 0.0,
                    "duration": 0.0,
                    "buffering": false,
                    "muted": false,
                    "volume": 100,
                    "fullscreen": state.fullscreen.load(Ordering::Relaxed),
                    "hwdec": null,
                    "audioTracks": [],
                    "subtitleTracks": [],
                    "videoTracks": [],
                }))
            }
        }
        "api:fetch" => {
            let path = p
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing api path"))?;
            if !path.starts_with("/api/") || path.contains("..") || path.contains('@') {
                anyhow::bail!("disallowed api path");
            }
            route_api_fetch(path).await
        }
        _ => Err(anyhow::anyhow!("unknown bridge method: {}", req.method)),
    }
}

fn tmdb_relative_img_path(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(idx) = s.find("https://image.tmdb.org/t/p/") {
        let after = &s[idx + "https://image.tmdb.org/t/p/".len()..];
        if let Some(slash) = after.find('/') {
            return Some(after[slash..].to_string());
        }
    }
    Some(s.to_string())
}

fn movie_item_to_tmdb_json(m: &MovieItem) -> Value {
    let date = m
        .year
        .as_deref()
        .map(|y| format!("{y}-01-01"))
        .unwrap_or_default();
    let is_tv = m.media_type == "tv";
    json!({
        "id": m.id,
        "media_type": m.media_type,
        "title": if is_tv { Value::Null } else { json!(m.title) },
        "name": if is_tv { json!(m.title) } else { Value::Null },
        "poster_path": tmdb_relative_img_path(m.poster.as_deref()),
        "backdrop_path": tmdb_relative_img_path(m.backdrop.as_deref()),
        "release_date": if is_tv { Value::Null } else { json!(date) },
        "first_air_date": if is_tv { json!(date) } else { Value::Null },
        "vote_average": m.rating.unwrap_or(0.0),
        "overview": m.overview,
        "genre_ids": m.genre_ids,
    })
}

fn movie_details_to_tmdb_json(d: &MovieDetails) -> Value {
    let is_tv = d.item.media_type == "tv";
    let date = d
        .item
        .year
        .as_deref()
        .map(|y| format!("{y}-01-01"))
        .unwrap_or_default();
    let genres: Vec<Value> = d
        .genres
        .iter()
        .enumerate()
        .map(|(i, name)| json!({ "id": i + 1, "name": name }))
        .collect();
    let seasons: Vec<Value> = d
        .seasons
        .iter()
        .map(|s| {
            json!({
                "season_number": s.season_number,
                "name": s.name,
                "episode_count": s.episode_count,
            })
        })
        .collect();
    let cast: Vec<Value> = d
        .cast
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "character": c.character,
                "profile_path": tmdb_relative_img_path(c.photo.as_deref()),
            })
        })
        .collect();
    let similar: Vec<Value> = d.similar.iter().map(movie_item_to_tmdb_json).collect();
    let cert_arr = d
        .certification
        .as_deref()
        .map(|c| vec![json!({ "iso_3166_1": "US", "rating": c, "release_dates": [{ "certification": c }] })])
        .unwrap_or_default();
    json!({
        "id": d.item.id,
        "media_type": d.item.media_type,
        "title": if is_tv { Value::Null } else { json!(d.item.title) },
        "name": if is_tv { json!(d.item.title) } else { Value::Null },
        "poster_path": tmdb_relative_img_path(d.item.poster.as_deref()),
        "backdrop_path": tmdb_relative_img_path(d.item.backdrop.as_deref()),
        "release_date": if is_tv { Value::Null } else { json!(date) },
        "first_air_date": if is_tv { json!(date) } else { Value::Null },
        "vote_average": d.item.rating.unwrap_or(0.0),
        "overview": d.item.overview,
        "tagline": d.tagline,
        "runtime": d.runtime,
        "status": d.status,
        "genres": genres,
        "seasons": seasons,
        "credits": { "cast": cast },
        "similar": { "results": similar },
        "external_ids": { "imdb_id": d.imdb_id },
        "imdb_id": d.imdb_id,
        "content_ratings": { "results": cert_arr },
        "release_dates": { "results": cert_arr },
    })
}

fn movie_episodes_to_tmdb_json(eps: &[MovieEpisode]) -> Value {
    let items: Vec<Value> = eps
        .iter()
        .map(|e| {
            json!({
                "episode_number": e.episode_number,
                "name": e.name,
                "overview": e.overview,
                "still_path": tmdb_relative_img_path(e.still.as_deref()),
                "runtime": e.runtime,
                "air_date": e.air_date,
            })
        })
        .collect();
    json!({ "episodes": items })
}

async fn route_api_fetch(raw_path: &str) -> anyhow::Result<Value> {
    let parsed = url::Url::parse(&format!(
        "https://zenkai.local{}",
        if raw_path.starts_with('/') {
            raw_path.to_string()
        } else {
            format!("/{raw_path}")
        }
    ))?;
    let path = parsed.path();
    let query: std::collections::HashMap<String, String> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    if matches!(
        path,
        "/api/servers-available"
            | "/api/servers"
            | "/api/stream"
            | "/api/subtitles"
            | "/api/filler"
            | "/api/tmdb"
            | "/api/app/release"
    ) || path.starts_with("/api/embed/")
        || path.starts_with("/api/manga/")
        || path.starts_with("/api/novel/")
        || path.starts_with("/api/tmdb/")
        || path.starts_with("/api/mapping/")
    {
        if let Ok(v) = forward_zenkai_api_json(raw_path).await {
            return Ok(v);
        }
    }
    if path.starts_with("/api/movies/") {
        if let Ok(v) = forward_zenkai_api_json(raw_path).await {
            return Ok(v);
        }
    }
    if path == "/api/movies/home" {
        return Ok(serde_json::to_value(fetch_movies_home().await?)?);
    }
    if path == "/api/movies/browse" {
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let genre = query.get("genre").and_then(|s| s.parse::<u32>().ok());
        let sort = query
            .get("sort")
            .map(String::as_str)
            .unwrap_or("popularity.desc");
        let page = query
            .get("page")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            browse_movies(mt, genre, sort, page).await?,
        )?);
    }
    if path == "/api/movies/search" {
        let q = query
            .get("q")
            .or_else(|| query.get("query"))
            .map(String::as_str)
            .unwrap_or("");
        let mt = query.get("type").map(String::as_str);
        return Ok(serde_json::to_value(search_movies_tmdb(q, mt).await?)?);
    }
    if path == "/api/movies/details" {
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let id = query
            .get("id")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        return Ok(serde_json::to_value(fetch_movie_details(mt, id).await?)?);
    }
    if path == "/api/movies/episodes" {
        let id = query
            .get("id")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let season = query
            .get("season")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            fetch_tv_season_episodes(id, season).await?,
        )?);
    }
    if path == "/api/movies/subtitles" {
        let imdb = query.get("imdb").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let season = query
            .get("season")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        let episode = query
            .get("episode")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            fetch_opensubtitles(imdb, mt, season, episode).await?,
        )?);
    }
    if let Some(rest) = path.strip_prefix("/api/movies/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        let page = query
            .get("page")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        match parts.as_slice() {
            ["trending", mt, _window] => {
                let items = browse_movies(mt, None, "popularity.desc", page).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 10 }));
            }
            ["search", mt] => {
                let q = query
                    .get("query")
                    .or_else(|| query.get("q"))
                    .map(String::as_str)
                    .unwrap_or("");
                let media_type = if *mt == "multi" { None } else { Some(*mt) };
                let items = search_movies_tmdb(q, media_type).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 1 }));
            }
            ["discover", mt] => {
                let genre = query.get("with_genres").and_then(|s| s.parse::<u32>().ok());
                let sort = query
                    .get("sort_by")
                    .map(String::as_str)
                    .unwrap_or("popularity.desc");
                let items = browse_movies(mt, genre, sort, page).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 10 }));
            }
            ["tv", id_str, "season", season_str] => {
                if let (Ok(id), Ok(season)) = (id_str.parse::<u64>(), season_str.parse::<u32>()) {
                    let eps = fetch_tv_season_episodes(id, season).await?;
                    return Ok(movie_episodes_to_tmdb_json(&eps));
                }
            }
            [mt, id_str, "external_ids"] if *mt == "movie" || *mt == "tv" => {
                if let Ok(id) = id_str.parse::<u64>() {
                    let details = fetch_movie_details(mt, id).await?;
                    return Ok(json!({ "id": id, "imdb_id": details.imdb_id }));
                }
            }
            [mt, shelf]
                if (*mt == "movie" || *mt == "tv")
                    && matches!(
                        *shelf,
                        "popular"
                            | "top_rated"
                            | "now_playing"
                            | "upcoming"
                            | "airing_today"
                            | "on_the_air"
                    ) =>
            {
                let sort = if *shelf == "top_rated" {
                    "vote_average.desc"
                } else {
                    "popularity.desc"
                };
                let items = browse_movies(mt, None, sort, page).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 10 }));
            }
            [mt, id_str] if *mt == "movie" || *mt == "tv" => {
                if let Ok(id) = id_str.parse::<u64>() {
                    let details = fetch_movie_details(mt, id).await?;
                    return Ok(movie_details_to_tmdb_json(&details));
                }
            }
            _ => {}
        }
    }
    if let Some(rest) = path.strip_prefix("/api/tmdb/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        match parts.as_slice() {
            ["search", mt] => {
                let q = query
                    .get("query")
                    .or_else(|| query.get("q"))
                    .map(String::as_str)
                    .unwrap_or("");
                let media_type = if *mt == "multi" { None } else { Some(*mt) };
                let items = search_movies_tmdb(q, media_type).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": 1, "total_pages": 1 }));
            }
            ["tv", id_str, "season", season_str] => {
                if let (Ok(id), Ok(season)) = (id_str.parse::<u64>(), season_str.parse::<u32>()) {
                    let eps = fetch_tv_season_episodes(id, season).await?;
                    return Ok(movie_episodes_to_tmdb_json(&eps));
                }
            }
            [mt, id_str] if *mt == "movie" || *mt == "tv" => {
                if let Ok(id) = id_str.parse::<u64>() {
                    let details = fetch_movie_details(mt, id).await?;
                    return Ok(movie_details_to_tmdb_json(&details));
                }
            }
            ["episodes"] => {
                let id = query
                    .get("id")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let season = query
                    .get("season")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(1);
                let eps = fetch_tv_season_episodes(id, season).await?;
                let mapped: Vec<Value> = eps
                    .iter()
                    .map(|e| {
                        json!({
                            "n": e.episode_number,
                            "name": e.name,
                            "overview": e.overview,
                            "still": tmdb_relative_img_path(e.still.as_deref()),
                            "runtime": e.runtime,
                            "air": e.air_date,
                        })
                    })
                    .collect();
                return Ok(json!({ "episodes": mapped }));
            }
            _ => {}
        }
    }
    if path == "/api/manga/home" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let home = fetch_manga_home_source(src).await?;
        return Ok(json!({
            "trending": home.trending,
            "latest": home.latest,
            "newRelease": home.new_release,
        }));
    }
    if path == "/api/manga/search" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let q = query.get("q").map(String::as_str).unwrap_or("");
        let results = search_manga_source(src, q).await?;
        return Ok(json!({ "results": results }));
    }
    if path == "/api/manga/chapters" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let id = query.get("id").map(String::as_str).unwrap_or("");
        let title = query.get("title").map(String::as_str).unwrap_or("");
        let list = fetch_manga_chapters_source(src, id, title).await?;
        let chapters: Vec<Value> = list
            .into_iter()
            .map(|c| {
                json!({
                    "chapterId": c.chapter_id,
                    "number": c.number,
                    "title": c.title,
                    "date": c.date,
                    "source": c.source,
                })
            })
            .collect();
        return Ok(json!({ "chapters": chapters }));
    }
    if path == "/api/manga/pages" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let id = query
            .get("chapterId")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        let pages = fetch_manga_pages_source(src, id).await?;
        return Ok(json!({ "pages": pages }));
    }
    if let Some(rest) = path.strip_prefix("/api/manga/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() == 2 {
            let (src, action) = (parts[0], parts[1]);
            match action {
                "home" => {
                    let home = fetch_manga_home_source(src).await?;
                    return Ok(json!({
                        "trending": home.trending,
                        "latest": home.latest,
                        "newRelease": home.new_release,
                    }));
                }
                "search" => {
                    let q = query.get("q").map(String::as_str).unwrap_or("");
                    let results = search_manga_source(src, q).await?;
                    return Ok(json!({ "results": results }));
                }
                _ => {}
            }
        }
    }
    if path == "/api/novel/home" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        return Ok(serde_json::to_value(fetch_novel_home_source(src).await?)?);
    }
    if path == "/api/novel/search" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let q = query.get("q").map(String::as_str).unwrap_or("");
        let results = search_novels_source(src, q).await?;
        return Ok(json!({ "results": results }));
    }
    if path == "/api/novel/detail" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let slug = query
            .get("slug")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        let detail = fetch_novel_detail_source(src, slug).await?;
        return Ok(json!({ "detail": detail }));
    }
    if path == "/api/novel/chapters" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let slug = query
            .get("slug")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        let chapters = fetch_novel_chapters_source(src, slug).await?;
        return Ok(json!({ "chapters": chapters }));
    }
    if path == "/api/novel/read" || path == "/api/novel/chapter" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let novel_slug = query
            .get("novelSlug")
            .or_else(|| query.get("novel"))
            .or_else(|| query.get("slug"))
            .map(String::as_str)
            .unwrap_or("");
        let chapter_slug = query
            .get("chapterSlug")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        return Ok(serde_json::to_value(
            fetch_novel_chapter_content_source(src, novel_slug, chapter_slug).await?,
        )?);
    }
    if let Some(rest) = path.strip_prefix("/api/novel/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() == 2 {
            let (src, action) = (parts[0], parts[1]);
            match action {
                "home" => return Ok(serde_json::to_value(fetch_novel_home_source(src).await?)?),
                "search" => {
                    let q = query.get("q").map(String::as_str).unwrap_or("");
                    let results = search_novels_source(src, q).await?;
                    return Ok(json!({ "results": results }));
                }
                _ => {}
            }
        }
    }
    if path == "/api/extensions/manifest" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        return Ok(serde_json::to_value(fetch_stremio_manifest(url).await?)?);
    }
    if path == "/api/extensions/catalog" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let cid = query.get("id").map(String::as_str).unwrap_or("top");
        let search = query.get("search").map(String::as_str);
        return Ok(serde_json::to_value(
            browse_stremio_catalog(url, mt, cid, search).await?,
        )?);
    }
    if path == "/api/extensions/meta" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let id = query.get("id").map(String::as_str).unwrap_or("");
        return Ok(serde_json::to_value(
            fetch_stremio_meta(url, mt, id).await?,
        )?);
    }
    if path == "/api/extensions/streams" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let id = query.get("id").map(String::as_str).unwrap_or("");
        return Ok(serde_json::to_value(
            fetch_stremio_streams(url, mt, id).await?,
        )?);
    }
    if path == "/api/community/posts" {
        let cat = query
            .get("category")
            .map(String::as_str)
            .filter(|c| *c != "all");
        let page = query
            .get("page")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            fetch_community_posts_paged(cat, page, 20).await?,
        )?);
    }
    if path == "/api/ranking" {
        return Ok(serde_json::to_value(fetch_leaderboard().await?)?);
    }

    anyhow::bail!("unsupported api route: {path}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
    use std::sync::Mutex;

    #[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
    static TEST_HOOK_LOCK: Mutex<()> = Mutex::new(());

    /// The binary `/__player-frame` endpoint and the JSON `player:renderFrame`
    /// method share `render_player_frame`; without an active MpvEngine it must
    /// fail closed with a self-describing error (the protocol handler maps it
    /// to HTTP 503 and the renderer back-retries while buffering).
    #[test]
    fn render_player_frame_fails_closed_without_an_active_player() {
        let state = BridgeState::new_in_memory().unwrap();
        let err = state
            .render_player_frame(320, 180)
            .expect_err("render must fail without an active mpv player");
        assert!(
            err.to_string().contains("player not loaded"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn bridge_settings_tmdb_and_security_work_without_exposing_secrets() {
        #[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
        let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let state = BridgeState::new_in_memory().unwrap();

        rt.block_on(async {
            let ver = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 1,
                    method: "app:version".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(ver.ok);

            let set_tmdb = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 2,
                    method: "tmdb:setCredentials".into(),
                    params: json!({ "credential": "test_secret_tmdb_key" }),
                },
            )
            .await;
            assert!(set_tmdb.ok);
            let s_txt = serde_json::to_string(&set_tmdb).unwrap();
            assert!(!s_txt.contains("test_secret_tmdb_key"));
            assert_eq!(set_tmdb.result.unwrap()["configured"], json!(true));

            let clear_tmdb = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 3,
                    method: "tmdb:clearCredentials".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(clear_tmdb.ok);

            let bad_ext = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 4,
                    method: "system:openExternal".into(),
                    params: json!("javascript:alert(1)"),
                },
            )
            .await;
            assert!(!bad_ext.ok);

            let bad_file = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 5,
                    method: "app:openFile".into(),
                    params: json!("/etc/passwd"),
                },
            )
            .await;
            assert!(!bad_file.ok);

            let srv = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 6,
                    method: "api:fetch".into(),
                    params: json!({ "path": "/api/servers-available?id=21&ep=1&title=One+Piece" }),
                },
            )
            .await;
            assert!(srv.ok, "servers-available failed: {:?}", srv.error);
            let srv_res = srv.result.unwrap();
            assert_eq!(srv_res["success"], json!(true));
            assert!(srv_res["servers"]["megaplay"]["sub"].as_bool() == Some(true));

            let novel = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 7,
                    method: "api:fetch".into(),
                    params: json!({ "path": "/api/novel/home?source=novelfire" }),
                },
            )
            .await;
            assert!(novel.ok, "novel home failed: {:?}", novel.error);

            // Path traversal / unsafe api:fetch rejection
            let bad_api = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 8,
                    method: "api:fetch".into(),
                    params: json!({ "path": "/api/../etc/passwd" }),
                },
            )
            .await;
            assert!(!bad_api.ok);

            // Playback state & upscale & close lifecycle
            let pb = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 9,
                    method: "player:play".into(),
                    params: json!({}),
                },
            )
            .await;
            assert!(pb.ok);
            assert!(*state.is_playing.lock().unwrap());

            let up = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 10,
                    method: "player:setUpscale".into(),
                    params: json!({ "enabled": true }),
                },
            )
            .await;
            assert!(up.ok);
            assert_eq!(up.result.unwrap()["aiUpscale"], json!(true));

            let cl = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 11,
                    method: "player:close".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(cl.ok);
            assert!(!*state.is_playing.lock().unwrap());

            // Downloads: duplicate prevention, storage freeBytes > 0, pause, remove
            let dl1 = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 12,
                    method: "downloads:start".into(),
                    params: json!({ "id": "dl_test_1", "name": "Test Ep", "anilistId": 0 }),
                },
            )
            .await;
            assert!(dl1.ok);
            let dl_dup = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 13,
                    method: "downloads:start".into(),
                    params: json!({ "id": "dl_test_1", "name": "Test Ep", "anilistId": 0 }),
                },
            )
            .await;
            assert!(!dl_dup.ok, "duplicate active download must be rejected");

            let stg = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 14,
                    method: "downloads:storage".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(stg.ok);
            assert!(stg.result.unwrap()["freeBytes"].as_u64().unwrap_or(0) > 0);

            let pause_dl = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 15,
                    method: "downloads:pause".into(),
                    params: json!({ "id": "dl_test_1" }),
                },
            )
            .await;
            assert!(pause_dl.ok);

            let rm_dl = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 16,
                    method: "downloads:remove".into(),
                    params: json!({ "id": "dl_test_1" }),
                },
            )
            .await;
            assert!(rm_dl.ok);

            // Real libmpv + LiveGpuUpscaler + preservePosition + repeated open/close cycle
            let dir = std::env::temp_dir().join(format!("zenkai_bridge_mpv_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let mp4_1 = dir.join("ep1.mp4");
            let mp4_2 = dir.join("ep2.mp4");
            let ff = std::process::Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=320x180:rate=24",
                    "-t",
                    "3",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    mp4_1.to_str().unwrap(),
                ])
                .output();
            if let Ok(out) = ff {
                if out.status.success() {
                    std::fs::copy(&mp4_1, &mp4_2).unwrap();

                    let l1 = dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 20,
                            method: "player:load".into(),
                            params: json!({ "url": mp4_1.to_str().unwrap() }),
                        },
                    )
                    .await;
                    assert!(l1.ok);

                    for _ in 0..30 {
                        if let Some(s) = state.snapshot_player_state() {
                            if s["loaded"].as_bool() == Some(true) {
                                break;
                            }
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    }
                    let _ = dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 21,
                            method: "player:seek".into(),
                            params: json!({ "position": 1.5 }),
                        },
                    )
                    .await;
                    let _ = state.snapshot_player_state();

                    let rf = dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 22,
                            method: "player:renderFrame".into(),
                            params: json!({ "width": 320, "height": 180 }),
                        },
                    )
                    .await;
                    assert!(rf.ok, "renderFrame failed: {:?}", rf.error);
                    let rf_val = rf.result.unwrap();
                    assert_eq!(rf_val["upscaled"], json!(true));
                    assert_eq!(rf_val["width"], json!(640));
                    assert_eq!(rf_val["height"], json!(360));

                    // Stream switch with preservePosition: true
                    let l2 = dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 23,
                            method: "player:load".into(),
                            params: json!({ "url": mp4_2.to_str().unwrap(), "preservePosition": true }),
                        },
                    )
                    .await;
                    assert!(l2.ok);
                    for _ in 0..30 {
                        if let Some(s) = state.snapshot_player_state() {
                            if s["loaded"].as_bool() == Some(true)
                                && s["position"].as_f64().unwrap_or(0.0) >= 1.0
                            {
                                break;
                            }
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    }
                    let final_s = state.snapshot_player_state().unwrap();
                    assert!(
                        final_s["position"].as_f64().unwrap_or(0.0) >= 1.0,
                        "expected preserved position >= 1.0, got {:?}",
                        final_s
                    );

                    // Close and re-open cycle
                    assert!(
                        dispatch_bridge(
                            Arc::clone(&state),
                            BridgeRequest {
                                id: 24,
                                method: "player:close".into(),
                                params: Value::Null,
                            },
                        )
                        .await
                        .ok
                    );
                    assert!(state.snapshot_player_state().is_none());
                    assert!(
                        dispatch_bridge(
                            Arc::clone(&state),
                            BridgeRequest {
                                id: 25,
                                method: "player:load".into(),
                                params: json!({ "url": mp4_1.to_str().unwrap() }),
                            },
                        )
                        .await
                        .ok
                    );
                    assert!(
                        dispatch_bridge(
                            Arc::clone(&state),
                            BridgeRequest {
                                id: 26,
                                method: "player:close".into(),
                                params: Value::Null,
                            },
                        )
                        .await
                        .ok
                    );
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        });
    }

    #[test]
    fn phase_d_downloads_path_settings_parity_and_updater_fail_closed() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let state = BridgeState::new_in_memory().unwrap();
        rt.block_on(async {
            // 1. Download path mapping
            {
                let st = state.storage.lock().unwrap();
                st.upsert_download(&DownloadRecord {
                    id: "dl-path-1".into(),
                    name: "Episode.mp4".into(),
                    status: "done".into(),
                    bytes: 100,
                    total: 100,
                    source_url: Some("https://secret.example/x.mp4".into()),
                    anilist_id: Some(21),
                    episode: Some(1),
                    audio: Some("sub".into()),
                    server: Some("megaplay".into()),
                    segments_total: 1,
                    segments_done: 1,
                    output_path: Some("/tmp/Episode.mp4".into()),
                    error: None,
                })
                .unwrap();
            }
            let list_resp = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 1,
                    method: "downloads:list".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(list_resp.ok);
            let arr = list_resp.result.unwrap();
            assert_eq!(arr[0]["path"], "/tmp/Episode.mp4");
            assert_eq!(arr[0]["outputPath"], "/tmp/Episode.mp4");
            assert!(arr[0].get("sourceUrl").is_none());

            // 2. Settings parity
            let s_init = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 2,
                    method: "settings:get".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(s_init.ok);
            assert_eq!(s_init.result.as_ref().unwrap()["spoilerFree"], false);
            assert_eq!(s_init.result.as_ref().unwrap()["theme"], "dark");

            let s_upd = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 3,
                    method: "settings:set".into(),
                    params: json!({
                        "spoilerFree": true,
                        "theme": "light",
                        "pauseOnClose": false,
                        "rpcEnabled": false,
                        "subtitleDelay": -150
                    }),
                },
            )
            .await;
            assert!(s_upd.ok);
            let res = s_upd.result.unwrap();
            assert_eq!(res["spoilerFree"], true);
            assert_eq!(res["theme"], "light");
            assert_eq!(res["pauseOnClose"], false);
            assert_eq!(res["rpcEnabled"], false);
            assert_eq!(res["subtitleDelay"], -150);

            let bad_theme = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 4,
                    method: "settings:set".into(),
                    params: json!({ "theme": "neon-invalid" }),
                },
            )
            .await;
            assert!(!bad_theme.ok);

            // 3. Updater fails closed without verified manifest & blocks SSRF manifest URLs
            let dl_fail = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 5,
                    method: "app:startUpdateDownload".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(dl_fail.ok);
            assert_eq!(dl_fail.result.unwrap()["success"], false);

            let ssrf_dl = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 51,
                    method: "app:startUpdateDownload".into(),
                    params: json!({
                        "manifestUrl": "http://127.0.0.1:9/manifest.json",
                        "signatureUrl": "http://127.0.0.1:9/manifest.sig"
                    }),
                },
            )
            .await;
            assert!(ssrf_dl.ok);
            assert_eq!(ssrf_dl.result.unwrap()["success"], false);

            let diag = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 52,
                    method: "app:updateDiagnostics".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(diag.ok);
            let diag_res = diag.result.unwrap();
            assert_eq!(diag_res["currentVersion"], crate::APP_VERSION);
            assert_eq!(diag_res["downloadState"], "failed");
            assert_eq!(diag_res["verificationState"], "failed");
            assert!(diag_res["selfUpdateSupported"].is_boolean());
            assert!(diag_res["installKind"].is_string());

            let inst_fail = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 6,
                    method: "app:installUpdate".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(!inst_fail.ok);

            // 4. Active playback defers update install
            *state.is_playing.lock().unwrap() = true;
            let inst_play = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 7,
                    method: "app:installUpdate".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(!inst_play.ok);
            *state.is_playing.lock().unwrap() = false;

            // 5. Poisoned lock returns controlled error instead of panicking
            let poisoned_state = BridgeState::new_in_memory().unwrap();
            let p_clone = Arc::clone(&poisoned_state);
            let _ = std::thread::spawn(move || {
                let _g = p_clone.storage.lock().unwrap();
                panic!("intentional poison");
            })
            .join();
            let poisoned_resp = dispatch_bridge(
                poisoned_state,
                BridgeRequest {
                    id: 8,
                    method: "settings:get".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(!poisoned_resp.ok);
            assert!(poisoned_resp.error.unwrap_or_default().contains("poisoned"));
        });
    }

    #[test]
    fn parse_posix_df_avail_bytes_handles_linux_and_macos() {
        let linux = "Filesystem     1024-blocks     Used Available Capacity Mounted on\n/dev/nvme0n1p7   152674828 86845088  58001520      60% /\n";
        assert_eq!(parse_posix_df_avail_bytes(linux), 58001520 * 1024);

        let macos = "Filesystem 1024-blocks     Used Available Capacity Mounted on\n/dev/disk3s1  482797652 21000000 123456789    15% /System/Volumes/Data Space\n";
        assert_eq!(parse_posix_df_avail_bytes(macos), 123456789 * 1024);

        assert_eq!(parse_posix_df_avail_bytes(""), 0);
    }

    #[test]
    fn player_volume_and_fullscreen_controls_round_trip() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let state = BridgeState::new_in_memory().unwrap();
        rt.block_on(async {
            let vol_res = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 1,
                    method: "player:setVolume".into(),
                    params: json!({ "volume": 65 }),
                },
            )
            .await;
            assert!(vol_res.ok);
            assert_eq!(vol_res.result.unwrap()["volume"], 65);

            let clamped_res = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 2,
                    method: "player:setVolume".into(),
                    params: json!({ "volume": 250 }),
                },
            )
            .await;
            assert!(clamped_res.ok);
            assert_eq!(clamped_res.result.unwrap()["volume"], 150);

            let fs_on = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 3,
                    method: "player:setFullscreen".into(),
                    params: json!({ "fullscreen": true }),
                },
            )
            .await;
            assert!(fs_on.ok);
            assert_eq!(fs_on.result.unwrap()["fullscreen"], true);

            let st = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 4,
                    method: "player:state".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(st.ok);
            let st_val = st.result.unwrap();
            assert_eq!(st_val["fullscreen"], true);
            assert_eq!(st_val["volume"], 100);
            assert_eq!(st_val["muted"], false);

            let fs_off = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 5,
                    method: "player:setFullscreen".into(),
                    params: json!({ "fullscreen": false }),
                },
            )
            .await;
            assert!(fs_off.ok);
            assert_eq!(fs_off.result.unwrap()["fullscreen"], false);
        });
    }

    #[test]
    fn stability_regression_playback_controls_and_updater_cycles() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let fixture = std::fs::canonicalize(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/e2e/fixtures/tiny.mp4"),
        )
        .expect("tracked tiny.mp4 fixture must exist");
        let dir = std::env::temp_dir().join(format!("zenkai_stab_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let data_dir = dir.join("data");
        let state = BridgeState::new_with_data_dir(Some(data_dir)).unwrap();

        rt.block_on(async {
            for cycle in 0..3 {
                let load = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 10 + cycle * 10,
                        method: "player:load".into(),
                        params: json!({ "url": fixture.to_str().unwrap() }),
                    },
                )
                .await;
                assert!(load.ok, "cycle {cycle} load failed: {:?}", load.error);
                for _ in 0..60 {
                    if state
                        .snapshot_player_state()
                        .and_then(|s| s["loaded"].as_bool())
                        == Some(true)
                    {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
                for (offset, method, params) in [
                    (1, "player:play", Value::Null),
                    (2, "player:seek", json!({ "position": 0.2 })),
                    (3, "player:setVolume", json!({ "volume": 40 + cycle * 15 })),
                    (4, "player:setMuted", json!({ "muted": cycle % 2 == 0 })),
                    (
                        5,
                        "player:setFullscreen",
                        json!({ "fullscreen": cycle % 2 == 0 }),
                    ),
                    (6, "player:pause", Value::Null),
                    (7, "player:close", Value::Null),
                ] {
                    let resp = dispatch_bridge(
                        Arc::clone(&state),
                        BridgeRequest {
                            id: 10 + cycle * 10 + offset,
                            method: method.into(),
                            params,
                        },
                    )
                    .await;
                    assert!(resp.ok, "cycle {cycle} {method} failed: {:?}", resp.error);
                }

                let dl = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 18 + cycle * 10,
                        method: "app:startUpdateDownload".into(),
                        params: Value::Null,
                    },
                )
                .await;
                assert!(dl.ok);
                assert_eq!(dl.result.unwrap()["success"], false);
                let diag = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 19 + cycle * 10,
                        method: "app:updateDiagnostics".into(),
                        params: Value::Null,
                    },
                )
                .await;
                assert!(diag.ok);
                assert_eq!(diag.result.unwrap()["downloadState"], "failed");
            }
            let fs_reset = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 99,
                    method: "player:setFullscreen".into(),
                    params: json!({ "fullscreen": false }),
                },
            )
            .await;
            assert!(fs_reset.ok);
        });

        let ok_db = state.storage.lock().unwrap().quick_check().unwrap();
        assert!(ok_db, "SQLite quick_check failed after stability cycles");
        drop(state);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Test-only fault injection must prove GPU enhancement is optional: shader
    /// init and render failures fall back to the normal frame, playback keeps
    /// advancing, resources are released on disable, and re-enabling recovers.
    #[cfg(all(test, feature = "test-fault-injection"))]
    #[test]
    fn gpu_faults_fall_back_to_normal_playback_and_recover() {
        #[cfg(any(feature = "test-fault-injection", feature = "test-local-fixtures"))]
        let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let state = BridgeState::new_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("zenkai_gpu_fault_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mp4 = dir.join("clip.mp4");
        let ff = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x180:rate=24",
                "-t",
                "3",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                mp4.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(ff.success(), "ffmpeg fixture generation failed");
        zenkai_gpu::test_hooks::set(false, false);

        rt.block_on(async {
            let load = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 1,
                    method: "player:load".into(),
                    params: json!({ "url": mp4.to_str().unwrap() }),
                },
            )
            .await;
            assert!(load.ok, "load failed: {:?}", load.error);
            for _ in 0..40 {
                if state
                    .snapshot_player_state()
                    .and_then(|s| s["loaded"].as_bool())
                    == Some(true)
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert_eq!(
                state.snapshot_player_state().unwrap()["loaded"],
                json!(true)
            );

            // 1. Shader initialization failure: no GPU resource acquired.
            zenkai_gpu::test_hooks::set(true, false);
            let on = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 2,
                    method: "player:setUpscale".into(),
                    params: json!({ "enabled": true }),
                },
            )
            .await;
            assert!(on.ok, "setUpscale failed: {:?}", on.error);
            assert_eq!(on.result.unwrap()["gpuInitialized"], json!(false));
            assert!(
                state.upscaler.lock().unwrap().is_none(),
                "failed init must not retain a device"
            );

            // 2. Normal frame path keeps working and playback advances.
            let rf = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 3,
                    method: "player:renderFrame".into(),
                    params: json!({ "width": 320, "height": 180 }),
                },
            )
            .await;
            assert!(
                rf.ok,
                "renderFrame panicked/errored on init failure: {:?}",
                rf.error
            );
            let rfv = rf.result.unwrap();
            assert_eq!(rfv["upscaled"], json!(false));
            assert_eq!(rfv["width"], json!(320));
            assert_eq!(rfv["height"], json!(180));
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            let pos = state.snapshot_player_state().unwrap()["position"]
                .as_f64()
                .unwrap_or(0.0);
            assert!(
                pos > 0.0,
                "playback stopped after GPU init failure, pos={pos}"
            );

            // 3. Shader execution failure after a successful init: still normal frame.
            zenkai_gpu::test_hooks::set(false, false);
            let ready = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 4,
                    method: "player:setUpscale".into(),
                    params: json!({ "enabled": true }),
                },
            )
            .await;
            assert_eq!(ready.result.unwrap()["gpuInitialized"], json!(true));
            zenkai_gpu::test_hooks::set(false, true);
            let rf2 = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 5,
                    method: "player:renderFrame".into(),
                    params: json!({ "width": 320, "height": 180 }),
                },
            )
            .await;
            assert!(
                rf2.ok,
                "renderFrame errored on shader failure: {:?}",
                rf2.error
            );
            let rf2v = rf2.result.unwrap();
            assert_eq!(rf2v["upscaled"], json!(false));
            assert_eq!(rf2v["width"], json!(320));
            assert_eq!(rf2v["height"], json!(180));

            // 4. Disabling releases the GPU resource; re-enabling after faults clear recovers.
            let off = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 6,
                    method: "player:setUpscale".into(),
                    params: json!({ "enabled": false }),
                },
            )
            .await;
            assert!(off.ok);
            assert!(
                state.upscaler.lock().unwrap().is_none(),
                "upscaler leaked after disable"
            );
            zenkai_gpu::test_hooks::set(false, false);
            let again = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 7,
                    method: "player:setUpscale".into(),
                    params: json!({ "enabled": true }),
                },
            )
            .await;
            assert_eq!(again.result.unwrap()["gpuInitialized"], json!(true));
            let rf3 = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 8,
                    method: "player:renderFrame".into(),
                    params: json!({ "width": 320, "height": 180 }),
                },
            )
            .await;
            assert!(rf3.ok, "renderFrame failed after recovery: {:?}", rf3.error);
            let rf3v = rf3.result.unwrap();
            assert_eq!(rf3v["upscaled"], json!(true));
            assert_eq!(rf3v["width"], json!(640));
            assert_eq!(rf3v["height"], json!(360));
        });
        zenkai_gpu::test_hooks::set(false, false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(test, feature = "test-local-fixtures"))]
    mod local_fixture {
        use super::*;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        fn ffmpeg_ts(dir: &std::path::Path, name: &str) -> Vec<u8> {
            let path = dir.join(name);
            let ok = std::process::Command::new("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=size=160x90:rate=12",
                    "-t",
                    "1",
                    "-c:v",
                    "mpeg2video",
                    "-f",
                    "mpegts",
                    path.to_str().unwrap(),
                ])
                .status()
                .unwrap()
                .success();
            assert!(ok, "ffmpeg TS fixture generation failed");
            std::fs::read(&path).unwrap()
        }

        async fn serve(
            listener: TcpListener,
            hls: Vec<u8>,
            movie: Vec<u8>,
            hits: Arc<AtomicUsize>,
        ) {
            let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let hls = hls.clone();
                let movie = movie.clone();
                let hits = Arc::clone(&hits);
                tokio::spawn(async move {
                    let mut buf = [0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    let json = |v: serde_json::Value| {
                        let body = v.to_string();
                        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body)
                    };
                    let bytes = |body: &[u8]| {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .into_bytes()
                        .into_iter()
                        .chain(body.iter().copied())
                        .collect::<Vec<u8>>()
                    };
                    let resp: Vec<u8> = if path.starts_with("/api/stream") {
                        let server = path
                            .split("server=")
                            .nth(1)
                            .unwrap_or("hls")
                            .split('&')
                            .next()
                            .unwrap_or("hls");
                        let target = if server == "file" {
                            format!("http://127.0.0.1:{port}/movie.mp4")
                        } else if server == "slow" {
                            format!("http://127.0.0.1:{port}/slow.m3u8")
                        } else {
                            format!("http://127.0.0.1:{port}/index.m3u8")
                        };
                        json(json!({ "streamUrl": target, "server": server, "audio": "sub", "format": "hls" })).into_bytes()
                    } else if path == "/index.m3u8" {
                        bytes(b"#EXTM3U\n#EXTINF:1.0,\nseg0.ts\n#EXTINF:1.0,\nseg1.ts\n#EXT-X-ENDLIST\n")
                    } else if path == "/slow.m3u8" {
                        bytes(b"#EXTM3U\n#EXTINF:1.0,\nseg0.ts\n#EXTINF:9.0,\nslow.ts\n#EXT-X-ENDLIST\n")
                    } else if path == "/seg0.ts" || path == "/seg1.ts" {
                        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                        bytes(&hls)
                    } else if path == "/slow.ts" {
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                        bytes(&hls)
                    } else if path == "/movie.mp4" {
                        let range = req
                            .lines()
                            .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                            .and_then(|l| l.split('=').nth(1))
                            .and_then(|s| s.split('-').next().unwrap_or("0").parse::<usize>().ok())
                            .unwrap_or(0);
                        if range > 0 {
                            let part = &movie[range.min(movie.len())..];
                            format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", part.len()).into_bytes()
                                .into_iter().chain(part.iter().copied()).collect::<Vec<u8>>()
                        } else {
                            hits.fetch_add(1, Ordering::SeqCst);
                            let half = movie.len() / 2;
                            // First attempt drops the connection mid-body to simulate interruption.
                            if hits.load(Ordering::SeqCst) == 1 {
                                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", movie.len()).into_bytes()
                                    .into_iter().chain(movie[..half].iter().copied()).collect::<Vec<u8>>()
                            } else {
                                bytes(&movie)
                            }
                        }
                    } else {
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    };
                    let _ = sock.write_all(&resp).await;
                    let _ = sock.flush().await;
                });
            }
        }

        async fn dispatch(
            state: &Arc<BridgeState>,
            id: u64,
            method: &str,
            params: serde_json::Value,
        ) -> BridgeResponse {
            dispatch_bridge(
                Arc::clone(state),
                BridgeRequest {
                    id,
                    method: method.into(),
                    params,
                },
            )
            .await
        }

        async fn wait_status(state: &Arc<BridgeState>, id: &str, want: &str) -> bool {
            for _ in 0..300 {
                let list = state
                    .storage
                    .lock()
                    .unwrap()
                    .list_downloads()
                    .unwrap_or_default();
                if list.iter().any(|d| d.id == id && d.status == want) {
                    return true;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            false
        }

        #[test]
        fn ui_download_flow_hls_progress_cancel_retry_sqlite_and_playback() {
            let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let state = BridgeState::new_in_memory().unwrap();
            let dir = std::env::temp_dir().join(format!("zenkai_dl_ui_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let hls = ffmpeg_ts(&dir, "seg.ts");
            let movie = hls.clone();
            let hits = Arc::new(AtomicUsize::new(0));

            rt.block_on(async {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let port = listener.local_addr().unwrap().port();
                let srv = tokio::spawn(serve(
                    listener,
                    hls.clone(),
                    movie.clone(),
                    Arc::clone(&hits),
                ));
                zenkai_api::test_hooks::set_api_base(Some(format!("http://127.0.0.1:{port}")));
                zenkai_core::test_hooks::allow_local(true);
                zenkai_media::test_hooks::allow_local(true);
                let dl = dir.join("downloads");
                let set = dispatch(
                    &state,
                    1,
                    "settings:set",
                    json!({ "downloadDir": dl.to_str().unwrap() }),
                )
                .await;
                assert!(set.ok, "settings:set failed: {:?}", set.error);

                let start = dispatch(
                    &state,
                    2,
                    "downloads:start",
                    json!({
                        "id": "hls_flow", "name": "Fixture Episode", "anilistId": 21,
                        "episode": 1, "audio": "sub", "server": "slow"
                    }),
                )
                .await;
                assert!(start.ok, "downloads:start failed: {:?}", start.error);

                // Real progress must reach SQLite while bytes are still arriving.
                let mut saw_progress = false;
                for _ in 0..100 {
                    let list = state
                        .storage
                        .lock()
                        .unwrap()
                        .list_downloads()
                        .unwrap_or_default();
                    if let Some(r) = list.iter().find(|d| d.id == "hls_flow") {
                        if r.bytes > 0 {
                            saw_progress = true;
                            break;
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                assert!(saw_progress, "no real download progress recorded in SQLite");

                // Cancellation while the second (slow) segment is in flight.
                let paused =
                    dispatch(&state, 3, "downloads:pause", json!({ "id": "hls_flow" })).await;
                assert!(paused.ok);
                assert!(
                    wait_status(&state, "hls_flow", "paused").await,
                    "cancel did not pause"
                );
                let rec = state
                    .storage
                    .lock()
                    .unwrap()
                    .list_downloads()
                    .unwrap()
                    .into_iter()
                    .find(|d| d.id == "hls_flow")
                    .unwrap();
                assert!(
                    rec.output_path.is_none(),
                    "cancelled download must not be marked complete"
                );
                let part = dl.join("Fixture_Episode_ep1.part");
                assert!(part.exists(), "partial file should remain for retry");

                // Retry must complete and produce the exact concatenated bytes.
                let retry =
                    dispatch(&state, 4, "downloads:retry", json!({ "id": "hls_flow" })).await;
                assert!(retry.ok, "retry failed: {:?}", retry.error);
                assert!(
                    wait_status(&state, "hls_flow", "done").await,
                    "retry did not finish"
                );
                let rec = state
                    .storage
                    .lock()
                    .unwrap()
                    .list_downloads()
                    .unwrap()
                    .into_iter()
                    .find(|d| d.id == "hls_flow")
                    .unwrap();
                let out = std::path::PathBuf::from(rec.output_path.clone().unwrap());
                assert!(out.is_file());
                assert_eq!(
                    std::fs::read(&out).unwrap(),
                    [hls.as_slice(), hls.as_slice()].concat()
                );
                assert_eq!(rec.bytes, (hls.len() * 2) as u64);

                // Playback of the completed local file through the real player bridge.
                let load = dispatch(
                    &state,
                    5,
                    "player:load",
                    json!({ "url": out.to_str().unwrap() }),
                )
                .await;
                assert!(
                    load.ok,
                    "completed download failed to load: {:?}",
                    load.error
                );
                for _ in 0..60 {
                    if state
                        .snapshot_player_state()
                        .and_then(|s| s["loaded"].as_bool())
                        == Some(true)
                    {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                assert_eq!(
                    state.snapshot_player_state().unwrap()["loaded"],
                    json!(true)
                );
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                assert!(
                    state.snapshot_player_state().unwrap()["position"]
                        .as_f64()
                        .unwrap_or(0.0)
                        > 0.0,
                    "completed download did not play"
                );
                srv.abort();
                zenkai_media::test_hooks::allow_local(false);
                zenkai_core::test_hooks::allow_local(false);
                zenkai_api::test_hooks::set_api_base(None);
            });
            let _ = std::fs::remove_dir_all(&dir);
        }

        #[test]
        fn ui_download_resume_after_interrupted_local_file_download() {
            let _hook_guard = TEST_HOOK_LOCK.lock().unwrap();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let state = BridgeState::new_in_memory().unwrap();
            let dir = std::env::temp_dir().join(format!("zenkai_dl_resume_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let movie = ffmpeg_ts(&dir, "movie.ts");

            rt.block_on(async {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let port = listener.local_addr().unwrap().port();
                let srv = tokio::spawn(serve(
                    listener,
                    movie.clone(),
                    movie.clone(),
                    Arc::new(AtomicUsize::new(0)),
                ));
                zenkai_api::test_hooks::set_api_base(Some(format!("http://127.0.0.1:{port}")));
                zenkai_core::test_hooks::allow_local(true);
                zenkai_media::test_hooks::allow_local(true);
                let dl = dir.join("downloads");
                assert!(
                    dispatch(
                        &state,
                        1,
                        "settings:set",
                        json!({ "downloadDir": dl.to_str().unwrap() })
                    )
                    .await
                    .ok
                );
                let start = dispatch(
                    &state,
                    2,
                    "downloads:start",
                    json!({
                        "id": "resume_flow", "name": "Resume Fixture", "anilistId": 21,
                        "episode": 1, "audio": "sub", "server": "file"
                    }),
                )
                .await;
                assert!(start.ok);
                assert!(
                    wait_status(&state, "resume_flow", "error").await,
                    "mid-body interruption should surface as an error, not silent corruption"
                );
                let part = dl.join("Resume_Fixture_ep1.part");
                let partial = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                assert!(
                    partial > 0 && partial < movie.len() as u64,
                    "partial bytes lost: {partial}"
                );

                let retry =
                    dispatch(&state, 3, "downloads:retry", json!({ "id": "resume_flow" })).await;
                assert!(retry.ok);
                assert!(
                    wait_status(&state, "resume_flow", "done").await,
                    "resume did not finish"
                );
                let rec = state
                    .storage
                    .lock()
                    .unwrap()
                    .list_downloads()
                    .unwrap()
                    .into_iter()
                    .find(|d| d.id == "resume_flow")
                    .unwrap();
                let out = std::path::PathBuf::from(rec.output_path.clone().unwrap());
                assert_eq!(
                    std::fs::read(&out).unwrap(),
                    movie,
                    "resumed file corrupted"
                );
                srv.abort();
                zenkai_media::test_hooks::allow_local(false);
                zenkai_core::test_hooks::allow_local(false);
                zenkai_api::test_hooks::set_api_base(None);
            });
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn security_and_recovery_hardening_in_bridge() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("zenkai_bridge_sec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Agent 6: Corrupt SQLite DB recovers via open_file_with_recovery
        let db_path = dir.join("zenkai.db");
        std::fs::write(&db_path, b"corrupt sqlite bytes").unwrap();
        let state = BridgeState::new_with_data_dir(Some(dir.clone())).unwrap();
        assert!(
            dir.join("zenkai.db.corrupt.bak").exists(),
            "corrupted DB must be quarantined"
        );

        rt.block_on(async {
            // Agent 5: app:installUpdate rejects caller-supplied targetPath
            let inst = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 1,
                    method: "app:installUpdate".into(),
                    params: json!({ "targetPath": "/tmp/evil-target" }),
                },
            )
            .await;
            assert!(!inst.ok);
            assert!(inst.error.as_deref().unwrap_or("").contains("disallowed"));

            // Agent 5: settings:set validates downloadDir strictly
            for bad_dir in [
                "",
                "relative/dir",
                "/etc/zenkai",
                "/tmp/../etc/evil",
                "/usr/local",
            ] {
                let r = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 2,
                        method: "settings:set".into(),
                        params: json!({ "downloadDir": bad_dir }),
                    },
                )
                .await;
                assert!(!r.ok, "expected downloadDir={bad_dir:?} to be rejected");
            }
            let valid_dl = dir.join("valid_downloads");
            let ok_dl = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 3,
                    method: "settings:set".into(),
                    params: json!({ "downloadDir": valid_dl.to_str().unwrap() }),
                },
            )
            .await;
            assert!(
                ok_dl.ok,
                "valid temp downloadDir rejected: {:?}",
                ok_dl.error
            );

            // Agent 5: app:openFile rejects executable extensions and +x scripts
            let sh_file = dir.join("payload.sh");
            std::fs::write(&sh_file, b"#!/bin/sh\necho hi\n").unwrap();
            let open_sh = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 4,
                    method: "app:openFile".into(),
                    params: json!({ "path": sh_file.to_str().unwrap() }),
                },
            )
            .await;
            assert!(!open_sh.ok);

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let exec_bin = dir.join("sneaky_bin");
                std::fs::write(&exec_bin, b"#!/bin/sh\n").unwrap();
                let mut perms = std::fs::metadata(&exec_bin).unwrap().permissions();
                perms.set_mode(0o755);
                std::fs::set_permissions(&exec_bin, perms).unwrap();
                let open_exec = dispatch_bridge(
                    Arc::clone(&state),
                    BridgeRequest {
                        id: 5,
                        method: "app:openFile".into(),
                        params: json!({ "path": exec_bin.to_str().unwrap() }),
                    },
                )
                .await;
                assert!(!open_exec.ok, "executable +x file must be blocked");
            }

            // Agent 4: player:seek clamps NaN / negative values safely
            let seek_nan = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 6,
                    method: "player:seek".into(),
                    params: json!({ "position": "nan" }),
                },
            )
            .await;
            assert!(seek_nan.ok);

            // Agent 4: gpu:getDiagnostics does not hardcode vaapi/auto when hwDecode=false
            let sw_set = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 7,
                    method: "settings:set".into(),
                    params: json!({ "hwDecode": false, "aiUpscale": false }),
                },
            )
            .await;
            assert!(sw_set.ok);
            assert!(!state.ai_upscale_enabled.load(Ordering::Acquire));
            let diag = dispatch_bridge(
                Arc::clone(&state),
                BridgeRequest {
                    id: 8,
                    method: "gpu:getDiagnostics".into(),
                    params: Value::Null,
                },
            )
            .await;
            assert!(diag.ok);
            assert_eq!(diag.result.unwrap()["activeDecoder"], json!("software"));
        });

        drop(state);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tmdb_response_shape_helpers_match_renderer_expectations() {
        let item = MovieItem {
            id: 42,
            media_type: "tv".into(),
            title: "Test Show".into(),
            poster: Some("https://image.tmdb.org/t/p/w500/poster.jpg".into()),
            backdrop: Some("https://image.tmdb.org/t/p/w1280/back.jpg".into()),
            year: Some("2024".into()),
            rating: Some(8.5),
            overview: "Desc".into(),
            genre_ids: vec![16],
        };
        let tmdb = movie_item_to_tmdb_json(&item);
        assert_eq!(tmdb["id"], 42);
        assert_eq!(tmdb["media_type"], "tv");
        assert_eq!(tmdb["name"], "Test Show");
        assert_eq!(tmdb["poster_path"], "/poster.jpg");
        assert_eq!(tmdb["backdrop_path"], "/back.jpg");
        assert_eq!(tmdb["first_air_date"], "2024-01-01");

        let details = MovieDetails {
            item,
            tagline: Some("Tag".into()),
            runtime: Some(24),
            status: Some("Ended".into()),
            certification: Some("TV-14".into()),
            genres: vec!["Animation".into()],
            seasons: vec![zenkai_api::MovieSeason {
                season_number: 1,
                name: "Season 1".into(),
                episode_count: 12,
            }],
            cast: vec![],
            similar: vec![],
            imdb_id: Some("tt1234567".into()),
        };
        let dj = movie_details_to_tmdb_json(&details);
        assert_eq!(dj["external_ids"]["imdb_id"], "tt1234567");
        assert_eq!(dj["seasons"][0]["season_number"], 1);
        assert_eq!(dj["genres"][0]["name"], "Animation");

        let eps = movie_episodes_to_tmdb_json(&[MovieEpisode {
            episode_number: 1,
            name: "Pilot".into(),
            overview: "First".into(),
            still: Some("https://image.tmdb.org/t/p/w500/still.jpg".into()),
            runtime: Some(24),
            air_date: Some("2024-01-01".into()),
        }]);
        assert_eq!(eps["episodes"][0]["episode_number"], 1);
        assert_eq!(eps["episodes"][0]["still_path"], "/still.jpg");
    }
}
