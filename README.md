# Zenkai Desktop

**Version:** `1.3.1-rc.2` (Zenkai 2 — Rust-native desktop architecture; `rust-v1.3.1` Stable preparation)
**Canonical Branch:** `main` (Electron fallback `v1.3.0` preserved intact)
**License:** `UNLICENSED` (proprietary)

Zenkai Desktop wraps the shared **React 19** Zenkai web application in a cross-platform desktop runtime for anime, movies/TV, manga, and local light novels. The repository currently houses **both** runtimes side by side during the final qualification phase of the Zenkai 2 migration:

- **Rust-native desktop runtime (`rust/`)** — 5-crate workspace using **Tao + Wry** (WebKitGTK 4.1 on Linux, WebView2 on Windows, WKWebView on macOS), **libmpv**, **wgpu**, **SQLite v7**, and an **Ed25519-signed auto-updater**.
- **Electron desktop shell (`src/main/`, `src/preload/`)** — Electron `45.3.2` runtime preserved intact as the fallback until controlled physical Linux qualification (M8-C) passes and Electron retirement is explicitly approved.

---

## 1. Install-and-Play Downloads & Current Release Status

| Platform | Recommended Download | Compatibility & Notes |
|---|---|---|
| **Windows 10/11 (x64)** | **`Zenkai-Setup-x64.exe`** | Per-user NSIS installer (no admin required). Start Menu & optional Desktop shortcut, Add/Remove Programs, safe `zenkai://` registration, preserves user data on upgrade/uninstall. *Unsigned (no Authenticode cert).* |
| **Linux (x64 — portable)** | **`Zenkai-x86_64.AppImage`** | Single-file portable AppImage built with SHA-256 pinned `appimagetool 1.9.0` and `type2-runtime 20251108`. Requires host `libc6 >= 2.39`, `libwebkit2gtk-4.1-0`, and `libmpv2` (Ubuntu/Pop!_OS 24.04+ baseline). |
| **Ubuntu / Debian (x64)** | **`zenkai-desktop-rust_<ver>_amd64.deb`** | Double-click in Software Center or `sudo apt install ./zenkai-desktop-rust_<ver>_amd64.deb`. Coexists side by side with Electron `v1.3.0`. *Unsigned `.deb` (Ed25519 manifest signed).* |
| **macOS (Apple Silicon / ARM64)** | **`Zenkai-macOS-AppleSilicon.dmg`** | Drag-and-drop `Zenkai Desktop.app` → `Applications` (macOS 12+, includes `AppIcon.icns` & `zenkai://` URL scheme). Requires Homebrew `mpv`/`ffmpeg`. *Ad-hoc signed, not notarized.* |
| **macOS (Intel / x86_64)** | *Not published* | Not built or advertised until validated on Intel hardware/CI. |
| **Advanced / OTA Archives** | `.tar.gz` (Linux/macOS), `.zip` (Windows) | Kept for technical users and seamless **Ed25519-signed OTA upgrades** from `rust-v1.3.1-rc.2`. |
| **Electron Fallback (`v1.3.0`)** | `v1.3.0` release (preserved) | Kept intact on its own profile (`~/.config/zenkai-desktop`). |

### Qualification Snapshot

| Track | Status | Evidence |
|---|---|---|
| **CI (`5982c4b`)** | **PASS (11/11 jobs)** | `Rust Native CI` `52161464547` (6/6: Linux 186/186, Windows 176/176, macOS 184/184, OTA E2E 56/56, Linux pkg 38/38), `CI` `52161464491` (2/2), `QA` `52161464565` (3/3). |
| **Security Audits** | **PASS (0 vulns)** | `cargo audit`: 0 vulnerabilities (4 allowed `unmaintained` warnings). `pnpm audit --prod`: 0 vulnerabilities (`semver@^7` overridden to `7.8.6`). |
| **Ed25519 OTA (`rc.1 → rc.2`)** | **PASS (live host)** | Production-signed `rust-v1.3.1-rc.2` verified with `update_verify`; real host upgrade, tampered-sig rejection, downgrade rejection, and same-version replay rejection passed. |
| **Pop!_OS COSMIC Desktop** | **PASS (automated)** | Real Wayland WebKitGTK render, onboarding overlap fix verified, live D-Bus `StatusNotifierItem` tray menu & `Show`/`Quit`, real PipeWire `mpv` sink input, AMD Vega (`RADV RENOIR`) GPU probe. |
| **Interactive Human QA** | **Pending** | Audible ear check, live Google/Supabase browser OAuth login, and optional `sudo apt install` `.deb` verification. |

---

## 2. Key Features

- **Unified React 19 UI (39 pages)** — Browse/Discover, Details, Anime/Movie Watch Player, Manga Reader (`Single`/`Strip`/`Double`, `LTR`/`RTL`, zoom), Local Novel Reader, Downloads, Schedule, Watchlist, Ascension, Community, and Settings.
- **Typed IPC Bridge (`window.zenkai`)** — Rust bridge decomposed into `app/`, `runtime/`, `platform/`, and `bridge/` with typed `IpcCommand` dispatch, origin authorization, structured `BridgeIpcError` codes, correlation IDs, and cancellable in-flight requests (`TaskSupervisor`).
- **Native Playback & Downloads (`zenkai-media`)** — Dynamic `libmpv` loading (with software fallback), SRT/ASS subtitle parsing/sanitization, and SSRF-guarded HTTP/HLS downloading with `206` `Content-Range` validation, `.part` resume, retry/backoff, and startup interrupted-download recovery.
- **GPU Capability Policy & Shaders (`zenkai-gpu`)** — `wgpu 23.0` Anime4K preset shaders (`Fast/CNNx2M`, `Denoise`, `ModeA/B/C/AA`) and honest capability/metrics policy (`policy.rs`) with automatic software fallback. *(See [Known Limitations](#13-known-limitations--technical-debt) regarding `libmpv` `"sw"` frame copy.)*
- **SQLite Persistence (`zenkai-core`)** — Bundled SQLite schema v7 (`WAL`, `foreign_keys = ON`, `PRAGMA quick_check`) with corruption-only recovery (sidecar `-wal`/`-shm` preserved, collision-safe `.bak`) and `VACUUM INTO` backups.
- **Offline Fallback Integrity** — Connects to live upstream APIs and falls back to authentic bundled catalog snapshots (`public/home-data.json`, `public/anime-mapping.json`) rather than synthetic mocks.

---

## 3. Screenshots

Captures from the application QA suite (`qa/screenshots/`):

| Home & Discover | Watch Player |
|---|---|
| ![Zenkai Home](qa/screenshots/02-anime-home.png) | ![Zenkai Watch Player](qa/screenshots/07-watch-player.png) |

| Desktop Settings & Updates | Manga Reader |
|---|---|
| ![Zenkai Settings](qa/screenshots/03-desktop-settings.png) | ![Zenkai Manga Reader](qa/screenshots/12-manga-reader.png) |

Additional historical captures are indexed in [docs/SCREENSHOTS.md](docs/SCREENSHOTS.md).

---

## 4. Architecture Overview

```text
┌──────────────────────────────────────────────────────────────────────┐
│                   Shared React 19 Frontend (39 pages)                │
│         src/renderer/src/  •  React Router v7  •  Tailwind v4        │
└───────────────────┬──────────────────────────────────┬───────────────┘
                    │ window.zenkai (shared contract)  │
         ┌──────────▼───────────┐           ┌──────────▼───────────┐
         │ Rust Desktop Runtime │           │ Electron Shell       │
         │ (rust/crates/*)      │           │ (preserved fallback) │
         │                      │           │                      │
         │ zenkai-ui            │           │ src/main/            │
         │  • Tao + Wry host    │           │ src/preload/         │
         │  • IPC bridge        │           │ server/*.js          │
         │  • TaskSupervisor    │           │ electron-updater     │
         │  • Platform hooks    │           └──────────────────────┘
         │ zenkai-core          │
         │  • SQLite v7 + bak   │
         │  • SSRF / URI / SHA  │
         │  • Ed25519 updater   │
         │  • OS keyring        │
         │ zenkai-api           │
         │  • Resilient clients │
         │ zenkai-media         │
         │  • libmpv + download │
         │ zenkai-gpu           │
         │  • wgpu + policy     │
         └──────────────────────┘
```

| Directory | Role |
|---|---|
| `rust/crates/zenkai-core/` | SQLite v7 storage, Electron importer, SSRF/path/URI/SHA security, Ed25519 updater, OS keyring, Discord RPC, single-instance lock |
| `rust/crates/zenkai-api/` | External API clients (AniList, TMDB, Movies, Manga, Novel, Extensions, Auth, Social, Schedule, Shield) and HTTP resilience |
| `rust/crates/zenkai-media/` | Dynamic `libmpv` playback engine, SRT/ASS subtitle parser/sanitizer, HTTP/HLS downloader |
| `rust/crates/zenkai-gpu/` | `wgpu 23.0` Anime4K shader pipeline and GPU enhancement policy/metrics |
| `rust/crates/zenkai-ui/` | Tao + Wry desktop host, modular IPC bridge (`app/`, `runtime/`, `platform/`, `bridge/`), novel parser, binary entry point |
| `src/renderer/` | Shared React 19 + TypeScript UI bundled into `out/renderer/` |
| `src/main/`, `src/preload/`, `src/shared/` | Preserved Electron shell and cross-process IPC contracts (`IpcContract` & `RustIpcContract`) |
| `server/` | 16 standalone Node streaming/metadata resolvers and SSRF helpers (used by Electron/local proxy) |
| `services/update-control/` | Dormant isolated backend microservice for rollout governance (not wired into `rust/` or CI) |
| `qa/`, `tests/` | QA registries (`37` features, `59` components, `20` gates), Vitest suites, and Playwright Electron E2E specs |

See [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md) and [docs/architecture/ELECTRON_ARCHITECTURE.md](docs/architecture/ELECTRON_ARCHITECTURE.md) for details.

---

## 5. Platform Support Summary

The **single authoritative platform-support matrix** lives in [docs/migration/RUST_PLATFORM_SUPPORT_SCOPE.md](docs/migration/RUST_PLATFORM_SUPPORT_SCOPE.md). High-level snapshot:

- **Tier 1 (Primary) — Linux (Ubuntu / Pop!_OS 24.04+):** CI `52101579511` **171/171 PASS**, `.deb` / `.tar.gz` / `-devtrust.AppImage` smoke-tested; physical M8-C pending.
- **Tier 2 (Preview) — Windows 10/11 (x64 MSVC):** CI `52101579511` **162/162 PASS** & portable ZIP smoke-tested; missing `CreateMutexW` unit tests, URI handler, named-pipe deep-link forwarding, tray, power events, and `.rc` embedding.
- **Deferred — macOS (ARM64):** CI `52101579511` **169/169 PASS**; opt-in only (`include_macos: false` in `rust-release.yml`).
- **Global shortcuts:** Explicitly unsupported (`UnsupportedSession`) on all platforms.

---

## 6. Technology Stack

- **Rust workspace (`1.3.0`, Edition 2021):** `tao 0.38`, `wry 0.58`, `wgpu 23.0`, `tokio 1.42`, `reqwest 0.12` (`rustls-tls`), `rusqlite 0.43` (`bundled`), `ed25519-dalek 3.0`, `keyring 3.6`, `libloading 0.8`, `getrandom 0.4`, `serde`, `thiserror 2.0`, `tracing`, `zbus 4.4` (Linux), `webkit2gtk 3.1` / `cairo-rs 0.22` (Linux).
- **Frontend & Tooling (`1.3.0`):** React `19.3.1`, React Router `7.18.5`, TypeScript `7.0.2`, Vite `8.3.8`, Tailwind CSS `4.3.5`, Framer Motion `14.14.0`, `hls.js 1.7.4`, `anime4k-webgpu 1.0.0`, `@supabase/supabase-js 2.119.0`, `zod 4.6.7`, Vitest `5.1.0`, Playwright `1.65.1`, ESLint `10.15.0`.
- **Preserved Electron Shell:** Electron `45.3.2`, `electron-vite 6.0.0`, `electron-builder 26.18.0`, `electron-updater 6.8.11`, `@xhayper/discord-rpc 1.5.1`.

---

## 7. Prerequisites

- **Rust toolchain** (stable, with `rustfmt` and `clippy`).
- **Node.js 22.x+** and **pnpm 12.x+**.
- **Linux runtime/build libraries (Ubuntu / Pop!_OS 24.04+, `libc6 >= 2.39`):**
  `libwebkit2gtk-4.1-0`, `libjavascriptcoregtk-4.1-0`, `libsoup-3.0-0`, `libgtk-3-0t64`, `libglib2.0-0t64`, `libcairo2`, `libgdk-pixbuf-2.0-0`, `libdbus-1-3`, `libwayland-client0`, `libxkbcommon0`, `libx11-6`, `libfontconfig1`, `libmpv2` (plus optional `libvulkan1`, `mesa-vulkan-drivers` for Vulkan GPU discovery).
  For compilation, install the corresponding `-dev` headers (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libmpv-dev`, etc.).
- **Windows builds:** MSVC toolchain + pinned `libmpv-2.dll` (tag `20261210`, SHA-256 verified in CI).

---

## 8. Quick Start (Local Development)

```bash
git clone https://github.com/johan-droid/Zenkai-Desktop-.git
cd Zenkai-Desktop-

# Install JS dependencies
pnpm install --frozen-lockfile

# Build frontend & Electron bundles (does not launch a window)
pnpm build

# Headless Rust workspace checks
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
env -u DBUS_SESSION_BUS_ADDRESS cargo test --manifest-path rust/Cargo.toml --workspace --no-fail-fast

# Frontend quality & test checks
pnpm typecheck && pnpm lint && pnpm release:check && pnpm qa:registry && pnpm test
```

> **Note:** Interactive GUI launch commands (`pnpm dev`, running `zenkai-ui` / Electron binaries, or `pnpm e2e`) open desktop windows / Xvfb sessions. See [docs/development/SETUP.md](docs/development/SETUP.md) and [docs/development/COMMANDS.md](docs/development/COMMANDS.md).

---

## 9. Build, Packaging & Release Pipelines

Release tracks are strictly separated by tag prefix (via `scripts/release-version.mjs`):

| Track | Tag Prefix | Workflow | Artifacts |
|---|---|---|---|
| **Rust 2.0** | `rust-v<version>` (`node scripts/release-version.mjs --rust`) | `.github/workflows/rust-release.yml` | Windows: `Zenkai-Setup-x64.exe` (NSIS) + OTA `.zip`<br>Linux: `Zenkai-x86_64.AppImage` (pinned tool + runtime), `zenkai-desktop-rust_<ver>_amd64.deb`, OTA `.tar.gz`<br>macOS Apple Silicon: `Zenkai-macOS-AppleSilicon.dmg` + OTA `.tar.gz` |
| **Rust CI (devtrust)** | push / PR | `.github/workflows/rust-ci.yml` | Also builds & smoke-tests `Zenkai-Desktop-<ver>-x86_64-devtrust.AppImage` using pinned `appimagetool 1.9.0` |
| **Electron (legacy)** | `v<version>` (`pnpm release:version`) | `.github/workflows/release.yml` | `Zenkai-Desktop-<ver>-x86_64.AppImage`, `.deb`, `.rpm`, NSIS Setup `.exe`, Portable `.zip`, `latest*.yml`, `SHA256SUMS.txt` |

Local Linux development package build (uses `ZENKAI_UPDATE_ALLOW_DEV_KEY=1`, no root required):

```bash
pnpm build
bash rust/scripts/package_linux.sh
```

Note: `rust-release.yml` enforces an exact-commit CI gate (`actions: read`) on `TAG_SHA` and builds install-and-play packages (Windows NSIS `.exe`, pinned Linux `AppImage` + `.deb`, macOS Apple Silicon `.dmg`) alongside the OTA `.tar.gz`/`.zip` archives.

---

## 10. Testing & Verification

Latest verified headless totals:

- **Rust workspace (local, Linux):** **174/174 PASS** (0 failed, 0 ignored) on `main` @ `6fbef862` + uncommitted Batches 1–2 remediation edits.
  *(CI `905eacce` reconciliation: Linux **171**, Windows MSVC **162** [`171 − 10 + 1`], macOS ARM64 **169** [`171 − 2`] — see [RUST_RC_BASELINE_CHECKLIST.md](docs/migration/RUST_RC_BASELINE_CHECKLIST.md).)*
- **Frontend (Vitest):** **57/57 files, 403/403 tests** verified on `905eacce` (1 live remote sub-check inside `tests/unit/stream-proxy.test.ts` skips on upstream Shield HTTP 405).
- **Environment-sensitive test:** `stremio_remote_e2e::real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors` passed on CI (`52101579511`) and locally with `ZENKAI_MPV_AO=null`, and the underlying `archive.wubby.tv` H.264 stream decodes non-black frames in `ffmpeg` and a direct `libmpv` probe (`1.01s`). Under live PipeWire + network latency (`1.87s` HTTP `206` Range timing), its fixed 20-iteration `poll_events(0.2)` loop can expire before the seek completes; it is preserved unmodified rather than skipped or weakened.
- **Static & QA Gates:** `pnpm typecheck`, `pnpm lint`, `pnpm release:check` (zero-mock integrity), `pnpm qa:registry` (`37` features, `59` components, `20` gates).
- **Pending manual qualification:** Physical Linux M8-C (GUI/Wayland/X11, `StartupWMClass`, AMD Vega GPU backends, `libmpv` playback, tray, opt-in notifications, DBus sleep/wake, live Supabase OAuth, signed OTA install/rollback).

---

## 11. Authentication & Supabase OAuth

Zenkai uses **Supabase Auth** with Google as an OAuth provider inside Supabase (no standalone Google token exchange and no embedded service-role keys):

- Desktop sign-in uses **Authorization Code Flow with PKCE** targeting `zenkai://auth/callback`, CSPRNG state generated via `getrandom 0.4`, and `OAuthAttemptManager` correlation.
- The Rust desktop runtime rejects legacy token-in-URI deep links (`AuthCallback`). Electron retains legacy compatibility.
- Session tokens are stored via `keyring 3.6` (OS keyring). If the OS keyring is unavailable, the Rust desktop runtime falls back to an **ephemeral in-memory map** rather than writing plaintext refresh tokens to `localStorage`.
- **Action required before M8-C:** Confirm `zenkai://auth/callback` is allow-listed in the Supabase Auth Dashboard redirect configuration and verify sign-in/restore/logout live.

---

## 12. Security & Privacy

- **Context Isolation & Preload Boundary:** Electron keeps `nodeIntegration: false`, `contextIsolation: true`, `sandbox: true`, and `webSecurity: true`. Rust enforces origin authorization (`is_trusted_ipc_origin`) and strict `api:fetch` path/method allow-lists.
- **Network & File Safety:** SSRF validation on outbound requests, `Content-Range` validation on `206` downloads, HLS manifest guards (`#EXT-X-STREAM-INF`, encrypted `#EXT-X-KEY`, `#EXT-X-MAP`), path containment (`safe_join_within`), symlink checks (`validate_open_path`), and secret redaction in logs.
- **Updater Integrity:** Detached Ed25519 manifest verification (`ed25519-dalek 3.0`), fail-closed release trust-anchor check (`E0080` panic guard without key unless `ZENKAI_UPDATE_ALLOW_DEV_KEY=1`), SHA-256/512 digest verification, durable fsync + temp cleanup, and `.prev.bak` rollback on failed health probe.
- **GitHub Actions Signing Config:** `ZENKAI_UPDATE_PUBLIC_KEY_B64` (repository variable) and `ZENKAI_UPDATE_SIGNING_KEY_B64` (repository secret) are configured; end-to-end verification against a published `rust-v*` release manifest is still pending.
- **Vulnerability reporting:** See [SECURITY.md](SECURITY.md).

---

## 13. Known Limitations & Technical Debt

Verified open findings kept transparent until remediated in dedicated changes:

- **SQLite / self-check:** `schema_version()` in `rust/crates/zenkai-core/src/storage.rs` swallows query errors via `.unwrap_or(0)`; `--self-check` in `zenkai-ui/src/main.rs` calls `open_file_with_recovery()` which can mutate the DB during updater health probes.
- **Electron-to-Rust migration wiring (explicit RC restriction):** Automatic migration is **intentionally not wired** for RC, and old Electron profiles remain completely untouched. See [docs/migration/ELECTRON_MIGRATION_RC_POLICY.md](docs/migration/ELECTRON_MIGRATION_RC_POLICY.md) for the exact offline importer key matrix and excluded dynamic/`IndexedDB` keys.
- **Downloader:** No `If-Range`/`ETag` validator on `206` resume; HLS downloads restart on retry without segment checkpoints and write raw TS bytes to `dest`; `dest.with_extension("part")` collides across extensions sharing a stem.
- **EventBus & socket hardening:** `webview.rs` uses `mpsc::unbounded_channel` (no progress coalescing/backpressure); Unix fallback socket uses `temp_dir()/zenkai-desktop-instance.sock` with `0o600` permissions but no `SO_PEERCRED` peer-UID check.
- **Media / GPU presentation:** `libmpv` uses the `"sw"` render API producing CPU RGBA frames copied over `/__player-frame` (not zero-copy GPU presentation). Physical GPU backend availability (Vulkan vs GL/GLES vs software) is unverified.
- **Security hardening backlog:** `security.rs` DNS checks are per-hop without IP pinning against DNS rebinding; `shield.rs` lacks explicit 401/403 token invalidation after IP change; Electron `src/main/security.ts` has `will-navigate` without `will-redirect`.
- **Packaging & dependencies:** Windows Authenticode, Apple Developer ID notarization, and GPG `.deb` signing are unconfigured; `cargo audit` reports 0 vulnerabilities and 4 unmaintained transitive warnings (`paste`, `zbus_names`, `zvariant`, `zvariant_derive`).
- **Dormant service:** `services/update-control/` has zero active references from `rust/`, `src/`, or `.github/`. Its `server.ts` now fails closed if no webhook secret is provided (removed the `"development-secret"` fallback).
- **Upstream-preserved unused UI files:** 22 React files in `src/renderer/src/` (from upstream sync commit `7f3e25c`) have no active imports and are tree-shaken out of the production bundle; they are intentionally retained to minimize upstream sync drift (`scripts/check-upstream-sync.mjs`).

---

## 14. Contributing & Documentation

- Read [AGENTS.md](AGENTS.md), [CONTRIBUTING.md](CONTRIBUTING.md), and [docs/ENGINEERING_QUALITY_GATES.md](docs/ENGINEERING_QUALITY_GATES.md) before making changes.
- **Documentation Hub:** [docs/README.md](docs/README.md)
- **Rust Migration Index:** [docs/migration/README.md](docs/migration/README.md)
- **Release Process & Signing:** [docs/releases/RELEASE_PROCESS.md](docs/releases/RELEASE_PROCESS.md) · [docs/releases/RUST_SIGNING_CEREMONY.md](docs/releases/RUST_SIGNING_CEREMONY.md)
- **GPU Architecture & Diagnostics:** [docs/gpu/README.md](docs/gpu/README.md)
- **Changelog:** [CHANGELOG.md](CHANGELOG.md)

---

## 15. License

`UNLICENSED` — Proprietary. See [LICENSE](LICENSE).
