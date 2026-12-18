# Linux Runtime Reliability, Packaging & WebView Security — Final Draft

**Branch:** `integration/web-upstream-202612`  
**Scope:** Agent 6 Phase 2 deliverables (`os_hooks.rs`, `storage.rs`, `webview.rs`, `main.rs`, `package_linux.sh`)  
**Status:** Phase 2 implementation and crate-level unit/check gates complete; Phase 3/4 candidate packaging SHA-256 & live smoke-test evidence pending.

---

## 1. Summary of Changes Implemented

### 1.1 `rust/crates/zenkai-core/src/os_hooks.rs`
- **Power-event `dbus-monitor` lifecycle (`PowerPauseGuard` + `start_power_pause_listener_guarded`):**
  - Replaced detached `dbus-monitor` child spawning with a guarded `Arc<Mutex<Option<Child>>>` handle (`PowerPauseGuard`).
  - `PowerPauseGuard::shutdown()` and `Drop` send `SIGKILL` (`child.kill()`) and `child.wait()` to terminate and reap `dbus-monitor` cleanly on window close, tray quit, update restart, or error exit — eliminating orphan `dbus-monitor` processes.
  - Added Linux unit test `os_hooks::tests::power_pause_guard_terminates_and_reaps_child_process` verifying `/proc/<pid>` is gone after `shutdown()`.
- **Single-instance IPC socket hardening:**
  - Added `500ms` read timeout (`set_read_timeout`) and `8192`-byte read cap (`take(8192)`) to the Unix socket accept loop in `start_single_instance_listener()` so an unclosed local client cannot wedge deep-link / focus forwarding.
- **AppImage-safe protocol registration (`resolve_protocol_exec_path`, `register_linux_protocol_handler`):**
  - Prefers `$APPIMAGE` when running inside an AppImage and refuses ephemeral `/tmp/.mount_*` executable paths when `$APPIMAGE` is absent.
  - Invokes `update-desktop-database` and `xdg-mime` only when `~/.local/share/applications/zenkai-desktop.desktop` was newly written or updated (`needs_write`).
  - Added unit test `os_hooks::tests::protocol_exec_path_prefers_appimage_and_skips_ephemeral_mount`.

### 1.2 `rust/crates/zenkai-core/src/storage.rs`
- **Absolute default download directory (`default_download_dir`):**
  - `AppSettings::default().download_dir` now resolves to an absolute path (`$XDG_DOWNLOAD_DIR/Zenkai`, `$HOME/Downloads/Zenkai` / `%USERPROFILE%\Downloads\Zenkai`, or `<app_data_dir>/downloads`) instead of relative `"Downloads/Zenkai"`.
  - `Storage::load_settings()` upgrades legacy relative `"Downloads/Zenkai"` or blank values to `default_download_dir()` while preserving all explicit user-configured paths.
  - Added `conn.busy_timeout(Duration::from_millis(5000))` in `Storage::open_file`.
  - Added unit test `storage::download_metadata_tests::default_download_dir_is_absolute_and_custom_paths_persist`.

### 1.3 `rust/crates/zenkai-ui/src/webview.rs`
- **Non-shell external URL launcher (`validate_external_launch_uri`, `spawn_external_browser`):**
  - Removed Windows `cmd /C start` shell invocation. External launches now validate `https://` (via `validate_external_url`, SSRF-safe) or `mailto:` and reject control characters, whitespace, quotes, backticks, and shell metacharacters (`&`, `|`, `;`, `$`, `>`, `<`, `^`, `!`, `(`, `)`).
  - Launches via `explorer.exe` on Windows, `xdg-open` on Linux, and `open` on macOS, reaping child processes in a waiter thread.
- **`/__proxy` & navigation security (`is_allowed_navigation_uri`, `sanitize_proxy_content_type`, `serve_static_asset`):**
  - `with_navigation_handler` now parses URIs and blocks top-level navigation to `/__proxy` and `/__player-frame` (as well as non-`zenkai-app://localhost` origins).
  - `/__proxy` rejects active/scriptable MIME types (`text/html`, `application/xhtml+xml`, `image/svg+xml`, `text/javascript`, `application/javascript`, `application/x-javascript`, `application/ecmascript`, `text/ecmascript`, `application/xml`, `text/xml`) with HTTP `415 Unsupported Media Type` and sets `X-Content-Type-Options: nosniff` on all proxy responses.
  - `serve_static_asset` returns HTTP `404` for `/api/...`, `/__proxy...`, and `/__player-frame...` instead of falling back to SPA `index.html`.
- **`api:fetch` JS shim fixes (`build_init_script`):**
  - Forwards `method`, `headers`, and `body` from `RequestInit` / `Request` to `invoke("api:fetch", ...)`.
  - Surfaces an explicit HTTP `502` JSON error `Response` when `api:fetch` fails rather than falling through to `origFetch` (which previously served SPA `index.html` with `200 OK`).
- **Clean shutdown & `libmpv` teardown (`cleanup_on_exit`):**
  - On `CloseRequested`, `TrayEvent::Quit`, `UserEvent::Quit`, and `UserEvent::RestartApp`: pauses and drops `MpvEngine` (releasing `mpv_render_context_free` + `mpv_terminate_destroy`), drops `LiveGpuUpscaler`, cancels active download tokens, shuts down Discord RPC, terminates/reaps `PowerPauseGuard`, and unlinks the single-instance socket (skipped in `--data-dir` or `ZENKAI_SCREENSHOT_PATH` modes).
- **Linux WebKitGTK renderer crash recovery:**
  - Hooked `wk.connect_web_process_terminated` on Linux to log termination reasons, auto-reload `zenkai-app://localhost/` up to 2 times within 30s, and display a styled recovery page with a manual reload button if rapid crashes repeat.
- Added 4 unit tests in `webview::tests` covering navigation/proxy MIME blocking, external URI shell-injection rejection, static asset SPA-fallback guarding, and JS shim `RequestInit`/`502` error surfacing.

### 1.4 `rust/crates/zenkai-ui/src/main.rs` & `rust/scripts/package_linux.sh`
- `APP_VERSION` fallback now uses `env!("CARGO_PKG_VERSION")` instead of hardcoded `"1.3.0"`.
- Startup skips `register_linux_protocol_handler` when `ZENKAI_SCREENSHOT_PATH` or `--data-dir` is set so isolated QA runs do not mutate host desktop entries.
- `rust/scripts/package_linux.sh` exports `ZENKAI_BUILD_VERSION="${PKG_VERSION}"` before `cargo build --release -p zenkai-ui`, aligns `.deb` `.desktop` metadata (`%u`, `StartupWMClass=zenkai-ui`, `MimeType=x-scheme-handler/zenkai;`), bundles `resources/icon.png` into the AppImage when available, and runs `--probe` on the built AppImage.

---

## 2. Phase 2 Verification Results (Observed)

| Check | Command | Result |
|---|---|---|
| `zenkai-core` tests | `cargo test --manifest-path rust/Cargo.toml -p zenkai-core -- --test-threads=2` | **PASS** (43 unit + 4 chromium migration + 2 sqlite migration + 5 updater acceptance = 54 passed, 0 failed) |
| `zenkai-core` Clippy | `cargo clippy --manifest-path rust/Cargo.toml -p zenkai-core --all-targets -- -D warnings` | **PASS** (0 warnings) |
| `zenkai-ui` check | `cargo check --manifest-path rust/Cargo.toml -p zenkai-ui --all-targets` | **PASS** |
| `zenkai-ui` WebView tests | `xvfb-run -a cargo test --manifest-path rust/Cargo.toml -p zenkai-ui -- --test-threads=2 webview::tests` | **PASS** (5 passed, 0 failed) |
| Packaging script syntax | `bash -n rust/scripts/package_linux.sh` | **PASS** |

---

## 3. Cross-File Integration Note (Outside Owned Files)

- `tests/unit/version-sync.test.ts:40-41` currently asserts `expect(rustMain).toContain('_ => "${version}"')`. Updating `APP_VERSION` in `main.rs` to `env!("CARGO_PKG_VERSION")` requires updating that Vitest assertion in `tests/unit/version-sync.test.ts` (not edited here per Phase 2 file ownership).

---

## 4. Phase 3 / Phase 4 Pending Evidence (Placeholders)

- **Candidate Build SHA-256 Checksums (`rust/target/dist/`):** *PENDING Phase 3/4 `package_linux.sh` run*
- **Live Linux Packaging & AppImage/DEB Smoke Test:** *PENDING Phase 3/4 execution*
- **Live Updater E2E (`rust/scripts/updater_e2e.sh`):** *PENDING Phase 3/4 execution*
- **Zero-Orphan Live GUI Close/Relaunch Verification:** *PENDING Phase 3/4 execution*
