# OS Integration Acceptance

**Date:** 2026-12-08  
**Host Platform Tested:** Linux (`x86_64`, Wayland `wayland-1` / X11 `:1`, `xvfb-run` available)  
**Scope:** Native Rust OS hooks (`rust/crates/zenkai-core/src/os_hooks.rs`, `discord_rpc.rs`, `platform.rs`) and `zenkai-ui` integration (`rust/crates/zenkai-ui/src/main.rs`).

---

## 1. Platform Verification Matrix

| Capability | Linux (`x86_64`) | Windows / macOS | Implementation & Evidence |
|---|---|---|---|
| **Single-Instance Lock & Deep-Link Forwarding** | **PASS** | **NOT APPLICABLE** (not tested on Windows/macOS hosts) | Unix domain socket listener (`start_single_instance_listener`, `try_forward_to_running_instance`) wired in `zenkai-ui` `main()` and `ZenkaiApp::new()`. Verified by `os_hooks::tests::single_instance_socket_forwards_deep_link_and_focus`. |
| **Deep-Link Parsing & Dispatch (`zenkai://`)** | **PASS** | **NOT APPLICABLE** (not tested on Windows/macOS hosts) | `parse_deep_link` + `Message::HandleDeepLink` (`AuthCallback`, `OpenAnime`). Linux `.desktop` + `xdg-mime` registration via `register_linux_protocol_handler`. Verified by `tests::validates_deep_links` and `tests::os_hooks_deep_link_sleep_pause_and_folder_picker_work`. |
| **Power / Sleep Pause Listener** | **PASS** (Listener & pause state wired) | **NOT APPLICABLE** | `start_power_pause_listener` monitors `dbus-monitor` `PrepareForSleep` on Linux (`/home/ashutoshsahoo/anaconda3/bin/dbus-monitor` present). `Message::SystemSleepPause` pauses `mpv`, flushes progress, clears Discord RPC, and shows toast. Verified by `tests::os_hooks_deep_link_sleep_pause_and_folder_picker_work`. |
| **Native Folder Picker (`Settings` Browse...)** | **BLOCKED** (on host missing `zenity`/`kdialog`) / **PASS** (UI fallback & handler) | **NOT APPLICABLE** | `pick_folder_native()` + `Message::PickDownloadFolder` / `Message::DownloadFolderPicked` wired in `Route::Settings`. `zenity` and `kdialog` are **not installed** on this Linux host (`which zenity kdialog` returned none), so `DownloadFolderPicked(None)` surfaces a clear fallback message while `DownloadFolderPicked(Some(dir))` persists the path. |
| **Discord Rich Presence Emit & Clear** | **PASS** | **NOT APPLICABLE** | `discord_rpc::emit_presence` on active playback and `discord_rpc::clear_presence` on pause (`TogglePlayPause`), `SystemSleepPause`, and navigating away from `Route::Player`. IPC socket detected (`discord_ipc_socket_present: true`). Verified by `discord_rpc::tests::frames_discord_ipc_handshake_and_activity_cleanly`. |
| **System Tray Indicator Libraries** | **PASS** (Capability detected) | **NOT APPLICABLE** | `pkg-config --exists ayatana-appindicator3-0.1 gtk+-3.0` succeeded (`desktop_tray_indicator_present: true` in `--probe`). |
| **OS Keyring (`Secret Service`)** | **PASS** | **NOT APPLICABLE** | Verified by `tests::os_keyring_roundtrip_when_secret_service_available` in `zenkai-core`. |

---

## 2. Reproducible Verification

```bash
cargo test --manifest-path rust/Cargo.toml -p zenkai-core
cargo test --manifest-path rust/Cargo.toml -p zenkai-ui
```
- `zenkai-core`: 28 unit + 8 integration tests passed (36/36).
- `zenkai-ui`: 3 lib + 24 bin tests passed (27/27).
