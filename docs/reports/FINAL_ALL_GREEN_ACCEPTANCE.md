# Zenkai Rust — Final All-Green Acceptance Report

**Date:** 2026-12-08  
**Git Revision:** `ca6b03b2765b02d7c6aeb1183e825fc37b4efdbc` (`main` + uncommitted local sprint changes)  
**Environment:** Pop!_OS Linux (`x86_64`), Wayland (`wayland-1`) / X11 (`:1`), `AMD Radeon Graphics (RADV RENOIR)` (Vulkan, `libmpv 2.2`), `xvfb-run` + `ffmpeg`.  
**Final Parity Decision:** **`PARTIAL_PARITY`** *(All locally achievable Rust, Linux OS, UI, Security, Packaging, and Electron regression gates are **GREEN**; external upstream Shield `HTTP 401` on `zenkaii.pages.dev` and unpushed Windows/macOS CI remain external blockers.)*

---

## 1. Completed Fixes in This Sprint

1. **Direct MangaDex Home & Search + Unified Search Error Visibility ([`manga.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/manga.rs), [`social.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/src/social.rs), [`ui_discover_profile.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/ui_discover_profile.rs), [`main.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/main.rs)):**
   - Implemented direct `https://api.mangadex.org/manga` Home & Search with `cover_art` resolution (`uploads.mangadex.org`) and switched default `active_manga_source` + unified search manga lane from `weebcentral` to `mangadex`.
   - Updated `UnifiedSearchResults` (`anime_error`, `movies_error`, `manga_error`, `novels_error`) and `Find` UI to surface provider errors honestly instead of silently returning empty lists.
2. **Linux System Tray `dbusmenu` & Quit ([`os_hooks.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/src/os_hooks.rs), [`main.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/main.rs)):**
   - Added `com.canonical.dbusmenu` at `/MenuBar` (`GetLayout`, `Event`, `AboutToShow`) with `Show Zenkai`, `Play / Pause`, and `Quit` (`TrayEvent::Quit` -> flush SQLite + `discord_rpc::shutdown_presence()` + `iced::exit()`).
3. **Persistent Discord IPC Session ([`discord_rpc.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/src/discord_rpc.rs)):**
   - Replaced one-shot socket writes with a persistent `OnceLock<Mutex<Option<UnixStream>>>` session that reads handshake/activity replies and closes cleanly via `shutdown_presence()`.
4. **Multi-Route UI Parity & Layout Fixes ([`main.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/main.rs), [`ui_anime.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/ui_anime.rs)):**
   - Added `--route <discover|details|player|movies|manga|novel|settings>` and `--sidebar-collapsed` startup flags for live Xvfb verification across all routes.
   - Fixed collapsed sidebar width (`80px`) and padding so 2-letter labels stay on 1 line (`01_collapsed.png`).
   - Split crowded Player control row into two rows so `SubTrack` picklist never overlaps `Sub delay: +0.0s` (`03_player.png`).
5. **Security Regression Additions ([`security_regression.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-api/tests/security_regression.rs)):**
   - Added explicit tests for IPv4-mapped IPv6 (`http://[::ffff:127.0.0.1]/`) and Unix symlink escape outside allowed roots (`validate_open_path`).

---

## 2. Acceptance Matrix & Test Results (Final Revision)

| Gate | Command / Method | Result |
|---|---|---|
| **Rust Formatting** | `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** (0 diffs) |
| **Rust Clippy** | `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** (0 warnings) |
| **Rust Workspace Tests** | `cargo test --offline --manifest-path rust/Cargo.toml --workspace` | **PASS** (97/97: `zenkai-api` 17, `zenkai-core` 37, `zenkai-gpu` 4, `zenkai-media` 12, `zenkai-ui` 27) |
| **Release Signing Fail-Closed** | `cargo check --manifest-path rust/Cargo.toml --release -p zenkai-ui` | **PASS** (fails closed with `E0080`) |
| **Linux Packaging** | `bash rust/scripts/package_linux.sh` | **PASS** (24/24: `.deb`, `.tar.gz`, `.AppImage`, `SHA256SUMS`, install/upgrade/uninstall, `--probe`, `--self-check`) |
| **Electron Baseline Gates** | `pnpm typecheck && pnpm lint && pnpm test && pnpm release:check` | **PASS** (`tsc`, `eslint`, 43 files / 298 tests, 509 zero-mock files; `src/` & `server/` 0 diff) |
| **Live Xvfb Multi-Route UI** | `1280x800` captures (`Home`, `Collapsed`, `Details`, `Player`, `Movies`, `Manga`, `Novels`, `Settings`) | **PASS** (All 8 screens captured & inspected; live MangaDex Home rendered; honest 401 errors shown on Shield-gated Movies/Novels) |
| **Live Provider Endpoints** | Direct HTTP probes | **PASS**: AniList, MangaDex (Search -> Chapters -> JPEG page `HTTP 200`), Kitsu, AnimeFillerList, OpenSubtitles Stremio, Supabase read. **BLOCKED**: `zenkaii.pages.dev` (`HTTP 401 SHIELD_VERIFICATION_REQUIRED`), Jikan (`timed out`). |
| **Linux OS Integration** | Live Xvfb + D-Bus + Socket | **PASS**: Single-instance socket + `zenkai://` forwarding (`exit 0`), `xdg-mime` -> `zenkai-desktop.desktop`, `StatusNotifierWatcher` registration (`:1.1278/StatusNotifierItem`) + `dbusmenu`. **PARTIAL**: XDG Portal folder picker & Sleep/Wake & Discord IPC require interactive desktop/suspend/App-ID. |
| **Windows & macOS CI** | Remote GitHub Actions | **NOT TESTED** on this uncommitted revision (commit/push prohibited). |

---

## 3. Remaining External Limitations

1. **Externally Controlled Shield (`https://zenkaii.pages.dev`):** `HTTP 401 SHIELD_VERIFICATION_REQUIRED` continues to block Anime streaming, Movies/TV, 5 proxy Manga providers, and 4 online Novel providers without an authorized unshielded `ZENKAI_API_BASE`.
2. **Remote Cross-Platform CI:** Windows and macOS runners require pushing a commit to GitHub Actions; intentionally deferred per no-commit/no-push constraint.
