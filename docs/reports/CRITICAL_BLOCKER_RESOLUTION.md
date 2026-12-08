# Zenkai Rust — Critical Blocker Resolution Report

**Date:** 2026-12-08  
**Base Commit:** `ca6b03b2765b02d7c6aeb1183e825fc37b4efdbc` (`main`, uncommitted local remediation changes)  
**Final Decision:** **`PARTIAL_PARITY`**  
**Electron Production Source (`src/`, `server/`):** Unmodified (`0` diff).

---

## 1. Priority 1 — Backend & Provider Functionality

### Blocker 1.1: Upstream Shield `HTTP 401` on `https://zenkaii.pages.dev`
- **Status:** **`BLOCKED`** (Anime Streams, Movies/TV, 5/6 Manga Sources, 4/4 Online Novel Sources) | **`PASS`** (AniList, MangaDex, Kitsu, AnimeFillerList, OpenSubtitles Stremio, Supabase Public Read, Local Novel Reader)
- **Original Defect:** Default backend `https://zenkaii.pages.dev` returned `HTTP 401 SHIELD_VERIFICATION_REQUIRED` for `/api/servers`, `/api/stream`, `/api/movies/*`, `/api/manga/*`, and `/api/novel/*`.
- **Root Cause:** `https://zenkaii.pages.dev` is an externally hosted Cloudflare Pages deployment (`nyyrox2/Zenkai`) governed by `server/shield.js` (`ZENKAI_BARRIER` / `SHIELD_SECRET`). This repository (`johan-droid/Zenkai-Desktop-`) does **not** control the deployed Cloudflare Pages secrets (`ZENKAI_BARRIER` / `SHIELD_SECRET`), and bypassing Shield or extracting protected credentials is prohibited.
- **Files Changed:** None (no Shield bypass attempted).
- **End-to-End Provider Verification:**
  - **MangaDex (`PASS`):** Verified live end-to-end: `GET https://api.mangadex.org/manga?title=Chainsaw+Man&limit=1` -> `HTTP 200` (`e896c48c-3150-437d-ba57-d8567eb399ae`) -> `/feed` Ch. 1 (`a20b549f-8332-42aa-8584-ef91f4edf43f`) -> `/at-home/server/...` -> actual JPEG page image `HTTP 200` (`image/jpeg`).
  - **AniList + AnimeFillerList + Kitsu + OpenSubtitles (`PASS`):** Verified `HTTP 200` live metadata/filler/subtitle responses (`ONE PIECE`, `tt1375666`).
  - **Jikan v4 (`BLOCKED`):** Timed out (`ERR <urlopen error timed out>`).
  - **Anime Streaming / Movies & TV / 5 Proxy Manga Sources / 4 Online Novel Sources (`BLOCKED`):** Live default host `zenkaii.pages.dev` returns `HTTP 401 SHIELD_VERIFICATION_REQUIRED`, preventing live end-to-end stream/page resolution without an authorized unshielded `ZENKAI_API_BASE`.
- **Reproducible Commands:**
  ```bash
  cargo test --offline --manifest-path rust/Cargo.toml -p zenkai-api
  ```
- **Actual Test Result:** `zenkai-api` 17/17 passed (unit + `provider_acceptance` + `security_regression`).
- **Remaining Limitations:** End-to-end playback/reading via `zenkaii.pages.dev` remains blocked until an authorized native-client endpoint or maintainer-deployed unshielded `ZENKAI_API_BASE` is configured.

---

## 2. Priority 2 — Native OS Integration (Linux Pop!_OS COSMIC/Wayland)

### Blocker 2.1: Missing Linux System Tray
- **Status:** **`PASS`** (D-Bus StatusNotifierItem registration verified live) / **`PARTIAL`** (Menu actions limited to `Activate` / `SecondaryActivate` / `ContextMenu` without `dbusmenu` popup)
- **Original Defect:** `zenkai-ui` had no system tray implementation (`desktop_tray_indicator_present` only probed `XDG_CURRENT_DESKTOP`).
- **Root Cause:** No `StatusNotifierItem` D-Bus service was implemented or wired into `zenkai-ui`.
- **Files Changed:** [`rust/crates/zenkai-core/Cargo.toml`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/Cargo.toml), [`rust/crates/zenkai-core/src/os_hooks.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/src/os_hooks.rs), [`rust/crates/zenkai-ui/src/main.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/main.rs).
- **Implementation Details:** Added `zbus = "4.4"` (already cached in `Cargo.lock`) on Linux to export `org.kde.StatusNotifierItem` at `/StatusNotifierItem` and register with `org.kde.StatusNotifierWatcher`. `TrayEvent::{ShowWindow, TogglePlayPause}` is polled in `ZenkaiApp::update` (`PollOsEvents`) and focuses the window via `window::gain_focus` or toggles playback.
- **Actual Test Result:** Live Xvfb run queried `org.kde.StatusNotifierWatcher.RegisteredStatusNotifierItems` via `gdbus` and confirmed active registration (`:1.1278/StatusNotifierItem`). Unit test `linux_tray_registers_with_status_notifier_watcher_when_available` passed.
- **Remaining Limitations:** Does not yet expose a multi-item `com.canonical.dbusmenu` context menu; tray click interaction was not manually clicked in COSMIC panel during headless Xvfb capture.

### Blocker 2.2: `zenkai://` Protocol Registration Conflict
- **Status:** **`PASS`**
- **Original Defect:** `xdg-mime query default x-scheme-handler/zenkai` returned `zenkai.desktop` (Electron) and `register_linux_protocol_handler` skipped rewriting existing `zenkai-desktop.desktop` files when binary paths changed.
- **Root Cause:** Missing `Exec=` diff check and `update-desktop-database` refresh.
- **Files Changed:** [`rust/crates/zenkai-core/src/os_hooks.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/src/os_hooks.rs).
- **Implementation Details:** `register_linux_protocol_handler` now updates `zenkai-desktop.desktop` whenever `Exec=` changes, adds `StartupWMClass=zenkai-ui`, runs `update-desktop-database`, and runs `xdg-mime default zenkai-desktop.desktop x-scheme-handler/zenkai`.
- **Actual Test Result:** `xdg-mime query default x-scheme-handler/zenkai` now returns `zenkai-desktop.desktop`.

### Blocker 2.3: Native Folder Selection Without `zenity`/`kdialog`
- **Status:** **`PARTIAL`** (Code implemented via XDG Desktop Portal; interactive portal dialog not clicked in headless session)
- **Original Defect:** `pick_folder_native()` returned `None` on hosts without `zenity` or `kdialog`.
- **Root Cause:** Missing `org.freedesktop.portal.FileChooser` integration.
- **Files Changed:** [`rust/crates/zenkai-core/src/os_hooks.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/src/os_hooks.rs).
- **Implementation Details:** Added `pick_folder_xdg_portal()` using `zbus` to invoke `org.freedesktop.portal.FileChooser.OpenFile` (`directory = true`) and await `org.freedesktop.portal.Request.Response`, retaining the clear text-input fallback notice when cancelled/unavailable.
- **Remaining Limitations:** Interactive portal dialog selection requires a human desktop click; not triggered automatically under Xvfb.

### Blocker 2.4: Sleep / Resume Lifecycle & Discord RPC
- **Status:** **`PARTIAL`** (State machine & IPC framing tested; physical machine suspend & live Discord client UI not tested)
- **Files Changed:** [`rust/crates/zenkai-core/src/os_hooks.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-core/src/os_hooks.rs), [`rust/crates/zenkai-ui/src/main.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/main.rs).
- **Implementation Details:** `start_power_pause_listener` emits `PowerEvent::{Sleep, Wake}` on `PrepareForSleep`; `SystemSleepPause` pauses `mpv`, sets `paused_by_sleep = true`, flushes SQLite progress, and calls `discord_rpc::clear_presence`; `SystemWakeResume` notifies user cleanly.
- **Actual Test Result:** `os_hooks_deep_link_sleep_pause_and_folder_picker_work` passed.

---

## 3. Priority 3 — UI Parity Remediation

### Blocker 3.1: Window Size, Hero Carousel Collision, Font & Glyph Rendering
- **Status:** **`PARTIAL`** (Home 1280×800 fixed and visually verified; 7 other routes not screenshot-traversed; bundled fonts & SVG sidebar icons remain missing)
- **Original Defect:** Default iced window (~1024px) clipped `Trending Now` cards horizontally and caused Hero Spotlight pagination dots to collide with the right border.
- **Files Changed:** [`rust/crates/zenkai-ui/src/main.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/main.rs), [`rust/crates/zenkai-ui/src/ui_home.rs`](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/rust/crates/zenkai-ui/src/ui_home.rs).
- **Implementation Details:** Set `.window_size(Size::new(1280.0, 800.0))` in `iced::application(...)`, widened hero artwork box to `320x180`, and moved `carousel_nav` (`‹ ● ○ ○ ○ ○ ›`) onto its own row below `controls_row`. Verified an intermediate `Noto Sans` + emoji attempt produced `▯` tofu boxes in Xvfb and reverted to Iced `SansSerif` + clean ASCII/Latin labels (`zenkai_xvfb_capture_v3.png`).
- **Actual Test Result:** Captured `1280x800` Xvfb frame (`183 KB` PNG) with zero tofu boxes, clean 5-card `Trending Now` horizontal layout, and non-overlapping Hero controls.
- **Remaining Limitations:** Still uses framed hero card rather than Electron's full-bleed backdrop overlay, system `SansSerif` rather than bundled `Plus Jakarta Sans`, and text sidebar labels rather than SVG icons. Multi-route automated screenshot capture (`Details`, `Player`, `Movies/TV`, `Manga`, `Novels`, `Settings`, collapsed sidebar) remains `NOT TESTED` (`xdotool`/`grim`/`scrot` absent).

---

## 4. Priority 4 — Final Regression & Packaging Gates

| Gate | Command | Status | Observed Result |
|---|---|---|---|
| **Rust Format** | `cargo fmt --manifest-path rust/Cargo.toml --all --check` | **PASS** | 0 formatting diffs |
| **Rust Clippy** | `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** | 0 warnings |
| **Rust Workspace Tests** | `cargo test --offline --manifest-path rust/Cargo.toml --workspace` | **PASS** | 97/97 passed (`api` 17, `core` 37, `gpu` 4, `media` 12, `ui` 27) |
| **Release Signing Fail-Closed** | `cargo check --manifest-path rust/Cargo.toml --release -p zenkai-ui` | **PASS** | Fails closed (`E0080: zenkai updater: no release signing key embedded`) |
| **Linux Packaging** | `bash rust/scripts/package_linux.sh` | **PASS** | 24/24 passed (`.deb`, `.tar.gz`, `.AppImage`, `SHA256SUMS`, `--probe`, `--self-check`, upgrade/uninstall) |
| **Electron Baseline Gates** | `pnpm typecheck && pnpm lint && pnpm test && pnpm release:check` | **PASS** | `tsc`, `eslint`, 43 files / 298 tests, 509 zero-mock files; `src/` & `server/` 0 diff |
| **Windows & macOS CI** | Remote GitHub Actions | **NOT TESTED** | Local changes are uncommitted/unpushed per non-publish constraint |

---

## 5. Final Verdict: **`PARTIAL_PARITY`**

Native Linux OS integration (StatusNotifierItem tray, XDG Portal folder picker, `zenkai://` registration, single-instance socket forwarding), Linux packaging (24/24), Rust test suites (97/97), and 1280×800 Home layout parity improved materially. However, **`PARTIAL_PARITY`** remains the required verdict because upstream Shield `HTTP 401` on `zenkaii.pages.dev` still blocks live end-to-end Anime streaming, Movies/TV, 5/6 Manga sources, and 4/4 Online Novel sources, 7/8 UI routes were not captured interactively, and Windows/macOS CI have not run on this revision.
