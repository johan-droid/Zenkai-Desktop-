pub mod api_router;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Security authorization tier for every renderer-invocable IPC command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthLevel {
    /// Read-only or non-destructive UI operations.
    Public,
    /// Mutations to user settings, downloads, local file opening, or external links.
    Sensitive,
    /// Credential storage and self-update installation.
    Privileged,
}

/// Typed IPC command catalog covering all Electron-parity and native Rust operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcCommand {
    // App & updater
    AppVersion,
    DebugLog,
    UpdaterCheck,
    UpdaterStartDownload,
    UpdaterInstall,
    UpdaterDiagnostics,
    // System & window
    SystemOpenFile,
    SystemOpenExternal,
    WindowLoadWebPortal,
    // Settings
    SettingsGet,
    SettingsSet,
    SettingsPickDownloadDir,
    // Downloads
    DownloadsList,
    DownloadsStorage,
    DownloadsRemove,
    DownloadsPause,
    DownloadsResume,
    DownloadsRetry,
    DownloadsStart,
    DownloadsResolve,
    // Presence & GPU
    RpcSet,
    RpcClear,
    GpuGetDiagnostics,
    // Credentials (secret-safe)
    TmdbStatus,
    TmdbSetCredentials,
    TmdbClearCredentials,
    // Desktop Supabase PKCE OAuth handoff & auth storage
    AuthBeginOAuth,
    AuthOpenAuthorizeUrl,
    AuthCancelOAuth,
    AuthDrainCallbacks,
    AuthStorageGet,
    AuthStorageSet,
    AuthStorageRemove,
    // Native player
    PlayerLoad,
    PlayerPlay,
    PlayerPause,
    PlayerClose,
    PlayerSetUpscale,
    PlayerRenderFrame,
    PlayerSeek,
    PlayerSetMuted,
    PlayerSetVolume,
    PlayerSetFullscreen,
    PlayerSetSpeed,
    PlayerAddSubtitle,
    PlayerSelectTrack,
    PlayerState,
    PlaybackState,
    // Backend API proxy
    ApiFetch,
    // IPC control plane
    IpcCancel,
}

impl IpcCommand {
    /// Resolves a wire method name (including legacy Electron aliases) into a typed command.
    pub fn from_method(method: &str) -> Option<Self> {
        match method {
            "app:version" => Some(Self::AppVersion),
            "debug:log" => Some(Self::DebugLog),
            "app:checkUpdate" | "updater:check" => Some(Self::UpdaterCheck),
            "app:startUpdateDownload" | "updater:start-download" => {
                Some(Self::UpdaterStartDownload)
            }
            "app:installUpdate" | "updater:install" => Some(Self::UpdaterInstall),
            "app:updateDiagnostics" | "updater:diagnostics" => Some(Self::UpdaterDiagnostics),
            "app:openFile" => Some(Self::SystemOpenFile),
            "system:openExternal" => Some(Self::SystemOpenExternal),
            "window:loadWebPortal" => Some(Self::WindowLoadWebPortal),
            "settings:get" => Some(Self::SettingsGet),
            "settings:set" => Some(Self::SettingsSet),
            "settings:pickDownloadDir" => Some(Self::SettingsPickDownloadDir),
            "downloads:list" => Some(Self::DownloadsList),
            "downloads:storage" => Some(Self::DownloadsStorage),
            "downloads:remove" => Some(Self::DownloadsRemove),
            "downloads:pause" => Some(Self::DownloadsPause),
            "downloads:resume" => Some(Self::DownloadsResume),
            "downloads:retry" => Some(Self::DownloadsRetry),
            "downloads:start" => Some(Self::DownloadsStart),
            "downloads:resolve" => Some(Self::DownloadsResolve),
            "rpc:set" => Some(Self::RpcSet),
            "rpc:clear" => Some(Self::RpcClear),
            "gpu:getDiagnostics" => Some(Self::GpuGetDiagnostics),
            "tmdb:status" => Some(Self::TmdbStatus),
            "tmdb:setCredentials" => Some(Self::TmdbSetCredentials),
            "tmdb:clearCredentials" => Some(Self::TmdbClearCredentials),
            "auth:beginOAuth" => Some(Self::AuthBeginOAuth),
            "auth:openAuthorizeUrl" => Some(Self::AuthOpenAuthorizeUrl),
            "auth:cancelOAuth" => Some(Self::AuthCancelOAuth),
            "auth:drainCallbacks" => Some(Self::AuthDrainCallbacks),
            "auth:storageGet" => Some(Self::AuthStorageGet),
            "auth:storageSet" => Some(Self::AuthStorageSet),
            "auth:storageRemove" => Some(Self::AuthStorageRemove),
            "player:load" => Some(Self::PlayerLoad),
            "player:play" => Some(Self::PlayerPlay),
            "player:pause" => Some(Self::PlayerPause),
            "player:close" => Some(Self::PlayerClose),
            "player:setUpscale" => Some(Self::PlayerSetUpscale),
            "player:renderFrame" => Some(Self::PlayerRenderFrame),
            "player:seek" => Some(Self::PlayerSeek),
            "player:setMuted" => Some(Self::PlayerSetMuted),
            "player:setVolume" => Some(Self::PlayerSetVolume),
            "player:setFullscreen" => Some(Self::PlayerSetFullscreen),
            "player:setSpeed" => Some(Self::PlayerSetSpeed),
            "player:addSubtitle" => Some(Self::PlayerAddSubtitle),
            "player:selectTrack" => Some(Self::PlayerSelectTrack),
            "player:state" => Some(Self::PlayerState),
            "playback:state" => Some(Self::PlaybackState),
            "api:fetch" => Some(Self::ApiFetch),
            "ipc:cancel" => Some(Self::IpcCancel),
            _ => None,
        }
    }

    pub fn auth_level(&self) -> AuthLevel {
        match self {
            Self::UpdaterInstall
            | Self::TmdbSetCredentials
            | Self::TmdbClearCredentials
            | Self::AuthStorageGet
            | Self::AuthStorageSet
            | Self::AuthStorageRemove => AuthLevel::Privileged,
            Self::UpdaterStartDownload
            | Self::SystemOpenFile
            | Self::SystemOpenExternal
            | Self::AuthBeginOAuth
            | Self::AuthOpenAuthorizeUrl
            | Self::AuthCancelOAuth
            | Self::AuthDrainCallbacks
            | Self::WindowLoadWebPortal
            | Self::SettingsSet
            | Self::SettingsPickDownloadDir
            | Self::DownloadsStart
            | Self::DownloadsRemove
            | Self::DownloadsPause
            | Self::DownloadsResume
            | Self::DownloadsRetry
            | Self::PlayerLoad
            | Self::PlayerAddSubtitle => AuthLevel::Sensitive,
            _ => AuthLevel::Public,
        }
    }

    /// Canonical wire method name for auditing and structured logs.
    pub fn canonical_name(&self) -> &'static str {
        match self {
            Self::AppVersion => "app:version",
            Self::DebugLog => "debug:log",
            Self::UpdaterCheck => "updater:check",
            Self::UpdaterStartDownload => "updater:start-download",
            Self::UpdaterInstall => "updater:install",
            Self::UpdaterDiagnostics => "updater:diagnostics",
            Self::SystemOpenFile => "app:openFile",
            Self::SystemOpenExternal => "system:openExternal",
            Self::WindowLoadWebPortal => "window:loadWebPortal",
            Self::SettingsGet => "settings:get",
            Self::SettingsSet => "settings:set",
            Self::SettingsPickDownloadDir => "settings:pickDownloadDir",
            Self::DownloadsList => "downloads:list",
            Self::DownloadsStorage => "downloads:storage",
            Self::DownloadsRemove => "downloads:remove",
            Self::DownloadsPause => "downloads:pause",
            Self::DownloadsResume => "downloads:resume",
            Self::DownloadsRetry => "downloads:retry",
            Self::DownloadsStart => "downloads:start",
            Self::DownloadsResolve => "downloads:resolve",
            Self::RpcSet => "rpc:set",
            Self::RpcClear => "rpc:clear",
            Self::GpuGetDiagnostics => "gpu:getDiagnostics",
            Self::TmdbStatus => "tmdb:status",
            Self::TmdbSetCredentials => "tmdb:setCredentials",
            Self::TmdbClearCredentials => "tmdb:clearCredentials",
            Self::AuthBeginOAuth => "auth:beginOAuth",
            Self::AuthOpenAuthorizeUrl => "auth:openAuthorizeUrl",
            Self::AuthCancelOAuth => "auth:cancelOAuth",
            Self::AuthDrainCallbacks => "auth:drainCallbacks",
            Self::AuthStorageGet => "auth:storageGet",
            Self::AuthStorageSet => "auth:storageSet",
            Self::AuthStorageRemove => "auth:storageRemove",
            Self::PlayerLoad => "player:load",
            Self::PlayerPlay => "player:play",
            Self::PlayerPause => "player:pause",
            Self::PlayerClose => "player:close",
            Self::PlayerSetUpscale => "player:setUpscale",
            Self::PlayerRenderFrame => "player:renderFrame",
            Self::PlayerSeek => "player:seek",
            Self::PlayerSetMuted => "player:setMuted",
            Self::PlayerSetVolume => "player:setVolume",
            Self::PlayerSetFullscreen => "player:setFullscreen",
            Self::PlayerSetSpeed => "player:setSpeed",
            Self::PlayerAddSubtitle => "player:addSubtitle",
            Self::PlayerSelectTrack => "player:selectTrack",
            Self::PlayerState => "player:state",
            Self::PlaybackState => "playback:state",
            Self::ApiFetch => "api:fetch",
            Self::IpcCancel => "ipc:cancel",
        }
    }
}

/// Validates caller-origin authorization against the command's required tier.
pub fn authorize_command(cmd: &IpcCommand, trusted_origin: bool) -> bool {
    if trusted_origin {
        return true;
    }
    // Untrusted frames are denied EVERY command, including Public reads.
    let _ = cmd.auth_level();
    false
}

/// Rejects unexpected non-object/non-null payloads for commands expecting named parameters.
pub fn expect_object_or_null(params: &Value, cmd: &IpcCommand) -> anyhow::Result<()> {
    if params.is_null() || params.is_object() {
        return Ok(());
    }
    // Allow bare string shorthand for openFile / openExternal / download id commands.
    if params.is_string()
        && matches!(
            cmd,
            IpcCommand::SystemOpenFile
                | IpcCommand::SystemOpenExternal
                | IpcCommand::DownloadsRemove
                | IpcCommand::DownloadsPause
                | IpcCommand::DownloadsResume
                | IpcCommand::DownloadsRetry
        )
    {
        return Ok(());
    }
    anyhow::bail!("invalid parameter shape for {}", cmd.canonical_name())
}
