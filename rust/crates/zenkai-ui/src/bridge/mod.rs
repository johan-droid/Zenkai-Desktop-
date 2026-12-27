pub mod commands;
pub mod errors;
pub mod events;
pub mod validation;

#[cfg(test)]
mod tests;

use crate::platform::NotificationSink;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use zenkai_api::{
    check_github_release_for_channel, clear_tmdb_credentials, has_tmdb_credentials,
    resolve_anime_stream, set_tmdb_credentials,
};
use zenkai_core::{
    discord_rpc::{clear_presence, emit_presence},
    keyring_store, os_hooks,
    updater::{
        can_install_update_now, current_self_update_capability,
        download_and_verify_update_with_progress, fetch_url_bounded,
        verify_signed_manifest_with_keys, SignedReleaseManifest,
    },
    validate_open_path, DownloadRecord, Storage,
};
use zenkai_gpu::{
    probe_gpu, recommend_enhancement_policy, Anime4kPreset, GpuAdapterReport, GpuMetricsCollector,
    LiveGpuUpscaler, UpscaleKind,
};
use zenkai_media::downloader::{
    download_file_resumable_with_progress, download_hls_vod_with_progress,
};
use zenkai_media::mpv::MpvEngine;
use zenkai_media::MediaEngine;

use crate::app::updater_host::{
    install_verified_update_to_target, read_update_state_seq, update_trust_keyring,
    SignedUpdateInstallOutcome, APP_VERSION,
};
#[cfg(test)]
pub(crate) use crate::platform::parse_posix_df_avail_bytes;
use crate::platform::{
    configured_supabase_origin, fs_free_bytes, is_allowed_auth_storage_key, open_with_os_launcher,
    resolve_web_portal_url, OAuthAttemptManager,
};
use crate::runtime::{run_with_cancel_and_timeout, CancelOrTimeout, TaskSupervisor};
use commands::api_router::route_api_fetch;
use commands::{authorize_command, expect_object_or_null, IpcCommand};
pub use errors::{BridgeError, BridgeErrorCode};
pub use events::{BridgeEvent, EventBus};
use validation::{
    sanitize_debug_log_msg, validate_api_fetch_path, validate_download_dir, validate_download_id,
    validate_external_uri, validate_server_name,
};

#[derive(Debug, Clone, Deserialize)]
pub struct BridgeRequest {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
    #[serde(default, alias = "correlationId")]
    pub correlation_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BridgeResponse {
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(rename = "errorCode", skip_serializing_if = "Option::is_none")]
    pub error_code: Option<BridgeErrorCode>,
    #[serde(rename = "correlationId", skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
}

impl BridgeResponse {
    pub fn ok(id: u64, result: Value) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
            error_code: None,
            correlation_id: None,
        }
    }

    pub fn ok_with_correlation(id: u64, result: Value, correlation_id: Option<String>) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
            error_code: None,
            correlation_id,
        }
    }

    pub fn err(id: u64, msg: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(msg.into()),
            error_code: Some(BridgeErrorCode::Internal),
            correlation_id: None,
        }
    }

    pub fn from_bridge_err(id: u64, err: BridgeError, correlation_id: Option<String>) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(err.message),
            error_code: Some(err.code),
            correlation_id,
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
    let last_seq = read_update_state_seq(data_dir)?;
    let manifest = verify_signed_manifest_with_keys(
        &manifest_bytes,
        sig_text.trim(),
        &update_trust_keyring(),
        APP_VERSION,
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
    pub cached_primary_adapter: Mutex<Option<GpuAdapterReport>>,
    pub gpu_metrics: GpuMetricsCollector,
    pub notification_status: Mutex<crate::platform::NotificationStatus>,
    pub oauth: OAuthAttemptManager,
    pub auth_listener_ready: AtomicBool,
    pub request_timeout_ms: AtomicU64,
    pub player_generation: AtomicU64,
    pub download_cancels: Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
    pub mpv_playing: AtomicBool,
    pub html5_playing: AtomicBool,
    pub is_playing: Mutex<bool>,
    pub fullscreen: AtomicBool,
    pub updater: Mutex<UpdaterRuntimeState>,
    pub events: EventBus,
    pub supervisor: Arc<TaskSupervisor>,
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
        Self::new_with_data_dir_and_supervisor(data_dir_override, Arc::new(TaskSupervisor::new()))
    }

    pub fn new_with_data_dir_and_supervisor(
        data_dir_override: Option<PathBuf>,
        supervisor: Arc<TaskSupervisor>,
    ) -> anyhow::Result<Arc<Self>> {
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
        // Recover any downloads left in `active`/`queued` state after an abrupt termination.
        if let Ok(count) = storage.recover_interrupted_downloads() {
            if count > 0 {
                tracing::info!("Recovered {count} interrupted download(s) to paused state");
            }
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
            cached_primary_adapter: Mutex::new(None),
            gpu_metrics: GpuMetricsCollector::new(),
            notification_status: Mutex::new(
                crate::platform::NoopNotificationSink::default().capability(),
            ),
            oauth: OAuthAttemptManager::new(),
            auth_listener_ready: AtomicBool::new(false),
            request_timeout_ms: AtomicU64::new(60_000),
            player_generation: AtomicU64::new(0),
            download_cancels: Mutex::new(HashMap::new()),
            mpv_playing: AtomicBool::new(false),
            html5_playing: AtomicBool::new(false),
            is_playing: Mutex::new(false),
            fullscreen: AtomicBool::new(false),
            updater: Mutex::new(UpdaterRuntimeState::default()),
            events: EventBus::new(),
            supervisor,
            data_dir,
        }))
    }

    #[cfg(test)]
    pub fn new_in_memory() -> anyhow::Result<Arc<Self>> {
        Self::new_in_memory_with_supervisor(Arc::new(TaskSupervisor::new()))
    }

    pub fn new_in_memory_with_supervisor(
        supervisor: Arc<TaskSupervisor>,
    ) -> anyhow::Result<Arc<Self>> {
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
            cached_primary_adapter: Mutex::new(None),
            gpu_metrics: GpuMetricsCollector::new(),
            notification_status: Mutex::new(
                crate::platform::NoopNotificationSink::default().capability(),
            ),
            oauth: OAuthAttemptManager::new(),
            auth_listener_ready: AtomicBool::new(false),
            request_timeout_ms: AtomicU64::new(60_000),
            player_generation: AtomicU64::new(0),
            download_cancels: Mutex::new(HashMap::new()),
            mpv_playing: AtomicBool::new(false),
            html5_playing: AtomicBool::new(false),
            is_playing: Mutex::new(false),
            fullscreen: AtomicBool::new(false),
            updater: Mutex::new(UpdaterRuntimeState::default()),
            events: EventBus::new(),
            supervisor,
            data_dir: std::env::temp_dir().join("zenkai_bridge_test"),
        }))
    }

    pub fn set_notification_status(&self, status: crate::platform::NotificationStatus) {
        if let Ok(mut guard) = self.notification_status.lock() {
            *guard = status;
        }
    }

    pub fn set_request_timeout(&self, timeout: std::time::Duration) {
        self.request_timeout_ms
            .store(timeout.as_millis().max(1) as u64, Ordering::Release);
    }

    pub fn request_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.request_timeout_ms.load(Ordering::Acquire).max(1))
    }

    pub fn set_event_sender(&self, tx: tokio::sync::mpsc::UnboundedSender<(String, Value)>) {
        self.events.set_sender(tx);
    }

    pub fn emit_ui_event(&self, name: &str, payload: Value) {
        self.events.emit_raw(name, payload);
    }

    pub fn emit_event(&self, event: BridgeEvent) {
        self.events.emit(event);
    }

    /// Updates native `libmpv` playback state and recomputes the aggregate
    /// `is_playing` flag inside the same mutex critical section so concurrent
    /// updates from HTML5 and `libmpv` can never leave a stale overwrite.
    pub fn set_mpv_playing(&self, playing: bool) {
        if let Ok(mut p) = self.is_playing.lock() {
            self.mpv_playing.store(playing, Ordering::Release);
            *p = self.html5_playing.load(Ordering::Acquire) || playing;
        } else {
            self.mpv_playing.store(playing, Ordering::Release);
        }
    }

    /// Updates HTML5 `<video>` playback state and recomputes the aggregate
    /// `is_playing` flag inside the same mutex critical section.
    pub fn set_html5_playing(&self, playing: bool) {
        if let Ok(mut p) = self.is_playing.lock() {
            self.html5_playing.store(playing, Ordering::Release);
            *p = self.mpv_playing.load(Ordering::Acquire) || playing;
        } else {
            self.html5_playing.store(playing, Ordering::Release);
        }
    }

    /// Linearized read of `mpv_playing || html5_playing`.
    pub fn is_any_playback_active(&self) -> bool {
        if let Ok(p) = self.is_playing.lock() {
            *p
        } else {
            self.mpv_playing.load(Ordering::Acquire) || self.html5_playing.load(Ordering::Acquire)
        }
    }

    pub fn pause_active_mpv(&self) {
        if let Ok(mut guard) = self.mpv.lock() {
            if let Some(mpv) = guard.as_mut() {
                let _ = mpv.pause();
            }
        }
        self.set_mpv_playing(false);
    }

    /// Toggles pause/play on the active libmpv player.
    /// Returns `Some(true)` if now paused, `Some(false)` if now playing, or
    /// `None` when no libmpv instance is loaded (so callers can fall back to HTML5).
    pub fn toggle_active_mpv(&self) -> Option<bool> {
        let mut guard = self.mpv.lock().ok()?;
        let mpv = guard.as_mut()?;
        let paused = mpv.get_prop("pause").as_deref() == Some("yes");
        let now_paused = if paused {
            let _ = mpv.play();
            false
        } else {
            let _ = mpv.pause();
            true
        };
        drop(guard);
        self.set_mpv_playing(!now_paused);
        Some(now_paused)
    }

    /// Releases playback, GPU, and download resources cleanly during shutdown.
    pub fn begin_shutdown(&self) {
        self.oauth.cancel();
        self.pause_active_mpv();
        self.set_html5_playing(false);
        if let Ok(mut guard) = self.mpv.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.pending_seek_after_load.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.upscaler.lock() {
            *guard = None;
        }
        if let Ok(mut cancels) = self.download_cancels.lock() {
            for (_, tx) in cancels.drain() {
                let _ = tx.send(true);
            }
        }
    }

    /// Rendered video frame shared by the JSON `player:renderFrame` bridge
    /// method and the binary `/__player-frame` custom-protocol endpoint.
    pub fn render_player_frame(&self, width: u32, height: u32) -> anyhow::Result<RenderedFrame> {
        let width = width.clamp(16, 3840);
        let height = height.clamp(16, 2160);
        let t_frame = std::time::Instant::now();
        let t_dec = std::time::Instant::now();
        let (rgba, frame_gen) = {
            let mut guard = lock_or_err(&self.mpv, "mpv")?;
            let gen = self.player_generation.load(Ordering::Acquire);
            let mpv = guard
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("player not loaded"))?;
            mpv.poll_events(0.01);
            (mpv.render_rgba_frame(width, height)?, gen)
        };
        let decode_ms = t_dec.elapsed().as_secs_f64() * 1000.0;
        let gpu_pref = self
            .gpu_preference
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "auto".into());
        let ai_enabled = self.ai_upscale_enabled.load(Ordering::Acquire);
        let cached_adapter = self
            .cached_primary_adapter
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let policy = recommend_enhancement_policy(
            cached_adapter.as_ref(),
            width,
            height,
            ai_enabled,
            &gpu_pref,
            false,
        );
        // Apply adaptive bypass / CPU fallback policy before touching the GPU device.
        // Only fall through to live GPU upscaling when no cached adapter contradicts it
        // (preserving lazy init on first frame before gpu:getDiagnostics has run).
        if !ai_enabled || (cached_adapter.is_some() && !policy.upscale_enabled) {
            self.gpu_metrics.record_bypass(
                decode_ms,
                t_frame.elapsed().as_secs_f64() * 1000.0,
                ai_enabled && !policy.upscale_enabled,
            );
            return Ok(RenderedFrame {
                width,
                height,
                upscaled: false,
                gpu_ms: None,
                rgba,
            });
        }
        let target_preset = policy.recommended_preset.unwrap_or(Anime4kPreset::Fast);
        let mut up_guard = lock_or_err(&self.upscaler, "upscaler")?;
        if up_guard.is_none() {
            let in_backoff = self
                .gpu_init_failed_until
                .lock()
                .ok()
                .and_then(|g| *g)
                .is_some_and(|until| std::time::Instant::now() < until);
            if !in_backoff {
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
                if let Ok((out_rgba, ow, oh, timings)) =
                    upscaler.process_rgba(UpscaleKind::Anime4k(target_preset), &rgba, width, height)
                {
                    self.gpu_metrics.record_upscaled_frame(
                        target_preset,
                        decode_ms,
                        timings.upload_ms,
                        timings.shader_ms,
                        timings.readback_ms,
                        t_frame.elapsed().as_secs_f64() * 1000.0,
                    );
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
        self.gpu_metrics
            .record_bypass(decode_ms, t_frame.elapsed().as_secs_f64() * 1000.0, false);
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
        self.set_mpv_playing(loaded && !paused && !ended);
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

fn sanitize_download_basename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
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

    let supervisor = Arc::clone(&state.supervisor);
    supervisor.spawn_tracked(async move {
        let dir_res = std::fs::create_dir_all(&dl_dir);
        let safe_name = sanitize_download_basename(&name);
        let out_path = dl_dir.join(format!("{safe_name}_ep{ep}.mp4"));
        let res: anyhow::Result<u64> = match dir_res {
            Err(e) => Err(anyhow::anyhow!("Cannot create download directory: {e}")),
            Ok(()) => {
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
                                    let _ = st.update_download_progress(&id_prog, b, 0, sd, stot);
                                }
                                st_prog.emit_event(BridgeEvent::DownloadsProgress {
                                    id: id_prog.clone(),
                                    status: "active".into(),
                                    bytes: b,
                                    total: 0,
                                    segments_done: sd,
                                    segments_total: stot,
                                    error: None,
                                });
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
                                    let _ = st.update_download_progress(&id_prog, b, tot, 0, 0);
                                }
                                st_prog.emit_event(BridgeEvent::DownloadsProgress {
                                    id: id_prog.clone(),
                                    status: "active".into(),
                                    bytes: b,
                                    total: tot,
                                    segments_done: 0,
                                    segments_total: 0,
                                    error: None,
                                });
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
        if let Ok(Some(mut rec)) = st.get_download(&dl_id) {
            match res {
                Ok(bytes) => {
                    rec.status = "done".into();
                    rec.bytes = bytes;
                    rec.total = bytes;
                    rec.output_path = Some(out_path.to_string_lossy().to_string());
                    rec.error = None;
                }
                Err(e) => {
                    let msg = zenkai_core::security::redact_secrets(&e.to_string());
                    if msg.to_ascii_lowercase().contains("cancelled") {
                        rec.status = "paused".into();
                    } else {
                        rec.status = "error".into();
                        rec.error = Some(msg);
                    }
                }
            }
            let _ = st.upsert_download(&rec);
            state.emit_event(BridgeEvent::DownloadsProgress {
                id: rec.id,
                status: rec.status,
                bytes: rec.bytes,
                total: rec.total,
                segments_done: rec.segments_done,
                segments_total: rec.segments_total,
                error: rec.error,
            });
        }
    });
}

fn ensure_mpv(guard: &mut Option<MpvEngine>, hw_decode: bool) -> anyhow::Result<&mut MpvEngine> {
    if guard.is_none() {
        *guard = Some(MpvEngine::open(hw_decode)?);
    }
    Ok(guard.as_mut().expect("mpv initialized"))
}

fn format_settings_json(state: &BridgeState, s: &zenkai_core::AppSettings) -> Value {
    let dl_dir = if s.download_dir.trim().is_empty() {
        state
            .data_dir
            .join("downloads")
            .to_string_lossy()
            .to_string()
    } else {
        s.download_dir.clone()
    };
    json!({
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
        "updateServerUrl": s.update_server_url.clone().unwrap_or_else(|| "https://update.zenkai.cfd".into()),
        "tmdbConfigured": has_tmdb_credentials(),
    })
}

/// Primary IPC entrypoint assuming a verified trusted WebView origin.
pub async fn dispatch_bridge(state: Arc<BridgeState>, req: BridgeRequest) -> BridgeResponse {
    dispatch_bridge_with_origin(state, req, true).await
}

/// Authorization-aware IPC entrypoint enforcing origin checks, typed command
/// parsing, parameter-shape validation, request cancellation tracking, and
/// structured error classification.
pub async fn dispatch_bridge_with_origin(
    state: Arc<BridgeState>,
    req: BridgeRequest,
    trusted_origin: bool,
) -> BridgeResponse {
    let id = req.id;
    let correlation_id = req.correlation_id.clone();

    let Some(cmd) = IpcCommand::from_method(&req.method) else {
        return BridgeResponse::from_bridge_err(
            id,
            BridgeError::unknown_method(&req.method),
            correlation_id,
        );
    };
    if !authorize_command(&cmd, trusted_origin) {
        tracing::warn!(
            method = cmd.canonical_name(),
            "Rejected IPC request from untrusted origin"
        );
        return BridgeResponse::from_bridge_err(
            id,
            BridgeError::unauthorized(format!(
                "unauthorized IPC sender for {}",
                cmd.canonical_name()
            )),
            correlation_id,
        );
    }
    if let Err(e) = expect_object_or_null(&req.params, &cmd) {
        return BridgeResponse::from_bridge_err(
            id,
            BridgeError::invalid_params(e.to_string()),
            correlation_id,
        );
    }

    let supervisor = Arc::clone(&state.supervisor);
    let can_cancel = !matches!(cmd, IpcCommand::IpcCancel | IpcCommand::UpdaterInstall);
    let timeout = state.request_timeout();
    let result = if can_cancel {
        let (handle_id, cancel_rx) = supervisor.register_request_handle(id);
        let outcome = run_with_cancel_and_timeout(
            dispatch_typed(state, cmd, &req.params),
            cancel_rx,
            timeout,
        )
        .await;
        supervisor.finish_request_handle(handle_id);
        match outcome {
            Ok(inner) => inner,
            Err(CancelOrTimeout::Cancelled) => {
                return BridgeResponse::from_bridge_err(
                    id,
                    BridgeError::cancelled("request cancelled"),
                    correlation_id,
                );
            }
            Err(CancelOrTimeout::Timeout) => {
                return BridgeResponse::from_bridge_err(
                    id,
                    BridgeError::timeout("request timed out"),
                    correlation_id,
                );
            }
        }
    } else {
        dispatch_typed(state, cmd, &req.params).await
    };

    match result {
        Ok(val) => BridgeResponse::ok_with_correlation(id, val, correlation_id),
        Err(e) => BridgeResponse::from_bridge_err(id, BridgeError::classify(e), correlation_id),
    }
}

async fn dispatch_typed(
    state: Arc<BridgeState>,
    cmd: IpcCommand,
    p: &Value,
) -> anyhow::Result<Value> {
    match cmd {
        IpcCommand::AppVersion => Ok(json!(APP_VERSION)),
        IpcCommand::DebugLog => {
            if let Some(msg) = p.get("msg").and_then(|v| v.as_str()) {
                let safe = sanitize_debug_log_msg(msg);
                tracing::warn!("[webview] {safe}");
            }
            Ok(Value::Null)
        }
        IpcCommand::IpcCancel => {
            let target_id = p
                .get("id")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| anyhow::anyhow!("missing request id"))?;
            let cancelled = state.supervisor.cancel_request(target_id);
            Ok(json!({ "cancelled": cancelled, "id": target_id }))
        }
        IpcCommand::WindowLoadWebPortal => {
            let url = resolve_web_portal_url();
            let safe = validate_external_uri(&url)?;
            open_with_os_launcher(&safe)?;
            Ok(json!({ "opened": true, "url": safe }))
        }
        IpcCommand::SettingsGet => {
            let st = lock_or_err(&state.storage, "storage")?;
            let s = st.load_settings()?;
            Ok(format_settings_json(&state, &s))
        }
        IpcCommand::SettingsSet => {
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
            if let Ok(mut guard) = state.mpv.lock() {
                if let Some(mpv) = guard.as_mut() {
                    let _ = mpv.set_subtitle_delay(s.subtitle_delay as f64 / 1000.0);
                }
            }
            Ok(format_settings_json(&state, &s))
        }
        IpcCommand::SettingsPickDownloadDir => {
            let picked = os_hooks::pick_folder_native().await;
            match picked {
                Some(path) => Ok(json!({ "canceled": false, "path": path })),
                None => Ok(json!({ "canceled": true })),
            }
        }
        IpcCommand::DownloadsList => {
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
        IpcCommand::DownloadsStorage => {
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
        IpcCommand::DownloadsRemove => {
            let raw_id = p
                .get("id")
                .or(p.as_str().map(|_| p))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let dl_id = validate_download_id(raw_id)?;
            if let Some(tx) =
                lock_or_err(&state.download_cancels, "download_cancels")?.remove(&dl_id)
            {
                let _ = tx.send(true);
            }
            let st = lock_or_err(&state.storage, "storage")?;
            st.remove_download(&dl_id)?;
            Ok(Value::Null)
        }
        IpcCommand::DownloadsPause => {
            let raw_id = p
                .get("id")
                .or(p.as_str().map(|_| p))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let dl_id = validate_download_id(raw_id)?;
            if let Some(tx) =
                lock_or_err(&state.download_cancels, "download_cancels")?.remove(&dl_id)
            {
                let _ = tx.send(true);
            }
            let st = lock_or_err(&state.storage, "storage")?;
            if let Some(mut item) = st.get_download(&dl_id)? {
                item.status = "paused".to_string();
                st.upsert_download(&item)?;
                state.emit_event(BridgeEvent::DownloadsProgress {
                    id: item.id,
                    status: item.status,
                    bytes: item.bytes,
                    total: item.total,
                    segments_done: item.segments_done,
                    segments_total: item.segments_total,
                    error: item.error,
                });
            }
            Ok(Value::Null)
        }
        IpcCommand::DownloadsResume | IpcCommand::DownloadsRetry => {
            let raw_id = p
                .get("id")
                .or(p.as_str().map(|_| p))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let dl_id = validate_download_id(raw_id)?;
            let (rec_opt, dl_dir) = {
                let st = lock_or_err(&state.storage, "storage")?;
                let s = st.load_settings()?;
                let base_dir = if s.download_dir.trim().is_empty() {
                    state.data_dir.join("downloads")
                } else {
                    PathBuf::from(&s.download_dir)
                };
                (st.get_download(&dl_id)?, base_dir)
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
        IpcCommand::DownloadsStart => {
            let raw_id = p.get("id").and_then(|v| v.as_str()).unwrap_or("dl");
            let dl_id = validate_download_id(raw_id)?;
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
            let raw_server = p
                .get("server")
                .and_then(|v| v.as_str())
                .unwrap_or("megaplay");
            let server = validate_server_name(raw_server)?;

            let dl_dir = {
                let st = lock_or_err(&state.storage, "storage")?;
                if let Some(existing) = st.get_download(&dl_id)? {
                    if existing.status == "active" || existing.status == "queued" {
                        anyhow::bail!("Duplicate download task prevented: {dl_id}");
                    }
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
        IpcCommand::DownloadsResolve => {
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
        IpcCommand::RpcSet => {
            let rpc_enabled = lock_or_err(&state.storage, "storage")?
                .load_settings()
                .map(|s| s.rpc_enabled)
                .unwrap_or(true);
            let title = p
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Zenkai Desktop");
            let details = p.get("details").and_then(|v| v.as_str());
            emit_presence(rpc_enabled, title, details);
            Ok(Value::Null)
        }
        IpcCommand::RpcClear => {
            clear_presence(true);
            Ok(Value::Null)
        }
        IpcCommand::UpdaterCheck => {
            let cap = current_self_update_capability();
            let channel = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| s.channel)
                    .unwrap_or_else(|_| "stable".into())
            };
            let current = APP_VERSION;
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
                        state.emit_event(BridgeEvent::UpdaterStatus(json!({
                            "status": "available",
                            "version": manifest.version,
                            "currentVersion": current,
                            "selfUpdateSupported": cap.supported,
                            "installKind": cap.install_kind,
                            "selfUpdateReason": cap.reason,
                            "manualUpgradeHint": cap.manual_upgrade_hint,
                        })));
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
                        state.emit_event(BridgeEvent::UpdaterStatus(json!({
                            "status": "error",
                            "error": e.to_string(),
                            "currentVersion": current,
                        })));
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
                                    state.emit_event(BridgeEvent::UpdaterStatus(json!({
                                        "status": "available",
                                        "version": manifest.version,
                                        "currentVersion": current,
                                        "notes": info.notes,
                                        "releaseUrl": info.release_url,
                                        "selfUpdateSupported": cap.supported,
                                        "installKind": cap.install_kind,
                                        "selfUpdateReason": cap.reason,
                                        "manualUpgradeHint": cap.manual_upgrade_hint,
                                    })));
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
                                    state.emit_event(BridgeEvent::UpdaterStatus(json!({
                                        "status": "error",
                                        "error": e.to_string(),
                                        "currentVersion": current,
                                    })));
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
                        state.emit_event(BridgeEvent::UpdaterStatus(json!({
                            "status": "available",
                            "version": info.available_version,
                            "currentVersion": current,
                            "notes": info.notes,
                            "releaseUrl": info.release_url,
                            "selfUpdateSupported": cap.supported,
                            "installKind": cap.install_kind,
                            "selfUpdateReason": cap.reason,
                            "manualUpgradeHint": cap.manual_upgrade_hint,
                        })));
                    } else {
                        state.emit_event(BridgeEvent::UpdaterStatus(
                            json!({ "status": "not-available", "currentVersion": current }),
                        ));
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
        IpcCommand::UpdaterStartDownload => {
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
                state.emit_event(BridgeEvent::UpdaterStatus(json!({
                    "status": "error",
                    "error": msg,
                    "currentVersion": APP_VERSION,
                })));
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
                        state.emit_event(BridgeEvent::UpdaterStatus(
                            json!({ "status": "error", "error": msg }),
                        ));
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
            state.emit_event(BridgeEvent::UpdaterStatus(json!({
                "status": "downloading",
                "version": manifest.version,
                "currentVersion": APP_VERSION,
                "progress": 0,
            })));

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
                            state_dl.emit_event(BridgeEvent::UpdaterStatus(json!({
                                "status": "downloading",
                                "version": ver_dl,
                                "currentVersion": APP_VERSION,
                                "progress": pct,
                            })));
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
                    state.emit_event(BridgeEvent::UpdaterStatus(json!({
                        "status": "downloaded",
                        "version": manifest.version,
                        "currentVersion": APP_VERSION,
                    })));
                    Ok(json!({ "success": true }))
                }
                Err(e) => {
                    let msg = e.to_string();
                    if let Ok(mut up) = state.updater.lock() {
                        up.download_state = "failed".into();
                        up.verification_state = "failed".into();
                        up.last_failure_reason = Some(msg.clone());
                    }
                    state.emit_event(BridgeEvent::UpdaterStatus(json!({
                        "status": "error",
                        "error": msg,
                        "currentVersion": APP_VERSION,
                    })));
                    Ok(json!({ "success": false, "message": msg }))
                }
            }
        }
        IpcCommand::UpdaterInstall => {
            let playing =
                state.is_any_playback_active() || *lock_or_err(&state.is_playing, "is_playing")?;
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

            match install_verified_update_to_target(
                &manifest,
                &staged_file,
                &state.data_dir,
                &target,
            ) {
                Ok(SignedUpdateInstallOutcome::Installed { version }) => {
                    let mut up = lock_or_err(&state.updater, "updater")?;
                    up.installation_state = "ready".into();
                    up.last_successful_update = Some(now_iso_unix());
                    up.last_failure_reason = None;
                    state.emit_event(BridgeEvent::UpdaterStatus(json!({
                        "status": "restarting",
                        "version": version,
                        "currentVersion": version,
                    })));
                    state.emit_event(BridgeEvent::InternalRestartApp {
                        exe: target.to_string_lossy().to_string(),
                    });
                    Ok(json!({ "installed": true, "version": version, "restarting": true }))
                }
                Ok(SignedUpdateInstallOutcome::RolledBack { version }) => {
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
        IpcCommand::UpdaterDiagnostics => {
            let cap = current_self_update_capability();
            let channel = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| s.channel)
                    .unwrap_or_else(|_| "stable".into())
            };
            let up = lock_or_err(&state.updater, "updater")?;
            Ok(json!({
                "currentVersion": APP_VERSION,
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
        IpcCommand::SystemOpenFile => {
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
        IpcCommand::SystemOpenExternal => {
            let target = p
                .as_str()
                .or_else(|| p.get("url").and_then(|v| v.as_str()))
                .ok_or_else(|| anyhow::anyhow!("missing external url"))?;
            let safe = validate_external_uri(target)?;
            open_with_os_launcher(&safe)?;
            Ok(Value::Null)
        }
        IpcCommand::AuthBeginOAuth => {
            let redirect_uri = p.get("redirectUri").and_then(|v| v.as_str());
            let client_state = p.get("state").and_then(|v| v.as_str());
            let timeout_secs = p.get("timeoutSecs").and_then(|v| v.as_u64());
            let info = state
                .oauth
                .begin(redirect_uri, client_state, timeout_secs)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            serde_json::to_value(info).map_err(Into::into)
        }
        IpcCommand::AuthOpenAuthorizeUrl => {
            let raw_url = p
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing OAuth authorize url"))?;
            let allowed_origin = configured_supabase_origin();
            let safe = state
                .oauth
                .validate_authorize_url(raw_url, &allowed_origin)
                .map_err(|e| anyhow::anyhow!("disallowed OAuth URL: {e}"))?;
            open_with_os_launcher(&safe)?;
            Ok(json!({ "opened": true }))
        }
        IpcCommand::AuthCancelOAuth => {
            state.oauth.cancel();
            Ok(json!({ "cancelled": true }))
        }
        IpcCommand::AuthDrainCallbacks => {
            state.auth_listener_ready.store(true, Ordering::Release);
            let callbacks = state.oauth.drain_buffered_callbacks();
            Ok(json!({ "callbacks": callbacks }))
        }
        IpcCommand::AuthStorageGet => {
            let key = p
                .get("key")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing auth storage key"))?;
            if !is_allowed_auth_storage_key(key) {
                anyhow::bail!("disallowed auth storage key");
            }
            match keyring_store::load_secret(key) {
                Ok(value) => Ok(json!({ "available": true, "value": value })),
                Err(_) => Ok(json!({ "available": false, "value": Value::Null })),
            }
        }
        IpcCommand::AuthStorageSet => {
            let key = p
                .get("key")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing auth storage key"))?;
            let value = p
                .get("value")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing auth storage value"))?;
            if !is_allowed_auth_storage_key(key) {
                anyhow::bail!("disallowed auth storage key");
            }
            if value.len() > 65_536 {
                anyhow::bail!("invalid auth storage value size");
            }
            match keyring_store::store_secret(key, value) {
                Ok(()) => Ok(json!({ "available": true, "stored": true })),
                Err(_) => Ok(json!({ "available": false, "stored": false })),
            }
        }
        IpcCommand::AuthStorageRemove => {
            let key = p
                .get("key")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing auth storage key"))?;
            if !is_allowed_auth_storage_key(key) {
                anyhow::bail!("disallowed auth storage key");
            }
            match keyring_store::delete_secret(key) {
                Ok(()) => Ok(json!({ "available": true, "removed": true })),
                Err(_) => Ok(json!({ "available": false, "removed": false })),
            }
        }
        IpcCommand::GpuGetDiagnostics => {
            let adapters = probe_gpu().await.unwrap_or_default();
            if let Ok(mut cached) = state.cached_primary_adapter.lock() {
                *cached = adapters.first().cloned();
            }
            let (hw, pref, ai_enabled) = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| (s.hw_decode, s.gpu_preference, s.ai_upscale))
                    .unwrap_or((true, "auto".into(), false))
            };
            let enhancement_policy =
                recommend_enhancement_policy(adapters.first(), 1280, 720, ai_enabled, &pref, false);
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
            let active_notif = state
                .notification_status
                .lock()
                .map(|s| s.clone())
                .unwrap_or_else(|_| crate::platform::NoopNotificationSink::default().capability());
            let mut native_caps = os_hooks::detect_native_platform_capabilities();
            // Reflect the active runtime NotificationSink, not static emitter presence.
            native_caps.notifications_implemented = active_notif.supported;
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
                "enhancementPolicy": enhancement_policy,
                "pipelineMetrics": state.gpu_metrics.snapshot(),
                "notificationStatus": active_notif,
                "nativePlatformCapabilities": native_caps,
                "details": details,
            }))
        }
        IpcCommand::TmdbStatus => Ok(json!({ "configured": has_tmdb_credentials() })),
        IpcCommand::TmdbSetCredentials => {
            let val = p
                .get("credential")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("empty TMDB credential"))?;
            let is_bearer = val.contains('.') || val.len() > 40;
            let persisted = if is_bearer {
                let _ = keyring_store::delete_secret("tmdb_api_key");
                let ok = keyring_store::store_secret("tmdb_bearer_token", val).is_ok();
                set_tmdb_credentials(None, Some(val));
                ok
            } else {
                let _ = keyring_store::delete_secret("tmdb_bearer_token");
                let ok = keyring_store::store_secret("tmdb_api_key", val).is_ok();
                set_tmdb_credentials(Some(val), None);
                ok
            };
            Ok(json!({ "configured": has_tmdb_credentials(), "persisted": persisted }))
        }
        IpcCommand::TmdbClearCredentials => {
            let _ = keyring_store::delete_secret("tmdb_api_key");
            let _ = keyring_store::delete_secret("tmdb_bearer_token");
            clear_tmdb_credentials();
            Ok(json!({ "configured": has_tmdb_credentials() }))
        }
        IpcCommand::PlayerLoad => {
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
            let (hw, sub_delay_ms) = {
                let st = lock_or_err(&state.storage, "storage")?;
                st.load_settings()
                    .map(|s| (s.hw_decode, s.subtitle_delay))
                    .unwrap_or((true, 0))
            };
            let mut guard = lock_or_err(&state.mpv, "mpv")?;
            let mpv = ensure_mpv(&mut guard, hw)?;
            let _ = mpv.set_subtitle_delay(sub_delay_ms as f64 / 1000.0);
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
        IpcCommand::PlayerPlay => {
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.play()?;
            }
            state.set_mpv_playing(true);
            Ok(Value::Null)
        }
        IpcCommand::PlayerPause => {
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.pause()?;
            }
            state.set_mpv_playing(false);
            Ok(Value::Null)
        }
        IpcCommand::PlayerClose => {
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
            state.set_mpv_playing(false);
            Ok(Value::Null)
        }
        IpcCommand::PlaybackState => {
            let playing = p
                .get("isPlaying")
                .and_then(|v| v.as_bool())
                .ok_or_else(|| anyhow::anyhow!("missing boolean isPlaying"))?;
            state.set_html5_playing(playing);
            Ok(json!({ "isPlaying": state.is_any_playback_active() }))
        }
        IpcCommand::PlayerSetUpscale => {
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
        IpcCommand::PlayerRenderFrame => {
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
        IpcCommand::PlayerSeek => {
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
        IpcCommand::PlayerSetMuted => {
            let muted = p.get("muted").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.set_mute(muted)?;
            }
            Ok(Value::Null)
        }
        IpcCommand::PlayerSetVolume => {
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
        IpcCommand::PlayerSetFullscreen => {
            let fs = p
                .get("fullscreen")
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| !state.fullscreen.load(Ordering::Relaxed));
            state.fullscreen.store(fs, Ordering::Relaxed);
            state.emit_event(BridgeEvent::InternalSetFullscreen { fullscreen: fs });
            Ok(json!({ "fullscreen": fs }))
        }
        IpcCommand::PlayerSetSpeed => {
            let speed = p.get("speed").and_then(|v| v.as_f64()).unwrap_or(1.0);
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.set_speed(speed)?;
            }
            Ok(Value::Null)
        }
        IpcCommand::PlayerAddSubtitle => {
            let url = p
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing subtitle url"))?;
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                mpv.add_external_subtitle(url)?;
            }
            Ok(Value::Null)
        }
        IpcCommand::PlayerSelectTrack => {
            let kind = p.get("kind").and_then(|v| v.as_str()).unwrap_or("sub");
            let pref = p.get("pref").and_then(|v| v.as_str()).unwrap_or("Off");
            if let Some(mpv) = lock_or_err(&state.mpv, "mpv")?.as_mut() {
                let picked = mpv.select_compatible_track_preference(kind, pref);
                return Ok(json!({ "selected": picked }));
            }
            Ok(json!({ "selected": pref }))
        }
        IpcCommand::PlayerState => {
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
        IpcCommand::ApiFetch => {
            let path = p
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow::anyhow!("missing api path"))?;
            let safe_path = validate_api_fetch_path(path)?;
            if let Some(method) = p.get("method").and_then(|v| v.as_str()) {
                let upper = method.to_ascii_uppercase();
                if !matches!(upper.as_str(), "GET" | "HEAD") {
                    anyhow::bail!("disallowed api method: {method} (Rust bridge currently supports GET/HEAD read routes only)");
                }
            }
            route_api_fetch(&safe_path).await
        }
    }
}
