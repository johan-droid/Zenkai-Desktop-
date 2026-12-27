# Zenkai Desktop — Rust Release-Candidate Baseline & Qualification Checklist

- **Baseline Commit:** `1a4afbe9579a04d35a0825ac6040d8ae4472d130` (`main` / `origin/main`)
- **Working Tree State:** Uncommitted, unpushed (39 modified files, 36 untracked files; **0** binaries, **0** secrets, **0** debug markers added)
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

## 2. Explicit Technical Cautions (Not Yet Verified)

1. **`StartupWMClass=zenkai-desktop`:** Static check only — must be verified physically against the live X11/Wayland window identity (`xprop` / Wayland app_id).
2. **GPU/Vulkan backend availability:** `wgpu::Backends::all()` enables discovery, not guaranteed availability on every system. Manual QA must distinguish: (a) Vulkan working, (b) GL/GLES fallback working, (c) software rendering working, (d) no usable backend.
3. **Pinned Windows `libmpv-2.dll`:** Statically validated in YAML only — download, SHA-256 verification, extraction, compilation, tests, and portable smoke check have **not** yet run on Windows CI.
4. **AppImage artifact:** Desktop entry passes `desktop-file-validate`, but the AppImage itself has **not** been built locally (`appimagetool` requires network download).
5. **Windows `.rc` resources (`winres`):** Not implemented yet (deferred until Windows runner verification).

---

## 3. Authorization-Gated Next Steps

### Step A — Review & Commit RC Baseline (Requires Explicit Approval)
```bash
git status
git diff --stat
# Only after explicit approval:
git add .github/workflows/rust-ci.yml .github/workflows/rust-release.yml rust/ src/ tests/ docs/migration/
git commit -m "feat(rust): complete M0-M7.11 migration hardening, IPC closure, and Linux packaging remediation"
```

### Step B — Trigger Current-Tree CI (Windows MSVC + Linux + AppImage)
```bash
# After push to an approved branch/PR:
gh workflow run rust-ci.yml --ref <approved-branch>
gh run watch
```
Confirm **all 6 stages** pass — specifically `Stage 3 — Windows Native Acceptance` (verifying the pinned `libmpv-2.dll` SHA-256 + `zenkai-ui.exe` + all workspace tests) and `Stage 3 — Linux Native Acceptance & Packaging` (building & testing the real AppImage).

### Step C — Approved Physical Linux Qualification (Pop!_OS / Ubuntu 24.04, When Ready)
- [ ] Launch `.deb` and AppImage builds on X11 and Wayland; verify window rendering, bounds persistence, icon, and `StartupWMClass`.
- [ ] Test `zenkai://` deep link + single-instance focus forwarding.
- [ ] Test tray icon (Show, Toggle Play/Pause, Quit) and clean exit (no zombie `dbus-monitor`).
- [ ] Test opt-in notifications (`ZENKAI_ENABLE_NATIVE_NOTIFICATIONS=1`).
- [ ] Test sleep/wake pause behavior (and verify wake does not unexpectedly auto-resume).
- [ ] Test `libmpv` + AMD/GPU playback & record which backend actually ran (Vulkan / GL / CPU fallback).
- [ ] Test signed OTA update download, verification, playback deferral (both `libmpv` and HTML5 `<video>`), install, and rollback.

### Step D — M8 Decision Gate
Only after Steps B and C pass may M8 (controlled Electron retirement) be authorized.
