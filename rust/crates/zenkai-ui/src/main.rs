mod novel;
mod theme;

use anyhow::Context;
use iced::keyboard::{self, key::Named, Key};
use iced::time;
use iced::widget::{
    button, column, container, image, pick_list, progress_bar, row, scrollable, slider, text,
    text_input, toggler,
};
use iced::{window, Element, Length, Size, Subscription, Task, Theme};
use novel::{load_local_novel, LoadedNovel};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::watch;
use zenkai_api::{
    check_github_latest_release, create_community_post, fetch_airing_schedule,
    fetch_anilist_catalog_paged, fetch_anilist_movies, fetch_anilist_viewer,
    fetch_community_posts_paged, fetch_image_bytes, fetch_mangadex_chapter_pages,
    fetch_mangadex_chapters, fetch_media_details, load_bundled_home_snapshot,
    save_anilist_list_entry, search_anilist, supabase_sign_in_password, AiringEntry, AnimeSummary,
    AuthViewer, CommunityPost, MangaChapter, MediaDetails, MediaRelation,
};
use zenkai_core::keyring_store;
use zenkai_core::migration::import_electron_userdata_with_backup;
use zenkai_core::platform::{probe_platform_capabilities, PlatformCapabilities};
use zenkai_core::updater::{can_install_update_now, UpdateInfo};
use zenkai_core::{
    init_tracing, safe_join_within, sanitize_filename, validate_external_url, AppSettings,
    AscensionState, DownloadRecord, MangaProgress, NovelProgress, PlaybackProgress, Storage,
    WatchlistItem, WindowState,
};
use zenkai_gpu::{
    benchmark_anime4k_cnn_x2m, benchmark_sobel_2x_frames, probe_gpu,
    upscale_single_frame_cnn_x2m_profiled, upscale_single_frame_preset, Anime4kPreset,
    GpuAdapterReport, LiveGpuUpscaler, UpscaleKind,
};
use zenkai_media::downloader::{download_file_resumable, download_hls_vod};
use zenkai_media::mpv::MpvEngine;
use zenkai_media::{libmpv_available, MediaEngine, PlaybackState};

const APP_VERSION: &str = match option_env!("ZENKAI_BUILD_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => "1.1.1",
};

/// Primary update-trust anchor for THIS binary (Phase 8.4 strict policy).
///
/// A release build (debug assertions off) without the ceremony key
/// (`ZENKAI_UPDATE_PUBLIC_KEY_B64`) FAILS TO COMPILE. The development
/// fallback key can only anchor a build that is a debug build or explicitly
/// opted in via `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` at compile time, so a
/// dev/test key can never silently become a production trust anchor.
pub const UPDATE_TRUST_PRIMARY_KEY: &str = match option_env!("ZENKAI_UPDATE_PUBLIC_KEY_B64") {
    Some(k) if !k.is_empty() => k,
    _ => {
        if cfg!(debug_assertions) {
            // Debug builds are development artifacts by definition.
            zenkai_core::updater::DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64
        } else {
            // The dev-key opt-in must be an explicit `1` or `true`. Anything
            // else — including `0`, `false`, `no`, or an arbitrary non-empty
            // string — fails the build, so a loosely-set CI switch can never
            // silently enable the development fallback trust key.
            match option_env!("ZENKAI_UPDATE_ALLOW_DEV_KEY") {
                Some(v) if !v.is_empty() => match v.as_bytes() {
                    b"1" | b"true" => zenkai_core::updater::DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64,
                    _ => panic!(
                        "zenkai updater: no release signing key embedded. Set \
                         ZENKAI_UPDATE_PUBLIC_KEY_B64=<ceremony public key> for release builds, or \
                         ZENKAI_UPDATE_ALLOW_DEV_KEY=1 to accept the development fallback key."
                    ),
                },
                _ => panic!(
                    "zenkai updater: no release signing key embedded. Set \
                     ZENKAI_UPDATE_PUBLIC_KEY_B64=<ceremony public key> for release builds, or \
                     ZENKAI_UPDATE_ALLOW_DEV_KEY=1 to accept the development fallback key."
                ),
            }
        }
    }
};

/// Optional previous-generation key for rotation windows (compile-time).
const UPDATE_TRUST_PREVIOUS_KEY: Option<&str> =
    option_env!("ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64");

/// The trust keyring this binary verifies update manifests against.
fn update_trust_keyring() -> Vec<&'static str> {
    let mut keys = vec![UPDATE_TRUST_PRIMARY_KEY];
    if let Some(prev) = UPDATE_TRUST_PREVIOUS_KEY {
        if !prev.trim().is_empty() {
            keys.push(prev);
        }
    }
    keys
}

// ---------------------------------------------------------------------------
// Signed update flow (GUI + CLI share these primitives; the CLI path is
// exercised end-to-end by rust/scripts/updater_e2e.sh on real signed builds).
// ---------------------------------------------------------------------------

/// Upper bound for signed-manifest and detached-signature fetches (1 MiB is
/// generous; artifacts are fetched separately under [`MAX_UPDATE_BYTES`]).
const MAX_MANIFEST_FETCH_BYTES: usize = 1024 * 1024;

/// Anti-replay state file, shared by the CLI `--apply-update` flow and the GUI
/// updater so both flows consume from the same monotonic sequence space.
fn update_state_path(db_dir: &Path) -> PathBuf {
    db_dir.join("update-state.json")
}

/// Reads the last consumed anti-replay manifest sequence. Fail-closed: a
/// corrupt or unreadable state file is an ERROR (the caller aborts the update)
/// rather than silently resetting the sequence to 0, which would widen the
/// replay window after a crash mid-write.
fn read_update_state_seq(db_dir: &Path) -> anyhow::Result<u64> {
    let path = update_state_path(db_dir);
    match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str::<serde_json::Value>(&s)
            .ok()
            .and_then(|v| v.get("last_seq").and_then(|x| x.as_u64()))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "corrupt update state file {}; delete it only if no update was ever installed",
                    path.display()
                )
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(anyhow::Error::from(e).context(format!("reading {}", path.display()))),
    }
}

/// Persists the anti-replay sequence atomically (temp file + rename) so a
/// crash mid-write can never leave a truncated state file behind.
fn persist_update_state_seq(db_dir: &Path, seq: u64, version: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(db_dir)?;
    let path = update_state_path(db_dir);
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write as _;
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        serde_json::to_writer(
            &mut f,
            &serde_json::json!({ "last_seq": seq, "version": version }),
        )?;
        f.flush()?;
        f.get_ref().sync_all().ok();
    }
    std::fs::rename(&tmp, &path)
        .with_context(|| format!("atomically persisting {}", path.display()))
}

/// Default application data directory (parent of the SQLite database path).
fn app_data_dir() -> PathBuf {
    Storage::default_db_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// UI state machine for the signed update flow on the Updates route.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SignedUpdateUiState {
    Idle,
    Checking,
    /// A manifest verified against the embedded trust keyring is available.
    Offered {
        version: String,
    },
    /// Installation deferred (e.g. active media playback).
    Deferred {
        reason: String,
    },
    Downloading,
    Installing,
    /// Installed and health-checked; takes effect on restart.
    Updated {
        version: String,
    },
    /// Health check failed; the previous version was restored automatically.
    RolledBack {
        version: String,
        error: String,
    },
    Failed {
        error: String,
    },
}

/// Terminal result of a verified install attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SignedUpdateInstallOutcome {
    Installed { version: String },
    RolledBack { version: String },
}

/// Fetches `latest-manifest.json` + `latest-manifest.sig` from the configured
/// update server over SSRF-safe HTTP and verifies the detached Ed25519
/// signature, platform/arch, expiry, anti-downgrade and anti-replay policy
/// against this binary's embedded trust keyring.
async fn fetch_signed_update_manifest(
    base_url: &str,
    current_version: &str,
    last_seq: u64,
) -> anyhow::Result<zenkai_core::updater::SignedReleaseManifest> {
    use zenkai_core::updater::verify_signed_manifest_with_keys;
    let base = base_url.trim().trim_end_matches('/');
    let manifest_bytes = zenkai_core::updater::fetch_url_bounded(
        &format!("{base}/latest-manifest.json"),
        MAX_MANIFEST_FETCH_BYTES,
    )
    .await?;
    let sig_bytes = zenkai_core::updater::fetch_url_bounded(
        &format!("{base}/latest-manifest.sig"),
        MAX_MANIFEST_FETCH_BYTES,
    )
    .await?;
    let sig_b64 = String::from_utf8(sig_bytes).context("update signature is not valid UTF-8")?;
    verify_signed_manifest_with_keys(
        &manifest_bytes,
        sig_b64.trim(),
        &update_trust_keyring(),
        current_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs() as i64,
        last_seq,
    )
}

/// Installs an ALREADY-VERIFIED manifest (signature/platform/expiry/replay
/// checks done by the caller): verifies the artifact digest, activates the
/// update, runs the `--self-check` health check and rolls back automatically
/// on failure. The anti-replay sequence is persisted only after a healthy
/// activation. Shared verbatim by the CLI `--apply-update` flow.
fn install_verified_update_to_target(
    manifest: &zenkai_core::updater::SignedReleaseManifest,
    staged_file: &Path,
    db_dir: &Path,
    target: &Path,
) -> anyhow::Result<SignedUpdateInstallOutcome> {
    use zenkai_core::updater::{run_staged_update_with_health_check, verify_staged_binary_sha256};
    verify_staged_binary_sha256(staged_file, &manifest.sha256)?;

    let health_db = db_dir.to_path_buf();
    let health_check = move |active: &Path| -> bool {
        std::process::Command::new(active)
            .arg("--self-check")
            .arg("--data-dir")
            .arg(&health_db)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    let healthy =
        run_staged_update_with_health_check(staged_file, target, &manifest.version, health_check)?;
    if !healthy {
        return Ok(SignedUpdateInstallOutcome::RolledBack {
            version: manifest.version.clone(),
        });
    }
    persist_update_state_seq(db_dir, manifest.manifest_seq, &manifest.version)?;
    Ok(SignedUpdateInstallOutcome::Installed {
        version: manifest.version.clone(),
    })
}

fn install_verified_update(
    manifest: &zenkai_core::updater::SignedReleaseManifest,
    staged_file: &Path,
    db_dir: &Path,
) -> anyhow::Result<SignedUpdateInstallOutcome> {
    let target = std::env::current_exe()?;
    install_verified_update_to_target(manifest, staged_file, db_dir, &target)
}

/// GUI install flow, part 1: download the artifact from the signed manifest's
/// URL and verify its digest (atomic `.part` → rename inside).
async fn download_signed_update_asset(
    manifest: zenkai_core::updater::SignedReleaseManifest,
) -> anyhow::Result<(zenkai_core::updater::SignedReleaseManifest, PathBuf)> {
    let staged = std::env::temp_dir().join(format!(
        "zenkai-signed-update-{}.bin",
        manifest.version.replace(['/', '\\'], "_")
    ));
    zenkai_core::updater::download_and_verify_update(
        &manifest.asset_url,
        &staged,
        Some(&manifest.sha256),
        None,
    )
    .await?;
    Ok((manifest, staged))
}

/// GUI install flow, part 2: install the downloaded artifact. Runs on the
/// async runtime; the install itself is blocking file/process work wrapped in
/// `tokio::task::spawn_blocking` so the UI thread is never stalled.
async fn install_downloaded_signed_update(
    manifest: zenkai_core::updater::SignedReleaseManifest,
    staged: PathBuf,
    db_dir: PathBuf,
) -> anyhow::Result<SignedUpdateInstallOutcome> {
    tokio::task::spawn_blocking(move || install_verified_update(&manifest, &staged, &db_dir))
        .await
        .map_err(|e| anyhow::anyhow!("install task panicked: {e}"))?
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Discover,
    Schedule,
    Watchlist,
    Details,
    MangaReader,
    NovelReader,
    Player,
    Downloads,
    Community,
    Ascension,
    Diagnostics,
    Updates,
    Settings,
}

/// Scale `(w, h)` down to fit 1920×1080 preserving aspect ratio; even dims.
fn cap_render_size((w, h): (u32, u32)) -> (u32, u32) {
    const MAX_W: u32 = 1920;
    const MAX_H: u32 = 1080;
    if w == 0 || h == 0 {
        return (640, 360);
    }
    let scale = (MAX_W as f64 / w as f64)
        .min(MAX_H as f64 / h as f64)
        .min(1.0);
    let w2 = (((w as f64 * scale) as u32) & !1).max(2);
    let h2 = (((h as f64 * scale) as u32) & !1).max(2);
    (w2, h2)
}

#[derive(Debug, Clone)]
enum Message {
    Navigate(Route),
    SearchChanged(String),
    SubmitSearch,
    SwitchCatalogKind(&'static str),
    DiscoverSortChanged(String),
    DiscoverPage(i32),
    SelectAnime(AnimeSummary),
    SelectEpisode(u32),
    ToggleWatchlist(AnimeSummary),
    UpdateWatchlistStatus(u64, String, String),
    WatchlistSynced(Result<String, String>),
    RemoveWatchlist(u64, String),
    DismissWelcome,
    ToggleTheme,
    ToggleHwDecode(bool),
    ToggleAiUpscale(bool),
    UpscaleModeChanged(String),
    GpuPrefChanged(String),
    ChannelChanged(String),
    DownloadDirChanged(String),
    ApplyDownloadDir,
    ImportElectronData,
    LaunchIsolatedWebFallback,
    MediaUrlChanged(String),
    LoadMediaUrl,
    LoadSampleClip,
    TogglePlayPause,
    ToggleMute,
    SeekChanged(f32),
    VolumeChanged(f32),
    SpeedChanged(String),
    AudioTrackChanged(String),
    SubTrackChanged(String),
    ExtSubInputChanged(String),
    LoadExtSub,
    SubDelayChanged(f64),
    ToggleUpscaleOverride(bool),
    ToggleFullscreen,
    PlayerTick,
    LoadMangaChapters(String),
    MangaChaptersLoaded(u64, Result<Vec<MangaChapter>, String>),
    DownloadUrlChanged(String),
    StartDownload(String, String),
    CancelDownload(String),
    RetryDownload(String),
    DownloadFinished(String, Result<(u64, String), String>),
    RemoveDownload(String),
    LoadDiscover,
    DiscoverLoaded(u64, Result<Vec<AnimeSummary>, String>),
    CoverImageLoaded(String, Option<Vec<u8>>),
    DetailsLoaded(u64, Result<MediaDetails, String>),
    OpenMangaChapter(MangaChapter),
    PrevMangaChapter,
    NextMangaChapter,
    MangaPagesLoaded(u64, Result<Vec<String>, String>),
    MangaPageImageLoaded(usize, Result<Vec<u8>, String>),
    RetryMangaPage,
    ToggleMangaFit,
    ToggleMangaDark,
    PrevMangaPage,
    NextMangaPage,
    RefreshCommunity(String),
    CommunityPage(i32),
    CommunityLoaded(u64, Result<Vec<CommunityPost>, String>),
    CommunityPostTitleChanged(String),
    CommunityPostBodyChanged(String),
    SubmitCommunityPost,
    CommunityPostSubmitted(Result<(), String>),
    AnilistTokenInputChanged(String),
    ConnectAnilistToken,
    AnilistViewerLoaded(Result<(AuthViewer, String), String>),
    SignOutAuth,
    SupabaseEmailChanged(String),
    SupabasePasswordChanged(String),
    SignInSupabase,
    SupabaseSignedIn(Result<(String, String), String>),
    SignOutSupabase,
    ScheduleLoaded(Result<Vec<AiringEntry>, String>),
    GpuLoaded(Result<Vec<GpuAdapterReport>, String>),
    CheckUpdates,
    UpdatesLoaded(Result<UpdateInfo, String>),
    /// Signed-update flow (Phase 8.5 GUI updater).
    CheckSignedUpdate,
    SignedUpdateChecked(Result<zenkai_core::updater::SignedReleaseManifest, String>),
    InstallSignedUpdate,
    SignedUpdateDownloaded(Result<(zenkai_core::updater::SignedReleaseManifest, PathBuf), String>),
    SignedUpdateInstallFinished(Result<SignedUpdateInstallOutcome, String>),
    DismissStorageNotice,
    WindowResized(Size),
    KeyPressed(Key),
    AccentPresetChanged(String),
    ToggleAnimeOnlyMode(bool),
    ToggleAutoNext(bool),
    ResumePlayback(u64, u32),
    ClearPlaybackProgress(u64, u32),
    ClearMangaProgress(u64, String),
    ClearNovelProgress(String),
    OpenRelatedMedia(MediaRelation),
    StepEpisode(i32),
    ToggleMiniPlayer,
    SeekRelative(f32),
    MangaReadingModeChanged(String),
    ToggleMangaDirection,
    MangaZoomDelta(i16),
    NovelPathChanged(String),
    OpenLocalNovel,
    OpenNovelPath(String),
    NovelPrevChapter,
    NovelNextChapter,
    NovelSelectChapter(usize),
    ToggleNovelBookmark,
    NovelFontDelta(i16),
    NovelWidthDelta(i16),
    NovelLineSpacingChanged(String),
    NovelThemeChanged(String),
}

struct ZenkaiApp {
    storage: Storage,
    route: Route,
    catalog_kind: &'static str,
    discover_sort: String,
    discover_page: u32,
    discover_req_seq: u64,
    details_req_seq: u64,
    chapters_req_seq: u64,
    pages_req_seq: u64,
    community_req_seq: u64,
    search: String,
    settings: AppSettings,
    download_dir_input: String,
    window_state: WindowState,
    selected_anime: Option<AnimeSummary>,
    selected_episode: u32,
    loading: bool,
    error: Option<String>,
    items: Vec<AnimeSummary>,
    schedule: Vec<AiringEntry>,
    schedule_error: Option<String>,
    watchlist: Vec<WatchlistItem>,
    watchlist_sync_msg: Option<String>,
    downloads: Vec<DownloadRecord>,
    download_cancels: HashMap<String, watch::Sender<bool>>,
    gpus: Vec<GpuAdapterReport>,
    platform_caps: PlatformCapabilities,
    migration_status: Option<String>,
    fallback_status: Option<String>,
    update_info: Option<UpdateInfo>,
    update_error: Option<String>,
    checking_updates: bool,
    signed_update: SignedUpdateUiState,
    pending_signed_manifest: Option<zenkai_core::updater::SignedReleaseManifest>,
    mpv_ready: bool,
    mpv: Option<MpvEngine>,
    mpv_error: Option<String>,
    media_url: String,
    video_frame: Option<image::Handle>,
    playing: bool,
    muted: bool,
    speed: String,
    position_sec: f32,
    volume: f32,
    audio_track: String,
    sub_track: String,
    available_audio_tracks: Vec<String>,
    available_sub_tracks: Vec<String>,
    track_prefs_applied_for_load: bool,
    ext_sub_input: String,
    sub_delay_sec: f64,
    duration_sec: f32,
    buffering: bool,
    hwdec_active: String,
    fullscreen: bool,
    manga_chapters: Vec<MangaChapter>,
    manga_error: Option<String>,
    loading_chapters: bool,
    selected_details: Option<MediaDetails>,
    active_chapter: Option<MangaChapter>,
    manga_page_urls: Vec<String>,
    manga_page_idx: usize,
    manga_page_image: Option<image::Handle>,
    manga_reader_error: Option<String>,
    loading_manga_page: bool,
    manga_fit_width: bool,
    manga_reader_dark: bool,
    community_category: String,
    community_page: u32,
    community_posts: Vec<CommunityPost>,
    community_error: Option<String>,
    loading_community: bool,
    community_post_title: String,
    community_post_body: String,
    community_post_status: Option<String>,
    ascension: AscensionState,
    anilist_token_input: String,
    auth_viewer: Option<AuthViewer>,
    auth_status: Option<String>,
    supabase_email_input: String,
    supabase_password_input: String,
    supabase_user: Option<String>,
    supabase_status: Option<String>,
    gpu_upscaler: Option<LiveGpuUpscaler>,
    player_perf_note: String,
    ai_upscale_manual_override: bool,
    adaptive_upscale_fallback: Option<String>,
    download_url_input: String,
    download_status_msg: Option<String>,
    recent_playback: Vec<PlaybackProgress>,
    recent_manga: Vec<MangaProgress>,
    recent_novels: Vec<NovelProgress>,
    manga_page_cache: HashMap<usize, image::Handle>,
    mini_player: bool,
    auto_next_triggered_ep: Option<u32>,
    armed_for_eof: bool,
    last_saved_progress_sec: f32,
    novel_path_input: String,
    novel_doc: Option<LoadedNovel>,
    novel_chapter_idx: usize,
    novel_bookmarked: bool,
    novel_error: Option<String>,
    storage_notice: Option<String>,
    cover_images: HashMap<String, image::Handle>,
    cover_fetching: HashSet<String>,
}

impl ZenkaiApp {
    fn from_storage(storage: Storage, spawn_tasks: bool) -> (Self, Task<Message>) {
        let settings = storage.load_settings().unwrap_or_default();
        let window_state = storage.load_window_state().unwrap_or_default();
        let downloads = storage.list_downloads().unwrap_or_default();
        let watchlist = storage.list_watchlist().unwrap_or_default();
        let recent_playback = storage.list_recent_playback_progress(6).unwrap_or_default();
        let recent_manga = storage.list_recent_manga_progress(6).unwrap_or_default();
        let recent_novels = storage.list_novel_progress(6).unwrap_or_default();
        let ascension = storage.load_ascension().unwrap_or(AscensionState {
            xp: 0,
            level: 1,
            rank_name: "E-Rank".to_string(),
            episodes_watched: 0,
            chapters_read: 0,
        });
        let mpv_ready = libmpv_available();
        let platform_caps = probe_platform_capabilities();

        let download_dir_input = settings.download_dir.clone();
        let audio_track = settings.preferred_audio_track.clone();
        let sub_track = settings.preferred_sub_track.clone();
        let app = Self {
            storage,
            route: Route::Discover,
            catalog_kind: "ANIME",
            discover_sort: "TRENDING_DESC".to_string(),
            discover_page: 1,
            discover_req_seq: 1,
            details_req_seq: 1,
            chapters_req_seq: 1,
            pages_req_seq: 1,
            community_req_seq: 1,
            search: String::new(),
            settings,
            download_dir_input,
            window_state,
            selected_anime: None,
            selected_episode: 1,
            loading: spawn_tasks,
            error: None,
            items: Vec::new(),
            schedule: Vec::new(),
            schedule_error: None,
            watchlist,
            watchlist_sync_msg: None,
            downloads,
            download_cancels: HashMap::new(),
            gpus: Vec::new(),
            platform_caps,
            migration_status: None,
            fallback_status: None,
            update_info: None,
            update_error: None,
            checking_updates: false,
            signed_update: SignedUpdateUiState::Idle,
            pending_signed_manifest: None,
            mpv_ready,
            mpv: None,
            mpv_error: None,
            media_url: String::new(),
            video_frame: None,
            playing: false,
            muted: false,
            speed: "1.0x".to_string(),
            position_sec: 0.0,
            volume: 80.0,
            audio_track,
            sub_track,
            available_audio_tracks: Vec::new(),
            available_sub_tracks: vec!["Off".to_string()],
            track_prefs_applied_for_load: false,
            ext_sub_input: String::new(),
            sub_delay_sec: 0.0,
            duration_sec: 0.0,
            buffering: false,
            hwdec_active: "auto".to_string(),
            fullscreen: false,
            manga_chapters: Vec::new(),
            manga_error: None,
            loading_chapters: false,
            selected_details: None,
            active_chapter: None,
            manga_page_urls: Vec::new(),
            manga_page_idx: 0,
            manga_page_image: None,
            manga_reader_error: None,
            loading_manga_page: false,
            manga_fit_width: true,
            manga_reader_dark: true,
            community_category: "General".to_string(),
            community_page: 1,
            community_posts: Vec::new(),
            community_error: None,
            loading_community: false,
            community_post_title: String::new(),
            community_post_body: String::new(),
            community_post_status: None,
            ascension,
            anilist_token_input: String::new(),
            auth_viewer: None,
            auth_status: None,
            supabase_email_input: String::new(),
            supabase_password_input: String::new(),
            supabase_user: None,
            supabase_status: None,
            gpu_upscaler: None,
            player_perf_note: String::new(),
            ai_upscale_manual_override: false,
            adaptive_upscale_fallback: None,
            download_url_input: String::new(),
            download_status_msg: None,
            recent_playback,
            recent_manga,
            recent_novels,
            manga_page_cache: HashMap::new(),
            mini_player: false,
            auto_next_triggered_ep: None,
            armed_for_eof: false,
            last_saved_progress_sec: -10.0,
            novel_path_input: String::new(),
            novel_doc: None,
            novel_chapter_idx: 0,
            novel_bookmarked: false,
            novel_error: None,
            storage_notice: None,
            cover_images: HashMap::new(),
            cover_fetching: HashSet::new(),
        };

        if !spawn_tasks {
            return (app, Task::none());
        }

        let load_discover = Task::perform(
            async {
                match fetch_anilist_catalog_paged("ANIME", "TRENDING_DESC", 1, 18).await {
                    Ok(v) if !v.is_empty() => Ok(v),
                    Ok(_) | Err(_) => {
                        load_bundled_home_snapshot(Path::new("public/home-data.json"))
                            .map_err(|e| e.to_string())
                    }
                }
            },
            |r| Message::DiscoverLoaded(1, r),
        );
        let load_gpu = Task::perform(
            async { probe_gpu().await.map_err(|e| e.to_string()) },
            Message::GpuLoaded,
        );
        let load_schedule = Task::perform(
            async { fetch_airing_schedule(16).await.map_err(|e| e.to_string()) },
            Message::ScheduleLoaded,
        );
        let load_community = Task::perform(
            async {
                fetch_community_posts_paged(Some("General"), 1, 20)
                    .await
                    .map_err(|e| e.to_string())
            },
            |r| Message::CommunityLoaded(1, r),
        );
        (
            app,
            Task::batch([load_discover, load_gpu, load_schedule, load_community]),
        )
    }

    fn new() -> (Self, Task<Message>) {
        let mut notice: Option<String> = None;
        let storage = match Storage::open_file_with_recovery(&Storage::default_db_path()) {
            Ok((s, recovered)) => {
                if recovered {
                    notice = Some(
                        "Corrupt local SQLite database was quarantined to .db.corrupt.bak and reinitialized cleanly."
                            .into(),
                    );
                }
                s
            }
            Err(e) => {
                notice = Some(format!(
                    "On-disk SQLite storage unavailable ({e}); running in temporary in-memory mode."
                ));
                Storage::open_in_memory().expect("in-memory sqlite")
            }
        };
        let (mut app, tasks) = Self::from_storage(storage, true);
        app.storage_notice = notice;
        (app, tasks)
    }

    fn ensure_mpv(&mut self) -> Option<&mut MpvEngine> {
        if self.mpv.is_none() && self.mpv_ready {
            match MpvEngine::open(self.settings.hw_decode) {
                Ok(m) => {
                    self.mpv = Some(m);
                    self.mpv_error = None;
                }
                Err(e) => {
                    self.mpv_error = Some(e.to_string());
                }
            }
        }
        self.mpv.as_mut()
    }

    fn flush_active_playback_progress(&mut self) {
        if let Some(a) = &self.selected_anime {
            let _ = self.storage.save_progress(&PlaybackProgress {
                anilist_id: a.id,
                episode: self.selected_episode,
                position_sec: self.position_sec as f64,
                duration_sec: self.duration_sec.max(1.0) as f64,
                updated_at: Self::now_unix(),
            });
            self.last_saved_progress_sec = self.position_sec;
            self.refresh_recent_activity();
        }
    }

    /// Deterministic adaptive upscaling guard: preserves 720p->1440p CNNx2M (~30 FPS) while
    /// bypassing >720p (1080p->4K) AI upscaling unless manual override is enabled, preventing
    /// integrated-GPU frame drops below 24 FPS and recording an observable fallback notice.
    fn select_effective_upscale_kind(&mut self, vw: u32, vh: u32) -> Option<UpscaleKind> {
        if !self.settings.ai_upscale {
            self.adaptive_upscale_fallback = None;
            return None;
        }
        let requested = match self.settings.upscale_mode.as_str() {
            "anime4k_cnn_x2_m" => Some(UpscaleKind::Anime4kCnnX2m),
            "sobel2x_prototype" => Some(UpscaleKind::Sobel2x),
            m => Anime4kPreset::from_mode_str(m).map(UpscaleKind::Anime4k),
        }?;
        if (vw > 1280 || vh > 720) && !self.ai_upscale_manual_override {
            self.adaptive_upscale_fallback = Some(format!(
                "Adaptive fallback: {vw}x{vh} AI upscale bypassed to preserve 24+ FPS on iGPU"
            ));
            return None;
        }
        self.adaptive_upscale_fallback = None;
        Some(requested)
    }

    fn sync_discovered_tracks(&mut self) {
        let Some(mpv) = self.mpv.as_mut() else {
            return;
        };
        if mpv.is_file_loaded() && !self.track_prefs_applied_for_load {
            let resolved_a = mpv
                .select_compatible_track_preference("audio", &self.settings.preferred_audio_track);
            let resolved_s =
                mpv.select_compatible_track_preference("sub", &self.settings.preferred_sub_track);
            self.audio_track = resolved_a;
            self.sub_track = resolved_s;
            self.track_prefs_applied_for_load = true;
        }
        let audio_labels: Vec<String> = mpv
            .audio_tracks()
            .iter()
            .map(zenkai_media::TrackInfo::display_label)
            .collect();
        let mut sub_labels: Vec<String> = mpv
            .subtitle_tracks()
            .iter()
            .map(zenkai_media::TrackInfo::display_label)
            .collect();
        sub_labels.push("Off".to_string());
        self.available_audio_tracks = audio_labels;
        self.available_sub_tracks = sub_labels;
    }

    fn load_media_target(&mut self, target: &str) {
        self.mpv_error = None;
        self.armed_for_eof = false;
        self.last_saved_progress_sec = -10.0;
        self.track_prefs_applied_for_load = false;
        self.available_audio_tracks.clear();
        self.available_sub_tracks = vec!["Off".to_string()];
        let vol = self.volume as u8;
        let muted = self.muted;
        let Some(mpv) = self.ensure_mpv() else {
            if self.mpv_error.is_none() {
                self.mpv_error = Some("libmpv runtime is not available on this host".into());
            }
            return;
        };
        if let Err(e) = mpv.load(target) {
            self.mpv_error = Some(e.to_string());
            self.playing = false;
            return;
        }
        let _ = mpv.set_volume(vol);
        let _ = mpv.set_mute(muted);
        mpv.poll_events(0.05);
        self.sync_discovered_tracks();
        if let Some(mpv) = self.mpv.as_ref() {
            let (vw, vh) = Self::mpv_render_size(mpv);
            let frame = mpv.render_rgba_frame(vw, vh).ok();
            self.playing = true;
            if let Some(rgba) = frame {
                self.video_frame = Some(image::Handle::from_rgba(vw, vh, rgba));
            }
        }
    }

    fn persist_settings(&self) {
        let _ = self.storage.save_settings(&self.settings);
    }

    fn trigger_discover_fetch(&mut self) -> Task<Message> {
        let q = self.search.trim().to_string();
        let kind = self.catalog_kind;
        let sort = self.discover_sort.clone();
        let page = self.discover_page;
        self.discover_req_seq = self.discover_req_seq.wrapping_add(1);
        let seq = self.discover_req_seq;
        self.loading = true;
        self.error = None;
        self.route = Route::Discover;
        Task::perform(
            async move {
                if !q.is_empty() {
                    search_anilist(&q, kind, 18)
                        .await
                        .map_err(|e| e.to_string())
                } else if kind == "MOVIE" {
                    fetch_anilist_movies(18).await.map_err(|e| e.to_string())
                } else {
                    fetch_anilist_catalog_paged(kind, &sort, page, 18)
                        .await
                        .map_err(|e| e.to_string())
                }
            },
            move |r| Message::DiscoverLoaded(seq, r),
        )
    }

    fn fetch_missing_covers(&mut self) -> Task<Message> {
        let mut urls: Vec<String> = Vec::new();
        for item in self.items.iter().take(24) {
            if let Some(u) = &item.cover_image {
                if !self.cover_images.contains_key(u) && self.cover_fetching.insert(u.clone()) {
                    urls.push(u.clone());
                }
            }
        }
        if let Some(hero) = self.items.first() {
            if let Some(b) = &hero.banner_image {
                if !self.cover_images.contains_key(b) && self.cover_fetching.insert(b.clone()) {
                    urls.push(b.clone());
                }
            }
        }
        if urls.is_empty() {
            return Task::none();
        }
        Task::batch(urls.into_iter().map(|url| {
            Task::perform(
                async move {
                    let bytes = fetch_image_bytes(&url).await.ok();
                    (url, bytes)
                },
                |(u, bytes)| Message::CoverImageLoaded(u, bytes),
            )
        }))
    }

    fn trigger_community_fetch(&mut self) -> Task<Message> {
        let cat = self.community_category.clone();
        let page = self.community_page;
        self.community_req_seq = self.community_req_seq.wrapping_add(1);
        let seq = self.community_req_seq;
        self.loading_community = true;
        self.community_error = None;
        Task::perform(
            async move {
                fetch_community_posts_paged(Some(&cat), page, 20)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |r| Message::CommunityLoaded(seq, r),
        )
    }

    fn launch_download_task(
        &mut self,
        id: String,
        name: String,
        clean_url: String,
        dest_path: std::path::PathBuf,
    ) -> Task<Message> {
        if let Some(old_tx) = self.download_cancels.remove(&id) {
            let _ = old_tx.send(true);
        }
        let (tx, mut rx) = watch::channel(false);
        self.download_cancels.insert(id.clone(), tx);

        let rec = DownloadRecord {
            id: id.clone(),
            name: name.clone(),
            status: "downloading".to_string(),
            bytes: 0,
            total: 0,
            source_url: Some(clean_url.clone()),
            anilist_id: self.selected_anime.as_ref().map(|a| a.id),
            episode: Some(self.selected_episode),
            audio: Some(self.audio_track.clone()),
            server: Some("native-hls".to_string()),
            segments_total: 0,
            segments_done: 0,
            output_path: Some(dest_path.to_string_lossy().into_owned()),
            error: None,
        };
        let _ = self.storage.upsert_download(&rec);
        self.downloads = self.storage.list_downloads().unwrap_or_default();
        self.download_status_msg = Some(format!("Started download: {name}"));
        let task_id = id.clone();
        Task::perform(
            async move {
                let out = dest_path.to_string_lossy().into_owned();
                let dl_fut = async {
                    if clean_url.contains(".m3u8") {
                        download_hls_vod(&clean_url, &dest_path)
                            .await
                            .map(|(_segs, bytes)| (bytes, out))
                            .map_err(|e| e.to_string())
                    } else {
                        download_file_resumable(&clean_url, &dest_path)
                            .await
                            .map(|bytes| (bytes, out))
                            .map_err(|e| e.to_string())
                    }
                };
                tokio::select! {
                    _ = rx.changed() => {
                        let _ = std::fs::remove_file(dest_path.with_extension("part"));
                        Err("Cancelled by user".to_string())
                    }
                    res = dl_fut => res
                }
            },
            move |res| Message::DownloadFinished(task_id.clone(), res),
        )
    }

    fn now_unix() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(1_796_000_000)
    }

    fn format_airing_countdown(airing_at: i64) -> String {
        let diff = airing_at - Self::now_unix();
        if diff <= 0 {
            return "Airing now".to_string();
        }
        let mins = diff / 60;
        let days = mins / (60 * 24);
        let hours = (mins % (60 * 24)) / 60;
        let rem_mins = mins % 60;
        if days > 0 {
            format!("airs in {days}d {hours}h")
        } else if hours > 0 {
            format!("airs in {hours}h {rem_mins}m")
        } else {
            format!("airs in {rem_mins}m")
        }
    }

    fn refresh_recent_activity(&mut self) {
        self.recent_playback = self
            .storage
            .list_recent_playback_progress(6)
            .unwrap_or_default();
        self.recent_manga = self
            .storage
            .list_recent_manga_progress(6)
            .unwrap_or_default();
        self.recent_novels = self.storage.list_novel_progress(6).unwrap_or_default();
    }

    fn resolve_media_title(&self, id: u64, kind: &str) -> String {
        self.watchlist
            .iter()
            .find(|w| w.media_id == id)
            .map(|w| w.title.clone())
            .or_else(|| {
                self.items
                    .iter()
                    .find(|i| i.id == id)
                    .map(|i| i.title.clone())
            })
            .unwrap_or_else(|| format!("{kind} #{id}"))
    }

    fn save_active_manga_progress(&mut self) {
        if let (Some(manga), Some(ch)) = (&self.selected_anime, &self.active_chapter) {
            let _ = self.storage.save_manga_progress(&MangaProgress {
                manga_id: manga.id,
                chapter_id: ch.id.clone(),
                page_index: self.manga_page_idx as u32,
                total_pages: self.manga_page_urls.len() as u32,
                updated_at: Self::now_unix(),
            });
            self.refresh_recent_activity();
        }
    }

    fn save_active_novel_progress(&mut self) {
        if let Some(doc) = &self.novel_doc {
            let _ = self.storage.save_novel_progress(&NovelProgress {
                doc_id: doc.doc_id.clone(),
                title: doc.title.clone(),
                chapter_idx: self.novel_chapter_idx as u32,
                scroll_pct: 0.0,
                bookmarked: self.novel_bookmarked,
                updated_at: Self::now_unix(),
            });
            self.refresh_recent_activity();
        }
    }

    fn fetch_manga_pages_for_mode(&mut self, start_idx: usize) -> Task<Message> {
        let count = match self.settings.manga_reading_mode.as_str() {
            "strip" => 5,
            "double" => 2,
            _ => 1,
        };
        let mut tasks = Vec::new();
        for offset in 0..count {
            let idx = start_idx + offset;
            if idx >= self.manga_page_urls.len() || self.manga_page_cache.contains_key(&idx) {
                continue;
            }
            if let Some(url) = self.manga_page_urls.get(idx).cloned() {
                if idx == self.manga_page_idx {
                    self.loading_manga_page = true;
                }
                tasks.push(Task::perform(
                    async move { fetch_image_bytes(&url).await.map_err(|e| e.to_string()) },
                    move |r| Message::MangaPageImageLoaded(idx, r),
                ));
            }
        }
        if tasks.is_empty() {
            self.loading_manga_page = false;
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    /// mpv's decoded video size, capped at 1080p so the software render +
    /// 2x GPU upscale stays within the proven realtime budget on this hardware.
    fn mpv_render_size(mpv: &MpvEngine) -> (u32, u32) {
        let native = match (
            mpv.get_prop("video-params/w")
                .and_then(|s| s.parse::<u32>().ok()),
            mpv.get_prop("video-params/h")
                .and_then(|s| s.parse::<u32>().ok()),
        ) {
            (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
            _ => (640, 360),
        };
        cap_render_size(native)
    }

    fn is_in_watchlist(&self, id: u64, media_type: &str) -> bool {
        self.watchlist
            .iter()
            .any(|w| w.media_id == id && w.media_type == media_type)
    }

    fn theme(&self) -> Theme {
        theme::zenkai_theme_with_accent(
            self.settings.theme != "light",
            &self.settings.accent_preset,
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            keyboard::on_key_press(|key, _mods| Some(Message::KeyPressed(key))),
            window::resize_events().map(|(_id, size)| Message::WindowResized(size)),
        ];
        if self.route == Route::Player && self.mpv.is_some() {
            subs.push(time::every(Duration::from_millis(33)).map(|_| Message::PlayerTick));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Navigate(route) => {
                if self.route == Route::Player && route != Route::Player && self.playing {
                    self.flush_active_playback_progress();
                }
                self.route = route;
                if self.mini_player && route != Route::Player {
                    self.mini_player = false;
                    return window::get_latest().and_then(|id| {
                        Task::batch([
                            window::resize(id, Size::new(1280.0, 800.0)),
                            window::change_level(id, window::Level::Normal),
                        ])
                    });
                }
                Task::none()
            }
            Message::SearchChanged(q) => {
                self.search = q;
                Task::none()
            }
            Message::SubmitSearch => {
                self.discover_page = 1;
                self.trigger_discover_fetch()
            }
            Message::SwitchCatalogKind(kind) => {
                self.catalog_kind = kind;
                self.discover_page = 1;
                self.trigger_discover_fetch()
            }
            Message::DiscoverSortChanged(sort) => {
                self.discover_sort = sort;
                self.discover_page = 1;
                self.trigger_discover_fetch()
            }
            Message::DiscoverPage(delta) => {
                let next = (self.discover_page as i32 + delta).max(1) as u32;
                if next != self.discover_page {
                    self.discover_page = next;
                    self.trigger_discover_fetch()
                } else {
                    Task::none()
                }
            }
            Message::SelectAnime(anime) => {
                if let Ok(Some(prog)) = self.storage.load_progress(anime.id, 1) {
                    self.position_sec = prog.position_sec as f32;
                } else {
                    self.position_sec = 0.0;
                }
                let id = anime.id;
                self.details_req_seq = self.details_req_seq.wrapping_add(1);
                let seq = self.details_req_seq;
                self.selected_anime = Some(anime);
                self.selected_details = None;
                self.manga_chapters.clear();
                self.selected_episode = 1;
                self.route = Route::Details;
                Task::perform(
                    async move { fetch_media_details(id).await.map_err(|e| e.to_string()) },
                    move |r| Message::DetailsLoaded(seq, r),
                )
            }
            Message::SelectEpisode(ep) => {
                self.selected_episode = ep;
                self.auto_next_triggered_ep = None;
                self.armed_for_eof = false;
                self.last_saved_progress_sec = -10.0;
                if let Some(mpv) = self.mpv.as_mut() {
                    let _ = mpv.pause();
                    let _ = mpv.seek_seconds(0.0);
                    self.playing = false;
                }
                let anime_id = self.selected_anime.as_ref().map(|a| a.id).unwrap_or(0);
                if anime_id > 0 {
                    self.position_sec = self
                        .storage
                        .load_progress(anime_id, ep)
                        .ok()
                        .flatten()
                        .map(|p| p.position_sec as f32)
                        .unwrap_or(0.0);
                    if let Ok((asc, _awarded)) = self
                        .storage
                        .record_unique_ascension_reward("ANIME", anime_id, ep, 50)
                    {
                        self.ascension = asc;
                    }
                }
                self.route = Route::Player;
                Task::none()
            }
            Message::ToggleWatchlist(anime) => {
                let mtype = anime
                    .media_type
                    .clone()
                    .unwrap_or_else(|| self.catalog_kind.to_string());
                if self.is_in_watchlist(anime.id, &mtype) {
                    let _ = self.storage.remove_watchlist(anime.id, &mtype);
                } else {
                    let _ = self.storage.upsert_watchlist(&WatchlistItem {
                        media_id: anime.id,
                        media_type: mtype,
                        title: anime.title.clone(),
                        list_status: "WATCHING".to_string(),
                        progress: self.selected_episode,
                        updated_at: 1_796_000_000,
                    });
                }
                self.watchlist = self.storage.list_watchlist().unwrap_or_default();
                Task::none()
            }
            Message::UpdateWatchlistStatus(media_id, mtype, new_status) => {
                let mut synced_progress = 0u32;
                if let Some(mut item) = self
                    .watchlist
                    .iter()
                    .find(|w| w.media_id == media_id && w.media_type == mtype)
                    .cloned()
                {
                    item.list_status = new_status.clone();
                    item.updated_at = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(1_796_000_000);
                    synced_progress = item.progress;
                    let _ = self.storage.upsert_watchlist(&item);
                    self.watchlist = self.storage.list_watchlist().unwrap_or_default();
                }
                if self.auth_viewer.is_some() {
                    if let Ok(Some(tok)) = keyring_store::load_secret("anilist_token") {
                        return Task::perform(
                            async move {
                                save_anilist_list_entry(
                                    &tok,
                                    media_id,
                                    &new_status,
                                    synced_progress,
                                )
                                .await
                                .map(|()| format!("Synced status to AniList (#{media_id})"))
                                .map_err(|e| e.to_string())
                            },
                            Message::WatchlistSynced,
                        );
                    }
                }
                self.watchlist_sync_msg = Some("Updated SQLite watchlist (local)".to_string());
                Task::none()
            }
            Message::WatchlistSynced(res) => {
                self.watchlist_sync_msg = Some(match res {
                    Ok(m) => m,
                    Err(e) => format!("AniList sync error: {e}"),
                });
                Task::none()
            }
            Message::RemoveWatchlist(id, mtype) => {
                let _ = self.storage.remove_watchlist(id, &mtype);
                self.watchlist = self.storage.list_watchlist().unwrap_or_default();
                Task::none()
            }
            Message::DismissWelcome => {
                self.settings.first_launch_seen = true;
                self.persist_settings();
                Task::none()
            }
            Message::ToggleTheme => {
                self.settings.theme = if self.settings.theme == "dark" {
                    "light".to_string()
                } else {
                    "dark".to_string()
                };
                self.persist_settings();
                Task::none()
            }
            Message::ToggleHwDecode(v) => {
                self.settings.hw_decode = v;
                self.persist_settings();
                Task::none()
            }
            Message::ToggleAiUpscale(v) => {
                self.settings.ai_upscale = v;
                if v && self.settings.upscale_mode == "off" {
                    // "fast" (CNNx2M) is the real-time 60fps verified default on integrated GPUs.
                    self.settings.upscale_mode = "fast".to_string();
                }
                self.persist_settings();
                Task::none()
            }
            Message::UpscaleModeChanged(mode) => {
                self.settings.ai_upscale = mode != "off";
                self.settings.upscale_mode = mode;
                self.persist_settings();
                Task::none()
            }
            Message::ToggleUpscaleOverride(v) => {
                self.ai_upscale_manual_override = v;
                if v {
                    // Never silent: >720p AI upscaling on an iGPU is expected to
                    // degrade below the 24 FPS budget.
                    self.player_perf_note = String::from(
                        "Manual override active: >720p AI upscale forced — expect frame drops below 24 FPS on integrated GPUs",
                    );
                } else {
                    self.adaptive_upscale_fallback = None;
                    self.player_perf_note = String::new();
                }
                Task::none()
            }
            Message::GpuPrefChanged(pref) => {
                self.settings.gpu_preference = pref;
                self.persist_settings();
                Task::none()
            }
            Message::ChannelChanged(ch) => {
                self.settings.channel = ch;
                self.persist_settings();
                Task::none()
            }
            Message::DownloadDirChanged(dir) => {
                self.download_dir_input = dir;
                Task::none()
            }
            Message::ApplyDownloadDir => {
                let candidate = self.download_dir_input.trim().to_string();
                if candidate.is_empty() || candidate.starts_with("\\\\") {
                    self.download_status_msg = Some("Invalid download directory".to_string());
                    return Task::none();
                }
                if let Err(e) = std::fs::create_dir_all(&candidate) {
                    self.download_status_msg = Some(format!("Directory error: {e}"));
                } else {
                    self.settings.download_dir = candidate;
                    self.persist_settings();
                    self.download_status_msg = Some(format!(
                        "Download directory saved: {}",
                        self.settings.download_dir
                    ));
                }
                Task::none()
            }
            Message::ImportElectronData => {
                let base = std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| {
                    format!("{}/.config", std::env::var("HOME").unwrap_or_default())
                });
                let candidates = [
                    Path::new(&base).join("Zenkai Desktop"),
                    Path::new(&base).join("zenkai-desktop"),
                ];
                if let Some(dir) = candidates.into_iter().find(|p| p.exists()) {
                    let db_p = Storage::default_db_path();
                    let db_opt = db_p.exists().then_some(db_p.as_path());
                    match import_electron_userdata_with_backup(&dir, db_opt, &self.storage) {
                        Ok(rep) => {
                            self.settings = self.storage.load_settings().unwrap_or_default();
                            self.download_dir_input = self.settings.download_dir.clone();
                            self.downloads = self.storage.list_downloads().unwrap_or_default();
                            self.watchlist = self.storage.list_watchlist().unwrap_or_default();
                            self.migration_status = Some(if rep.already_migrated {
                                format!(
                                    "Already migrated from {} (idempotent no-op; SQLite preserved)",
                                    dir.display()
                                )
                            } else {
                                format!(
                                    "Migrated from {}: settings={}, downloads={}, watchlist={}, progress={}, warnings={}",
                                    dir.display(),
                                    rep.settings_migrated,
                                    rep.downloads_migrated,
                                    rep.watchlist_migrated,
                                    rep.progress_migrated,
                                    rep.warnings.len()
                                )
                            });
                        }
                        Err(e) => self.migration_status = Some(format!("Import error: {e}")),
                    }
                } else {
                    self.migration_status =
                        Some("No existing Electron userData directory found.".to_string());
                }
                Task::none()
            }
            Message::LaunchIsolatedWebFallback => {
                // WatchParty, Call/WebRTC, Embed iframe & signed OAuth web flows require isolated browser runtime.
                let mut candidates: Vec<std::path::PathBuf> = Vec::new();
                if let Ok(explicit) = std::env::var("ZENKAI_FALLBACK_BIN") {
                    if !explicit.trim().is_empty() {
                        candidates.push(std::path::PathBuf::from(explicit));
                    }
                }
                if let Ok(home) = std::env::var("HOME") {
                    let app_dir = std::path::PathBuf::from(home).join("Applications/Zenkai");
                    candidates.push(app_dir.join("Zenkai-Desktop.AppImage"));
                    candidates.push(app_dir.join("Zenkai-Desktop-1.1.1-x86_64.AppImage"));
                    candidates.push(app_dir.join("Zenkai-Desktop-1.0.0-x86_64.AppImage"));
                }
                candidates.push(std::path::PathBuf::from(
                    "/opt/Zenkai Desktop/zenkai-desktop",
                ));
                candidates.push(std::path::PathBuf::from(
                    "/usr/local/bin/zenkai-desktop-electron",
                ));

                if let Some(bin) = candidates.into_iter().find(|p| p.is_file()) {
                    match std::process::Command::new(&bin)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                    {
                        Ok(_) => {
                            self.fallback_status = Some(format!(
                                "Launched Electron fallback ({}) for WatchParty/WebRTC/Embed/OAuth workflows.",
                                bin.display()
                            ));
                        }
                        Err(e) => {
                            self.fallback_status =
                                Some(format!("Fallback launch failed ({}): {e}", bin.display()));
                        }
                    }
                } else {
                    self.fallback_status = Some(
                        "Electron fallback binary not found (set ZENKAI_FALLBACK_BIN or install Zenkai-Desktop.AppImage in ~/Applications/Zenkai/).".into(),
                    );
                }
                Task::none()
            }
            Message::MediaUrlChanged(u) => {
                self.media_url = u;
                Task::none()
            }
            Message::LoadMediaUrl => {
                let u = self.media_url.trim().to_string();
                if !u.is_empty() {
                    self.load_media_target(&u);
                }
                Task::none()
            }
            Message::LoadSampleClip => {
                let clip = Path::new("tests/e2e/fixtures/test-720p.mp4");
                if clip.exists() {
                    if let Ok(abs) = std::fs::canonicalize(clip) {
                        let s = abs.to_string_lossy().into_owned();
                        self.media_url = s.clone();
                        self.load_media_target(&s);
                    }
                } else {
                    self.mpv_error =
                        Some("Sample clip tests/e2e/fixtures/test-720p.mp4 not found".into());
                }
                Task::none()
            }
            Message::TogglePlayPause => {
                let target_play = !self.playing;
                if let Some(mpv) = self.mpv.as_mut() {
                    let res = if target_play { mpv.play() } else { mpv.pause() };
                    if res.is_ok() {
                        self.playing = target_play;
                    }
                } else if self.mpv_ready {
                    self.playing = target_play;
                }
                if !self.playing {
                    self.flush_active_playback_progress();
                }
                Task::none()
            }
            Message::ToggleMute => {
                self.muted = !self.muted;
                if let Some(mpv) = self.mpv.as_mut() {
                    let _ = mpv.set_mute(self.muted);
                }
                Task::none()
            }
            Message::SeekChanged(pos) => {
                self.position_sec = pos;
                if self.duration_sec > 5.0 && pos < self.duration_sec - 1.0 {
                    self.armed_for_eof = true;
                }
                if let Some(mpv) = self.mpv.as_mut() {
                    let _ = mpv.seek_seconds(pos as f64);
                }
                if (pos - self.last_saved_progress_sec).abs() >= 2.0 || pos <= 0.1 {
                    self.flush_active_playback_progress();
                }
                Task::none()
            }
            Message::VolumeChanged(vol) => {
                self.volume = vol;
                if let Some(mpv) = self.mpv.as_mut() {
                    let _ = mpv.set_volume(vol as u8);
                }
                Task::none()
            }
            Message::SpeedChanged(sp) => {
                if let Some(mpv) = self.mpv.as_mut() {
                    if let Ok(val) = sp.trim_end_matches('x').parse::<f64>() {
                        let _ = mpv.set_speed(val);
                    }
                }
                self.speed = sp;
                Task::none()
            }
            Message::AudioTrackChanged(t) => {
                if let Some(mpv) = self.mpv.as_mut() {
                    if let Some(id) = zenkai_media::TrackInfo::parse_id_from_label(&t) {
                        let _ = mpv.set_audio_track(id);
                    }
                }
                self.audio_track = t.clone();
                self.settings.preferred_audio_track = t;
                self.persist_settings();
                Task::none()
            }
            Message::SubTrackChanged(t) => {
                if let Some(mpv) = self.mpv.as_mut() {
                    let sid = if t == "Off" {
                        None
                    } else {
                        zenkai_media::TrackInfo::parse_id_from_label(&t)
                    };
                    let _ = mpv.set_subtitle_track(sid);
                }
                self.sub_track = t.clone();
                self.settings.preferred_sub_track = t;
                self.persist_settings();
                Task::none()
            }
            Message::ExtSubInputChanged(s) => {
                self.ext_sub_input = s;
                Task::none()
            }
            Message::LoadExtSub => {
                let sub = self.ext_sub_input.trim().to_string();
                if !sub.is_empty() {
                    if let Some(mpv) = self.mpv.as_mut() {
                        if let Err(e) = mpv.add_external_subtitle(&sub) {
                            self.mpv_error = Some(format!("External subtitle error: {e}"));
                        } else {
                            mpv.poll_events(0.05);
                            self.track_prefs_applied_for_load = false;
                            self.sync_discovered_tracks();
                        }
                    }
                }
                Task::none()
            }
            Message::SubDelayChanged(delta) => {
                self.sub_delay_sec = if delta == 0.0 {
                    0.0
                } else {
                    (self.sub_delay_sec + delta).clamp(-60.0, 60.0)
                };
                if let Some(mpv) = self.mpv.as_mut() {
                    let _ = mpv.set_subtitle_delay(self.sub_delay_sec);
                }
                Task::none()
            }
            Message::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                let exited_mini = if self.fullscreen && self.mini_player {
                    self.mini_player = false;
                    true
                } else {
                    false
                };
                let mode = if self.fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                };
                window::get_latest().and_then(move |id| {
                    if exited_mini {
                        Task::batch([
                            window::change_level(id, window::Level::Normal),
                            window::change_mode(id, mode),
                        ])
                    } else {
                        window::change_mode(id, mode)
                    }
                })
            }
            Message::PlayerTick => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.poll_events(0.0);
                    if let PlaybackState::Error(err) = mpv.state() {
                        self.mpv_error = Some(err.clone());
                        self.playing = false;
                    }
                    if let Some(tp) = mpv.time_pos() {
                        self.position_sec = tp as f32;
                    }
                    if let Some(dur) = mpv.duration() {
                        self.duration_sec = dur as f32;
                    }
                    self.buffering = mpv.is_buffering();
                    if let Some(hw) = mpv.hwdec_current() {
                        self.hwdec_active = hw;
                    }
                    if mpv.is_file_loaded() {
                        let (vw, vh) = Self::mpv_render_size(mpv);
                        let t_dec = std::time::Instant::now();
                        if let Ok(rgba) = mpv.render_rgba_frame(vw, vh) {
                            let dec_ms = t_dec.elapsed().as_secs_f64() * 1000.0;
                            let kind = self.select_effective_upscale_kind(vw, vh);
                            if let Some(k) = kind {
                                if self.gpu_upscaler.is_none() {
                                    self.gpu_upscaler = LiveGpuUpscaler::init_sync().ok();
                                }
                                if let Some(up) = self.gpu_upscaler.as_mut() {
                                    if let Ok((up_rgba, dw, dh, tm)) =
                                        up.process_rgba(k, &rgba, vw, vh)
                                    {
                                        self.player_perf_note = format!(
                                            "{:?} {dw}x{dh} | decode {:.1}ms · gpu {:.1}ms · readback {:.1}ms",
                                            k, dec_ms, tm.upload_and_shader_ms, tm.readback_ms
                                        );
                                        self.video_frame =
                                            Some(image::Handle::from_rgba(dw, dh, up_rgba));
                                    } else {
                                        self.video_frame =
                                            Some(image::Handle::from_rgba(vw, vh, rgba));
                                    }
                                } else {
                                    self.video_frame = Some(image::Handle::from_rgba(vw, vh, rgba));
                                }
                            } else {
                                self.player_perf_note =
                                    if let Some(fb) = self.adaptive_upscale_fallback.as_deref() {
                                        format!("{fb} · SW {vw}x{vh} | decode {dec_ms:.1}ms")
                                    } else {
                                        format!("SW {vw}x{vh} | decode {dec_ms:.1}ms")
                                    };
                                self.video_frame = Some(image::Handle::from_rgba(vw, vh, rgba));
                            }
                        }
                    }
                    if self.playing
                        && self.duration_sec > 5.0
                        && self.position_sec < self.duration_sec - 1.0
                    {
                        self.armed_for_eof = true;
                    }
                    if self.playing
                        && self.selected_anime.is_some()
                        && (self.position_sec - self.last_saved_progress_sec).abs() >= 5.0
                    {
                        self.flush_active_playback_progress();
                    }
                    if self.playing
                        && self.settings.auto_next_episode
                        && self.armed_for_eof
                        && self.duration_sec > 5.0
                        && self.position_sec >= self.duration_sec - 0.4
                        && self.auto_next_triggered_ep != Some(self.selected_episode)
                    {
                        self.armed_for_eof = false;
                        self.auto_next_triggered_ep = Some(self.selected_episode);
                        return self.update(Message::StepEpisode(1));
                    }
                }
                self.sync_discovered_tracks();
                Task::none()
            }
            Message::LoadMangaChapters(title) => {
                self.loading_chapters = true;
                self.manga_error = None;
                self.manga_chapters.clear();
                self.chapters_req_seq = self.chapters_req_seq.wrapping_add(1);
                let seq = self.chapters_req_seq;
                Task::perform(
                    async move {
                        fetch_mangadex_chapters(&title, 12)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |r| Message::MangaChaptersLoaded(seq, r),
                )
            }
            Message::MangaChaptersLoaded(seq, res) => {
                if seq != self.chapters_req_seq {
                    return Task::none();
                }
                self.loading_chapters = false;
                match res {
                    Ok(chs) => self.manga_chapters = chs,
                    Err(e) => self.manga_error = Some(e),
                }
                Task::none()
            }
            Message::DownloadUrlChanged(u) => {
                self.download_url_input = u;
                Task::none()
            }
            Message::StartDownload(name, url) => {
                let clean_url = url.trim().to_string();
                if let Err(err) = validate_external_url(&clean_url) {
                    self.download_status_msg = Some(format!("Blocked URL: {err}"));
                    return Task::none();
                }
                let id = format!(
                    "dl-{}-{}",
                    sanitize_filename(&name),
                    self.downloads.len() + 1
                );
                let ext = if clean_url.contains(".m3u8") {
                    "ts"
                } else {
                    "mp4"
                };
                let dest_dir = Path::new(&self.settings.download_dir).to_path_buf();
                let dest_path = match safe_join_within(
                    &dest_dir,
                    &format!("{}.{ext}", sanitize_filename(&name)),
                ) {
                    Ok(p) => p,
                    Err(err) => {
                        self.download_status_msg = Some(format!("Unsafe download path: {err}"));
                        return Task::none();
                    }
                };
                self.launch_download_task(id, name, clean_url, dest_path)
            }
            Message::CancelDownload(id) => {
                if let Some(tx) = self.download_cancels.remove(&id) {
                    let _ = tx.send(true);
                }
                if let Some(mut rec) = self.downloads.iter().find(|d| d.id == id).cloned() {
                    rec.status = "cancelled".to_string();
                    rec.error = Some("Cancelled by user".to_string());
                    if let Some(ref p) = rec.output_path {
                        let _ = std::fs::remove_file(Path::new(p).with_extension("part"));
                    }
                    let _ = self.storage.upsert_download(&rec);
                    self.downloads = self.storage.list_downloads().unwrap_or_default();
                    self.download_status_msg = Some(format!("Cancelled: {}", rec.name));
                }
                Task::none()
            }
            Message::RetryDownload(id) => {
                let Some(rec) = self.downloads.iter().find(|d| d.id == id).cloned() else {
                    return Task::none();
                };
                let Some(src_url) = rec.source_url.clone() else {
                    self.download_status_msg = Some("Cannot retry: missing source URL".into());
                    return Task::none();
                };
                if let Err(err) = validate_external_url(&src_url) {
                    self.download_status_msg = Some(format!("Blocked URL: {err}"));
                    return Task::none();
                }
                let ext = if src_url.contains(".m3u8") {
                    "ts"
                } else {
                    "mp4"
                };
                let dest_path = match rec.output_path.as_deref() {
                    Some(p) => Path::new(p).to_path_buf(),
                    None => match safe_join_within(
                        Path::new(&self.settings.download_dir),
                        &format!("{}.{ext}", sanitize_filename(&rec.name)),
                    ) {
                        Ok(p) => p,
                        Err(e) => {
                            self.download_status_msg = Some(format!("Unsafe path: {e}"));
                            return Task::none();
                        }
                    },
                };
                self.launch_download_task(rec.id, rec.name, src_url, dest_path)
            }
            Message::DownloadFinished(id, res) => {
                self.download_cancels.remove(&id);
                if let Some(mut rec) = self.downloads.iter().find(|d| d.id == id).cloned() {
                    if rec.status == "cancelled" {
                        return Task::none();
                    }
                    match res {
                        Ok((bytes, out_path)) => {
                            rec.status = "completed".to_string();
                            rec.bytes = bytes;
                            rec.total = bytes;
                            rec.error = None;
                            rec.output_path = Some(out_path);
                            self.download_status_msg =
                                Some(format!("Completed: {} ({bytes} B)", rec.name));
                        }
                        Err(err) => {
                            rec.status = "failed".to_string();
                            rec.error = Some(err.clone());
                            self.download_status_msg = Some(format!("Download failed: {err}"));
                        }
                    }
                    let _ = self.storage.upsert_download(&rec);
                    self.downloads = self.storage.list_downloads().unwrap_or_default();
                }
                Task::none()
            }
            Message::RemoveDownload(id) => {
                if let Some(tx) = self.download_cancels.remove(&id) {
                    let _ = tx.send(true);
                }
                let _ = self.storage.remove_download(&id);
                self.downloads = self.storage.list_downloads().unwrap_or_default();
                Task::none()
            }
            Message::LoadDiscover => self.trigger_discover_fetch(),
            Message::DiscoverLoaded(seq, res) => {
                if seq != self.discover_req_seq {
                    return Task::none();
                }
                self.loading = false;
                match res {
                    Ok(items) => {
                        if self.selected_anime.is_none() {
                            self.selected_anime = items.first().cloned();
                        }
                        self.items = items;
                        return self.fetch_missing_covers();
                    }
                    Err(e) => self.error = Some(e),
                }
                Task::none()
            }
            Message::CoverImageLoaded(url, bytes) => {
                self.cover_fetching.remove(&url);
                if let Some(b) = bytes {
                    self.cover_images.insert(url, image::Handle::from_bytes(b));
                }
                Task::none()
            }
            Message::DetailsLoaded(seq, res) => {
                if seq == self.details_req_seq {
                    if let Ok(d) = res {
                        self.selected_details = Some(d);
                    }
                }
                Task::none()
            }
            Message::OpenMangaChapter(ch) => {
                let ch_id = ch.id.clone();
                let manga_id = self
                    .selected_anime
                    .as_ref()
                    .map(|a| a.id)
                    .unwrap_or_else(|| {
                        ch.id
                            .bytes()
                            .fold(1u64, |acc, b| acc.wrapping_mul(131).wrapping_add(b as u64))
                    });
                let unit_num: u32 = ch
                    .chapter
                    .split('.')
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| {
                        ch.id
                            .bytes()
                            .fold(1u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32))
                    });
                let saved_page = self
                    .storage
                    .load_manga_progress(manga_id, &ch_id)
                    .ok()
                    .flatten()
                    .map(|p| p.page_index as usize)
                    .unwrap_or(0);
                self.active_chapter = Some(ch);
                self.manga_page_urls.clear();
                self.manga_page_cache.clear();
                self.manga_page_idx = saved_page;
                self.manga_page_image = None;
                self.manga_reader_error = None;
                self.loading_manga_page = true;
                self.route = Route::MangaReader;
                self.pages_req_seq = self.pages_req_seq.wrapping_add(1);
                let seq = self.pages_req_seq;
                if let Ok((asc, _awarded)) = self
                    .storage
                    .record_unique_ascension_reward("MANGA", manga_id, unit_num, 25)
                {
                    self.ascension = asc;
                }
                Task::perform(
                    async move {
                        fetch_mangadex_chapter_pages(&ch_id)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |r| Message::MangaPagesLoaded(seq, r),
                )
            }
            Message::PrevMangaChapter => {
                if let Some(cur) = &self.active_chapter {
                    if let Some(pos) = self.manga_chapters.iter().position(|c| c.id == cur.id) {
                        if let Some(prev_ch) = self.manga_chapters.get(pos + 1).cloned() {
                            return self.update(Message::OpenMangaChapter(prev_ch));
                        }
                    }
                }
                Task::none()
            }
            Message::NextMangaChapter => {
                if let Some(cur) = &self.active_chapter {
                    if let Some(pos) = self.manga_chapters.iter().position(|c| c.id == cur.id) {
                        if pos > 0 {
                            if let Some(next_ch) = self.manga_chapters.get(pos - 1).cloned() {
                                return self.update(Message::OpenMangaChapter(next_ch));
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::MangaPagesLoaded(seq, res) => {
                if seq != self.pages_req_seq {
                    return Task::none();
                }
                match res {
                    Ok(urls) => {
                        self.manga_page_urls = urls;
                        if !self.manga_page_urls.is_empty() {
                            self.manga_page_idx =
                                self.manga_page_idx.min(self.manga_page_urls.len() - 1);
                            self.fetch_manga_pages_for_mode(self.manga_page_idx)
                        } else {
                            self.loading_manga_page = false;
                            self.manga_reader_error =
                                Some("No pages returned for this chapter".into());
                            Task::none()
                        }
                    }
                    Err(e) => {
                        self.loading_manga_page = false;
                        self.manga_reader_error = Some(e);
                        Task::none()
                    }
                }
            }
            Message::MangaPageImageLoaded(idx, res) => {
                self.loading_manga_page = false;
                match res {
                    Ok(bytes) => {
                        let handle = image::Handle::from_bytes(bytes);
                        self.manga_page_cache.insert(idx, handle.clone());
                        if idx == self.manga_page_idx {
                            self.manga_page_image = Some(handle);
                            self.manga_reader_error = None;
                            self.save_active_manga_progress();
                        }
                    }
                    Err(e) => {
                        if idx == self.manga_page_idx {
                            self.manga_reader_error = Some(e);
                        }
                    }
                }
                Task::none()
            }
            Message::RetryMangaPage => {
                self.manga_reader_error = None;
                self.manga_page_cache.remove(&self.manga_page_idx);
                self.fetch_manga_pages_for_mode(self.manga_page_idx)
            }
            Message::ToggleMangaFit => {
                self.manga_fit_width = !self.manga_fit_width;
                Task::none()
            }
            Message::ToggleMangaDark => {
                self.manga_reader_dark = !self.manga_reader_dark;
                Task::none()
            }
            Message::PrevMangaPage => {
                let step = if self.settings.manga_reading_mode == "double" {
                    2usize
                } else {
                    1usize
                };
                if self.manga_page_idx > 0 {
                    self.manga_page_idx = self.manga_page_idx.saturating_sub(step);
                    self.manga_page_image =
                        self.manga_page_cache.get(&self.manga_page_idx).cloned();
                    self.save_active_manga_progress();
                    return self.fetch_manga_pages_for_mode(self.manga_page_idx);
                }
                Task::none()
            }
            Message::NextMangaPage => {
                let step = if self.settings.manga_reading_mode == "double" {
                    2usize
                } else {
                    1usize
                };
                if self.manga_page_idx + 1 < self.manga_page_urls.len() {
                    let max_idx = self.manga_page_urls.len().saturating_sub(1);
                    self.manga_page_idx = (self.manga_page_idx + step).min(max_idx);
                    self.manga_page_image =
                        self.manga_page_cache.get(&self.manga_page_idx).cloned();
                    self.save_active_manga_progress();
                    return self.fetch_manga_pages_for_mode(self.manga_page_idx);
                }
                Task::none()
            }
            Message::RefreshCommunity(cat) => {
                self.community_category = cat.clone();
                self.community_page = 1;
                self.trigger_community_fetch()
            }
            Message::CommunityPage(delta) => {
                let next = (self.community_page as i32 + delta).max(1) as u32;
                if next != self.community_page {
                    self.community_page = next;
                    self.trigger_community_fetch()
                } else {
                    Task::none()
                }
            }
            Message::CommunityLoaded(seq, res) => {
                if seq != self.community_req_seq {
                    return Task::none();
                }
                self.loading_community = false;
                match res {
                    Ok(posts) => self.community_posts = posts,
                    Err(e) => self.community_error = Some(e),
                }
                Task::none()
            }
            Message::CommunityPostTitleChanged(s) => {
                self.community_post_title = s;
                Task::none()
            }
            Message::CommunityPostBodyChanged(s) => {
                self.community_post_body = s;
                Task::none()
            }
            Message::SubmitCommunityPost => {
                let tok = match keyring_store::load_secret("supabase_token") {
                    Ok(Some(t)) if !t.trim().is_empty() => t,
                    _ => {
                        self.community_post_status =
                            Some("Sign in to Supabase in Settings before posting.".into());
                        return Task::none();
                    }
                };
                let user = self
                    .supabase_user
                    .clone()
                    .or_else(|| self.auth_viewer.as_ref().map(|v| v.name.clone()))
                    .unwrap_or_else(|| "Zenkai User".to_string());
                let title = self.community_post_title.clone();
                let body = self.community_post_body.clone();
                let cat = if self.community_category == "All" {
                    "General".to_string()
                } else {
                    self.community_category.clone()
                };
                self.community_post_status = Some("Publishing post...".into());
                Task::perform(
                    async move {
                        create_community_post(&tok, &user, &title, &body, &cat)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::CommunityPostSubmitted,
                )
            }
            Message::CommunityPostSubmitted(res) => match res {
                Ok(()) => {
                    self.community_post_title.clear();
                    self.community_post_body.clear();
                    self.community_post_status = Some("Post published.".into());
                    self.community_page = 1;
                    self.trigger_community_fetch()
                }
                Err(e) => {
                    self.community_post_status = Some(format!("Post error: {e}"));
                    Task::none()
                }
            },
            Message::AnilistTokenInputChanged(t) => {
                self.anilist_token_input = t;
                Task::none()
            }
            Message::ConnectAnilistToken => {
                let tok = self.anilist_token_input.trim().to_string();
                if tok.is_empty() {
                    self.auth_status = Some("Enter an AniList OAuth token first".into());
                    return Task::none();
                }
                self.auth_status = Some("Verifying token with AniList Viewer...".into());
                Task::perform(
                    async move {
                        let viewer = fetch_anilist_viewer(&tok)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok((viewer, tok))
                    },
                    Message::AnilistViewerLoaded,
                )
            }
            Message::AnilistViewerLoaded(res) => {
                match res {
                    Ok((v, tok)) => {
                        match keyring_store::store_secret("anilist_token", &tok) {
                            Ok(()) => {
                                self.auth_status = Some(format!(
                                    "Signed in via OS Keyring as {} (#{})",
                                    v.name, v.id
                                ));
                            }
                            Err(err) => {
                                self.auth_status = Some(format!(
                                    "Verified {} (#{}) (OS Keyring unavailable: {err})",
                                    v.name, v.id
                                ));
                            }
                        }
                        self.auth_viewer = Some(v);
                        self.anilist_token_input.clear();
                    }
                    Err(e) => {
                        self.auth_viewer = None;
                        self.auth_status = Some(format!(
                            "AniList verification failed (token not saved): {e}"
                        ));
                    }
                }
                Task::none()
            }
            Message::SignOutAuth => {
                let _ = keyring_store::delete_secret("anilist_token");
                self.auth_viewer = None;
                self.anilist_token_input.clear();
                self.auth_status = Some("Cleared OS Keyring credentials".into());
                Task::none()
            }
            Message::SupabaseEmailChanged(s) => {
                self.supabase_email_input = s;
                Task::none()
            }
            Message::SupabasePasswordChanged(s) => {
                self.supabase_password_input = s;
                Task::none()
            }
            Message::SignInSupabase => {
                let email = self.supabase_email_input.trim().to_string();
                let pass = self.supabase_password_input.clone();
                if email.is_empty() || pass.is_empty() {
                    self.supabase_status = Some("Enter Supabase email and password".into());
                    return Task::none();
                }
                self.supabase_status = Some("Signing in to Supabase...".into());
                Task::perform(
                    async move {
                        supabase_sign_in_password(&email, &pass)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::SupabaseSignedIn,
                )
            }
            Message::SupabaseSignedIn(res) => {
                self.supabase_password_input.clear();
                match res {
                    Ok((tok, email)) => {
                        let kr = keyring_store::store_secret("supabase_token", &tok);
                        self.supabase_user = Some(email.clone());
                        self.supabase_status = Some(match kr {
                            Ok(()) => format!("Supabase signed in via OS Keyring ({email})"),
                            Err(e) => format!("Supabase signed in ({email}); keyring warning: {e}"),
                        });
                    }
                    Err(e) => {
                        self.supabase_user = None;
                        self.supabase_status = Some(format!("Supabase sign-in failed: {e}"));
                    }
                }
                Task::none()
            }
            Message::SignOutSupabase => {
                let _ = keyring_store::delete_secret("supabase_token");
                self.supabase_user = None;
                self.supabase_password_input.clear();
                self.supabase_status = Some("Cleared Supabase OS Keyring session".into());
                Task::none()
            }
            Message::ScheduleLoaded(res) => {
                match res {
                    Ok(entries) => {
                        self.schedule = entries;
                        self.schedule_error = None;
                    }
                    Err(e) => self.schedule_error = Some(e),
                }
                Task::none()
            }
            Message::GpuLoaded(res) => {
                if let Ok(gpus) = res {
                    self.gpus = gpus;
                }
                Task::none()
            }
            Message::CheckUpdates => {
                self.checking_updates = true;
                self.update_error = None;
                Task::perform(
                    async {
                        check_github_latest_release(APP_VERSION)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::UpdatesLoaded,
                )
            }
            Message::UpdatesLoaded(res) => {
                self.checking_updates = false;
                match res {
                    Ok(mut info) => {
                        if let Err(reason) = can_install_update_now(self.playing) {
                            info.deferred_reason = Some(reason.to_string());
                        }
                        self.update_info = Some(info);
                    }
                    Err(e) => self.update_error = Some(e),
                }
                Task::none()
            }
            Message::CheckSignedUpdate => {
                match self
                    .settings
                    .update_server_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    None => {
                        self.signed_update = SignedUpdateUiState::Failed {
                            error: "No signed update server URL configured".into(),
                        };
                        Task::none()
                    }
                    Some(base) => {
                        self.signed_update = SignedUpdateUiState::Checking;
                        let base = base.to_string();
                        let current = APP_VERSION.to_string();
                        Task::perform(
                            async move {
                                let db_dir = app_data_dir();
                                let last_seq =
                                    read_update_state_seq(&db_dir).map_err(|e| e.to_string())?;
                                fetch_signed_update_manifest(&base, &current, last_seq)
                                    .await
                                    .map_err(|e| e.to_string())
                            },
                            Message::SignedUpdateChecked,
                        )
                    }
                }
            }
            Message::SignedUpdateChecked(res) => {
                match res {
                    Ok(manifest) => {
                        self.pending_signed_manifest = Some(manifest.clone());
                        self.signed_update = SignedUpdateUiState::Offered {
                            version: manifest.version,
                        };
                    }
                    Err(e) => {
                        self.pending_signed_manifest = None;
                        self.signed_update = SignedUpdateUiState::Failed { error: e };
                    }
                }
                Task::none()
            }
            Message::InstallSignedUpdate => {
                // Playback deferral gate: an update must never interrupt or
                // corrupt active media playback.
                if let Err(reason) = can_install_update_now(self.playing) {
                    self.signed_update = SignedUpdateUiState::Deferred {
                        reason: reason.to_string(),
                    };
                    return Task::none();
                }
                match self.pending_signed_manifest.clone() {
                    Some(manifest) => {
                        self.signed_update = SignedUpdateUiState::Downloading;
                        Task::perform(download_signed_update_asset(manifest), |r| {
                            Message::SignedUpdateDownloaded(r.map_err(|e| e.to_string()))
                        })
                    }
                    None => {
                        self.signed_update = SignedUpdateUiState::Failed {
                            error: "No verified update offer pending".into(),
                        };
                        Task::none()
                    }
                }
            }
            Message::SignedUpdateDownloaded(res) => match res {
                Ok((manifest, staged)) => {
                    self.signed_update = SignedUpdateUiState::Installing;
                    let db_dir = app_data_dir();
                    Task::perform(
                        install_downloaded_signed_update(manifest, staged, db_dir),
                        |r| Message::SignedUpdateInstallFinished(r.map_err(|e| e.to_string())),
                    )
                }
                Err(e) => {
                    self.signed_update = SignedUpdateUiState::Failed { error: e };
                    Task::none()
                }
            },
            Message::SignedUpdateInstallFinished(res) => {
                match res {
                    Ok(SignedUpdateInstallOutcome::Installed { version }) => {
                        self.pending_signed_manifest = None;
                        self.signed_update = SignedUpdateUiState::Updated { version };
                    }
                    Ok(SignedUpdateInstallOutcome::RolledBack { version }) => {
                        self.pending_signed_manifest = None;
                        self.signed_update = SignedUpdateUiState::RolledBack {
                            version,
                            error: "post-install health check failed; previous version restored"
                                .into(),
                        };
                    }
                    Err(e) => {
                        self.signed_update = SignedUpdateUiState::Failed { error: e };
                    }
                }
                Task::none()
            }
            Message::DismissStorageNotice => {
                self.storage_notice = None;
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window_state.width = (size.width as u32).max(640);
                self.window_state.height = (size.height as u32).max(480);
                let _ = self.storage.save_window_state(&self.window_state);
                Task::none()
            }
            Message::KeyPressed(key) => {
                match key {
                    Key::Named(Named::Escape) => {
                        if !self.settings.first_launch_seen {
                            self.settings.first_launch_seen = true;
                            self.persist_settings();
                        } else if self.fullscreen {
                            return self.update(Message::ToggleFullscreen);
                        }
                    }
                    Key::Named(Named::Space) if self.route == Route::Player => {
                        return self.update(Message::TogglePlayPause);
                    }
                    Key::Named(Named::ArrowLeft) => match self.route {
                        Route::Player => return self.update(Message::SeekRelative(-10.0)),
                        Route::MangaReader => {
                            let msg = if self.settings.manga_direction == "rtl" {
                                Message::NextMangaPage
                            } else {
                                Message::PrevMangaPage
                            };
                            return self.update(msg);
                        }
                        Route::NovelReader => return self.update(Message::NovelPrevChapter),
                        _ => {}
                    },
                    Key::Named(Named::ArrowRight) => match self.route {
                        Route::Player => return self.update(Message::SeekRelative(10.0)),
                        Route::MangaReader => {
                            let msg = if self.settings.manga_direction == "rtl" {
                                Message::PrevMangaPage
                            } else {
                                Message::NextMangaPage
                            };
                            return self.update(msg);
                        }
                        Route::NovelReader => return self.update(Message::NovelNextChapter),
                        _ => {}
                    },
                    Key::Named(Named::ArrowUp) if self.route == Route::Player => {
                        let vol = (self.volume + 5.0).min(100.0);
                        return self.update(Message::VolumeChanged(vol));
                    }
                    Key::Named(Named::ArrowDown) if self.route == Route::Player => {
                        let vol = (self.volume - 5.0).max(0.0);
                        return self.update(Message::VolumeChanged(vol));
                    }
                    Key::Character(ref c) => {
                        let low = c.to_ascii_lowercase();
                        if self.route == Route::Player {
                            if low == "m" {
                                return self.update(Message::ToggleMute);
                            } else if low == "f" {
                                return self.update(Message::ToggleFullscreen);
                            }
                        } else if self.route == Route::MangaReader {
                            if low == "j" {
                                return self.update(Message::NextMangaPage);
                            } else if low == "k" {
                                return self.update(Message::PrevMangaPage);
                            }
                        }
                    }
                    _ => {}
                }
                Task::none()
            }
            Message::AccentPresetChanged(preset) => {
                self.settings.accent_preset = preset;
                self.persist_settings();
                Task::none()
            }
            Message::ToggleAnimeOnlyMode(v) => {
                self.settings.anime_only_mode = v;
                if v && self.catalog_kind != "ANIME" {
                    self.catalog_kind = "ANIME";
                    if matches!(self.route, Route::MangaReader | Route::NovelReader) {
                        self.route = Route::Discover;
                    }
                }
                self.persist_settings();
                if v {
                    self.trigger_discover_fetch()
                } else {
                    Task::none()
                }
            }
            Message::ToggleAutoNext(v) => {
                self.settings.auto_next_episode = v;
                self.persist_settings();
                Task::none()
            }
            Message::ResumePlayback(anilist_id, episode) => {
                let summary = self
                    .items
                    .iter()
                    .find(|i| i.id == anilist_id)
                    .cloned()
                    .unwrap_or_else(|| AnimeSummary {
                        id: anilist_id,
                        title: self.resolve_media_title(anilist_id, "Anime"),
                        episodes: None,
                        average_score: None,
                        format: None,
                        media_type: Some("ANIME".into()),
                        cover_image: None,
                        banner_image: None,
                        genres: Vec::new(),
                    });
                self.selected_anime = Some(summary);
                self.update(Message::SelectEpisode(episode))
            }
            Message::ClearPlaybackProgress(anilist_id, episode) => {
                let _ = self.storage.clear_playback_progress(anilist_id, episode);
                self.refresh_recent_activity();
                Task::none()
            }
            Message::ClearMangaProgress(manga_id, chapter_id) => {
                let _ = self.storage.clear_manga_progress(manga_id, &chapter_id);
                self.refresh_recent_activity();
                Task::none()
            }
            Message::ClearNovelProgress(doc_id) => {
                let _ = self.storage.remove_novel_progress(&doc_id);
                self.refresh_recent_activity();
                Task::none()
            }
            Message::OpenRelatedMedia(rel) => {
                let summary = AnimeSummary {
                    id: rel.id,
                    title: rel.title,
                    episodes: None,
                    average_score: None,
                    format: rel.format,
                    media_type: Some(rel.media_type),
                    cover_image: None,
                    banner_image: None,
                    genres: Vec::new(),
                };
                self.update(Message::SelectAnime(summary))
            }
            Message::StepEpisode(delta) => {
                let max_ep = self
                    .selected_details
                    .as_ref()
                    .and_then(|d| d.episodes)
                    .or_else(|| self.selected_anime.as_ref().and_then(|a| a.episodes))
                    .unwrap_or(9999);
                let next_ep = (self.selected_episode as i32 + delta).clamp(1, max_ep as i32) as u32;
                if next_ep != self.selected_episode {
                    self.update(Message::SelectEpisode(next_ep))
                } else {
                    Task::none()
                }
            }
            Message::ToggleMiniPlayer => {
                self.mini_player = !self.mini_player;
                let mini = self.mini_player;
                window::get_latest().and_then(move |id| {
                    let target_size = if mini {
                        Size::new(720.0, 440.0)
                    } else {
                        Size::new(1280.0, 800.0)
                    };
                    let level = if mini {
                        window::Level::AlwaysOnTop
                    } else {
                        window::Level::Normal
                    };
                    Task::batch([
                        window::resize(id, target_size),
                        window::change_level(id, level),
                    ])
                })
            }
            Message::SeekRelative(delta) => {
                let max_dur = self.duration_sec.max(1.0);
                let target = (self.position_sec + delta).clamp(0.0, max_dur);
                self.update(Message::SeekChanged(target))
            }
            Message::MangaReadingModeChanged(mode) => {
                self.settings.manga_reading_mode = mode;
                self.persist_settings();
                self.fetch_manga_pages_for_mode(self.manga_page_idx)
            }
            Message::ToggleMangaDirection => {
                self.settings.manga_direction = if self.settings.manga_direction == "rtl" {
                    "ltr".to_string()
                } else {
                    "rtl".to_string()
                };
                self.persist_settings();
                Task::none()
            }
            Message::MangaZoomDelta(delta) => {
                let next = (self.settings.manga_zoom_pct as i16 + delta).clamp(75, 200) as u16;
                self.settings.manga_zoom_pct = next;
                self.persist_settings();
                Task::none()
            }
            Message::NovelPathChanged(p) => {
                self.novel_path_input = p;
                Task::none()
            }
            Message::OpenLocalNovel => {
                let p = self.novel_path_input.clone();
                self.update(Message::OpenNovelPath(p))
            }
            Message::OpenNovelPath(path) => {
                let extra = [std::path::PathBuf::from(&self.settings.download_dir)];
                match load_local_novel(&path, &extra) {
                    Ok(doc) => {
                        let saved = self.storage.load_novel_progress(&doc.doc_id).ok().flatten();
                        let ch_idx = saved
                            .as_ref()
                            .map(|p| p.chapter_idx as usize)
                            .unwrap_or(0)
                            .min(doc.chapters.len().saturating_sub(1));
                        self.novel_bookmarked = saved.map(|p| p.bookmarked).unwrap_or(false);
                        self.novel_chapter_idx = ch_idx;
                        self.novel_path_input = doc.doc_id.clone();
                        self.novel_doc = Some(doc);
                        self.novel_error = None;
                        self.route = Route::NovelReader;
                        self.save_active_novel_progress();
                    }
                    Err(e) => {
                        self.novel_error = Some(e.to_string());
                        self.route = Route::NovelReader;
                    }
                }
                Task::none()
            }
            Message::NovelPrevChapter => {
                if self.novel_chapter_idx > 0 {
                    self.novel_chapter_idx -= 1;
                    self.save_active_novel_progress();
                }
                Task::none()
            }
            Message::NovelNextChapter => {
                if let Some(doc) = &self.novel_doc {
                    if self.novel_chapter_idx + 1 < doc.chapters.len() {
                        self.novel_chapter_idx += 1;
                        self.save_active_novel_progress();
                    }
                }
                Task::none()
            }
            Message::NovelSelectChapter(idx) => {
                if let Some(doc) = &self.novel_doc {
                    if idx < doc.chapters.len() {
                        self.novel_chapter_idx = idx;
                        self.save_active_novel_progress();
                    }
                }
                Task::none()
            }
            Message::ToggleNovelBookmark => {
                self.novel_bookmarked = !self.novel_bookmarked;
                self.save_active_novel_progress();
                Task::none()
            }
            Message::NovelFontDelta(delta) => {
                self.settings.novel_font_size =
                    (self.settings.novel_font_size as i16 + delta).clamp(12, 32) as u16;
                self.persist_settings();
                Task::none()
            }
            Message::NovelWidthDelta(delta) => {
                self.settings.novel_width =
                    (self.settings.novel_width as i16 + delta).clamp(520, 1100) as u16;
                self.persist_settings();
                Task::none()
            }
            Message::NovelLineSpacingChanged(s) => {
                let pct = match s.as_str() {
                    "1.4x" => 140,
                    "1.8x" => 180,
                    "2.0x" => 200,
                    _ => 160,
                };
                self.settings.novel_line_height_pct = pct;
                self.persist_settings();
                Task::none()
            }
            Message::NovelThemeChanged(t) => {
                self.settings.novel_theme = t;
                self.persist_settings();
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let is_dark = self.settings.theme != "light";
        let accent = self.settings.accent_preset.clone();

        let nav_btn = |label: &'static str, r: Route| {
            let active = self.route == r;
            let ac = accent.clone();
            let prefix = if active { "▸ " } else { "  " };
            button(text(format!("{prefix}{label}")).size(14))
                .style(move |t, st| theme::nav_button_style(t, st, &ac, is_dark, active))
                .padding([8, 12])
                .width(Length::Fill)
                .on_press(Message::Navigate(r))
        };

        let mut side_col = column![
            column![
                text("ZENKAI").size(22),
                text(format!("v{APP_VERSION} · {}", self.settings.accent_preset)).size(11),
            ]
            .spacing(2)
            .padding([0, 4]),
            nav_btn("Discover", Route::Discover),
            nav_btn("Schedule", Route::Schedule),
            nav_btn("My List", Route::Watchlist),
            nav_btn("Details", Route::Details),
        ]
        .spacing(6);
        if !self.settings.anime_only_mode {
            side_col = side_col
                .push(nav_btn("Reader", Route::MangaReader))
                .push(nav_btn("Novels", Route::NovelReader));
        }
        side_col = side_col
            .push(nav_btn("Player", Route::Player))
            .push(nav_btn("Downloads", Route::Downloads))
            .push(nav_btn("Community", Route::Community))
            .push(nav_btn("Ascension", Route::Ascension))
            .push(nav_btn("Diagnostics", Route::Diagnostics))
            .push(nav_btn("Updates", Route::Updates))
            .push(nav_btn("Settings", Route::Settings));

        let ac_side = accent.clone();
        let sidebar = container(side_col)
            .style(move |_| theme::sidebar_style(&ac_side, is_dark))
            .width(Length::Fixed(196.0))
            .height(Length::Fill)
            .padding(14);

        let kind_btn = |label: &'static str, kind: &'static str| {
            let active = self.catalog_kind == kind;
            let ac = accent.clone();
            button(text(label).size(13))
                .style(move |t, st| theme::pill_button_style(t, st, &ac, is_dark, active))
                .padding([7, 14])
                .on_press(Message::SwitchCatalogKind(kind))
        };

        let mut header_row = row![
            text_input("Search anime & manga (Enter for AniList)...", &self.search)
                .on_input(Message::SearchChanged)
                .on_submit(Message::SubmitSearch)
                .padding([8, 12])
                .width(Length::Fill),
            kind_btn("Anime", "ANIME"),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        if !self.settings.anime_only_mode {
            header_row = header_row
                .push(kind_btn("Movies", "MOVIE"))
                .push(kind_btn("Manga", "MANGA"));
        }
        let ac_theme = accent.clone();
        let header = header_row.push(
            button(
                text(if self.settings.theme == "light" {
                    "Dark"
                } else {
                    "Light"
                })
                .size(13),
            )
            .style(move |t, st| theme::pill_button_style(t, st, &ac_theme, is_dark, false))
            .padding([7, 14])
            .on_press(Message::ToggleTheme),
        );

        let ac_welcome = accent.clone();
        let welcome_banner: Option<Element<'_, Message>> = if !self.settings.first_launch_seen {
            Some(
                container(
                    row![
                        column![
                            text("Welcome to Zenkai Desktop (Rust Native)").size(16),
                            text("SQLite v5 + OS Keyring persistence & libmpv 2.2 engine ready. Electron v1.1.1 remains safe."),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                        button("Dismiss").on_press(Message::DismissWelcome),
                    ]
                    .spacing(12),
                )
                .style(move |t| theme::card_style(t, &ac_welcome, is_dark))
                .padding(12)
                .into(),
            )
        } else {
            None
        };

        let body: Element<'_, Message> = match self.route {
            Route::Discover => {
                let mut continue_items = row![].spacing(8);
                let mut has_continue = false;
                for p in self.recent_playback.iter().take(3) {
                    has_continue = true;
                    let title = self.resolve_media_title(p.anilist_id, "Anime");
                    let ac = self.settings.accent_preset.clone();
                    continue_items = continue_items.push(
                        container(
                            row![
                                column![
                                    text(title).size(14),
                                    text(format!("Ep {} · {:.0}s", p.episode, p.position_sec)).size(12),
                                ]
                                .spacing(2),
                                button("Resume")
                                    .on_press(Message::ResumePlayback(p.anilist_id, p.episode)),
                                button("×").on_press(Message::ClearPlaybackProgress(
                                    p.anilist_id,
                                    p.episode
                                )),
                            ]
                            .spacing(6),
                        )
                        .style(move |t| theme::card_style(t, &ac, is_dark))
                        .padding(8),
                    );
                }
                if !self.settings.anime_only_mode {
                    for m in self.recent_manga.iter().take(2) {
                        has_continue = true;
                        let title = self.resolve_media_title(m.manga_id, "Manga");
                        let ac = self.settings.accent_preset.clone();
                        continue_items = continue_items.push(
                            container(
                                row![
                                    column![
                                        text(title).size(14),
                                        text(format!(
                                            "Manga p.{}/{}",
                                            m.page_index + 1,
                                            m.total_pages.max(1)
                                        ))
                                        .size(12),
                                    ]
                                    .spacing(2),
                                    button("×").on_press(Message::ClearMangaProgress(
                                        m.manga_id,
                                        m.chapter_id.clone()
                                    )),
                                ]
                                .spacing(6),
                            )
                            .style(move |t| theme::card_style(t, &ac, is_dark))
                            .padding(8),
                        );
                    }
                    for n in self.recent_novels.iter().take(2) {
                        has_continue = true;
                        let ac = self.settings.accent_preset.clone();
                        continue_items = continue_items.push(
                            container(
                                row![
                                    column![
                                        text(n.title.clone()).size(14),
                                        text(format!(
                                            "Novel Ch. {}{}",
                                            n.chapter_idx + 1,
                                            if n.bookmarked { " ★" } else { "" }
                                        ))
                                        .size(12),
                                    ]
                                    .spacing(2),
                                    button("Read")
                                        .on_press(Message::OpenNovelPath(n.doc_id.clone())),
                                    button("×")
                                        .on_press(Message::ClearNovelProgress(n.doc_id.clone())),
                                ]
                                .spacing(6),
                            )
                            .style(move |t| theme::card_style(t, &ac, is_dark))
                            .padding(8),
                        );
                    }
                }
                let toolbar = row![
                    text(format!(
                        "{} Catalog · Page {}",
                        self.catalog_kind, self.discover_page
                    ))
                    .width(Length::Fill),
                    pick_list(
                        ["TRENDING_DESC", "POPULARITY_DESC", "SCORE_DESC"],
                        Some(self.discover_sort.as_str()),
                        |s| Message::DiscoverSortChanged(s.to_string())
                    ),
                    button("Prev").on_press(Message::DiscoverPage(-1)),
                    button("Next").on_press(Message::DiscoverPage(1)),
                ]
                .spacing(8);
                if self.loading {
                    column![
                        toolbar,
                        text(format!("Loading {} catalog...", self.catalog_kind))
                    ]
                    .spacing(10)
                    .into()
                } else if let Some(err) = &self.error {
                    column![
                        toolbar,
                        text(format!("Discovery error: {err}")),
                        button("Retry").on_press(Message::LoadDiscover),
                    ]
                    .spacing(8)
                    .into()
                } else {
                    let q = self.search.to_lowercase();
                    let filtered: Vec<&AnimeSummary> = self
                        .items
                        .iter()
                        .filter(|i| q.is_empty() || i.title.to_lowercase().contains(&q))
                        .collect();

                    let mut discover_content = column![].spacing(14);

                    if q.is_empty() {
                        if let Some(hero) = filtered.first().copied() {
                            let hero_mtype =
                                hero.media_type.as_deref().unwrap_or(self.catalog_kind);
                            let hero_in_list = self.is_in_watchlist(hero.id, hero_mtype);
                            let ac_hero = accent.clone();
                            let ac_open = accent.clone();
                            let ac_list = accent.clone();

                            let hero_poster: Element<'_, Message> = if let Some(handle) = hero
                                .cover_image
                                .as_ref()
                                .and_then(|u| self.cover_images.get(u))
                            {
                                container(
                                    image(handle.clone())
                                        .width(Length::Fixed(130.0))
                                        .height(Length::Fixed(185.0))
                                        .content_fit(iced::ContentFit::Cover),
                                )
                                .into()
                            } else {
                                container(text("FEATURED").size(12))
                                    .style(move |_| {
                                        theme::poster_placeholder_style(&ac_hero, is_dark)
                                    })
                                    .width(Length::Fixed(130.0))
                                    .height(Length::Fixed(185.0))
                                    .center_x(Length::Fixed(130.0))
                                    .center_y(Length::Fixed(185.0))
                                    .into()
                            };

                            let hero_meta = format!(
                                "{} · {} · ★ {}",
                                hero.format.as_deref().unwrap_or(hero_mtype),
                                hero.episodes
                                    .map_or("Ongoing".into(), |e| format!("{e} eps")),
                                hero.average_score
                                    .map_or("N/A".into(), |s| format!("{s}%")),
                            );
                            let genres_line = if hero.genres.is_empty() {
                                "Trending Now on AniList".to_string()
                            } else {
                                hero.genres.join(" · ")
                            };

                            let ac_box = accent.clone();
                            let hero_card = container(
                                row![
                                    hero_poster,
                                    column![
                                        text("FEATURED SPOTLIGHT").size(11),
                                        text(hero.title.clone()).size(24),
                                        text(hero_meta).size(13),
                                        text(genres_line).size(12),
                                        row![
                                            button(text("▶  Open & Watch").size(14))
                                                .style(move |t, st| theme::pill_button_style(
                                                    t, st, &ac_open, is_dark, true
                                                ))
                                                .padding([9, 18])
                                                .on_press(Message::SelectAnime(hero.clone())),
                                            button(
                                                text(if hero_in_list {
                                                    "✓ In My List"
                                                } else {
                                                    "+ My List"
                                                })
                                                .size(14),
                                            )
                                            .style(move |t, st| theme::pill_button_style(
                                                t,
                                                st,
                                                &ac_list,
                                                is_dark,
                                                hero_in_list
                                            ))
                                            .padding([9, 16])
                                            .on_press(Message::ToggleWatchlist(hero.clone())),
                                        ]
                                        .spacing(10),
                                    ]
                                    .spacing(8)
                                    .width(Length::Fill),
                                ]
                                .spacing(18)
                                .align_y(iced::Alignment::Center),
                            )
                            .style(move |_| theme::hero_banner_style(&ac_box, is_dark))
                            .padding(16)
                            .width(Length::Fill);

                            discover_content = discover_content.push(hero_card);
                        }
                    }

                    let mut grid = column![].spacing(12);
                    for chunk in filtered.chunks(4) {
                        let mut grid_row = row![].spacing(12);
                        for item in chunk {
                            let mtype = item.media_type.as_deref().unwrap_or(self.catalog_kind);
                            let in_list = self.is_in_watchlist(item.id, mtype);
                            let ac_card = accent.clone();
                            let ac_ph = accent.clone();
                            let ac_b1 = accent.clone();
                            let ac_b2 = accent.clone();

                            let poster: Element<'_, Message> = if let Some(handle) = item
                                .cover_image
                                .as_ref()
                                .and_then(|u| self.cover_images.get(u))
                            {
                                image(handle.clone())
                                    .width(Length::Fill)
                                    .height(Length::Fixed(210.0))
                                    .content_fit(iced::ContentFit::Cover)
                                    .into()
                            } else {
                                container(text(item.title.clone()).size(13))
                                    .style(move |_| {
                                        theme::poster_placeholder_style(&ac_ph, is_dark)
                                    })
                                    .width(Length::Fill)
                                    .height(Length::Fixed(210.0))
                                    .padding(10)
                                    .center_y(Length::Fixed(210.0))
                                    .into()
                            };

                            let meta = format!(
                                "{} · {} · ★ {}",
                                item.format.as_deref().unwrap_or(mtype),
                                item.episodes.map_or("?".into(), |e| format!("{e} ep")),
                                item.average_score
                                    .map_or("?".into(), |s| format!("{s}%")),
                            );

                            let card = container(
                                column![
                                    poster,
                                    text(item.title.clone()).size(14),
                                    text(meta).size(11),
                                    row![
                                        button(text("Open").size(12))
                                            .style(move |t, st| theme::pill_button_style(
                                                t, st, &ac_b1, is_dark, true
                                            ))
                                            .padding([6, 12])
                                            .width(Length::Fill)
                                            .on_press(Message::SelectAnime((*item).clone())),
                                        button(text(if in_list { "✓" } else { "+" }).size(12))
                                            .style(move |t, st| theme::pill_button_style(
                                                t, st, &ac_b2, is_dark, in_list
                                            ))
                                            .padding([6, 10])
                                            .on_press(Message::ToggleWatchlist((*item).clone())),
                                    ]
                                    .spacing(6),
                                ]
                                .spacing(6),
                            )
                            .style(move |t| theme::card_style(t, &ac_card, is_dark))
                            .padding(10)
                            .width(Length::FillPortion(1));

                            grid_row = grid_row.push(card);
                        }
                        for _ in chunk.len()..4 {
                            grid_row = grid_row.push(
                                container(text(""))
                                    .width(Length::FillPortion(1))
                                    .padding(10),
                            );
                        }
                        grid = grid.push(grid_row);
                    }
                    discover_content = discover_content.push(grid);

                    let mut col = column![toolbar];
                    if has_continue {
                        col = col
                            .push(text("Continue Watching & Reading").size(15))
                            .push(continue_items);
                    }
                    col.push(scrollable(
                        discover_content.padding(iced::Padding {
                            right: 12.0,
                            ..iced::Padding::ZERO
                        }),
                    ))
                    .spacing(10)
                    .into()
                }
            }
            Route::Schedule => {
                if let Some(err) = &self.schedule_error {
                    text(format!("Schedule error: {err}")).into()
                } else if self.schedule.is_empty() {
                    text("Loading upcoming airing schedule...").into()
                } else {
                    let list = self
                        .schedule
                        .iter()
                        .fold(column![].spacing(6), |col, entry| {
                            col.push(text(format!(
                                "{} — Ep {} (Unix {})",
                                entry.title, entry.episode, entry.airing_at
                            )))
                        });
                    scrollable(list).into()
                }
            }
            Route::Watchlist => {
                let mut col = column![text("My List (SQLite Watchlist + AniList Sync)").size(20)]
                    .spacing(8);
                if let Some(msg) = &self.watchlist_sync_msg {
                    col = col.push(text(msg).size(12));
                }
                if self.watchlist.is_empty() {
                    col = col.push(text(
                        "No saved titles yet. Click '+ List' on Discover to track Anime or Manga.",
                    ));
                    col.into()
                } else {
                    let list = self.watchlist.iter().fold(column![].spacing(8), |c, w| {
                        let mid = w.media_id;
                        let mtype = w.media_type.clone();
                        let summary = AnimeSummary {
                            id: w.media_id,
                            title: w.title.clone(),
                            episodes: None,
                            average_score: None,
                            format: None,
                            media_type: Some(w.media_type.clone()),
                            cover_image: None,
                            banner_image: None,
                            genres: Vec::new(),
                        };
                        c.push(
                            row![
                                text(format!(
                                    "{} [{} · ep/ch {}]",
                                    w.title, w.media_type, w.progress
                                ))
                                .width(Length::Fill),
                                pick_list(
                                    ["WATCHING", "PLANNING", "COMPLETED", "PAUSED", "DROPPED"],
                                    Some(w.list_status.as_str()),
                                    move |st| Message::UpdateWatchlistStatus(
                                        mid,
                                        mtype.clone(),
                                        st.to_string()
                                    )
                                ),
                                button("Open").on_press(Message::SelectAnime(summary)),
                                button("Remove").on_press(Message::RemoveWatchlist(
                                    w.media_id,
                                    w.media_type.clone()
                                )),
                            ]
                            .spacing(8),
                        )
                    });
                    col.push(scrollable(list)).into()
                }
            }
            Route::Details => {
                if let Some(anime) = &self.selected_anime {
                    let total_eps = anime.episodes.unwrap_or(12).min(24);
                    let mut ep_row = row![].spacing(6);
                    for ep in 1..=total_eps.min(8) {
                        ep_row = ep_row.push(
                            button(text(format!("Ep {ep}"))).on_press(Message::SelectEpisode(ep)),
                        );
                    }
                    let mtype = anime.media_type.as_deref().unwrap_or(self.catalog_kind);
                    let in_list = self.is_in_watchlist(anime.id, mtype);
                    let mut col = column![
                        row![
                            text(&anime.title).size(22).width(Length::Fill),
                            button(if in_list {
                                "Remove from List"
                            } else {
                                "Add to My List"
                            })
                            .on_press(Message::ToggleWatchlist(anime.clone())),
                        ]
                        .spacing(8),
                        text(format!(
                            "AniList ID: {} · Format: {} · Units: {}",
                            anime.id,
                            anime.format.as_deref().unwrap_or("TV"),
                            anime.episodes.map_or("?".into(), |e| e.to_string())
                        )),
                        text(
                            self.selected_details
                                .as_ref()
                                .map(|d| {
                                    let genres = d.genres.join(", ");
                                    let desc: String = d.description.chars().take(280).collect();
                                    format!(
                                        "{} · {} ({})\n{}",
                                        d.status.as_deref().unwrap_or("UNKNOWN"),
                                        d.season_year.map_or("?".into(), |y| y.to_string()),
                                        genres,
                                        desc
                                    )
                                })
                                .unwrap_or_else(|| "Loading AniList details...".into())
                        ),
                    ]
                    .spacing(12);
                    if let Some(d) = &self.selected_details {
                        if let Some(next) = &d.next_airing_episode {
                            let ac = self.settings.accent_preset.clone();
                            col = col.push(
                                container(text(format!(
                                    "● Episode {} {}",
                                    next.episode,
                                    Self::format_airing_countdown(next.airing_at)
                                )))
                                .style(move |t| theme::card_style(t, &ac, is_dark))
                                .padding(8),
                            );
                        }
                        if !d.relations.is_empty() {
                            let mut rel_col = column![].spacing(6);
                            let mut pair_row = row![].spacing(8);
                            for (idx, rel) in d.relations.iter().take(4).enumerate() {
                                let short_title: String = if rel.title.chars().count() > 28 {
                                    format!("{}…", rel.title.chars().take(27).collect::<String>())
                                } else {
                                    rel.title.clone()
                                };
                                let label = if rel.media_type == "ANIME"
                                    && rel.relation_type == "ADAPTATION"
                                {
                                    format!("▶ Watch Anime: {short_title}")
                                } else if rel.media_type == "MANGA"
                                    && rel.relation_type == "ADAPTATION"
                                {
                                    format!("Read Manga: {short_title}")
                                } else {
                                    format!("{}: {short_title}", rel.relation_type)
                                };
                                pair_row = pair_row.push(
                                    button(text(label).size(13))
                                        .style(button::secondary)
                                        .on_press(Message::OpenRelatedMedia(rel.clone())),
                                );
                                if idx % 2 == 1 {
                                    rel_col = rel_col.push(pair_row);
                                    pair_row = row![].spacing(8);
                                }
                            }
                            if d.relations.iter().take(4).count() % 2 == 1 {
                                rel_col = rel_col.push(pair_row);
                            }
                            col = col.push(text("Related & Adaptations:")).push(rel_col);
                        }
                    }
                    if mtype != "MANGA" {
                        col = col.push(text("Select Episode to Play:")).push(ep_row);
                    }
                    if mtype == "MANGA" {
                        col = col.push(
                            button(if self.loading_chapters {
                                "Loading MangaDex Chapters..."
                            } else {
                                "Load MangaDex Chapters"
                            })
                            .on_press(Message::LoadMangaChapters(anime.title.clone())),
                        );
                        if let Some(err) = &self.manga_error {
                            col = col.push(text(format!("MangaDex error: {err}")));
                        } else if !self.loading_chapters && !self.manga_chapters.is_empty() {
                            let ch_list =
                                self.manga_chapters
                                    .iter()
                                    .fold(column![].spacing(6), |c, ch| {
                                        c.push(
                                            row![
                                                text(format!(
                                                    "Ch. {} — {} ({} pages)",
                                                    ch.chapter,
                                                    if ch.title.is_empty() {
                                                        "Untitled"
                                                    } else {
                                                        &ch.title
                                                    },
                                                    ch.pages
                                                ))
                                                .width(Length::Fill),
                                                button("Read")
                                                    .on_press(Message::OpenMangaChapter(ch.clone())),
                                            ]
                                            .spacing(8),
                                        )
                                    });
                            col = col.push(scrollable(ch_list));
                        }
                    }
                    col.into()
                } else {
                    text("Select a title from Discover to view details and episodes.").into()
                }
            }
            Route::MangaReader => {
                let title = self
                    .active_chapter
                    .as_ref()
                    .map(|c| format!("Chapter {} — {}", c.chapter, c.title))
                    .unwrap_or_else(|| "Manga Reader (Select a chapter in Details)".to_string());
                let zoom_w = if self.manga_fit_width {
                    760.0 * (self.settings.manga_zoom_pct as f32 / 100.0)
                } else {
                    620.0 * (self.settings.manga_zoom_pct as f32 / 100.0)
                };
                let page_view: Element<'_, Message> = if self.manga_page_image.is_some()
                    || self.manga_page_cache.contains_key(&self.manga_page_idx)
                {
                    match self.settings.manga_reading_mode.as_str() {
                        "strip" => {
                            let mut strip_col = column![].spacing(10);
                            for idx in 0..self.manga_page_urls.len() {
                                if let Some(h) = self.manga_page_cache.get(&idx) {
                                    strip_col = strip_col.push(
                                        container(
                                            image::Image::new(h.clone())
                                                .width(Length::Fixed(zoom_w)),
                                        )
                                        .padding(4),
                                    );
                                }
                            }
                            scrollable(strip_col).into()
                        }
                        "double" => {
                            let left_h = self
                                .manga_page_cache
                                .get(&self.manga_page_idx)
                                .cloned()
                                .or_else(|| self.manga_page_image.clone());
                            let right_h = self.manga_page_cache.get(&(self.manga_page_idx + 1)).cloned();
                            let half_w = Length::Fixed((zoom_w * 0.62).max(320.0));
                            let (first_h, second_h) = if self.settings.manga_direction == "rtl" {
                                (right_h, left_h)
                            } else {
                                (left_h, right_h)
                            };
                            let mut spread = row![].spacing(10);
                            if let Some(h) = first_h {
                                spread = spread.push(image::Image::new(h).width(half_w));
                            }
                            if let Some(h) = second_h {
                                spread = spread.push(image::Image::new(h).width(half_w));
                            }
                            scrollable(container(spread).padding(8)).into()
                        }
                        _ => {
                            let img_w = if self.manga_fit_width && self.settings.manga_zoom_pct == 100
                            {
                                Length::Fill
                            } else {
                                Length::Fixed(zoom_w)
                            };
                            let h = self
                                .manga_page_cache
                                .get(&self.manga_page_idx)
                                .cloned()
                                .or_else(|| self.manga_page_image.clone());
                            if let Some(handle) = h {
                                scrollable(
                                    container(image::Image::new(handle).width(img_w)).padding(8),
                                )
                                .into()
                            } else {
                                text("Loading page...").into()
                            }
                        }
                    }
                } else if self.loading_manga_page {
                    text("Fetching page from MangaDex@Home...").into()
                } else if let Some(err) = &self.manga_reader_error {
                    column![
                        text(format!("Reader error: {err}")),
                        button("Retry Page").on_press(Message::RetryMangaPage),
                    ]
                    .spacing(8)
                    .into()
                } else {
                    text("Open a Manga in Discover -> Load MangaDex Chapters -> Read.").into()
                };
                let rtl = self.settings.manga_direction == "rtl";
                column![
                    row![
                        text(title).size(18).width(Length::Fill),
                        button("Prev Ch").on_press(Message::PrevMangaChapter),
                        button("Next Ch").on_press(Message::NextMangaChapter),
                        pick_list(
                            ["single", "strip", "double"],
                            Some(self.settings.manga_reading_mode.as_str()),
                            |s| Message::MangaReadingModeChanged(s.to_string())
                        ),
                        button(if rtl { "RTL ←" } else { "LTR →" })
                            .on_press(Message::ToggleMangaDirection),
                        button("-").on_press(Message::MangaZoomDelta(-25)),
                        text(format!("{}%", self.settings.manga_zoom_pct)),
                        button("+").on_press(Message::MangaZoomDelta(25)),
                    ]
                    .spacing(6),
                    row![
                        button(if self.manga_fit_width {
                            "Original"
                        } else {
                            "Fit Width"
                        })
                        .on_press(Message::ToggleMangaFit),
                        button(if self.manga_reader_dark {
                            "Paper"
                        } else {
                            "Dark"
                        })
                        .on_press(Message::ToggleMangaDark),
                        button("Prev Page").on_press(Message::PrevMangaPage),
                        text(format!(
                            "Page {}/{} · Keys: ←/→ or J/K",
                            if self.manga_page_urls.is_empty() {
                                0
                            } else {
                                self.manga_page_idx + 1
                            },
                            self.manga_page_urls.len()
                        )),
                        button("Next Page").on_press(Message::NextMangaPage),
                    ]
                    .spacing(8),
                    page_view,
                ]
                .spacing(10)
                .into()
            }
            Route::NovelReader => {
                let spacing_label = match self.settings.novel_line_height_pct {
                    140 => "1.4x",
                    180 => "1.8x",
                    200 => "2.0x",
                    _ => "1.6x",
                };
                let top_bar = row![
                    text_input(
                        "Enter safe local .txt, .md, or .html novel file path...",
                        &self.novel_path_input
                    )
                    .on_input(Message::NovelPathChanged)
                    .on_submit(Message::OpenLocalNovel)
                    .width(Length::Fill),
                    button("Open Novel").on_press(Message::OpenLocalNovel),
                ]
                .spacing(8);

                let prefs_bar = row![
                    button("A-").on_press(Message::NovelFontDelta(-2)),
                    text(format!("{}px", self.settings.novel_font_size)),
                    button("A+").on_press(Message::NovelFontDelta(2)),
                    button("W-").on_press(Message::NovelWidthDelta(-60)),
                    text(format!("{}px", self.settings.novel_width)),
                    button("W+").on_press(Message::NovelWidthDelta(60)),
                    pick_list(
                        ["1.4x", "1.6x", "1.8x", "2.0x"],
                        Some(spacing_label),
                        |s| Message::NovelLineSpacingChanged(s.to_string())
                    ),
                    pick_list(
                        ["dark", "sepia", "paper"],
                        Some(self.settings.novel_theme.as_str()),
                        |s| Message::NovelThemeChanged(s.to_string())
                    ),
                    button(if self.novel_bookmarked {
                        "★ Bookmarked"
                    } else {
                        "☆ Bookmark"
                    })
                    .on_press(Message::ToggleNovelBookmark),
                ]
                .spacing(6);

                let mut col = column![text("Novel Reader (Safe Local .txt / .md / .html)").size(20), top_bar, prefs_bar].spacing(10);
                if let Some(err) = &self.novel_error {
                    col = col.push(text(format!("Novel error: {err}")));
                }
                if let Some(doc) = &self.novel_doc {
                    let ch_titles: Vec<String> =
                        doc.chapters.iter().map(|c| c.title.clone()).collect();
                    let active_ch = doc.chapters.get(self.novel_chapter_idx);
                    let active_title = active_ch.map(|c| c.title.clone());
                    let nav_bar = row![
                        button("Prev Ch").on_press(Message::NovelPrevChapter),
                        pick_list(ch_titles, active_title.clone(), move |chosen| {
                            let idx = doc
                                .chapters
                                .iter()
                                .position(|c| c.title == chosen)
                                .unwrap_or(0);
                            Message::NovelSelectChapter(idx)
                        })
                        .width(Length::Fill),
                        text(format!(
                            "Ch {}/{}",
                            self.novel_chapter_idx + 1,
                            doc.chapters.len()
                        )),
                        button("Next Ch").on_press(Message::NovelNextChapter),
                    ]
                    .spacing(8);
                    col = col.push(nav_bar);

                    if let Some(ch) = active_ch {
                        let novel_theme = self.settings.novel_theme.clone();
                        let font_sz = self.settings.novel_font_size;
                        let line_h = iced::widget::text::LineHeight::Relative(
                            self.settings.novel_line_height_pct as f32 / 100.0,
                        );
                        let surface = container(
                            column![
                                text(format!("{} — {}", doc.title, ch.title)).size(font_sz + 4),
                                text(&ch.body).size(font_sz).line_height(line_h),
                            ]
                            .spacing(14),
                        )
                        .style(move |_| theme::novel_surface_style(&novel_theme))
                        .width(Length::Fixed(self.settings.novel_width as f32))
                        .padding(24);
                        col = col.push(scrollable(surface));
                    }
                } else {
                    let mut recent_col = column![
                        text("Load any local .txt, .md, or stripped .html light novel file safely (HTML scripts are removed; max 10 MiB).").size(14),
                    ]
                    .spacing(6);
                    for np in &self.recent_novels {
                        recent_col = recent_col.push(
                            row![
                                text(format!(
                                    "{} · Ch. {}{}",
                                    np.title,
                                    np.chapter_idx + 1,
                                    if np.bookmarked { " ★" } else { "" }
                                ))
                                .width(Length::Fill),
                                button("Resume").on_press(Message::OpenNovelPath(np.doc_id.clone())),
                            ]
                            .spacing(8),
                        );
                    }
                    col = col.push(recent_col);
                }
                col.into()
            }
            Route::Player => {
                let video_area: Element<'_, Message> = if let Some(handle) = &self.video_frame {
                    container(image::Image::new(handle.clone()).width(Length::Fill))
                        .padding(8)
                        .into()
                } else {
                    let msg = self.mpv_error.as_deref().unwrap_or(if self.mpv_ready {
                        "libmpv 2.2 ready — click 'Load Sample 720p' or enter a stream/file URL"
                    } else {
                        "BLOCKED: libmpv shared library not installed on host"
                    });
                    container(text(msg)).padding(24).width(Length::Fill).into()
                };

                column![
                    row![
                        text(format!(
                            "Player — {} (Episode {})",
                            self.selected_anime
                                .as_ref()
                                .map(|a| a.title.as_str())
                                .unwrap_or("Local / Stream Playback"),
                            self.selected_episode
                        ))
                        .size(20)
                        .width(Length::Fill),
                        button("Prev Ep").on_press(Message::StepEpisode(-1)),
                        button("Next Ep").on_press(Message::StepEpisode(1)),
                        toggler(self.settings.auto_next_episode)
                            .label("Auto-Next")
                            .on_toggle(Message::ToggleAutoNext),
                        button(if self.mini_player {
                            "Full Window"
                        } else {
                            "Mini PiP"
                        })
                        .on_press(Message::ToggleMiniPlayer),
                    ]
                    .spacing(8),
                    row![
                        text_input("https://...m3u8 or /path/to/video.mp4", &self.media_url)
                            .on_input(Message::MediaUrlChanged)
                            .on_submit(Message::LoadMediaUrl)
                            .width(Length::Fill),
                        button("Load").on_press(Message::LoadMediaUrl),
                        button("Load Sample 720p").on_press(Message::LoadSampleClip),
                    ]
                    .spacing(8),
                    row![
                        text_input("External subtitle (.srt / .ass)...", &self.ext_sub_input)
                            .on_input(Message::ExtSubInputChanged)
                            .on_submit(Message::LoadExtSub)
                            .width(Length::Fill),
                        button("Add Sub").on_press(Message::LoadExtSub),
                    ]
                    .spacing(8),
                    video_area,
                    row![
                        button(if self.playing { "Pause" } else { "Play" })
                            .on_press(Message::TogglePlayPause),
                        button(if self.muted { "Unmute" } else { "Mute" })
                            .on_press(Message::ToggleMute),
                        button(if self.fullscreen {
                            "Exit Fullscreen"
                        } else {
                            "Fullscreen"
                        })
                        .on_press(Message::ToggleFullscreen),
                        text(format!(
                            "{:.1}s / {:.1}s{}{}",
                            self.position_sec,
                            self.duration_sec,
                            if self.buffering { " [Buffering]" } else { "" },
                            if self.hwdec_active.is_empty() {
                                String::new()
                            } else {
                                format!(" · hwdec:{}", self.hwdec_active)
                            }
                        )),
                        slider(
                            0.0..=self.duration_sec.max(1.0),
                            self.position_sec,
                            Message::SeekChanged
                        ),
                    ]
                    .spacing(10),
                    row![
                        text(format!("Vol: {:.0}%", self.volume)),
                        slider(0.0..=100.0, self.volume, Message::VolumeChanged),
                        pick_list(
                            ["0.5x", "1.0x", "1.25x", "1.5x", "2.0x"],
                            Some(self.speed.as_str()),
                            |s| Message::SpeedChanged(s.to_string())
                        ),
                        pick_list(
                            if self.available_audio_tracks.is_empty() {
                                vec!["None".to_string()]
                            } else {
                                self.available_audio_tracks.clone()
                            },
                            Some(if self.available_audio_tracks.is_empty() {
                                "None".to_string()
                            } else {
                                self.audio_track.clone()
                            }),
                            Message::AudioTrackChanged
                        ),
                        pick_list(
                            self.available_sub_tracks.clone(),
                            Some(self.sub_track.clone()),
                            Message::SubTrackChanged
                        ),
                        text(format!("Sub delay: {:+.1}s", self.sub_delay_sec)),
                        button("-0.5s").on_press(Message::SubDelayChanged(-0.5)),
                        button("0s").on_press(Message::SubDelayChanged(0.0)),
                        button("+0.5s").on_press(Message::SubDelayChanged(0.5)),
                        pick_list(
                            [
                                "off",
                                "fast",
                                "denoise",
                                "modeA",
                                "modeB",
                                "modeC",
                                "modeAA",
                                "sobel2x_prototype",
                            ],
                            Some(self.settings.upscale_mode.as_str()),
                            |s| Message::UpscaleModeChanged(s.to_string())
                        ),
                        toggler(self.ai_upscale_manual_override)
                            .label("Force >720p AI (may drop below 24 FPS on iGPU)")
                            .on_toggle(Message::ToggleUpscaleOverride),
                    ]
                    .spacing(8),
                    text(if self.player_perf_note.is_empty() {
                        "Space: Play/Pause · ←/→: ±10s · ↑/↓: Vol · M: Mute · F: Fullscreen".to_string()
                    } else {
                        format!(
                            "{} | Shortcuts: Space / ←→ / ↑↓ / M / F",
                            self.player_perf_note
                        )
                    })
                    .size(12),
                ]
                .spacing(10)
                .into()
            }
            Route::Downloads => {
                let title_hint = self
                    .selected_anime
                    .as_ref()
                    .map(|a| format!("{}-ep{}", a.title, self.selected_episode))
                    .unwrap_or_else(|| format!("episode-{}", self.selected_episode));
                let mut col = column![
                    text("Downloads (Resumable HLS / MP4 over SSRF-Guarded HTTP)").size(20),
                    row![
                        text_input("https://... (.m3u8 or .mp4 URL)", &self.download_url_input)
                            .on_input(Message::DownloadUrlChanged)
                            .width(Length::Fill),
                        button("Download").on_press(Message::StartDownload(
                            title_hint,
                            self.download_url_input.clone()
                        )),
                    ]
                    .spacing(8),
                ]
                .spacing(10);
                if let Some(msg) = &self.download_status_msg {
                    col = col.push(text(msg));
                }
                if self.downloads.is_empty() {
                    col = col.push(text(
                        "No downloads recorded in SQLite yet. Paste an HTTPS media URL above or import from Electron in Settings.",
                    ));
                } else {
                    let list = self.downloads.iter().fold(column![].spacing(8), |c, d| {
                        let frac = if d.total > 0 {
                            (d.bytes as f32 / d.total as f32).clamp(0.0, 1.0)
                        } else if d.status == "completed" {
                            1.0
                        } else {
                            0.0
                        };
                        let mut r = row![
                            column![
                                text(format!("{} [{} · {} B]", d.name, d.status, d.bytes)),
                                progress_bar(0.0..=1.0, frac),
                            ]
                            .width(Length::Fill),
                        ]
                        .spacing(10);
                        if d.status == "downloading" {
                            r = r.push(
                                button("Cancel").on_press(Message::CancelDownload(d.id.clone())),
                            );
                        } else if (d.status == "failed" || d.status == "cancelled")
                            && d.source_url.is_some()
                        {
                            r = r.push(
                                button("Retry").on_press(Message::RetryDownload(d.id.clone())),
                            );
                        }
                        r = r.push(button("Remove").on_press(Message::RemoveDownload(d.id.clone())));
                        c.push(r)
                    });
                    col = col.push(scrollable(list));
                }
                col.into()
            }
            Route::Community => {
                let mut col = column![
                    row![
                        text(format!("Community Feed · Page {}", self.community_page))
                            .size(20)
                            .width(Length::Fill),
                        button("General").on_press(Message::RefreshCommunity("General".into())),
                        button("Episode Talk")
                            .on_press(Message::RefreshCommunity("Episode Talk".into())),
                        button("All").on_press(Message::RefreshCommunity("All".into())),
                        button("Prev").on_press(Message::CommunityPage(-1)),
                        button("Next").on_press(Message::CommunityPage(1)),
                    ]
                    .spacing(8),
                    row![
                        text_input("Post title...", &self.community_post_title)
                            .on_input(Message::CommunityPostTitleChanged)
                            .width(Length::FillPortion(1)),
                        text_input("Write a post (requires Supabase sign-in in Settings)...", &self.community_post_body)
                            .on_input(Message::CommunityPostBodyChanged)
                            .width(Length::FillPortion(2)),
                        button("Publish").on_press(Message::SubmitCommunityPost),
                    ]
                    .spacing(8),
                    text("Note: WatchParty/Call WebRTC rooms, NovelReader & Embed third-party iframes stay isolated in the Electron fallback.")
                        .size(12),
                ]
                .spacing(10);
                if let Some(msg) = &self.community_post_status {
                    col = col.push(text(msg).size(12));
                }
                if self.loading_community {
                    col = col.push(text("Fetching Supabase community posts..."));
                } else if let Some(err) = &self.community_error {
                    col = col.push(text(format!("Community fetch error: {err}")));
                } else if self.community_posts.is_empty() {
                    col = col.push(text("No community posts found on this page."));
                } else {
                    let list = self.community_posts.iter().fold(column![].spacing(8), |c, p| {
                        c.push(
                            column![
                                text(format!(
                                    "{} — {} [{}] · ♥ {}",
                                    p.title, p.username, p.category, p.likes
                                )),
                                text(p.content.chars().take(180).collect::<String>()).size(13),
                            ]
                            .spacing(2),
                        )
                    });
                    col = col.push(scrollable(list));
                }
                col.into()
            }
            Route::Ascension => column![
                text("Ascension Hunter Progression (SQLite v4 Persistent)").size(20),
                text(format!("Rank: {}", self.ascension.rank_name)).size(18),
                text(format!(
                    "Level {} · Total XP: {} (Next level at {} XP)",
                    self.ascension.level,
                    self.ascension.xp,
                    self.ascension.level * 250
                )),
                progress_bar(0.0..=250.0, (self.ascension.xp % 250) as f32),
                text(format!(
                    "Verified Activity: {} Episodes Launched (+50 XP each) · {} Manga Chapters Opened (+25 XP each)",
                    self.ascension.episodes_watched,
                    self.ascension.chapters_read
                )),
            ]
            .spacing(10)
            .into(),
            Route::Diagnostics => {
                let mut col = column![
                    text("GPU, Media & OS Diagnostics").size(20),
                    text(format!(
                        "OS: {} ({}) | Tray: {} | Discord IPC socket: {} | Window: {}x{}",
                        self.platform_caps.os,
                        self.platform_caps.arch,
                        self.platform_caps.desktop_tray_indicator_present,
                        self.platform_caps.discord_ipc_socket_present,
                        self.window_state.width,
                        self.window_state.height
                    )),
                    text(format!("libmpv runtime loaded: {}", self.mpv_ready)),
                    text(format!(
                        "SQLite schema v{}",
                        self.storage.schema_version().unwrap_or(0)
                    )),
                ]
                .spacing(8);
                for g in &self.gpus {
                    col = col.push(text(format!(
                        "GPU: {} [{}] backend={} init={} buf={} wgsl={}",
                        g.name,
                        g.device_type,
                        g.backend,
                        g.device_initialized,
                        g.buffer_allocated,
                        g.wgsl_compiled
                    )));
                }
                col.into()
            }
            Route::Updates => {
                let mut col = column![
                    text("Software Updates").size(20),
                    text(format!(
                        "Current: v{APP_VERSION} · Channel: {}",
                        self.settings.channel
                    )),
                    button(if self.checking_updates {
                        "Checking..."
                    } else {
                        "Check GitHub Releases"
                    })
                    .on_press(Message::CheckUpdates),
                ]
                .spacing(10);
                if let Some(err) = &self.update_error {
                    col = col.push(text(format!("Update check error: {err}")));
                }
                if let Some(info) = &self.update_info {
                    col = col.push(text(format!(
                        "Latest: {} · Update available: {}",
                        info.available_version.as_deref().unwrap_or("unknown"),
                        info.update_available
                    )));
                    if let Some(def) = &info.deferred_reason {
                        col = col.push(text(def));
                    }
                }
                // Signed update server (Phase 8.5 GUI updater): manifest
                // signature, platform/arch, expiry, anti-downgrade and
                // anti-replay are all verified before anything is downloaded.
                col = col.push(text("── Signed update server ──"));
                match &self.settings.update_server_url {
                    Some(url) if !url.trim().is_empty() => {
                        col = col.push(text(format!("Server: {url}")));
                    }
                    _ => col = col.push(text(
                        "No signed update server URL configured (carried over from Electron settings)",
                    )),
                }
                let checking = matches!(self.signed_update, SignedUpdateUiState::Checking);
                col = col.push(
                    button(if checking {
                        "Checking..."
                    } else {
                        "Check Signed Update Server"
                    })
                    .on_press_maybe(if checking {
                        None
                    } else {
                        Some(Message::CheckSignedUpdate)
                    }),
                );
                match &self.signed_update {
                    SignedUpdateUiState::Idle => {}
                    SignedUpdateUiState::Checking => {
                        col = col.push(text("Verifying signed manifest (signature, platform, expiry, replay)…"));
                    }
                    SignedUpdateUiState::Offered { version } => {
                        col = col.push(text(format!(
                            "Signed update v{version} verified against the embedded release key"
                        )));
                        col = col.push(text(
                            "Installing replaces the running binary and runs a health check; \
                             if the check fails, the previous version is restored automatically.",
                        ));
                        col = col.push(
                            button(text(format!("Download && Install v{version}")))
                                .on_press(Message::InstallSignedUpdate),
                        );
                    }
                    SignedUpdateUiState::Deferred { reason } => {
                        col = col.push(text(format!("Update deferred: {reason}")));
                    }
                    SignedUpdateUiState::Downloading => {
                        col = col.push(text("Downloading update artifact (digest-verified)…"));
                    }
                    SignedUpdateUiState::Installing => {
                        col = col.push(text("Installing update…"));
                    }
                    SignedUpdateUiState::Updated { version } => {
                        col = col.push(text(format!(
                            "Updated to v{version}. Restart the application to run the new version."
                        )));
                    }
                    SignedUpdateUiState::RolledBack { version, error } => {
                        col = col.push(text(format!(
                            "Update to v{version} FAILED and was rolled back: {error}"
                        )));
                    }
                    SignedUpdateUiState::Failed { error } => {
                        col = col.push(text(format!("Signed update failed: {error}")));
                    }
                }
                col.into()
            }
            Route::Settings => {
                let mut col = column![
                    text("Settings (SQLite v5 Persisted)").size(20),
                    row![
                        text("Accent Preset:"),
                        pick_list(
                            ["cyan", "crimson", "gold", "violet", "sakura"],
                            Some(self.settings.accent_preset.as_str()),
                            |s| Message::AccentPresetChanged(s.to_string())
                        ),
                        toggler(self.settings.anime_only_mode)
                            .label("Anime-Only Mode")
                            .on_toggle(Message::ToggleAnimeOnlyMode),
                        toggler(self.settings.auto_next_episode)
                            .label("Auto-Next Episode")
                            .on_toggle(Message::ToggleAutoNext),
                    ]
                    .spacing(10),
                    toggler(self.settings.hw_decode)
                        .label("Hardware Video Decode (vaapi/auto-safe)")
                        .on_toggle(Message::ToggleHwDecode),
                    toggler(self.settings.ai_upscale)
                        .label("GPU Super-Resolution (Anime4K CNNx2M / Sobel2x WGSL)")
                        .on_toggle(Message::ToggleAiUpscale),
                    pick_list(
                        ["high-performance", "power-saving", "auto"],
                        Some(self.settings.gpu_preference.as_str()),
                        |s| Message::GpuPrefChanged(s.to_string())
                    ),
                    pick_list(
                        ["stable", "beta", "internal"],
                        Some(self.settings.channel.as_str()),
                        |s| Message::ChannelChanged(s.to_string())
                    ),
                    row![
                        text_input("Download directory...", &self.download_dir_input)
                            .on_input(Message::DownloadDirChanged)
                            .width(Length::Fill),
                        button("Save Dir").on_press(Message::ApplyDownloadDir),
                    ]
                    .spacing(8),
                    row![
                        button("Import Electron userData (Backup + Idempotent)")
                            .on_press(Message::ImportElectronData),
                        button("Open Electron Isolated Fallback (WatchParty/WebRTC)")
                            .on_press(Message::LaunchIsolatedWebFallback),
                    ]
                    .spacing(8),
                    text("AniList Auth (Verified before OS Keyring Save)").size(16),
                    row![
                        text_input("Paste AniList Bearer token...", &self.anilist_token_input)
                            .on_input(Message::AnilistTokenInputChanged)
                            .width(Length::Fill),
                        button("Verify & Save Keyring").on_press(Message::ConnectAnilistToken),
                        button("Sign Out").on_press(Message::SignOutAuth),
                    ]
                    .spacing(8),
                    text("Supabase Community Auth (OS Keyring Protected)").size(16),
                    row![
                        text_input("Supabase email...", &self.supabase_email_input)
                            .on_input(Message::SupabaseEmailChanged)
                            .width(Length::Fill),
                        text_input("Password...", &self.supabase_password_input)
                            .on_input(Message::SupabasePasswordChanged)
                            .secure(true)
                            .width(Length::Fill),
                        button("Sign In").on_press(Message::SignInSupabase),
                        button("Sign Out").on_press(Message::SignOutSupabase),
                    ]
                    .spacing(8),
                ]
                .spacing(10);
                if let Some(msg) = &self.auth_status {
                    col = col.push(text(msg));
                }
                if let Some(v) = &self.auth_viewer {
                    col = col.push(text(format!("Authenticated: {} (ID {})", v.name, v.id)));
                }
                if let Some(msg) = &self.supabase_status {
                    col = col.push(text(msg));
                }
                if let Some(msg) = &self.migration_status {
                    col = col.push(text(msg));
                }
                if let Some(msg) = &self.fallback_status {
                    col = col.push(text(msg));
                }
                col.into()
            }
        };

        let mut content = column![header];
        if let Some(banner) = welcome_banner {
            content = content.push(banner);
        }
        if let Some(notice) = self.storage_notice.as_deref() {
            let notice_accent = self.settings.accent_preset.clone();
            content = content.push(
                container(
                    row![
                        text(format!("Storage notice: {notice}")).width(Length::Fill),
                        button("Dismiss").on_press(Message::DismissStorageNotice),
                    ]
                    .spacing(12),
                )
                .style(move |t| theme::card_style(t, &notice_accent, is_dark))
                .padding(10),
            );
        }
        content = content.push(body);

        let content_area = container(content.spacing(14))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(16);
        if self.mini_player {
            content_area.into()
        } else {
            row![sidebar, content_area].into()
        }
    }
}

fn cli_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|p| args.get(p + 1))
        .cloned()
}

/// Full signed-update application flow: verify manifest signature with the
/// embedded public key (platform/arch, expiry, anti-downgrade, anti-replay),
/// verify artifact SHA-256, stage + activate with automatic rollback on a
/// failed health check, then persist the anti-replay sequence only on success.
fn apply_signed_update_cli(args: &[String]) -> anyhow::Result<()> {
    use zenkai_core::updater::verify_signed_manifest_with_keys;
    let manifest_path = std::path::PathBuf::from(
        cli_flag_value(args, "--manifest")
            .ok_or_else(|| anyhow::anyhow!("--apply-update requires --manifest <file>"))?,
    );
    let signature_path = std::path::PathBuf::from(
        cli_flag_value(args, "--signature")
            .ok_or_else(|| anyhow::anyhow!("--apply-update requires --signature <file>"))?,
    );
    let asset_path = std::path::PathBuf::from(
        cli_flag_value(args, "--asset")
            .ok_or_else(|| anyhow::anyhow!("--apply-update requires --asset <file>"))?,
    );

    let manifest_json = std::fs::read(&manifest_path)
        .with_context(|| format!("reading manifest {}", manifest_path.display()))?;
    let signature_b64 = std::fs::read_to_string(&signature_path)
        .with_context(|| format!("reading signature {}", signature_path.display()))?;
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;

    // Anti-replay sequence state lives in the app data directory, shared with
    // the GUI updater; a corrupt state file is fail-closed.
    let db_dir = match cli_flag_value(args, "--data-dir") {
        Some(d) => std::path::PathBuf::from(d),
        None => app_data_dir(),
    };
    std::fs::create_dir_all(&db_dir)?;
    let last_seq = read_update_state_seq(&db_dir)?;

    let manifest = verify_signed_manifest_with_keys(
        &manifest_json,
        signature_b64.trim(),
        &update_trust_keyring(),
        APP_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        now_unix,
        last_seq,
    )?;
    println!(
        "manifest verified: version={} seq={} asset={}",
        manifest.version, manifest.manifest_seq, manifest.asset_name
    );

    // Signature verification happened BEFORE any installation step; the shared
    // installer re-verifies the artifact digest, activates, health-checks and
    // rolls back — the exact code path the GUI updater uses.
    let target = std::env::current_exe()?;
    match install_verified_update(&manifest, &asset_path, &db_dir)? {
        SignedUpdateInstallOutcome::Installed { version } => {
            println!("artifact SHA-256 verified");
            println!(
                "update applied: version={version} active={}",
                target.display()
            );
            Ok(())
        }
        SignedUpdateInstallOutcome::RolledBack { .. } => {
            anyhow::bail!("update health check failed; previous version restored from backup")
        }
    }
}

fn main() -> anyhow::Result<()> {
    init_tracing();
    let rt = tokio::runtime::Runtime::new()?;

    if std::env::args().any(|a| a == "--probe") {
        let gpus = rt.block_on(probe_gpu())?;
        for g in &gpus {
            println!(
                "GPU: {} vendor=0x{:04x} device=0x{:04x} backend={} type={} init={} buf={} wgsl={}",
                g.name,
                g.vendor,
                g.device,
                g.backend,
                g.device_type,
                g.device_initialized,
                g.buffer_allocated,
                g.wgsl_compiled
            );
        }
        println!("libmpv_available={}", libmpv_available());
        println!("platform={:?}", probe_platform_capabilities());
        return Ok(());
    }

    let args: Vec<String> = std::env::args().collect();

    // ---- Update CLI: signed-manifest application flow ----
    // Ceremony and threat model: docs/reports/PHASE_8_3_UPDATER_SECURITY.md
    if args.iter().any(|a| a == "--version") {
        println!("zenkai-ui {APP_VERSION}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-check") {
        let db = match cli_flag_value(&args, "--data-dir") {
            Some(d) => std::path::PathBuf::from(d).join("zenkai.db"),
            None => Storage::default_db_path(),
        };
        let (storage, recovered) = Storage::open_file_with_recovery(&db)?;
        if !storage.quick_check()? {
            anyhow::bail!(
                "self-check failed: SQLite quick_check reported corruption at {}",
                db.display()
            );
        }
        println!(
            "self-check ok version={APP_VERSION} db={} recovered={recovered}",
            db.display()
        );
        return Ok(());
    }
    if args.iter().any(|a| a == "--apply-update") {
        return apply_signed_update_cli(&args);
    }

    if args.get(1).map(String::as_str) == Some("--validate-cnn") && args.len() >= 6 {
        let w: u32 = args[2].parse()?;
        let h: u32 = args[3].parse()?;
        let in_rgba = std::fs::read(&args[4])?;
        let (out_rgba, profile) =
            rt.block_on(upscale_single_frame_cnn_x2m_profiled(&in_rgba, w, h))?;
        std::fs::write(&args[5], &out_rgba)?;
        println!("{}", serde_json::to_string_pretty(&profile)?);
        return Ok(());
    }

    // Usage: --validate-preset <preset> <w> <h> <in.rgba> <out.rgba>
    // Presets: fast | denoise | modeA | modeB | modeC | modeAA
    if args.get(1).map(String::as_str) == Some("--validate-preset") && args.len() >= 7 {
        let preset = Anime4kPreset::from_mode_str(&args[2])
            .with_context(|| format!("unknown preset '{}'", args[2]))?;
        let w: u32 = args[3].parse()?;
        let h: u32 = args[4].parse()?;
        let in_rgba = std::fs::read(&args[5])?;
        let (out_rgba, ow, oh, ms, vram, passes) =
            rt.block_on(upscale_single_frame_preset(preset, &in_rgba, w, h))?;
        std::fs::write(&args[6], &out_rgba)?;
        println!(
            "{}",
            serde_json::json!({
                "preset": preset.as_str(),
                "input": format!("{w}x{h}"),
                "output": format!("{ow}x{oh}"),
                "gpu_ms": ms,
                "est_vram_bytes": vram,
                "passes": passes,
            })
        );
        return Ok(());
    }

    if std::env::args().any(|a| a == "--gpu-bench") {
        let mut sobel_results = Vec::new();
        let mut cnn_results = Vec::new();
        let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
        if f720.exists() {
            sobel_results.push(rt.block_on(benchmark_sobel_2x_frames(
                "720p->1440p Sobel2x WGSL",
                f720,
                1280,
                720,
                true,
                30,
            ))?);
            cnn_results.push(rt.block_on(benchmark_anime4k_cnn_x2m(
                "720p->1440p Anime4K CNNx2M",
                f720,
                1280,
                720,
                15,
            ))?);
        }
        let f1080 = Path::new("tests/e2e/fixtures/test-1080p.mp4");
        if f1080.exists() {
            sobel_results.push(rt.block_on(benchmark_sobel_2x_frames(
                "1080p->4K Sobel2x WGSL",
                f1080,
                1920,
                1080,
                true,
                15,
            ))?);
            cnn_results.push(rt.block_on(benchmark_anime4k_cnn_x2m(
                "1080p->4K Anime4K CNNx2M",
                f1080,
                1920,
                1080,
                10,
            ))?);
        }
        let f4k = Path::new("tests/e2e/fixtures/test-4k.mp4");
        if f4k.exists() {
            sobel_results.push(rt.block_on(benchmark_sobel_2x_frames(
                "4K Native 1x Sobel WGSL",
                f4k,
                3840,
                2160,
                false,
                10,
            ))?);
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "sobel2x": sobel_results,
                "anime4k_cnn_x2_m": cnn_results,
            }))?
        );
        return Ok(());
    }

    if let Some(pos) = args.iter().position(|a| a == "--realtime-bench") {
        let soak_secs: u64 = args.get(pos + 1).and_then(|s| s.parse().ok()).unwrap_or(15);
        run_realtime_bench(soak_secs)?;
        return Ok(());
    }

    if let Some(pos) = args.iter().position(|a| a == "--playback-matrix") {
        let soak_secs: u64 = args.get(pos + 1).and_then(|s| s.parse().ok()).unwrap_or(10);
        run_playback_matrix(soak_secs)?;
        return Ok(());
    }

    if let Some(pos) = args.iter().position(|a| a == "--soak-720p") {
        let soak_secs: u64 = args
            .get(pos + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1800);
        let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
        let mut upscaler = LiveGpuUpscaler::init_sync()?;
        let res = bench_realtime_clip_cfg(
            "720p->1440p CNNx2M Long Endurance Soak",
            f720,
            1280,
            720,
            true,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            soak_secs,
        )?;
        println!("{}", serde_json::to_string_pretty(&res)?);
        return Ok(());
    }

    iced::application(
        "Zenkai Desktop (Native Rust)",
        ZenkaiApp::update,
        ZenkaiApp::view,
    )
    .theme(ZenkaiApp::theme)
    .subscription(ZenkaiApp::subscription)
    .run_with(ZenkaiApp::new)?;
    Ok(())
}

fn read_rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(0)
}

fn read_cpu_ticks() -> u64 {
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|s| {
            let after_comm = s.rsplit_once(')')?.1;
            let fields: Vec<&str> = after_comm.split_whitespace().collect();
            let utime: u64 = fields.get(11)?.parse().ok()?;
            let stime: u64 = fields.get(12)?.parse().ok()?;
            Some(utime + stime)
        })
        .unwrap_or(0)
}

fn read_amd_gpu_busy() -> Option<u64> {
    for entry in std::fs::read_dir("/sys/class/drm").ok()? {
        let p = entry.ok()?.path().join("device/gpu_busy_percent");
        if let Ok(val) = std::fs::read_to_string(p) {
            if let Ok(num) = val.trim().parse::<u64>() {
                return Some(num);
            }
        }
    }
    None
}

fn read_hwmon_temps_c() -> serde_json::Value {
    let mut map = serde_json::Map::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/hwmon") {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = std::fs::read_to_string(p.join("name"))
                .unwrap_or_default()
                .trim()
                .to_string();
            let temp_mc = std::fs::read_to_string(p.join("temp1_input"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok());
            if !name.is_empty() {
                if let Some(mc) = temp_mc {
                    map.insert(name, serde_json::json!(mc / 1000.0));
                }
            }
        }
    }
    serde_json::Value::Object(map)
}

fn bench_realtime_clip(
    label: &str,
    path: &Path,
    src_w: u32,
    src_h: u32,
    upscaler: &mut LiveGpuUpscaler,
    duration_secs: u64,
) -> anyhow::Result<serde_json::Value> {
    bench_realtime_clip_cfg(
        label,
        path,
        src_w,
        src_h,
        true,
        true,
        "anime4k_cnn_x2_m",
        upscaler,
        duration_secs,
    )
}

#[allow(clippy::too_many_arguments)]
fn bench_realtime_clip_cfg(
    label: &str,
    path: &Path,
    src_w: u32,
    src_h: u32,
    hw_decode: bool,
    do_upscale: bool,
    preset: &str,
    upscaler: &mut LiveGpuUpscaler,
    duration_secs: u64,
) -> anyhow::Result<serde_json::Value> {
    let abs = std::fs::canonicalize(path)?;
    let mut mpv = MpvEngine::open(hw_decode)?;
    mpv.set_prop("loop-file", "inf")?;
    mpv.load(&abs.to_string_lossy())?;
    for _ in 0..40 {
        mpv.poll_events(0.05);
        if mpv.is_file_loaded() {
            break;
        }
    }
    anyhow::ensure!(mpv.is_file_loaded(), "clip failed to load");
    let hwdec = mpv.hwdec_current().unwrap_or_default();

    // Warm-up exclusion (Phase 8.4): the first WARMUP_FRAMES decoded frames
    // are discarded from every timing array so shader-pipeline compilation,
    // VAO/texture allocation and VAAPI warm-up are consistently excluded
    // across all matrix rows.
    const WARMUP_FRAMES: usize = 30;

    let mut warmup_seen = 0usize;
    let mut dec_times = Vec::new();
    let mut upload_times = Vec::new();
    let mut shader_times = Vec::new();
    let mut gpu_times = Vec::new();
    let mut rb_times = Vec::new();
    let mut total_times = Vec::new();
    let mut dropped_24fps = 0usize;
    let mut dropped_60fps = 0usize;
    let mut busy_samples = Vec::new();
    let mut checkpoints = Vec::new();
    let rss_start = read_rss_kb();
    let mut rss_peak = rss_start;
    let temps_start = read_hwmon_temps_c();
    let ticks_start = read_cpu_ticks();
    let t_start = std::time::Instant::now();
    let mut next_ckpt_s = 60u64;
    let target = std::time::Duration::from_secs(duration_secs);
    while t_start.elapsed() < target {
        let tf = std::time::Instant::now();
        mpv.poll_events(0.0);
        let td = std::time::Instant::now();
        let rgba = mpv.render_rgba_frame(src_w, src_h)?;
        let dec_ms = td.elapsed().as_secs_f64() * 1000.0;
        if warmup_seen < WARMUP_FRAMES {
            // Warm-up frame: run the full pipeline (so allocations happen) but
            // exclude every measurement from the reported statistics.
            warmup_seen += 1;
            if do_upscale {
                let _ = upscaler.process_rgba(
                    UpscaleKind::Anime4k(Anime4kPreset::Fast),
                    &rgba,
                    src_w,
                    src_h,
                )?;
            }
            continue;
        }
        if do_upscale {
            let (_out, _dw, _dh, tm) = upscaler.process_rgba(
                UpscaleKind::Anime4k(Anime4kPreset::Fast),
                &rgba,
                src_w,
                src_h,
            )?;
            upload_times.push(tm.upload_ms);
            shader_times.push(tm.shader_ms);
            gpu_times.push(tm.upload_and_shader_ms);
            rb_times.push(tm.readback_ms);
        } else {
            upload_times.push(0.0);
            shader_times.push(0.0);
            gpu_times.push(0.0);
            rb_times.push(0.0);
        }
        let tot_ms = tf.elapsed().as_secs_f64() * 1000.0;
        if tot_ms > 41.67 {
            dropped_24fps += 1;
        }
        if tot_ms > 16.67 {
            dropped_60fps += 1;
        }
        dec_times.push(dec_ms);
        total_times.push(tot_ms);
        if total_times.len() % 10 == 0 {
            if let Some(b) = read_amd_gpu_busy() {
                busy_samples.push(b);
            }
        }
        let el_s = t_start.elapsed().as_secs();
        if duration_secs >= 120 && el_s >= next_ckpt_s {
            let cur_rss = read_rss_kb();
            rss_peak = rss_peak.max(cur_rss);
            let cur_temps = read_hwmon_temps_c();
            let cur_fps = total_times.len() as f64 / t_start.elapsed().as_secs_f64();
            let ck = serde_json::json!({
                "t_s": el_s,
                "frames": total_times.len(),
                "fps": (cur_fps * 100.0).round() / 100.0,
                "drops_24fps": dropped_24fps,
                "rss_kb": cur_rss,
                "temps_c": cur_temps,
            });
            eprintln!("SOAK_CKPT {ck}");
            checkpoints.push(ck);
            next_ckpt_s += 60;
        }
    }
    let elapsed_s = t_start.elapsed().as_secs_f64();
    let rss_end = read_rss_kb();
    rss_peak = rss_peak.max(rss_end);
    let temps_end = read_hwmon_temps_c();
    let ticks_end = read_cpu_ticks();
    let cpu_percent = ((ticks_end.saturating_sub(ticks_start) as f64) / 100.0) / elapsed_s * 100.0;
    let n = total_times.len().max(1) as f64;
    let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let mut sorted = total_times.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p99_ms = sorted
        .get(((sorted.len() as f64 * 0.99) as usize).min(sorted.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);
    let max_ms = sorted.last().copied().unwrap_or(0.0);
    let min_fps = if max_ms > 0.0 { 1000.0 / max_ms } else { 0.0 };
    let p1_low_fps = if p99_ms > 0.0 { 1000.0 / p99_ms } else { 0.0 };
    let avg_gpu_busy = if busy_samples.is_empty() {
        None
    } else {
        Some(busy_samples.iter().sum::<u64>() as f64 / busy_samples.len() as f64)
    };
    let (out_w, out_h) = if do_upscale {
        // Anime4K CNNx2M is a 2x pass; the adaptive render cap applies upstream.
        (src_w * 2, src_h * 2)
    } else {
        (src_w, src_h)
    };
    Ok(serde_json::json!({
        "label": label,
        "adapter": upscaler.adapter_name,
        "hwdec": hwdec,
        "decode_path": if hw_decode { "hardware" } else { "software" },
        "upscale": do_upscale,
        "preset": preset,
        "warmup_frames_excluded": WARMUP_FRAMES,
        "includes_readback": true,
        "includes_compositor_presentation": false,
        "input_resolution": format!("{src_w}x{src_h}"),
        "output_resolution": format!("{out_w}x{out_h}"),
        "frames": total_times.len(),
        "elapsed_secs": elapsed_s,
        "effective_fps": n / elapsed_s,
        "min_fps": min_fps,
        "p1_low_fps": p1_low_fps,
        "avg_decode_ms": avg(&dec_times),
        "avg_gpu_upload_ms": avg(&upload_times),
        "avg_gpu_shader_ms": avg(&shader_times),
        "avg_gpu_upload_and_cnn_ms": avg(&gpu_times),
        "avg_gpu_readback_ms": avg(&rb_times),
        "avg_total_frame_ms": avg(&total_times),
        "p99_frame_ms": p99_ms,
        "max_frame_ms": max_ms,
        "dropped_24fps_budget": dropped_24fps,
        "dropped_60fps_budget": dropped_60fps,
        "cpu_percent": cpu_percent,
        "rss_start_kb": rss_start,
        "rss_end_kb": rss_end,
        "rss_peak_kb": rss_peak,
        "temps_start_c": temps_start,
        "temps_end_c": temps_end,
        "avg_gpu_busy_percent": avg_gpu_busy,
        "checkpoints": checkpoints,
    }))
}

fn run_playback_matrix(soak_secs: u64) -> anyhow::Result<()> {
    let mut upscaler = LiveGpuUpscaler::init_sync()?;
    let mut out = Vec::new();
    let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
    let f1080 = Path::new("tests/e2e/fixtures/test-1080p.mp4");
    let f4k = Path::new("tests/e2e/fixtures/test-4k.mp4");
    if f720.exists() {
        out.push(bench_realtime_clip_cfg(
            "720p HW-Decode Baseline (no AI upscale)",
            f720,
            1280,
            720,
            true,
            false,
            "none",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p SW-Decode Baseline (hwdec=no, no AI upscale)",
            f720,
            1280,
            720,
            false,
            false,
            "none",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p->1440p HW-Decode + CNNx2M (AI enabled, known-good config)",
            f720,
            1280,
            720,
            true,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p->1440p SW-Decode (hwdec=no) + CNNx2M (decode fallback)",
            f720,
            1280,
            720,
            false,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p->1440p CNNx2M Sustained Soak",
            f720,
            1280,
            720,
            true,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            soak_secs,
        )?);
    }
    if f1080.exists() {
        out.push(bench_realtime_clip_cfg(
            "1080p HW-Decode Baseline (Adaptive AI Bypass active - NOT AI-upscaled)",
            f1080,
            1920,
            1080,
            true,
            false,
            "none (adaptive bypass)",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "1080p->4K CNNx2M (Manual Override - AI forced, expected degradation)",
            f1080,
            1920,
            1080,
            true,
            true,
            "anime4k_cnn_x2_m (manual override)",
            &mut upscaler,
            10,
        )?);
    }
    if f4k.exists() {
        out.push(bench_realtime_clip_cfg(
            "4K HW-Decode Baseline (1080p RenderCap, no AI upscale)",
            f4k,
            1920,
            1080,
            true,
            false,
            "none",
            &mut upscaler,
            10,
        )?);
    }
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

fn run_realtime_bench(soak_secs: u64) -> anyhow::Result<()> {
    let mut upscaler = LiveGpuUpscaler::init_sync()?;
    let mut out = Vec::new();
    let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
    if f720.exists() {
        out.push(bench_realtime_clip(
            "720p->1440p Anime4K CNNx2M RealTime Soak",
            f720,
            1280,
            720,
            &mut upscaler,
            soak_secs,
        )?);
    }
    let f1080 = Path::new("tests/e2e/fixtures/test-1080p.mp4");
    if f1080.exists() {
        out.push(bench_realtime_clip(
            "1080p->4K Anime4K CNNx2M RealTime",
            f1080,
            1920,
            1080,
            &mut upscaler,
            10,
        )?);
    }
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_trust_keyring_contains_valid_public_keys_only() {
        use base64::Engine as _;
        let keys = update_trust_keyring();
        assert!(!keys.is_empty(), "trust keyring must never be empty");
        assert_eq!(keys[0], UPDATE_TRUST_PRIMARY_KEY);
        for k in keys {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(k.trim())
                .expect("trust key must be valid base64");
            assert_eq!(
                bytes.len(),
                32,
                "trust keys must be PUBLIC Ed25519 keys (32 bytes)"
            );
        }
    }

    #[test]
    fn cap_render_size_bounds_and_preserves_aspect() {
        // Within budget → untouched.
        assert_eq!(cap_render_size((640, 360)), (640, 360));
        assert_eq!(cap_render_size((1920, 1080)), (1920, 1080));
        // 4K → 1080p cap.
        assert_eq!(cap_render_size((3840, 2160)), (1920, 1080));
        // 21:9 ultrawide → width-bound, aspect kept, even dims.
        assert_eq!(cap_render_size((2560, 1080)), (1920, 810));
        // Degenerate input falls back to the safe default.
        assert_eq!(cap_render_size((0, 0)), (640, 360));
        // Result is always even (chroma-subsampled render targets).
        let (w, h) = cap_render_size((1921, 1081));
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
    }

    #[test]
    fn ui_state_transitions_and_sqlite_persistence_work() {
        let storage = Storage::open_in_memory().unwrap();
        let (mut app, _) = ZenkaiApp::from_storage(storage, false);
        assert_eq!(app.route, Route::Discover);
        assert!(!app.settings.first_launch_seen);

        let sample = AnimeSummary {
            id: 21,
            title: "One Piece".into(),
            episodes: Some(1100),
            average_score: Some(88),
            format: Some("TV".into()),
            media_type: Some("ANIME".into()),
            cover_image: None,
            banner_image: None,
            genres: Vec::new(),
        };

        let _ = app.update(Message::ToggleTheme);
        assert_eq!(app.settings.theme, "light");

        let _ = app.update(Message::KeyPressed(Key::Named(Named::Escape)));
        assert!(app.settings.first_launch_seen);

        let _ = app.update(Message::SelectAnime(sample.clone()));
        assert_eq!(app.route, Route::Details);

        let _ = app.update(Message::ToggleWatchlist(sample.clone()));
        assert_eq!(app.watchlist.len(), 1);
        assert!(app.is_in_watchlist(21, "ANIME"));

        let _ = app.update(Message::SelectEpisode(5));
        assert_eq!(app.route, Route::Player);
        assert_eq!(app.selected_episode, 5);

        let _ = app.update(Message::SeekChanged(321.0));
        assert_eq!(
            app.storage
                .load_progress(21, 5)
                .unwrap()
                .unwrap()
                .position_sec,
            321.0
        );

        let _ = app.update(Message::RemoveWatchlist(21, "ANIME".into()));
        assert!(app.watchlist.is_empty());
    }

    #[test]
    fn ui_persists_state_across_restart_and_window_resize() {
        let db_path = std::env::temp_dir().join("zenkai_ui_restart_test.db");
        let _ = std::fs::remove_file(&db_path);

        {
            let storage = Storage::open_file(&db_path).unwrap();
            let (mut app, _) = ZenkaiApp::from_storage(storage, false);
            let _ = app.update(Message::ToggleTheme);
            let _ = app.update(Message::DismissWelcome);
            let _ = app.update(Message::GpuPrefChanged("power-saving".into()));
            let _ = app.update(Message::ChannelChanged("beta".into()));
            let _ = app.update(Message::WindowResized(Size::new(1600.0, 920.0)));
            let _ = app.update(Message::ToggleWatchlist(AnimeSummary {
                id: 99,
                title: "Frieren".into(),
                episodes: Some(28),
                average_score: Some(91),
                format: Some("TV".into()),
                media_type: Some("ANIME".into()),
                cover_image: None,
                banner_image: None,
                genres: Vec::new(),
            }));
            let _ = app.update(Message::SelectAnime(AnimeSummary {
                id: 99,
                title: "Frieren".into(),
                episodes: Some(28),
                average_score: Some(91),
                format: Some("TV".into()),
                media_type: Some("ANIME".into()),
                cover_image: None,
                banner_image: None,
                genres: Vec::new(),
            }));
            let _ = app.update(Message::SelectEpisode(4));
            let _ = app.update(Message::SeekChanged(515.0));
        }

        let storage2 = Storage::open_file(&db_path).unwrap();
        let (mut app2, _) = ZenkaiApp::from_storage(storage2, false);
        assert_eq!(app2.settings.theme, "light");
        assert!(app2.settings.first_launch_seen);
        assert_eq!(app2.settings.gpu_preference, "power-saving");
        assert_eq!(app2.settings.channel, "beta");
        assert_eq!(app2.window_state.width, 1600);
        assert_eq!(app2.window_state.height, 920);

        // Manual >720p AI override must never be silent: enabling it surfaces an
        // explicit performance-degradation warning, disabling clears it.
        let db_path2 = std::env::temp_dir().join("zenkai_ui_override_test.db");
        let _ = std::fs::remove_file(&db_path2);
        let storage = Storage::open_file(&db_path2).unwrap();
        let (mut app3, _) = ZenkaiApp::from_storage(storage, false);
        let _ = app3.update(Message::ToggleUpscaleOverride(true));
        assert!(app3.player_perf_note.contains("expect frame drops"));
        assert!(app3.ai_upscale_manual_override);
        let _ = app3.update(Message::ToggleUpscaleOverride(false));
        assert!(!app3.ai_upscale_manual_override);
        assert!(app3.player_perf_note.is_empty());
        let _ = std::fs::remove_file(&db_path2);
        assert!(app2.is_in_watchlist(99, "ANIME"));
        assert_eq!(
            app2.storage
                .load_progress(99, 4)
                .unwrap()
                .unwrap()
                .position_sec,
            515.0
        );

        let _ = app2.update(Message::Navigate(Route::Schedule));
        let _ = app2.update(Message::ScheduleLoaded(Err("network down".into())));
        assert_eq!(app2.schedule_error.as_deref(), Some("network down"));
        let _ = app2.update(Message::ScheduleLoaded(Ok(vec![AiringEntry {
            media_id: 99,
            title: "Frieren".into(),
            episode: 1,
            airing_at: 1800000000,
        }])));
        assert!(app2.schedule_error.is_none());
        assert_eq!(app2.schedule.len(), 1);

        // Live libmpv integration inside ZenkaiApp when libmpv is present on host
        if app2.mpv_ready {
            let clip = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../tests/e2e/fixtures/test-720p.mp4");
            if clip.exists() {
                let _ = app2.update(Message::Navigate(Route::Player));
                let _ = app2.update(Message::MediaUrlChanged(
                    clip.to_string_lossy().into_owned(),
                ));
                let _ = app2.update(Message::LoadMediaUrl);
                assert!(app2.playing);
                assert!(app2.mpv.is_some());
                assert!(
                    app2.video_frame.is_some(),
                    "Iced Player must hold rendered RGBA video Handle"
                );
                let _ = app2.update(Message::TogglePlayPause);
                assert!(!app2.playing);
                let _ = app2.update(Message::SeekChanged(1.25));
                let _ = app2.update(Message::VolumeChanged(60.0));
                let _ = app2.update(Message::ToggleMute);
                assert!(app2.muted);
                let _ = app2.update(Message::SubDelayChanged(0.5));
                assert!((app2.sub_delay_sec - 0.5).abs() < 0.01);
                let _ = app2.update(Message::SubDelayChanged(0.0));
                assert_eq!(app2.sub_delay_sec, 0.0);
                let _ = app2.update(Message::ToggleFullscreen);
                assert!(app2.fullscreen);
                let _ = app2.update(Message::UpscaleModeChanged("anime4k_cnn_x2_m".into()));
                assert_eq!(app2.settings.upscale_mode, "anime4k_cnn_x2_m");
            }
        }

        // Verify SSRF block + MangaDex chapters state + Download finished state persistence
        let _ = app2.update(Message::SwitchCatalogKind("MOVIE"));
        assert_eq!(app2.catalog_kind, "MOVIE");
        let _ = app2.update(Message::MangaChaptersLoaded(
            app2.chapters_req_seq,
            Ok(vec![MangaChapter {
                id: "ch-1".into(),
                chapter: "101".into(),
                title: "Departure".into(),
                pages: 22,
            }]),
        ));
        assert_eq!(app2.manga_chapters.len(), 1);
        // Stale sequence responses must be ignored
        let _ = app2.update(Message::MangaChaptersLoaded(0, Ok(vec![])));
        assert_eq!(app2.manga_chapters.len(), 1);

        let _ = app2.update(Message::StartDownload(
            "Local Test".into(),
            "http://127.0.0.1/blocked.mp4".into(),
        ));
        assert!(app2
            .download_status_msg
            .as_deref()
            .unwrap_or("")
            .contains("Blocked URL"));
        app2.storage
            .upsert_download(&DownloadRecord {
                id: "dl-1".into(),
                name: "Episode 1".into(),
                status: "downloading".into(),
                bytes: 0,
                total: 0,
                source_url: Some("https://cdn.example/ep1.mp4".into()),
                anilist_id: Some(99),
                episode: Some(1),
                audio: Some("Auto (1)".into()),
                server: Some("native-hls".into()),
                segments_total: 0,
                segments_done: 0,
                output_path: None,
                error: None,
            })
            .unwrap();
        app2.downloads = app2.storage.list_downloads().unwrap();
        let _ = app2.update(Message::DownloadFinished(
            "dl-1".into(),
            Ok((2048, "Downloads/Zenkai/ep1.mp4".into())),
        ));
        assert_eq!(app2.downloads[0].status, "completed");
        assert_eq!(app2.downloads[0].bytes, 2048);

        // Cancel download removes pending state cleanly
        app2.storage
            .upsert_download(&DownloadRecord {
                id: "dl-cancel".into(),
                name: "Cancelable".into(),
                status: "downloading".into(),
                bytes: 0,
                total: 0,
                source_url: Some("https://cdn.example/cancel.mp4".into()),
                anilist_id: Some(99),
                episode: Some(2),
                audio: None,
                server: None,
                segments_total: 0,
                segments_done: 0,
                output_path: None,
                error: None,
            })
            .unwrap();
        app2.downloads = app2.storage.list_downloads().unwrap();
        let _ = app2.update(Message::CancelDownload("dl-cancel".into()));
        assert_eq!(
            app2.downloads
                .iter()
                .find(|d| d.id == "dl-cancel")
                .unwrap()
                .status,
            "cancelled"
        );

        // Watchlist status mutation persists
        let _ = app2.update(Message::UpdateWatchlistStatus(
            99,
            "ANIME".into(),
            "COMPLETED".into(),
        ));
        assert_eq!(
            app2.storage
                .list_watchlist()
                .unwrap()
                .iter()
                .find(|w| w.media_id == 99)
                .unwrap()
                .list_status,
            "COMPLETED"
        );

        // Verify Ascension unique reward (no XP farming) + MangaReader state + progress resume
        let _ = app2.update(Message::OpenMangaChapter(MangaChapter {
            id: "ch-real-id".into(),
            chapter: "1".into(),
            title: "Start".into(),
            pages: 10,
        }));
        assert_eq!(app2.route, Route::MangaReader);
        let xp_after_first = app2.ascension.xp;
        assert!(xp_after_first >= 25);
        assert_eq!(app2.ascension.chapters_read, 1);
        // Re-opening same chapter must NOT farm duplicate XP
        let _ = app2.update(Message::OpenMangaChapter(MangaChapter {
            id: "ch-real-id".into(),
            chapter: "1".into(),
            title: "Start".into(),
            pages: 10,
        }));
        assert_eq!(app2.ascension.xp, xp_after_first);

        let _ = app2.update(Message::MangaPagesLoaded(
            app2.pages_req_seq,
            Ok(vec![
                "https://uploads.mangadex.org/data/h/1.png".into(),
                "https://uploads.mangadex.org/data/h/2.png".into(),
            ]),
        ));
        assert_eq!(app2.manga_page_urls.len(), 2);
        let _ = app2.update(Message::NextMangaPage);
        assert_eq!(app2.manga_page_idx, 1);
        let _ = app2.update(Message::ToggleMangaFit);
        assert!(!app2.manga_fit_width);
        let _ = app2.update(Message::ToggleMangaDark);
        assert!(!app2.manga_reader_dark);
        let _ = app2.update(Message::PrevMangaPage);
        assert_eq!(app2.manga_page_idx, 0);

        let _ = app2.update(Message::CommunityLoaded(
            app2.community_req_seq,
            Ok(vec![CommunityPost {
                id: "p1".into(),
                created_at: "2026-12-07T00:00:00Z".into(),
                username: "Tester".into(),
                title: "Hi".into(),
                content: "Real schema row".into(),
                category: "General".into(),
                likes: 1,
            }]),
        ));
        assert_eq!(app2.community_posts.len(), 1);

        // Invalid token verification clears viewer and refuses saving unverified token
        let _ = app2.update(Message::AnilistViewerLoaded(Err("401 Unauthorized".into())));
        assert!(app2.auth_viewer.is_none());
        let _ = app2.update(Message::AnilistViewerLoaded(Ok((
            AuthViewer {
                id: 777,
                name: "ZenkaiTester".into(),
                site_url: None,
            },
            "verified_tok".into(),
        ))));
        assert_eq!(
            app2.auth_viewer.as_ref().map(|v| v.name.as_str()),
            Some("ZenkaiTester")
        );
        let _ = keyring_store::delete_secret("anilist_token");

        let _ = std::fs::remove_file(&db_path);
    }

    #[test]
    fn nyyrox_inspired_features_and_persistence_work() {
        let tmp = std::env::temp_dir().join("zenkai_p8_ui_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let db_path = tmp.join("p8_ui.sqlite");
        let novel_path = tmp.join("demo_novel.md");
        std::fs::write(
            &novel_path,
            "# Chapter 1: Ignition\nText one.\n\n# Chapter 2: Horizon\nText two.\n",
        )
        .unwrap();

        {
            let (st, _) = Storage::open_file_with_recovery(&db_path).unwrap();
            let (mut app, _) = ZenkaiApp::from_storage(st, false);

            let _ = app.update(Message::AccentPresetChanged("crimson".into()));
            assert_eq!(app.settings.accent_preset, "crimson");
            let _ = app.update(Message::ToggleAutoNext(false));
            assert!(!app.settings.auto_next_episode);
            let _ = app.update(Message::ToggleAnimeOnlyMode(true));
            assert!(app.settings.anime_only_mode);
            let _ = app.update(Message::ToggleAnimeOnlyMode(false));

            // Adaptation jump & explicit episode stepper
            let _ = app.update(Message::OpenRelatedMedia(MediaRelation {
                id: 21,
                relation_type: "ADAPTATION".into(),
                media_type: "ANIME".into(),
                format: Some("TV".into()),
                title: "ONE PIECE".into(),
            }));
            assert_eq!(app.route, Route::Details);
            let _ = app.update(Message::SelectEpisode(5));
            assert_eq!(app.selected_episode, 5);
            let _ = app.update(Message::StepEpisode(1));
            assert_eq!(app.selected_episode, 6);
            let _ = app.update(Message::StepEpisode(-1));
            assert_eq!(app.selected_episode, 5);

            // Manga reader RTL/Strip/Double/Zoom
            app.route = Route::MangaReader;
            app.manga_page_urls = vec![
                "https://uploads.mangadex.org/data/x/1.png".into(),
                "https://uploads.mangadex.org/data/x/2.png".into(),
                "https://uploads.mangadex.org/data/x/3.png".into(),
            ];
            let _ = app.update(Message::ToggleMangaDirection);
            assert_eq!(app.settings.manga_direction, "rtl");
            // In RTL mode, ArrowLeft moves to NEXT page!
            let _ = app.update(Message::KeyPressed(Key::Named(Named::ArrowLeft)));
            assert_eq!(app.manga_page_idx, 1);
            let _ = app.update(Message::MangaReadingModeChanged("double".into()));
            assert_eq!(app.settings.manga_reading_mode, "double");
            let _ = app.update(Message::MangaZoomDelta(25));
            assert_eq!(app.settings.manga_zoom_pct, 125);

            // Novel reader open + typography + chapter + bookmark persistence
            let _ = app.update(Message::OpenNovelPath(novel_path.to_str().unwrap().into()));
            assert_eq!(app.route, Route::NovelReader);
            assert_eq!(app.novel_chapter_idx, 0);
            let _ = app.update(Message::NovelNextChapter);
            assert_eq!(app.novel_chapter_idx, 1);
            let _ = app.update(Message::ToggleNovelBookmark);
            assert!(app.novel_bookmarked);
            let _ = app.update(Message::NovelFontDelta(4));
            assert_eq!(app.settings.novel_font_size, 22);
            let _ = app.update(Message::NovelThemeChanged("sepia".into()));
            assert_eq!(app.settings.novel_theme, "sepia");
        }

        // Verify persistence across simulated app restart
        let (st2, _) = Storage::open_file_with_recovery(&db_path).unwrap();
        let (mut app2, _) = ZenkaiApp::from_storage(st2, false);
        assert_eq!(app2.settings.accent_preset, "crimson");
        assert!(!app2.settings.auto_next_episode);
        assert_eq!(app2.settings.manga_direction, "rtl");
        assert_eq!(app2.settings.manga_reading_mode, "double");
        assert_eq!(app2.settings.manga_zoom_pct, 125);
        assert_eq!(app2.settings.novel_font_size, 22);
        assert_eq!(app2.settings.novel_theme, "sepia");
        assert_eq!(app2.recent_novels.len(), 1);
        let _ = app2.update(Message::OpenNovelPath(novel_path.to_str().unwrap().into()));
        assert_eq!(app2.novel_chapter_idx, 1);
        assert!(app2.novel_bookmarked);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn phase81_stabilization_audit_edges() {
        let tmp = std::env::temp_dir().join("zenkai_p81_audit_edges");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let db_path = tmp.join("edges.sqlite");

        {
            let (st, _) = Storage::open_file_with_recovery(&db_path).unwrap();
            let (mut app, _) = ZenkaiApp::from_storage(st, false);

            // Empty Continue Watching/Reading initial state
            assert!(app.recent_playback.is_empty());
            assert!(app.recent_manga.is_empty());
            assert!(app.recent_novels.is_empty());

            // Deleted/stale novel errors cleanly & navigates to NovelReader
            let _ = app.update(Message::OpenNovelPath(
                "/tmp/nonexistent_novel_81.txt".into(),
            ));
            assert_eq!(app.route, Route::NovelReader);
            assert!(app.novel_error.is_some());

            // Select anime with 3 episodes + verify SeekChanged write throttling + Resume + Dismissal
            let _ = app.update(Message::SelectAnime(AnimeSummary {
                id: 4242,
                title: "Bounded Series".into(),
                episodes: Some(3),
                average_score: Some(85),
                format: Some("TV".into()),
                media_type: Some("ANIME".into()),
                cover_image: None,
                banner_image: None,
                genres: Vec::new(),
            }));
            let _ = app.update(Message::SelectEpisode(2));
            app.duration_sec = 600.0;
            app.last_saved_progress_sec = 100.0;
            // Small delta (<2s) during rapid drag MUST NOT trigger SQLite write
            let _ = app.update(Message::SeekChanged(100.5));
            assert!(app.storage.load_progress(4242, 2).unwrap().is_none());
            // Significant delta (>=2s) writes SQLite cleanly
            let _ = app.update(Message::SeekChanged(125.0));
            assert_eq!(
                app.storage
                    .load_progress(4242, 2)
                    .unwrap()
                    .unwrap()
                    .position_sec,
                125.0
            );
            assert_eq!(app.recent_playback.len(), 1);

            // Auto-Next armed-EOF guard + missing next episode boundary (max ep = 3)
            app.playing = true;
            app.armed_for_eof = true;
            app.position_sec = 599.8;
            if app.playing
                && app.settings.auto_next_episode
                && app.armed_for_eof
                && app.duration_sec > 5.0
                && app.position_sec >= app.duration_sec - 0.4
            {
                app.armed_for_eof = false;
                app.auto_next_triggered_ep = Some(app.selected_episode);
                let _ = app.update(Message::StepEpisode(1));
            }
            assert_eq!(app.selected_episode, 3);
            // Duplicate EOF without re-arming in body must NOT advance again or wrap past ep 3
            let _ = app.update(Message::StepEpisode(1));
            assert_eq!(app.selected_episode, 3);

            // Mini PiP cleanup on Navigate & Fullscreen
            let _ = app.update(Message::ToggleMiniPlayer);
            assert!(app.mini_player);
            let _ = app.update(Message::ToggleFullscreen);
            assert!(app.fullscreen);
            assert!(
                !app.mini_player,
                "Fullscreen must clear Mini PiP AlwaysOnTop"
            );
            let _ = app.update(Message::ToggleFullscreen);
            let _ = app.update(Message::ToggleMiniPlayer);
            assert!(app.mini_player);
            let _ = app.update(Message::Navigate(Route::Discover));
            assert!(
                !app.mini_player,
                "Leaving Player must clear Mini PiP AlwaysOnTop"
            );

            // Audio & Subtitle persistence
            let _ = app.update(Message::AudioTrackChanged("Track 2".into()));
            let _ = app.update(Message::SubTrackChanged("Off".into()));
            assert_eq!(app.settings.preferred_audio_track, "Track 2");
            assert_eq!(app.settings.preferred_sub_track, "Off");

            // Dismiss Continue Watching items (both ep 2 seek and ep 3 flushed on Navigate)
            let _ = app.update(Message::ClearPlaybackProgress(4242, 2));
            let _ = app.update(Message::ClearPlaybackProgress(4242, 3));
            assert!(app.recent_playback.is_empty());

            // Manga RTL: ArrowLeft/ArrowRight flip page order, while Prev/Next chapter preserves chapter progression
            app.manga_chapters = vec![
                MangaChapter {
                    id: "ch2".into(),
                    chapter: "2".into(),
                    title: "Two".into(),
                    pages: 5,
                },
                MangaChapter {
                    id: "ch1".into(),
                    chapter: "1".into(),
                    title: "One".into(),
                    pages: 5,
                },
            ];
            let _ = app.update(Message::OpenMangaChapter(app.manga_chapters[1].clone()));
            let _ = app.update(Message::MangaPagesLoaded(
                app.pages_req_seq,
                Ok(vec![
                    "https://uploads.mangadex.org/data/a/1.png".into(),
                    "https://uploads.mangadex.org/data/a/2.png".into(),
                ]),
            ));
            let _ = app.update(Message::ToggleMangaDirection); // RTL
            let _ = app.update(Message::KeyPressed(Key::Named(Named::ArrowLeft)));
            assert_eq!(app.manga_page_idx, 1);
            let _ = app.update(Message::NextMangaChapter);
            assert_eq!(app.active_chapter.as_ref().unwrap().chapter, "2");
            let _ = app.update(Message::MangaPageImageLoaded(0, Err("404 Missing".into())));
            assert_eq!(app.manga_reader_error.as_deref(), Some("404 Missing"));
            let _ = app.update(Message::MangaZoomDelta(-100));
            assert_eq!(app.settings.manga_zoom_pct, 75);
            let _ = app.update(Message::MangaZoomDelta(500));
            assert_eq!(app.settings.manga_zoom_pct, 200);

            // Cycle all 5 accent presets + Light theme
            for p in ["cyan", "crimson", "gold", "violet", "sakura"] {
                let _ = app.update(Message::AccentPresetChanged(p.into()));
            }
            let _ = app.update(Message::ToggleTheme); // Dark -> Light
        }

        // Restart persistence check for audio, sub, sakura + light
        let (st2, _) = Storage::open_file_with_recovery(&db_path).unwrap();
        let (app2, _) = ZenkaiApp::from_storage(st2, false);
        assert_eq!(app2.settings.preferred_audio_track, "Track 2");
        assert_eq!(app2.settings.preferred_sub_track, "Off");
        assert_eq!(app2.audio_track, "Track 2");
        assert_eq!(app2.sub_track, "Off");
        assert_eq!(app2.settings.accent_preset, "sakura");
        assert_eq!(app2.settings.theme, "light");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn phase82_adaptive_upscale_guard_and_track_parsing() {
        let storage = Storage::open_in_memory().unwrap();
        let (mut app, _) = ZenkaiApp::from_storage(storage, false);

        // 1. 720p -> 1440p CNNx2M preserved cleanly
        let _ = app.update(Message::UpscaleModeChanged("fast".into()));
        assert!(app.select_effective_upscale_kind(1280, 720).is_some());
        assert!(app.adaptive_upscale_fallback.is_none());

        // 2. 1080p -> 4K automatically bypassed on iGPU without manual override, recording notice
        assert!(app.select_effective_upscale_kind(1920, 1080).is_none());
        assert!(app
            .adaptive_upscale_fallback
            .as_deref()
            .is_some_and(|s| s.contains("Adaptive fallback: 1920x1080")));

        // 3. Manual override restores forced >720p AI upscale and clears fallback notice
        let _ = app.update(Message::ToggleUpscaleOverride(true));
        assert!(app.select_effective_upscale_kind(1920, 1080).is_some());
        assert!(app.adaptive_upscale_fallback.is_none());

        // 4. Dynamic track-list label parsing & persistence
        let _ = app.update(Message::AudioTrackChanged(
            "#2 · Japanese Audio · jpn · aac".into(),
        ));
        assert_eq!(
            app.settings.preferred_audio_track,
            "#2 · Japanese Audio · jpn · aac"
        );
        assert_eq!(
            zenkai_media::TrackInfo::parse_id_from_label(&app.audio_track),
            Some(2)
        );
    }

    fn sample_signed_manifest(version: &str) -> zenkai_core::updater::SignedReleaseManifest {
        zenkai_core::updater::SignedReleaseManifest {
            version: version.to_string(),
            target_os: std::env::consts::OS.to_string(),
            target_arch: std::env::consts::ARCH.to_string(),
            asset_name: "zenkai-desktop".into(),
            asset_url: "https://releases.example.com/zenkai-desktop".into(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            issued_at_unix: 1_000,
            expires_at_unix: 2_000,
            manifest_seq: 7,
        }
    }

    #[test]
    fn update_state_seq_round_trips_and_is_fail_closed() {
        let dir = std::env::temp_dir().join(format!("zenkai_seq_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Missing file → 0 (fresh installation).
        assert_eq!(read_update_state_seq(&dir).unwrap(), 0);

        // Round trip.
        persist_update_state_seq(&dir, 42, "1.2.4").unwrap();
        assert_eq!(read_update_state_seq(&dir).unwrap(), 42);

        // Atomic write: no .tmp residue after a successful persist.
        assert!(!update_state_path(&dir).with_extension("json.tmp").exists());

        // Corrupt state file must FAIL (never silently reset the replay seq).
        std::fs::write(update_state_path(&dir), b"{truncated").unwrap();
        assert!(
            read_update_state_seq(&dir).is_err(),
            "corrupt anti-replay state must fail closed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signed_update_ui_state_machine_transitions() {
        let storage = Storage::open_in_memory().unwrap();
        let (mut app, _) = ZenkaiApp::from_storage(storage, false);

        // No update server configured → explicit failure, no network call.
        app.settings.update_server_url = None;
        let _ = app.update(Message::CheckSignedUpdate);
        assert_eq!(
            app.signed_update,
            SignedUpdateUiState::Failed {
                error: "No signed update server URL configured".into()
            }
        );

        // A verified manifest becomes an installable offer.
        let _ = app.update(Message::SignedUpdateChecked(Ok(sample_signed_manifest(
            "1.2.4",
        ))));
        assert_eq!(
            app.signed_update,
            SignedUpdateUiState::Offered {
                version: "1.2.4".into()
            }
        );
        assert!(app.pending_signed_manifest.is_some());

        // A failed verification clears the offer.
        let _ = app.update(Message::SignedUpdateChecked(Err(
            "signature rejected".into()
        )));
        assert!(matches!(
            app.signed_update,
            SignedUpdateUiState::Failed { .. }
        ));
        assert!(app.pending_signed_manifest.is_none());

        // Install without a pending offer → explicit failure (no install).
        let _ = app.update(Message::InstallSignedUpdate);
        assert!(matches!(
            app.signed_update,
            SignedUpdateUiState::Failed { .. }
        ));
    }

    #[test]
    fn signed_update_install_is_deferred_during_playback() {
        let storage = Storage::open_in_memory().unwrap();
        let (mut app, _) = ZenkaiApp::from_storage(storage, false);
        let _ = app.update(Message::SignedUpdateChecked(Ok(sample_signed_manifest(
            "1.2.4",
        ))));
        app.playing = true;
        let _ = app.update(Message::InstallSignedUpdate);
        assert_eq!(
            app.signed_update,
            SignedUpdateUiState::Deferred {
                reason: "Deferred: active media playback in progress".into()
            }
        );
        // Deferred install must NOT have started a download (still offered).
        assert!(app.pending_signed_manifest.is_some());
    }

    #[test]
    fn signed_update_install_outcomes_map_to_terminal_states() {
        let storage = Storage::open_in_memory().unwrap();
        let (mut app, _) = ZenkaiApp::from_storage(storage, false);
        let _ = app.update(Message::SignedUpdateChecked(Ok(sample_signed_manifest(
            "1.2.4",
        ))));

        // Healthy install → Updated, offer consumed.
        let _ = app.update(Message::SignedUpdateInstallFinished(Ok(
            SignedUpdateInstallOutcome::Installed {
                version: "1.2.4".into(),
            },
        )));
        assert_eq!(
            app.signed_update,
            SignedUpdateUiState::Updated {
                version: "1.2.4".into()
            }
        );
        assert!(app.pending_signed_manifest.is_none());

        // Rolled-back install (failed health check) is reported honestly.
        let _ = app.update(Message::SignedUpdateChecked(Ok(sample_signed_manifest(
            "1.2.5",
        ))));
        let _ = app.update(Message::SignedUpdateInstallFinished(Ok(
            SignedUpdateInstallOutcome::RolledBack {
                version: "1.2.5".into(),
            },
        )));
        assert!(matches!(
            app.signed_update,
            SignedUpdateUiState::RolledBack { .. }
        ));

        // Infrastructure error during install → Failed.
        let _ = app.update(Message::SignedUpdateChecked(Ok(sample_signed_manifest(
            "1.2.6",
        ))));
        let _ = app.update(Message::SignedUpdateInstallFinished(Err(
            "download digest mismatch".into(),
        )));
        assert!(matches!(
            app.signed_update,
            SignedUpdateUiState::Failed { .. }
        ));
    }

    #[test]
    fn storage_fallback_notice_surfaces_non_silently_and_dismisses() {
        let storage = Storage::open_in_memory().unwrap();
        let (mut app, _) = ZenkaiApp::from_storage(storage, false);
        assert!(app.storage_notice.is_none());
        app.storage_notice = Some("In-memory fallback active".into());
        assert_eq!(
            app.storage_notice.as_deref(),
            Some("In-memory fallback active")
        );
        let _ = app.update(Message::DismissStorageNotice);
        assert!(app.storage_notice.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn gui_updater_live_https_server_roundtrip_and_rollback() {
        use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
        use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
        use sha2::{Digest, Sha256};
        use zenkai_core::storage::WatchlistItem;

        let tmp = std::env::temp_dir().join("zenkai_p92_gui_https_updater");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("srv")).unwrap();
        std::fs::create_dir_all(tmp.join("app")).unwrap();
        std::fs::create_dir_all(tmp.join("data")).unwrap();

        // 1. Generate TLS cert + key for local HTTPS server
        let cert_pem = tmp.join("cert.pem");
        let key_pem = tmp.join("key.pem");
        let openssl_cnf = tmp.join("openssl.cnf");
        std::fs::write(
            &openssl_cnf,
            "[req]\ndistinguished_name = dn\nx509_extensions = v3_ext\nprompt = no\n[dn]\nCN = 127.0.0.1\n[v3_ext]\nbasicConstraints = critical,CA:FALSE\nkeyUsage = critical,digitalSignature,keyEncipherment\nextendedKeyUsage = serverAuth\nsubjectAltName = IP:127.0.0.1\n",
        )
        .unwrap();
        let ssl_ok = std::process::Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-sha256",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-config",
                openssl_cnf.to_str().unwrap(),
                "-keyout",
                key_pem.to_str().unwrap(),
                "-out",
                cert_pem.to_str().unwrap(),
            ])
            .status()
            .expect("openssl required for HTTPS updater test");
        assert!(ssl_ok.success());

        // 2. Seed SQLite user data & initial v1.1.1 installed app
        let db_path = tmp.join("data/zenkai.db");
        let st = Storage::open_file(&db_path).unwrap();
        st.upsert_watchlist(&WatchlistItem {
            media_id: 21,
            media_type: "ANIME".into(),
            title: "ONE PIECE".into(),
            list_status: "WATCHING".into(),
            progress: 1120,
            updated_at: 1_796_200_000,
        })
        .unwrap();
        let (mut app, _) = ZenkaiApp::from_storage(st, false);

        let target_exe = tmp.join("app/zenkai-desktop");
        std::fs::write(
            &target_exe,
            b"#!/bin/sh\nif [ \"$1\" = \"--self-check\" ]; then echo v1.1.1; exit 0; fi\n",
        )
        .unwrap();

        // 3. Build signed v1.2.4 (healthy) and v1.2.5 (failing health check) payloads
        let signing_key = SigningKey::from_bytes(&[77u8; 32]);
        let verifying_key = VerifyingKey::from(&signing_key);

        let good_bin =
            b"#!/bin/sh\nif [ \"$1\" = \"--self-check\" ]; then echo v1.2.4 OK; exit 0; fi\n";
        let good_sha = format!("{:x}", Sha256::digest(good_bin));
        std::fs::write(tmp.join("srv/zenkai-1.2.4.bin"), good_bin).unwrap();

        let bad_bin = b"#!/bin/sh\nexit 134\n";
        let bad_sha = format!("{:x}", Sha256::digest(bad_bin));
        std::fs::write(tmp.join("srv/zenkai-1.2.5.bin"), bad_bin).unwrap();

        // 4. Start local HTTPS server via python3 stdlib ssl + http.server
        let port_file = tmp.join("port.txt");
        let srv_child = std::process::Command::new("python3")
            .args([
                "-c",
                r#"
import http.server, os, ssl, sys
os.chdir(sys.argv[1])
class Q(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
httpd = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Q)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(sys.argv[2], sys.argv[3])
httpd.socket = ctx.wrap_socket(httpd.socket, server_side=True)
open(sys.argv[4], "w").write(str(httpd.server_port))
httpd.serve_forever()
"#,
                tmp.join("srv").to_str().unwrap(),
                cert_pem.to_str().unwrap(),
                key_pem.to_str().unwrap(),
                port_file.to_str().unwrap(),
            ])
            .spawn()
            .expect("python3 https server");

        struct KillOnDrop(std::process::Child);
        impl Drop for KillOnDrop {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let _srv_guard = KillOnDrop(srv_child);

        let mut port = None;
        for _ in 0..200 {
            if let Ok(p) = std::fs::read_to_string(&port_file) {
                if let Ok(n) = p.trim().parse::<u16>() {
                    port = Some(n);
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let port = port.expect("HTTPS server did not bind port");

        let run_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            let good_manifest = zenkai_core::updater::SignedReleaseManifest {
                version: "1.2.4".into(),
                target_os: std::env::consts::OS.into(),
                target_arch: std::env::consts::ARCH.into(),
                asset_name: "zenkai-1.2.4.bin".into(),
                asset_url: format!("https://127.0.0.1:{port}/zenkai-1.2.4.bin"),
                sha256: good_sha.clone(),
                issued_at_unix: now - 60,
                expires_at_unix: now + 3600,
                manifest_seq: 1,
            };
            let gm_bytes = serde_json::to_vec(&good_manifest).unwrap();
            let gm_sig = B64.encode(signing_key.sign(&gm_bytes).to_bytes());
            std::fs::write(tmp.join("srv/latest-manifest.json"), &gm_bytes).unwrap();
            std::fs::write(tmp.join("srv/latest-manifest.sig"), &gm_sig).unwrap();

            let cert_bytes = std::fs::read(&cert_pem).unwrap();
            let req_cert = reqwest::Certificate::from_pem(&cert_bytes).unwrap();
            let client = reqwest::Client::builder()
                .add_root_certificate(req_cert)
                .build()
                .unwrap();

            let rt = tokio::runtime::Runtime::new().unwrap();
            let (fetched_m, staged_good) = rt.block_on(async {
                let m_bytes = client
                    .get(format!("https://127.0.0.1:{port}/latest-manifest.json"))
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap();
                let s_txt = client
                    .get(format!("https://127.0.0.1:{port}/latest-manifest.sig"))
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .text()
                    .await
                    .unwrap();
                let sig_arr: [u8; 64] = B64.decode(s_txt.trim()).unwrap().try_into().unwrap();
                verifying_key
                    .verify_strict(&m_bytes, &ed25519_dalek::Signature::from_bytes(&sig_arr))
                    .unwrap();
                let parsed: zenkai_core::updater::SignedReleaseManifest =
                    serde_json::from_slice(&m_bytes).unwrap();
                let asset = client
                    .get(&parsed.asset_url)
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap();
                let staged = tmp.join("staged-1.2.4.bin");
                std::fs::write(&staged, &asset).unwrap();
                zenkai_core::security::verify_sha256_hex(&asset, &parsed.sha256).unwrap();
                (parsed, staged)
            });

            // Playback deferral check in GUI state machine
            let _ = app.update(Message::SignedUpdateChecked(Ok(fetched_m.clone())));
            app.playing = true;
            let _ = app.update(Message::InstallSignedUpdate);
            assert!(matches!(
                app.signed_update,
                SignedUpdateUiState::Deferred { .. }
            ));
            app.playing = false;

            // Healthy GUI install + --self-check
            let outcome = install_verified_update_to_target(
                &fetched_m,
                &staged_good,
                &tmp.join("data"),
                &target_exe,
            )
            .unwrap();
            let _ = app.update(Message::SignedUpdateInstallFinished(Ok(outcome)));
            assert_eq!(
                app.signed_update,
                SignedUpdateUiState::Updated {
                    version: "1.2.4".into()
                }
            );
            assert_eq!(read_update_state_seq(&tmp.join("data")).unwrap(), 1);

            // Failed v1.2.5 HTTPS download -> --self-check fails -> rollback to v1.2.4
            let bad_manifest = zenkai_core::updater::SignedReleaseManifest {
                version: "1.2.5".into(),
                target_os: std::env::consts::OS.into(),
                target_arch: std::env::consts::ARCH.into(),
                asset_name: "zenkai-1.2.5.bin".into(),
                asset_url: format!("https://127.0.0.1:{port}/zenkai-1.2.5.bin"),
                sha256: bad_sha,
                issued_at_unix: now - 60,
                expires_at_unix: now + 3600,
                manifest_seq: 2,
            };
            let bm_bytes = serde_json::to_vec(&bad_manifest).unwrap();
            let bm_sig = B64.encode(signing_key.sign(&bm_bytes).to_bytes());
            std::fs::write(tmp.join("srv/latest-manifest.json"), &bm_bytes).unwrap();
            std::fs::write(tmp.join("srv/latest-manifest.sig"), &bm_sig).unwrap();

            let staged_bad = rt.block_on(async {
                let asset = client
                    .get(&bad_manifest.asset_url)
                    .send()
                    .await
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap();
                let staged = tmp.join("staged-1.2.5.bin");
                std::fs::write(&staged, &asset).unwrap();
                staged
            });
            let _ = app.update(Message::SignedUpdateChecked(Ok(bad_manifest.clone())));
            let rb_outcome = install_verified_update_to_target(
                &bad_manifest,
                &staged_bad,
                &tmp.join("data"),
                &target_exe,
            )
            .unwrap();
            let _ = app.update(Message::SignedUpdateInstallFinished(Ok(rb_outcome)));
            assert!(matches!(
                app.signed_update,
                SignedUpdateUiState::RolledBack { .. }
            ));
            assert_eq!(std::fs::read(&target_exe).unwrap(), good_bin);
            assert_eq!(read_update_state_seq(&tmp.join("data")).unwrap(), 1);
            let st_check = Storage::open_file(&db_path).unwrap();
            assert!(st_check.quick_check().unwrap());
            assert_eq!(st_check.list_watchlist().unwrap().len(), 1);
        }));

        drop(_srv_guard);
        let _ = std::fs::remove_dir_all(&tmp);
        run_res.unwrap();
    }
}
