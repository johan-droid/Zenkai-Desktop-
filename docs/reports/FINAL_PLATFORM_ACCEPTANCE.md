# Zenkai Rust — Final Platform Acceptance & Release Readiness Report

**Date:** 2026-12-08  
**Git Revision:** `ca6b03b2765b02d7c6aeb1183e825fc37b4efdbc` (`main` + preserved uncommitted local changes)  
**Electron Baseline (`src/`, `server/`, `v1.1.1`):** Unmodified (`0` diff).  
**Final Parity Decision:** **`PARTIAL_PARITY`** *(Linux platform, packaging, security, and regression gates are **PASS**; external Shield `HTTP 401` on `zenkaii.pages.dev` remains **BLOCKED**, and remote Windows/macOS CI runners are **NOT TESTED** on this uncommitted revision.)*

---

## 1. Linux Installed-Package Acceptance (`.deb`, `.tar.gz`, `.AppImage`)

Verified against generated artifacts in `rust/target/dist/` using isolated root (`dpkg-deb -x`), isolated `HOME` / `XDG_DATA_HOME` / `XDG_CONFIG_HOME`, `xvfb-run` + `ffmpeg`, and `sha256sum -c SHA256SUMS.txt`:

| Package / Check | Status | Observed Evidence |
|---|---|---|
| **Checksum Integrity (`SHA256SUMS.txt`)** | **PASS** | `zenkai-desktop_1.1.1_amd64-devtrust.deb: OK`, `zenkai-desktop-1.1.1-linux-x86_64-devtrust.tar.gz: OK`, `Zenkai-Desktop-1.1.1-x86_64-devtrust.AppImage: OK` |
| **Clean `.deb` Install + Launch + SQLite** | **PASS** | `DEB_VER=zenkai-ui 1.1.1`, `DEB_SC=self-check ok ... recovered=false`, `DEB_PROBE=OK`, `zenkai.db` (`120K`) created cleanly |
| **Installed `.deb` Deep-Link Forwarding & Manga GUI** | **PASS** | Launched in Xvfb (`--route manga`), captured `deb_installed_manga.png` (`62K`), forwarded `zenkai://open/anime/21?ep=12` (`DEB_DEEPLINK_FWD=0`) |
| **`.deb` Uninstall + Reinstall Data Preservation** | **PASS** | Removed extracted root, reinstalled `.deb`, verified `DEB_REINSTALL_SC=self-check ok ... recovered=false` with existing `zenkai.db` intact |
| **`.tar.gz` Portable Archive** | **PASS** | Extracted and ran `TGZ_VER=zenkai-ui 1.1.1` and `TGZ_SC=self-check ok ... recovered=false` |
| **`.AppImage` Runtime & Live GUI Render** | **PASS** | `APPIMG_VER=zenkai-ui 1.1.1`, `APPIMG_SC=self-check ok ... recovered=false`; live Xvfb capture `appimage_installed_home.png` (`571K`) rendered Hero artwork + 4 live Anime posters cleanly |
| **Linux Packaging Script (`package_linux.sh`)** | **PASS** | 24/24 checks passed |

---

## 2. Linux COSMIC / Wayland Runtime Acceptance

| Runtime Workflow | Status | Observed Evidence |
|---|---|---|
| **COSMIC Wayland Session Launch** | **PASS** | Launched `rust/target/release/zenkai-ui --route discover` directly on `WAYLAND_DISPLAY=wayland-1` (`WAYLAND_ALIVE=YES`) |
| **System Tray (`StatusNotifierItem` + `dbusmenu`)** | **PASS** | Registered on `org.kde.StatusNotifierWatcher`; `com.canonical.dbusmenu.GetLayout` returned `Show Zenkai`, `Play / Pause`, `Quit`; `Event(3, "clicked")` exited cleanly (`WAYLAND_QUIT_EXIT=0`) |
| **Deep-Link Registration & Forwarding** | **PASS** | `xdg-mime query default x-scheme-handler/zenkai` -> `zenkai-desktop.desktop`; Unix socket forwarding exited `0` |
| **Local Media Playback (`libmpv`) & SQLite** | **PASS** | 12/12 `zenkai-media` tests (incl. 6 live `libmpv` multitrack/HLS/subtitle tests) + 37/37 `zenkai-core` tests (incl. v1–v7 migrations & corrupt DB recovery) |
| **XDG Portal Folder Picker (`FileChooser`)** | **PARTIAL** | Implemented asynchronously via `org.freedesktop.portal.FileChooser.OpenFile`; interactive desktop folder click not triggered in automated run |
| **Physical Sleep / Resume & Live Discord UI** | **PARTIAL** | `PrepareForSleep` `Sleep`/`Wake` + persistent Discord IPC handshake (`discord-ipc-0`) verified; physical suspend cycle & live Discord client UI with `ZENKAI_DISCORD_APP_ID` not triggered |

---

## 3. Cross-Platform CI, Protected Backend & Release Security

| Gate / Area | Status | Observed Evidence |
|---|---|---|
| **Windows Acceptance (`.github/workflows/rust-ci.yml` `windows-latest`)** | **NOT TESTED** | Workflow configured; not executed remotely because local changes are uncommitted/unpushed |
| **macOS Acceptance (`.github/workflows/rust-ci.yml` `macos-latest` / `macos-15-intel`)** | **NOT TESTED** | Workflow configured; not executed remotely because local changes are uncommitted/unpushed |
| **Direct Public Providers (AniList, MangaDex, Kitsu, AnimeFillerList, OpenSubtitles, Supabase Read)** | **PASS** | Live `HTTP 200` and MangaDex E2E (Search -> Chapters -> JPEG page image) verified |
| **Protected Backend (`https://zenkaii.pages.dev`) & Jikan** | **BLOCKED** | `HTTP 401 SHIELD_VERIFICATION_REQUIRED` on Anime streams, Movies/TV, 5 proxy Manga sources, and 4 online Novel sources (Shield not bypassed; UI surfaces honest errors); Jikan timed out |
| **Release Signing & Key Policy** | **PASS** | `cargo check --release -p zenkai-ui` fails closed (`E0080`) without authorized key; dev packaging artifacts explicitly suffixed `-devtrust`; `git ls-files` has 0 binaries/keys |

---

## 4. Final Regression Suite (Exact Final Revision)

- `cargo fmt --manifest-path rust/Cargo.toml --all --check`: **PASS**
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`: **PASS** (0 warnings)
- `cargo test --offline --manifest-path rust/Cargo.toml --workspace`: **PASS** (97/97: `zenkai-api` 17, `zenkai-core` 37, `zenkai-gpu` 4, `zenkai-media` 12, `zenkai-ui` 27)
- `pnpm typecheck && pnpm lint && pnpm test && pnpm release:check`: **PASS** (`tsc`, `eslint`, 43 files / 298 tests, 509 zero-mock files; `src/` & `server/` 0 diff)
