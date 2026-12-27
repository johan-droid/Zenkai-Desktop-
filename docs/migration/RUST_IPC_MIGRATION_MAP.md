# Zenkai Desktop — IPC Migration Map (HEAD `1a4afbe`)

Complete audit of every Electron IPC channel (`src/shared/ipc-contract.ts`, `src/main/ipc/*.ipc.ts`, `src/preload/index.ts`) and every Rust bridge command (`rust/crates/zenkai-ui/src/bridge.rs`, `rust/crates/zenkai-ui/src/webview.rs`).

## 1. Request / Response Commands

| IPC Channel | Electron Owner | Rust Handler (`bridge.rs`) | Target Typed Command (M2) | Auth Level | Validation Rules | Status |
|---|---|---|---|---|---|---|
| `app:version` | `app.ipc.ts` | `"app:version"` | `AppCommand::Version` | Public | No params | Mapped |
| `app:checkUpdate` | `updater.ipc.ts` | `"app:checkUpdate"` | `UpdaterCommand::Check` | Public | No params | Mapped |
| `app:startUpdateDownload` | `updater.ipc.ts` | `"app:startUpdateDownload"` | `UpdaterCommand::StartDownload` | Sensitive | No params; requires verified manifest | Mapped |
| `app:installUpdate` | `updater.ipc.ts` | `"app:installUpdate"` | `UpdaterCommand::Install` | Privileged | Deferred while playing; verified archive only | Mapped |
| `app:updateDiagnostics` | `updater.ipc.ts` | `"app:updateDiagnostics"` | `UpdaterCommand::Diagnostics` | Public | No params | Mapped |
| `app:openFile` | `open-file.ipc.ts` | `"app:openFile"` | `SystemCommand::OpenFile` | Sensitive | Path containment, no symlinks out of roots, no executables/.app, no UNC/NUL | Mapped |
| `updater:check` | `updater.ipc.ts` | `IpcCommand::UpdaterCheck` (alias) | `UpdaterCommand::Check` | Public | Identical auth tier as `app:checkUpdate` | **Integrated (M7.5)** |
| `updater:start-download` | `updater.ipc.ts` | `IpcCommand::UpdaterStartDownload` (alias) | `UpdaterCommand::StartDownload` | Sensitive | Identical auth tier as `app:startUpdateDownload` | **Integrated (M7.5)** |
| `updater:install` | `updater.ipc.ts` | `IpcCommand::UpdaterInstall` (alias) | `UpdaterCommand::Install` | Privileged | Identical auth tier as `app:installUpdate` | **Integrated (M7.5)** |
| `updater:diagnostics` | `updater.ipc.ts` | `IpcCommand::UpdaterDiagnostics` (alias) | `UpdaterCommand::Diagnostics` | Public | Identical auth tier as `app:updateDiagnostics` | **Integrated (M7.5)** |
| `settings:get` | `settings.ipc.ts` | `"settings:get"` | `SettingsCommand::Get` | Public | No params; no secrets returned | Mapped |
| `settings:set` | `settings.ipc.ts` | `"settings:set"` | `SettingsCommand::Set` | Sensitive | Typed patch schema; validates `downloadDir` containment/system paths | Mapped |
| `settings:pickDownloadDir` | `settings.ipc.ts` | `"settings:pickDownloadDir"` | `SettingsCommand::PickDownloadDir` | Sensitive | No params; returns `{ canceled, path? }` | Mapped |
| `downloads:start` | `downloads.ipc.ts` | `"downloads:start"` | `DownloadCommand::Start` | Sensitive | ID bounds, positive IDs, safe server regex, SSRF check on URL | Mapped |
| `downloads:resolve` | `downloads.ipc.ts` | `"downloads:resolve"` | `DownloadCommand::Resolve` | Public | Positive `anilistId`/`episode`, `sub`/`dub`, safe `server` | Mapped |
| `downloads:list` | `downloads.ipc.ts` | `"downloads:list"` | `DownloadCommand::List` | Public | No params | Mapped |
| `downloads:remove` | `downloads.ipc.ts` | `"downloads:remove"` | `DownloadCommand::Remove` | Sensitive | Non-empty bounded `id` | Mapped |
| `downloads:pause` | `downloads.ipc.ts` | `"downloads:pause"` | `DownloadCommand::Pause` | Sensitive | Non-empty bounded `id` | Mapped |
| `downloads:resume` | `downloads.ipc.ts` | `"downloads:resume"` | `DownloadCommand::Resume` | Sensitive | Non-empty bounded `id` | Mapped |
| `downloads:retry` | `downloads.ipc.ts` | `"downloads:retry"` | `DownloadCommand::Retry` | Sensitive | Non-empty bounded `id` | Mapped |
| `downloads:storage` | `downloads.ipc.ts` | `"downloads:storage"` | `DownloadCommand::Storage` | Public | No params | Mapped |
| `rpc:set` | `rpc.ipc.ts` | `"rpc:set"` | `RpcCommand::Set` | Public | Bounded title/details, optional finite `startedAt` | Mapped |
| `rpc:clear` | `rpc.ipc.ts` | `"rpc:clear"` | `RpcCommand::Clear` | Public | No params | Mapped |
| `gpu:getDiagnostics` | `gpu.ipc.ts` | `IpcCommand::GpuGetDiagnostics` | `GpuCommand::GetDiagnostics` | Public | Returns `enhancementPolicy`, `pipelineMetrics` (honest `None` for unmeasured GPU timestamps/present), and `nativePlatformCapabilities` | **Integrated (M7.6)** |
| `window:loadWebPortal` | `window.ipc.ts` | `IpcCommand::WindowLoadWebPortal` | `WindowCommand::LoadWebPortal` | Sensitive | Opens validated external web portal URL via `validate_external_launch_uri` | **Integrated (M7.5)** |
| `playback:state` | `playback.ipc.ts` (one-way) | Handled via Rust `mpv` | `PlayerCommand::State` | Public | Read-only state snapshot | Mapped |
| `system:openExternal` | N/A (new in Rust) | `"system:openExternal"` | `SystemCommand::OpenExternal` | Sensitive | Strict `https`/`mailto` only, no shell metachars/whitespace/control chars, SSRF check | **Harden in M2/M7** |
| `tmdb:status` | N/A (Rust-only) | `"tmdb:status"` | `TmdbCommand::Status` | Public | Returns `{ configured: bool }` (never returns key!) | Mapped |
| `tmdb:setCredentials` | N/A (Rust-only) | `"tmdb:setCredentials"` | `TmdbCommand::SetCredentials` | Privileged | Non-empty bounded string; stored in OS keyring; never echoed | Mapped |
| `tmdb:clearCredentials` | N/A (Rust-only) | `"tmdb:clearCredentials"` | `TmdbCommand::ClearCredentials` | Privileged | Deletes from OS keyring + memory | Mapped |
| `player:load` | N/A (Rust-only) | `"player:load"` | `PlayerCommand::Load` | Sensitive | Validated media URL/path, optional referer & seek | Mapped |
| `player:play` | N/A (Rust-only) | `"player:play"` | `PlayerCommand::Play` | Public | No params | Mapped |
| `player:pause` | N/A (Rust-only) | `"player:pause"` | `PlayerCommand::Pause` | Public | No params | Mapped |
| `player:close` | N/A (Rust-only) | `"player:close"` | `PlayerCommand::Close` | Public | No params | Mapped |
| `player:seek` | N/A (Rust-only) | `"player:seek"` | `PlayerCommand::Seek` | Public | Finite non-negative seconds | Mapped |
| `player:setMuted` | N/A (Rust-only) | `"player:setMuted"` | `PlayerCommand::SetMuted` | Public | Boolean | Mapped |
| `player:setVolume` | N/A (Rust-only) | `"player:setVolume"` | `PlayerCommand::SetVolume` | Public | Finite clamped `0..=150` | Mapped |
| `player:setFullscreen` | N/A (Rust-only) | `"player:setFullscreen"` | `PlayerCommand::SetFullscreen` | Public | Boolean | Mapped |
| `player:setSpeed` | N/A (Rust-only) | `"player:setSpeed"` | `PlayerCommand::SetSpeed` | Public | Finite clamped `0.25..=4.0` | Mapped |
| `player:setUpscale` | N/A (Rust-only) | `"player:setUpscale"` | `PlayerCommand::SetUpscale` | Public | Boolean | Mapped |
| `player:renderFrame` | N/A (Rust-only) | `"player:renderFrame"` | `PlayerCommand::RenderFrame` | Public | Bounded dimensions `16..=1920 x 16..=1080` | Mapped |
| `player:addSubtitle` | N/A (Rust-only) | `"player:addSubtitle"` | `PlayerCommand::AddSubtitle` | Sensitive | Validated URL or contained path | Mapped |
| `player:selectTrack` | N/A (Rust-only) | `"player:selectTrack"` | `PlayerCommand::SelectTrack` | Public | Kind enum (`audio`/`sub`/`video`), optional bounded pref | Mapped |
| `player:state` | N/A (Rust-only) | `"player:state"` | `PlayerCommand::State` | Public | No params | Mapped |
| `api:fetch` | N/A (Electron used HTTP proxy) | `IpcCommand::ApiFetch` | `ApiCommand::Fetch` | Public | Strict `validate_api_path`, GET/HEAD only (non-GET rejected explicitly rather than silently downgraded) | **Integrated (M7.5)** |
| `debug:log` | N/A (Rust-only) | `IpcCommand::DebugLog` | `DebugCommand::Log` | Public | Bounded string, redacted via `redact_secrets` before tracing output | **Integrated (M7.5)** |
| `ipc:cancel` | N/A (new in M2) | `IpcCommand::IpcCancel` | `IpcCommand::Cancel` | Public | Cooperatively aborts in-flight `dispatch_typed` future via `run_with_cancel_and_timeout` (`IpcCancel`/`UpdaterInstall` exempt) | **Integrated (M7.5)** |

## 2. Host → Renderer Events

| Event Name | Electron Source | Rust Source | Payload Schema | Status |
|---|---|---|---|---|
| `updater:status` | `src/main/updater.ts` | `bridge.rs` (updater handlers) | `UpdateStatusEvent` | Mapped |
| `playback:pause` | `playback.ts` / `power.ts` / `tray.ts` | `webview.rs` (tray/power) | `null` / `void` | Mapped |
| `notify:click` | `src/main/notify.ts` | `webview.rs` listener (needs emitter service) | `{ id: string }` | Partial |
| `auth:callback` | `src/main/protocol.ts` | `webview.rs` (deep link) | `{ token: string }` | Mapped |
| `player:state` | N/A | `webview.rs` (250ms mpv pump) | `NativePlayerState` | Mapped |
| `downloads:progress` | N/A (polling only) | `BridgeEvent::DownloadsProgress` → `webview.rs` `init_script` → `DownloadsPage.tsx` | `DownloadProgressEvent` | **Integrated (M7.5)** |
