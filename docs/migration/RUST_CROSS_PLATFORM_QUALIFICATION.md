# Zenkai Desktop — M7.9C Cross-Platform Compilation & IPC Contract Qualification

- **Baseline SHA:** `1a4afbe` + uncommitted M0–M7.9C working tree
- **Execution Mode:** Strictly headless (no desktop binary, Electron, WebView, browser, tray, notification, shortcut, or physical GPU test launched)
- **Electron Status:** Preserved intact
- **Final Decision:** **CONDITIONAL — specific toolchain or contract gaps remain**

---

> **M8 Update:** Gap closure complete — `getrandom = "0.4"` cross-platform CSPRNG, Rust desktop legacy token-in-URI rejection, ephemeral in-memory fallback when OS keyring unavailable, `TaskSupervisor` monotonic request handles, and unified `zenkai-desktop-rust_*` `.deb`/`.tar.gz` artifact names are all implemented and verified headlessly (`171/171` Rust, `57/57` Vitest / `403/403` tests). Windows MSVC CI run and physical Linux/OAuth qualification remain pending. See [RUST_RC_BASELINE_CHECKLIST.md](RUST_RC_BASELINE_CHECKLIST.md).

> **M7.9D Update:** All three IPC contract gaps listed below (`err.code`/`correlationId`/`cancelled`, HTML5 `<video>` aggregate `playback:state`, and `window:loadWebPortal` type reconciliation) are now **closed and verified**. See [RUST_IPC_AND_WINDOWS_QUALIFICATION.md](RUST_IPC_AND_WINDOWS_QUALIFICATION.md).

---

## 1. Linux Compilation & System Dependency Qualification (Tier 1 — Primary)

- **Host OS:** Pop!_OS 24.04 LTS (Ubuntu 24.04 base)
- **Verified System Libraries (`pkg-config --modversion`):**
  - `webkit2gtk-4.1`: `2.52.6`
  - `gtk+-3.0`: `3.24.41`
  - `mpv` (`libmpv`): `2.2.0`
  - `dbus-1`: `1.14.10`
- **Rust Targets Installed:** `x86_64-unknown-linux-gnu`, `x86_64-unknown-linux-musl`, `x86_64-pc-windows-gnu`, `x86_64-pc-windows-msvc`, `x86_64-apple-darwin`
- **Compilation Results:**
  - `cargo fmt --manifest-path rust/Cargo.toml --all --check`: **PASS**
  - `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`: **PASS** (0 errors, 0 warnings)
  - `cargo check --manifest-path rust/Cargo.toml --workspace` (debug): **PASS**
  - `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo check --manifest-path rust/Cargo.toml --release -p zenkai-ui` (release): **PASS** (`7.22s`)
  - Fail-closed trust-anchor check (`env -u ZENKAI_UPDATE_PUBLIC_KEY_B64 -u ZENKAI_UPDATE_ALLOW_DEV_KEY cargo check --release -p zenkai-ui`): **PASS** — failed closed with `error[E0080]` on `app::updater_host::UPDATE_TRUST_PRIMARY_KEY`.
- **Packaging / CI:** `.github/workflows/rust-ci.yml` (`ubuntu-24.04`) installs `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libmpv-dev`, `libdbus-1-dev`, `libwayland-dev`, `libx11-dev`, `libxkbcommon-dev`, `libsoup-3.0-dev`, and `mesa-vulkan-drivers`, and packages `.deb`/`.tar.gz`/AppImage via `rust/scripts/package_linux.sh`.

---

## 2. Windows Compilation Qualification (Tier 2 — Secondary)

- **Local Cross-Compilation Toolchains:** `x86_64-w64-mingw32-gcc`, `clang`, `lld`, and `cargo-xwin` are **NOT installed** on this host.
- **Crate-by-Crate Status:**
  - `zenkai-gpu` (`x86_64-pc-windows-gnu`): **PASS** (verified in M7.7, `19.09s`; crate unchanged in M7.9C).
  - `zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-ui` (local cross-compile): **BLOCKED — missing toolchain** (`ring v0.17.14` requires `x86_64-w64-mingw32-gcc` or MSVC).
- **Existing CI MSVC Job (Verified by Inspection):** `.github/workflows/rust-ci.yml` lines 290–450 (`windows-acceptance`, `runs-on: windows-latest`, `x86_64-pc-windows-msvc`):
  - Provisions `ffmpeg` + `mpv` + `libmpv-2.dll` (and verifies `LoadLibrary("libmpv-2.dll")` via `PATH`).
  - Runs `cargo test --manifest-path rust/Cargo.toml --workspace --no-fail-fast`.
  - Runs `cargo build --manifest-path rust/Cargo.toml --release --target x86_64-pc-windows-msvc -p zenkai-ui` (transitively builds all 5 crates including `ring`, WebView2 via `wry`, and Windows `#[cfg]` code).
  - Runs `--version`, `--self-check`, `--probe`, and `--playback-smoke` against the extracted portable ZIP with CI PATH removed.
  - **Status of remote run:** **NOT RUN** (no push/dispatch authorized in this session).
- **Windows Packaging Gap Noted:** `rust/crates/zenkai-ui/build.rs` handles `rerun-if-env-changed` for updater trust keys, and does **not** yet embed a Windows `.rc` icon/version manifest (`winres`).

---

## 3. React / Rust IPC Contract Qualification

Added machine-checkable contract test: [tests/unit/rust-ipc-contract.test.ts](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop-freeze/tests/unit/rust-ipc-contract.test.ts) (**5/5 PASS**, `47ms`).

| Contract Surface | Status | Evidence / Nuance |
|---|---|---|
| Method names (`IpcContract` + `RustIpcContract` + `player:*` + `tmdb:*` + `system:*` + `api:fetch`) | **PASS** | 100% matched across `src/shared/ipc-contract.ts`, `bridge/commands/mod.rs`, and `webview.rs::build_init_script`. |
| Argument shapes (`downloads:{remove,pause,resume,retry}`, `app:openFile`) | **PASS** | Electron passes raw string; Rust `init_script` wraps `{ id }`/`{ path }`; `bridge/mod.rs` accepts **both** wrapped object and raw string (`p.get("id").or(p.as_str().map(...))`). |
| `BridgeErrorCode` (10 variants) | **PASS** | All 10 match across `ipc-contract.ts` and `bridge/errors.rs`. |
| Structured error propagation in JS | **Minor gap** | `webview.rs::window.__zenkaiResolve` rejects with `new Error(resp.error \|\| "Bridge error")` and does **not** yet attach `err.code = resp.errorCode`. |
| Event names (`playback:pause`, `notify:click`, `auth:callback`, `downloads:progress`, `updater:status`, `player:state`) | **PASS** | All match across `ipc-contract.ts`, `bridge/events.rs`, and `webview.rs`. |
| `downloads:progress` payload fields | **PASS** | `id`, `status`, `bytes`, `total`, `segmentsDone`, `segmentsTotal`, `error` aligned. |
| `window:loadWebPortal` return type | **Minor gap** | `IpcContract`: `() => void` (`ipcRenderer.send`); `RustIpcContract`: `() => Promise<{ opened: boolean; url: string }>` (`invoke`). |
| HTML5 `<video>` `playback:state` event | **Minor gap** | Electron `src/preload/index.ts:88-120` sends `playback:state` on `<video>` play/pause/ended for updater deferral; Rust `webview.rs` does not yet attach those DOM listeners (only native `libmpv` tracks playing state). |
| Cancellation (`ipc:cancel`) & origin authorization | **PASS** | Verified by `ipc_contract_integration` (**5/5 PASS**, `0.26s`). |

---

## 4. Frontend Build Compatibility (Zero Electron Runtime Dependency)

- **Direct Electron references in `src/renderer/src/`:** **0** matches for `window.electron`, `ipcRenderer`, `require(`, or `ELECTRON_` (enforced by `rust-ipc-contract.test.ts`).
- **Entry points & config:** `electron.vite.config.ts` imports `electron-vite` only as the build orchestrator; `src/renderer/index.html`, `src/renderer/src/main.tsx`, and `src/renderer/src/env.d.ts` have zero Electron imports.
- **`src/renderer/src/lib/shield.ts:35-42`:** Checks `!!window.zenkai` **first** before checking `process.versions?.electron`.
- **Note:** `pnpm build` still runs `electron-vite build` (outputs `out/main`, `out/preload`, and standalone `out/renderer/`). In M8, `out/renderer/` can be built directly with Vite without `electron-vite`.

---

## 5. Verification Summary

| Command / Check | Status | Details |
|---|---|---|
| `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** | Clean |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** | 0 errors, 0 warnings |
| `cargo check --manifest-path rust/Cargo.toml --workspace` | **PASS** | All 5 Linux crates (`6.57s`) |
| `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo check --release -p zenkai-ui` | **PASS** | Linux release check (`7.22s`) |
| Release trust-anchor fail-closed check (no key, no dev flag) | **PASS** | Failed closed with `error[E0080]` on `UPDATE_TRUST_PRIMARY_KEY` |
| `env -u DBUS_SESSION_BUS_ADDRESS cargo test -p zenkai-ui --test ipc_contract_integration` | **PASS** | **5/5** (`0.26s`) |
| `pnpm vitest run tests/unit/rust-ipc-contract.test.ts` | **PASS** | **5/5** (`47ms`) |
| `pnpm typecheck` | **PASS** | `tsc --noEmit` |
| `pnpm lint` | **PASS** | `eslint .` |
| `pnpm release:check` | **PASS** | 532 files zero-mock |
| `pnpm qa:registry` | **PASS** | 37/37 features, 59/59 components, 20/20 gates |
| `pnpm build` | **PASS** | `out/renderer` built in `950ms`; resulting binary **not** launched |
| `cargo check --target x86_64-pc-windows-gnu -p zenkai-gpu` | **PASS** | Verified M7.7 (`19.09s`, crate unchanged) |
| Local Windows cross-compile (`zenkai-core`/`api`/`media`/`ui`) | **BLOCKED — missing toolchain** | `x86_64-w64-mingw32-gcc` / MSVC absent on host |
| Remote CI `windows-acceptance` (`windows-latest` MSVC) | **NOT RUN** | Existing workflow inspected; no push/dispatch authorized |
| Physical Linux/Windows GUI, GPU & OTA qualification | **BLOCKED — physical/manual qualification** | Prohibited by headless policy |

---

## 6. M7.10 — Linux Packaging Audit & Windows Qualification Preparation

### A. Linux Release Artifact & Package Inspection (Local Build + Inspection, Headless Only)

- **Release binary (`ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo build --release -p zenkai-ui`):** `PASS` (`1m 59s`, `27M` unstripped ELF 64-bit x86-64 PIE, `BuildID=bd8374dc5f2c045409bfb33e7ab9b4ef0b1df05d`).
- **Offline `.deb` (devtrust, built in temp dir & cleaned):** `9.8M` (`10,260,552` bytes, `246` files), SHA-256 `45fc4e199d2b1b01621bda6eb099a958e4876aecd0b3b547fd01dc8f24ae9e3b`, `desktop-file-validate` **PASS**.
- **Offline portable `.tar.gz` (devtrust, built in temp dir & cleaned):** `13M`, SHA-256 `3b0063a65fc385a89d2bbae3bee4a9cb997e6129ca6a7bcadb5b88e28f5d8a6d`.
- **Electron absence check:** `NO_ELECTRON_IN_DEB` (zero `electron`, `libffmpeg`, `chrome_crashpad`, or `resources.pak` files).
- **Renderer check:** `/usr/bin/zenkai-desktop` and `/usr/share/zenkai-desktop/renderer/index.html` (`5,259` bytes) present; matches `webview.rs::resolve_web_dist_dir_with` (`../share/zenkai-desktop/renderer`).
- **Dynamic linkage:** `15` direct `DT_NEEDED` libs; `ldd`: `129` libs total, **`0` unresolved**; `RPATH`/`RUNPATH`: **`NONE`**.
- **Max glibc symbol version:** **`GLIBC_2.39`** (Ubuntu/Pop!_OS 24.04+ required).
- **Headless CLI checks (no GUI launched):**
  - `zenkai-ui --version` → `zenkai-ui 1.3.0` (**PASS**)
  - `zenkai-ui --self-check --data-dir <temp>` → `self-check ok version=1.3.0 ... recovered=false` (**PASS**)
- **AppImage:** **NOT BUILT locally** (`package_linux.sh` downloads `appimagetool-1.9.0` over the network; skipped offline).

### B. Linux Packaging Findings

| Severity | Finding |
|---|---|
| **HIGH** | `GLIBC_2.39` floor mismatch: binary requires `GLIBC_2.39`, but `.deb` declares unversioned `libc6` with Ubuntu 22.04 `\| libglib2.0-0` / `\| libgtk-3-0` fallbacks that cannot run this binary. |
| **HIGH** | All 3 Linux `.desktop` generators disagree & omit metadata: `rust-release.yml` `.deb` lacks `Icon=`, icon file, `%u`, `MimeType=x-scheme-handler/zenkai;`, and `StartupWMClass=`; `package_linux.sh` `.deb` lacks `Icon=` and icon file; `package_linux.sh` AppImage lacks `%u`, `MimeType=`, and `StartupWMClass=`. (`resources/icon.png` exists, `30,173` bytes.) |
| **MEDIUM** | `dpkg-deb --build` runs without `--root-owner-group` (embeds builder UID/username inside `.deb` payload). |
| **MEDIUM** | `libvulkan1` / `mesa-vulkan-drivers` (dynamically `dlopen`'d by `wgpu`) missing from `.deb` `Depends:` / `Recommends:`. (`libmpv2` is correctly declared in `Depends:`.) |
| **LOW** | Binary is `not stripped` (`27M`); placeholder `Maintainer: Zenkai Desktop <noreply@example.com>`; `updater_host.rs:92` discards `sync_all()` errors (`sync_all().ok()`) before atomic rename. |

### C. Windows Qualification Preparation Blockers

- **Local cross-compile:** **BLOCKED — missing toolchain** (`x86_64-w64-mingw32-gcc` absent).
- **CI runner (`windows-latest` MSVC):** Baseline `1a4afbe` passed (`52076012680`); uncommitted M0–M7.10 tree **NOT RUN** (no push/dispatch authorized).
- **Supply-chain pin gap:** `rust-release.yml` / `rust-ci.yml` download Windows `libmpv-2.dll` from `shinchiro/mpv-winbuild-cmake` `releases/latest` without version pin or SHA-256 verification (unlike Linux `appimagetool-1.9.0`).
- **Missing Windows resources:** `zenkai-ui/build.rs` does not embed `resources/icon.ico` (`23,072` bytes) or version metadata (`winres`).

### D. Evidence Distinction

| Category | Status |
|---|---|
| Local Linux release build (`zenkai-ui`) | **PASS** (`27M`, `1m 59s`, `-devtrust`) |
| Local `.deb` / `.tar.gz` inspection (ELF, `ldd`, Electron absence, CLI) | **PASS with findings** (see §6B) |
| Remote CI (Windows MSVC + Linux + macOS) | **Baseline `1a4afbe` PASS** (`52076012680`); **Current tree NOT RUN** |
| Physical runtime qualification (GUI, tray, libmpv/GPU, OTA) | **BLOCKED — manual qualification required** |

---

---

## 7. M7.11 — Linux Packaging Remediation & Windows Supply-Chain Hardening

### Status Classification
- **Fixed and tested (Linux local headless):**
  - **GLIBC policy:** Minimum Linux baseline explicitly set to **Ubuntu/Pop!_OS 24.04 x86-64 (`libc6 >= 2.39`)**. Removed misleading Ubuntu 22.04 `| libglib2.0-0` / `| libgtk-3-0` fallbacks in `rust/scripts/package_linux.sh` and `.github/workflows/rust-release.yml`.
  - **GPU runtime dependency policy:** Verified `zenkai-gpu/src/lib.rs:191` uses `wgpu::Backends::all()` (Vulkan + GL/GLES + CPU fallback via `policy.rs`). Added `Recommends: libvulkan1, mesa-vulkan-drivers` (not hard `Depends:`); kept `libmpv2` in `Depends:`.
  - **Desktop integration:** Unified all 3 desktop entries (`package_linux.sh` `.deb`, `package_linux.sh` AppImage, `rust-release.yml` `.deb`) with `Icon=zenkai-desktop`, `Exec=... %u`, `MimeType=x-scheme-handler/zenkai;`, `StartupWMClass=zenkai-desktop`, `Terminal=false`, `Categories=AudioVideo;Video;`. Installed `resources/icon.png` (`30,173` bytes) into `/usr/share/icons/hicolor/256x256/apps/zenkai-desktop.png` in `.deb`. Both `.deb` and AppImage `.desktop` files pass `desktop-file-validate`. Verified `zenkai://` deep-link handler exists in `main.rs` + `os_hooks.rs`.
  - **Reproducible root ownership & maintainer:** Added `--root-owner-group` to `dpkg-deb --build` (`NON_ROOT_ENTRIES=0` across `251` entries) and replaced placeholder maintainer with `Zenkai Desktop Maintainers <dev@zenkai.cfd>`.
  - **Updater durability (`updater_host.rs`):** `persist_update_state_seq` now propagates `sync_all()` errors explicitly (`?`), syncs the parent directory on Unix, and cleans up `.json.tmp` on any failure. Added 3 unit tests (`persist_update_state_seq_roundtrip_and_cleans_tmp`, `persist_update_state_seq_cleans_tmp_on_rename_failure`, `read_update_state_seq_fails_closed_on_corrupt_json`) — all **PASS**.
  - **Remediated offline artifacts (temp dir, cleaned):**
    - `.deb`: `9.9M` (`10,283,442` bytes, `251` files, `0` non-root owners, `NO_ELECTRON_IN_DEB`), SHA-256 `6e78b419d58cbb7e69bc3eb83ee7cf531f43bb2231e8ece9dead25aa812f57e1`
    - `.tar.gz`: `13M` (`NO_ELECTRON_IN_TAR`), SHA-256 `641746c35ec177abde44921aa47ca065ad14844d9b09fbdee989c03a17957811`
    - `GLIBC_2.39` max symbol; `zenkai-ui --version` and `--self-check` **PASS**.
- **Fixed but NOT tested on Windows:**
  - Replaced unpinned `releases/latest` `shinchiro/mpv-winbuild-cmake` download in BOTH `.github/workflows/rust-ci.yml` and `.github/workflows/rust-release.yml` with immutable tag `20261210` / `mpv-dev-x86_64-20261210-git-afd386480c.7z` and fail-closed SHA-256 verification against the upstream GitHub Releases API digest (`9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5`). YAML syntax verified (`YAML_OK`).
- **Not implemented:**
  - Windows `.rc` icon/version resource embedding (`winres` in `zenkai-ui/build.rs`) — intentionally deferred until verifiable on a Windows build runner.
  - Binary stripping (`not stripped`, `27M`) — optional future optimization with separate debug symbol archive.
  - Local AppImage build (`appimagetool` requires network download; skipped offline).
- **Blocked by physical qualification:**
  - Linux X11/Wayland GUI launch, `WM_CLASS` verification, icon/protocol desktop launch, tray, opt-in notifications, sleep pause, `libmpv` + GPU playback, live signed OTA update, and Windows runtime QA.

---

## 8. Final Decision: **CONDITIONAL**

Linux compile qualification, release trust-anchor enforcement, machine-checkable IPC contract tests, and frontend Electron-independence checks all **PASS**. Qualification is **CONDITIONAL** (not `PASS`) because:
1. Full 5-crate Windows MSVC/MinGW compilation has not yet executed on a Windows/MinGW runner.
2. Three minor IPC contract polish items remain (attach `err.code` in `window.__zenkaiResolve`, forward HTML5 `<video>` `playback:state` for updater deferral, align `window:loadWebPortal` return type).
3. `zenkai-ui/build.rs` does not yet embed Windows `.rc` icon/manifest resources (`winres`).
4. Physical Linux qualification (M7.9E) has not yet been executed.
