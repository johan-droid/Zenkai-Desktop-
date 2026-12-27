# Zenkai Desktop — Rust Release-Candidate Baseline & Qualification Checklist

> [!NOTE]
> **Current Repository State (Updated post-M8-B):** `main` / `origin/main` is at `6fbef862c42b7c1e63c54391450239deb5420b2f` (doc-only advance over the CI-qualified code baseline `905eacce4d7378ee0116706c603c4c3695bdf194` recorded in Section 2 below). GitHub Actions signing configuration names (`ZENKAI_UPDATE_PUBLIC_KEY_B64` repository variable and `ZENKAI_UPDATE_SIGNING_KEY_B64` repository secret) are verified present; no published production-signed `rust-v*` release manifest has been verified end-to-end yet. Uncommitted local Batches 1–2 fixes and cleanup/doc modernization changes sit on top of `6fbef862`.

- **Original Audit Baseline Commit:** `1a4afbe9579a04d35a0825ac6040d8ae4472d130` (pre-PR #17; merged M8-B CI baseline is `905eacce` below)
- **Electron Status:** Preserved intact (do **NOT** retire until all gates below pass)

---

## 1. Hygiene & Parity Verification (Completed Headlessly)

- [x] **Diff Hygiene (M8 Verified):** `git status --short --branch` reviewed (`39` modified, `36` untracked). Zero untracked binaries, zero debug/secret additions (`NO_DEBUG_OR_SECRET_ADDITIONS`).
- [x] **M8 Gap-Closure Fixes Verified:**
  - `M8-001` (P0): `generate_oauth_state()` now uses cross-platform `getrandom = "0.4"` (`getrandom::fill`, 256-bit OS CSPRNG on Linux/Windows/macOS; zero `unsafe`, zero fake fallbacks).
  - `M8-002` (P0): Native Rust desktop rejects legacy token-in-URI (`DeepLinkAction::AuthCallback`) in both `webview.rs` and `AuthContext.tsx` (Electron keeps backward-compat).
  - `M8-003` (P0): Documented exact `@supabase/auth-js` v2.119.0 PKCE binding vs `OAuthAttemptManager` active-attempt correlation (`GoTrueClient.js:4899` warns extra query params break exact redirect allow-list matching).
  - `M8-004` (P1): OS keyring unavailable on Rust desktop falls back to ephemeral in-memory `Map` (never silently writes plaintext refresh tokens to `localStorage`).
  - `M8-005` (P1): `TaskSupervisor` now keys `inflight_requests` by monotonic `handle_id` (`register_request_handle` / `finish_request_handle`) preventing reload `id = 1` collisions.
  - `M8-006` (P2): `rust/scripts/package_linux.sh` unified to `zenkai-desktop-rust_${PKG_VERSION}_amd64-devtrust.deb` and `zenkai-desktop-rust-${PKG_VERSION}-linux-x86_64-devtrust.tar.gz`, matching `.github/workflows/rust-release.yml`.
- [x] **Bridge Behavioral Parity (M8-A):** Full differential audit against `HEAD:rust/crates/zenkai-ui/src/bridge.rs`:
  - **37/37** original IPC command arms accounted for (**33 PRESERVED**, **4 CHANGED_INTENTIONALLY**: `debug:log`, `system:openExternal`, `gpu:getDiagnostics`, `app:updateDiagnostics`; **0 REGRESSION**, **0 MISSING**).
  - **13** new commands added → **50** `IpcCommand` variants, **54** wire methods, **0** duplicates.
  - `api_router.rs`: **35/35** `/api/*` routes logic-equivalent to `HEAD:bridge.rs`.
- [x] **Linux Package Metadata Parity (Byte-for-Byte Match):** `rust/scripts/package_linux.sh` and `.github/workflows/rust-release.yml` emit identical:
  - `Depends: libc6 (>= 2.39), libgcc-s1, libglib2.0-0t64, libgtk-3-0t64, libwebkit2gtk-4.1-0, libjavascriptcoregtk-4.1-0, libsoup-3.0-0, libcairo2, libgdk-pixbuf-2.0-0, libdbus-1-3, libwayland-client0, libxkbcommon0, libx11-6, libfontconfig1, libmpv2`
  - `Recommends: libvulkan1, mesa-vulkan-drivers`
  - `Maintainer: Zenkai Desktop Maintainers <dev@zenkai.cfd>`
  - `Description: Zenkai Desktop native Rust client (Ubuntu/Pop!_OS 24.04+)`
  - `.desktop`: `Exec=... %u`, `Icon=zenkai-desktop`, `Type=Application`, `Terminal=false`, `Categories=AudioVideo;Video;`, `StartupWMClass=zenkai-desktop`, `MimeType=x-scheme-handler/zenkai;`
  - `dpkg-deb --root-owner-group` (`NON_ROOT_ENTRIES=0` / `251` entries)
  - Real `resources/icon.png` (`30,173` bytes) installed to `/usr/share/icons/hicolor/256x256/apps/zenkai-desktop.png`
- [x] **Windows `libmpv` Pin Parity (Byte-for-Byte Match):** `.github/workflows/rust-ci.yml` and `.github/workflows/rust-release.yml` share identical:
  - Tag: `20261210`
  - Asset: `mpv-dev-x86_64-20261210-git-afd386480c.7z`
  - SHA-256 (64 hex chars, upstream GitHub Releases API digest): `9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5`
  - Fail-closed `throw` on hash mismatch or missing `libmpv-2.dll`; zero `releases/latest` fallbacks.
- [x] **Headless Test & Build Baseline (M8 Verified):**
  - `cargo fmt --all -- --check` / `cargo check --workspace` / `cargo clippy --workspace --all-targets -- -D warnings`: **PASS**
  - `zenkai-api`: **32/32** (25 lib + 4 `provider_acceptance` + 3 `security_regression`)
  - `zenkai-core`: **65/65** (54 lib + 4 `electron_chromium_migration` + 2 `sqlite_v5_migration` + 5 `updater_acceptance`)
  - `zenkai-gpu`: **6/6**
  - `zenkai-media`: **17/17** (10 lib + 7 `dynamic_track_regression`)
  - `zenkai-ui`: **51/51** (38 lib + 2 main + 8 `ipc_contract_integration` + 1 `local_player_e2e` + 2 `stremio_remote_e2e` [env-dependent; passed this run])
  - Frontend: `pnpm test` **57/57 files, 403/403 tests** (1 live sub-check skipped inside `stream-proxy.test.ts`: remote Shield HTTP 405), `typecheck`, `lint`, `release:check` (532 files), `qa:registry` (37/59/20), `pnpm build` (**PASS**, binary not launched)
  - Offline script/workflow validation: `bash -n rust/scripts/package_linux.sh` **PASS**, YAML parse of `rust-ci.yml` & `rust-release.yml` **PASS**.
  - Offline Linux artifacts (M7.11, previously built & cleaned): `.deb` `9.9M` (`6e78b419d58cbb7e69bc3eb83ee7cf531f43bb2231e8ece9dead25aa812f57e1`), `.tar.gz` `13M` (`641746c35ec177abde44921aa47ca065ad14844d9b09fbdee989c03a17957811`), `NO_ELECTRON_IN_DEB`, `NO_ELECTRON_IN_TAR`, `0` unresolved `ldd`, `RPATH=NONE`, max `GLIBC_2.39`. *(Not rebuilt during M8.)*

---

## 2. M8-B CI Qualification Record — **PASS (`main` @ `905eacce`)**

- **Merged PR:** `#17` (`ci/m8-rust-qualification` → `main`; topic branch deleted; `main` is the single canonical branch locally and on `origin`).
- **Commit SHA:** `905eacce4d7378ee0116706c603c4c3695bdf194`
- **All 11/11 CI jobs green:**
  - `CI` (`52101579427`): **2/2 PASS**
  - `QA — Main Branch Integration` (`52101579492`): **3/3 PASS**
  - `Rust Native CI` (`52101579511`): **6/6 PASS** (Stage 1, Stage 2 + 42/42 Updater E2E, Windows MSVC, macOS ARM64, Linux Packaging `33/33`, Stage 4 Aggregator)
- **Verified CI Linux Artifacts (`52101579511`):**
  - `zenkai-desktop-rust_1.3.0_amd64-devtrust.deb`: `7dad3744bdcba7b51761b928164efb55cbc83c0fc779e07787f03c19b46709e7`
  - `zenkai-desktop-rust-1.3.0-linux-x86_64-devtrust.tar.gz`: `3eaafb78008fc8736ae2a211374f14e0b3353e4150e7f3728120b93a5b759a55`
  - `Zenkai-Desktop-1.3.0-x86_64-devtrust.AppImage`: `3c74f8d9fcd82ae139fd1f40bf0dae9da4e76ba9800d6280f624259d3cfdb3ff` (pinned `appimagetool` 1.9.0 verified; passed `--version`, `--self-check`, `--probe`)
- **Verified Platform Test-Count Reconciliation (`52101579511`):**
  - **Linux (`161103848585`):** **171** passed, 0 failed, 0 ignored.
  - **Windows MSVC (`161103848488`):** **162** passed, 0 failed, 0 ignored (`171 − 10 + 1 = 162`).
    - *10 Linux/Unix-only tests excluded on Windows:*
      - `discord_rpc::tests::discord_ipc_connect_update_reconnect_clear_and_shutdown`
      - `end_to_end_updater_interruption_health_rollback_and_sqlite_integrity`
      - `os_hooks::tests::power_pause_guard_terminates_and_reaps_child_process`
      - `os_hooks::tests::single_instance_guard_full_acquire_listen_forward_release_reacquire`
      - `os_hooks::tests::single_instance_lock_concurrent_threads_allow_only_one_winner`
      - `os_hooks::tests::single_instance_lock_ignores_stale_and_reused_pid_text`
      - `os_hooks::tests::single_instance_lock_prevents_races_and_recovers_stale_pid`
      - `os_hooks::tests::single_instance_lock_recovers_after_child_sigkill`
      - `os_hooks::tests::single_instance_lock_repeated_acquire_release_cycles`
      - `security::tests::validate_open_path_blocks_unix_executable_files_and_symlink_escapes`
    - *1 Windows-only test added on Windows:*
      - `updater::embedded_key_tests::displaced_running_paths_are_unique_per_attempt`
  - **macOS ARM64 (`161103848368`):** **169** passed, 0 failed, 0 ignored (`171 − 2 = 169`).
    - *2 Linux-only tests excluded on macOS:*
      - `os_hooks::tests::power_pause_guard_terminates_and_reaps_child_process`
      - `os_hooks::tests::single_instance_lock_recovers_after_child_sigkill`

---

## 3. Explicit Technical Cautions & Backlog (Preserve `905eacce` Until M8-C Complete)

1. **`StartupWMClass=zenkai-desktop` (P1 — M8-C):** Static check only — must be verified physically against the live X11/Wayland window identity (`xprop` / Wayland `app_id`).
2. **GPU/Vulkan backend availability (P1 — M8-C):** `wgpu::Backends::all()` enables discovery, not guaranteed availability. Manual QA must distinguish: (a) Vulkan working, (b) GL/GLES fallback working, (c) software rendering working, (d) no usable backend.
3. **Live Supabase Google OAuth (P1 — M8-C):** Confirm `zenkai://auth/callback` is allow-listed in Supabase Dashboard; verify sign-in, OS-keyring persistence, restore, and logout.
4. **Windows `CreateMutexW` single-instance test (P2):** Add dedicated Windows-side unit tests verifying acquire, contention, release, stale-process recovery, and install/user scoping (separate from Windows deep-link forwarding).
5. **Four unmaintained `cargo audit` warnings (P2):** `paste 1.0.15`, `zbus_names 3.0.0`, `zvariant 4.2.0`, `zvariant_derive 4.2.0` — audit exact dependency paths and production-binary inclusion before replacing.
6. **GitHub Actions Node 20 deprecation warnings (P2)** & **Windows `.rc` resources (`winres`, P2)** — deferred post-M8-C.
7. **Windows unused imports (`verify_sha256_hex`, `verify_sha512_base64`, P3)** & **AppImage AppStream metadata (P3)** — non-blocking polish.

---

## 4. Next Phase — M8-C Controlled Physical Linux Qualification (Pop!_OS 24.04)

Run sequentially (do not merge P2/P3 cleanup into `905eacce` beforehand; resolve OAuth before attributing auth-dependent failures to the native runtime):

1. [x] Commit, push via PR #17, pass all 11/11 CI jobs, merge to `main` (`905eacce`), delete extra branches.
2. [ ] Confirm `zenkai://auth/callback` is allow-listed in Supabase Dashboard.
3. [ ] Test desktop Google OAuth handoff and session restoration/logout (keyring).
4. [ ] Launch the Rust desktop manually on Pop!_OS (`.deb` / AppImage); verify window rendering, bounds persistence, icon, and `StartupWMClass`.
5. [ ] Verify React↔Rust IPC and window lifecycle (incl. `zenkai://` single-instance focus forwarding).
6. [ ] Test `libmpv` playback and download resume/recovery.
7. [ ] Verify AMD Vega GPU capability reporting and fallback (Vulkan / GL / CPU).
8. [ ] Test opt-in notifications (`ZENKAI_ENABLE_NATIVE_NOTIFICATIONS=1`), tray icon (Show / Play-Pause / Quit), and sleep/wake pause (clean exit, no zombie `dbus-monitor`).
9. [ ] Test signed OTA update download, verification, playback deferral (`libmpv` and HTML5 `<video>`), install, restart, and rollback.

### Final Electron Retirement Gate
Only after M8-C passes may Electron retirement be authorized (separate controlled change).
