# Zenkai Desktop — Native Rust Release Readiness

**Date:** 2026-12-17 (blocker remediation + CI qualification pass)
**Candidate commit:** `5db771df606f0b673aa5234c56455fd5fff2ab97` (branch `audit/rust-deep-qualification`; remediation `9704823` + CI renderer-bundle fix `5db771d`) on top of `820a845524313cee7df66697cd94d7d988106125`
**Candidate CI evidence on `5db771df`:**

- `Rust Native CI (Simplified Stages 1-4)` run `50095788167` — **all 6 jobs PASS** (Stage 1 repo/Electron, Stage 2 fmt/clippy/96 Rust tests/audit/42-check updater E2E, Stage 3 Linux packaging 27/27, Stage 3 Windows native acceptance with bundled `libmpv-2.dll` + PATH-stripped smoke, Stage 3 macOS arm64 acceptance, Stage 4 aggregator)
- `CI` run `50065240649` and `QA — Pull Request Gate` run `50065240321` — baseline PASS on `820a8455` (workflows trigger on `main`/PR only)

**Final Decision:** **`CONDITIONAL GO`** on candidate `5db771df606f0b673aa5234c56455fd5fff2ab97` (CI run `50095788167`, 6/6 jobs PASS) under the documented platform/product scope limits in §3 & §5 (macOS experimental/unsigned/0 dylibs, Windows/macOS GUI unverified, fullscreen/volume slider absent, 2h/6h/4K endurance not run, release requires merge to `main` + version bump + ceremony key).

---

## 1. Release readiness & blocker remediation summary

All four production blockers (**B-1..B-4**) and **R-7** identified on `820a8455` have been fixed and verified locally plus on remote CI run `50095788167` (candidate `5db771df`):

1. **B-1 (Critical · Updater OTA archive install) — FIXED & VERIFIED LOCALLY:**
   - `SignedReleaseManifest` adds signed `package_format` (`scripts/generate-rust-manifests.mjs` + `zenkai-core/src/updater.rs`); format resolution enforces signed manifest metadata (`package_format`, `target_os`, `asset_name`, `asset_url`) rather than local staging filename.
   - `run_staged_archive_update_with_health_check` verifies Ed25519 signature, platform/arch, version, anti-replay sequence, SHA-256, and magic bytes (`tar.gz` / `zip`) before extraction, extracts into an isolated staging directory with entry/byte caps, rejects traversal/`..`, absolute paths, `\`/`:`/`\0`, symlinks/hardlinks, duplicate collisions, and unexpected layouts, atomically installs executable + `renderer/` + Windows DLL companions (+ macOS `Info.plist`), verifies `renderer/index.html` + `--self-check`, and rolls back completely (including newly added files) on failure.
   - `zip` crate updated to `9.9.0` (0 RustSec vulnerabilities in `cargo audit`).
   - `fetch_and_verify_manifest` and `app:startUpdateDownload` (`zenkai-ui/src/bridge.rs`) enforce `stable`/`beta` channel isolation on prerelease tags; `download_and_verify_update` HTTP `.part` `Range` `206` resume and `416` recovery verified over real local `TcpListener`.
2. **B-2 (High · Linux `.deb` packaging) — FIXED & VERIFIED ON CLEAN UBUNTU 24.04:**
   - Added runtime `Depends:` (`libc6, libgcc-s1, libglib2.0-0t64 | libglib2.0-0, libgtk-3-0t64 | libgtk-3-0, libwebkit2gtk-4.1-0, libjavascriptcoregtk-4.1-0, libsoup-3.0-0, libcairo2, libgdk-pixbuf-2.0-0, libdbus-1-3, libwayland-client0, libxkbcommon0, libx11-6, libfontconfig1, libmpv2`) to `rust/scripts/package_linux.sh` and `.github/workflows/rust-release.yml`.
   - Verified in a clean `ubuntu:24.04` Docker container (`apt-get install -y` of the `.deb` alone): `ldd` 0 missing libraries, `--version`, `--self-check`, `--probe` (`libmpv_available=true`), `--playback-smoke` (`320×180` non-black decoded RGBA frame), and Xvfb GUI launch (`deb_ubuntu2404_gui.png`).
3. **B-3 (High · Windows `libmpv-2.dll` bundling) — FIXED & VERIFIED ON `windows-latest` CI:**
   - `.github/workflows/rust-ci.yml` (`windows-acceptance`) and `.github/workflows/rust-release.yml` (`build-windows`) now copy `libmpv-2.dll` into `dist/zenkai-desktop-win-x64/libmpv-2.dll` and fail if absent.
   - Both workflows extract the generated `.zip`, replace `$env:PATH` with OS System32 only (stripping `$RUNNER_TEMP\libmpv-bin` and Chocolatey/mpv), and run `--version`, `--self-check`, `--probe` (`libmpv_available=true`), and `--playback-smoke` (`main.rs`).
   - CI run `50095788167` (Windows job `154454475196`): `.zip` contains `libmpv-2.dll`, `zenkai-desktop.exe`, `renderer/index.html`; PATH-stripped probe log reports `libmpv_available=true` and `playback-smoke ok width=320 height=180 bytes=230400`.
4. **B-4 (High · Player enhancement rendering) — FIXED & VERIFIED IN LIVE APPIMAGE GUI:**
   - `NativePlayerView.tsx` + `src/renderer/src/lib/nativePlayer.ts` keep the `/__player-frame` fetch target fixed at `1280×720` (`NATIVE_FRAME_REQUEST_W` × `H`) while `applyFrameDimensions` resizes `canvas.width`/`canvas.height` to match `x-zenkai-frame-w`/`h` (`1280×720` ↔ `2560×1440`) with `object-contain`.
   - Verified on extracted devtrust AppImage under Xvfb (`RADV RENOIR` Vulkan + `vaapi-copy`): 4-quadrant 720p video rendered uncropped across `1280×720` → `2560×1440` (all 4 color quadrants verified in screenshot + DOM pixel sampling) → `1280×720`.
5. **R-7 (P2 · Spurious EOF error banner) — FIXED & VERIFIED IN LIVE APPIMAGE GUI:**
   - `bridge.rs::snapshot_player_state` maps `PlaybackState::Ended` into `ended: true` and `PlaybackState::Loading` into `buffering: true`; `NativePlayerView.tsx` (`nativePlayerOverlayStatus`) shows `"Playback finished"` + working `"Replay"` control on `ended` without showing the red error banner. Verified on 3s MP4 natural EOF + Replay in AppImage GUI.

### Prior remediation conditions & remaining release-engineering items

| #   | Condition                                                   | Severity | Post-remediation status                                                                                                                                                                                                                                        |
| --- | ----------------------------------------------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C-1 | Native player reachability + interactive verification (F-2) | High     | **CLOSED for core player + Vision + EOF** (`VA-API`, `RADV`, tracks, subtitles, B-4, R-7 verified); UI gaps remain non-blocking (no fullscreen/volume-slider, WatchPage/MovieWatchPage GUI click-through & Downloads external-sub picker not implemented/run). |
| C-2 | Endurance qualification (O-2)                               | Medium   | **30-min PASS** (`820a8455` log: 125,928 frames, `vaapi-copy`, RSS +0.18%, linear pos); 2h/6h/4K profiles not completed.                                                                                                                                       |
| C-3 | Distributable artifact & installed-artifact audit           | High     | **Linux `.deb`/`.tar.gz`/AppImage VERIFIED** (incl. clean Ubuntu 24.04 Docker `.deb` install); **Windows `.zip` B-3 VERIFIED in CI `50095788167`**; macOS `.app` remains unsigned & relies on Homebrew `mpv`.                                                  |
| C-4 | Remote-platform CI certification                            | Medium   | **CLOSED** — `rust-ci.yml` run `50095788167` 6/6 jobs PASS on candidate `5db771df`.                                                                                                                                                                            |

Release-engineering note: `v1.2.0` tag/release already exists on `main`; `rust-release.yml` requires commits merged to `main` and a bumped version (`> 1.2.0`).

## 2. Verification evidence

### Candidate CI run `50095788167` on `5db771df606f0b673aa5234c56455fd5fff2ab97` (all 6 jobs PASS)

```
Stage 1 — Repository & Electron Validation   → PASS (zero-mock, typecheck, lint, 335/335 Vitest, renderer bundle)
Stage 2 — Rust Validation, Security & Updater E2E → PASS (fmt, clippy -D warnings, 96/96 Rust tests,
                                               cargo audit 0 vulns / 4 allowed unmaintained warnings,
                                               trust-guard fails closed without key, updater_e2e.sh 42/42)
Stage 3 — Linux Native Acceptance & Packaging → PASS (package_linux.sh 27/27; .deb Depends verified;
                                               .deb/tar.gz/AppImage built + self-check/version/probe)
Stage 3 — Windows Native Acceptance          → PASS (all Rust tests incl. live libmpv; .zip bundles
                                               libmpv-2.dll + renderer/index.html; PATH stripped to System32:
                                               libmpv_available=true, playback-smoke ok 320x180)
Stage 3 — macOS Native Acceptance (arm64)    → PASS (tests/build/probe; libmpv_available=true; 0 .dylib bundled)
Stage 4 — Final Acceptance Aggregator        → PASS
```

### Local verification evidence (working tree at candidate; targeted reruns after F-1/F-2 review fixes)

```
--- Toolchain, Lint, Audit & Unit/Integration Suites ---
pnpm qa:registry                   → PASS (37 features, 59 components, 20 gates)
pnpm typecheck && pnpm lint        → PASS (0 TS errors, 0 ESLint warnings)
pnpm test                          → PASS (46/46 files, 335/335 tests; incl. 15/15 in tests/unit/native-player.test.ts)
pnpm build && pnpm release:check   → PASS (Vite build OK; zero-mock gate 516 files clean)
cargo fmt --all -- --check         → PASS
cargo clippy --workspace --all-targets -- -D warnings → PASS (0 warnings)
cargo audit --file rust/Cargo.lock  → PASS (0 vulnerabilities across 515 crates incl. zip 9.9.0; 4 allowed unmaintained warnings)
cargo test --workspace -- --test-threads=2 → PASS (96/96 tests across all 5 crates; incl. 36 lib + 11 integration in zenkai-core)

--- Archive Updater & Linux Artifact Verification ---
bash rust/scripts/updater_e2e.sh   → PASS (42/42 checks: 3 ceremony-key release builds, .tar.gz upgrade from untrusted filename,
                                           tamper manifest & tampered archive rejection, signed ../traversal archive rejection,
                                           downgrade/invalid-sig/replay rejection, unhealthy .tar.gz full binary+renderer rollback,
                                           concurrent .tar.gz update serialization)
bash rust/scripts/package_linux.sh → PASS (27/27 checks: .deb / .tar.gz / AppImage built + checksummed; .deb Depends verified)
Clean Ubuntu 24.04 Docker (.deb)   → PASS (apt-get install zenkai-desktop_1.2.0_amd64-devtrust.deb; ldd 0 missing; --version,
                                           --self-check, --probe libmpv_available=true, --playback-smoke ok, Xvfb GUI capture OK)
AppImage Xvfb GUI (B-4 + R-7)      → PASS (extracted AppImage on Xvfb + RADV Renoir + vaapi-copy: 1280x720 -> 2560x1440 Vision
                                           all 4 color quadrants uncropped -> 1280x720 restored; 3s MP4 natural EOF "Playback finished" +
                                           "Replay" without red error banner)

--- Endurance Baseline (carried from 820a8455; media loop unchanged) ---
Endurance 30-min (endurance_30m.log) → PASS (1800s, 125,928 frames, vaapi-copy, RSS 174,316→174,632 kB, pos linear)
```

## 3. Platform certification

| Platform                                                 | Status                                                               | Basis                                                                                                                                                                                                                                     |
| -------------------------------------------------------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Linux x86_64 (Pop!_OS 24.04 & clean Ubuntu 24.04 Docker) | **Verified Locally (`.deb`, `.tar.gz`, AppImage)**                   | Clean minimal `ubuntu:24.04` `.deb` `apt` install (`ldd` 0 missing, probe, `--playback-smoke`, Xvfb GUI) + AppImage Xvfb GUI playback incl. B-4 Vision `2560×1440` uncropped & R-7 EOF/Replay + 30-min endurance + 42/42 archive OTA E2E. |
| Linux x86_64 (NVIDIA / other distros)                    | Structurally tested                                                  | No physical NVIDIA GPU test; `libglib2.0-0t64 \| libglib2.0-0` and `libgtk-3-0t64 \| libgtk-3-0` fallbacks present in `.deb` `Depends`. |
| Windows x86_64                                           | **CI Verified (portable `.zip`); GUI unverified**                    | CI run `50095788167` passed all Rust tests, bundled `libmpv-2.dll`, and fresh-ZIP System32-only `PATH` `--version`/`--self-check`/`--probe`/`--playback-smoke`; interactive Windows GUI not run.                                          |
| macOS (`arm64` only)                                     | **Experimental (CI Verified build/tests; unsigned, unverified GUI)** | CI run `50095788167` passed tests/build/`--probe` with Homebrew `mpv`; `.tar.gz` bundles 0 `.dylib`s, is unsigned/unnotarized, and GUI has not been run; Intel macOS is NOT built/tested.                                                 |

## 4. Real-hardware GPU enhancement measurements (AMD Lucienne / RADV RENOIR, Mesa 26.1.6)

| Input     | fps  | Verdict                                                                     |
| --------- | ---- | --------------------------------------------------------------------------- |
| 1280×720  | 62.8 | Real-time (rendered uncropped at 2560×1440 in fixed `NativePlayerView.tsx`) |
| 1920×1080 | 30.4 | Marginal real-time                                                          |
| 2560×1440 | 9.6  | **Not real-time**                                                           |
| 3840×2160 | 4.1  | **Not real-time**                                                           |

**No real-time 4K/8K enhancement claim is supportable on this hardware.** The backend GPU path is fail-safe and `NativePlayerView.tsx` now resizes `<canvas>` to full 2x output dimensions (`2560×1440` for 720p input) without cropping.

## 5. Blocker register & remaining non-blocking items

### Release blockers status

| ID      | Defect                                                        | Resolution                                                                                                        | Verification state                                                                                                     |
| ------- | ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| **B-1** | OTA overwrote raw exe instead of extracting `.tar.gz`/`.zip`  | Implemented format-aware signed-manifest extraction, path/symlink/layout sandboxing & atomic rollback             | **Closed locally + CI `50095788167`** (`updater.rs` 18/18, `updater_acceptance.rs` 5/5, `updater_e2e.sh` 42/42)     |
| **B-2** | `.deb` omitted WebKitGTK/GTK3/libsoup runtime `Depends`       | Added verified Ubuntu 24.04 runtime packages in `package_linux.sh` & `rust-release.yml`                           | **Closed locally + CI `50095788167`** (`ubuntu:24.04` Docker clean `apt` install + playback + GUI OK)               |
| **B-3** | Windows portable `.zip` omitted `libmpv-2.dll`                | Bundled `libmpv-2.dll` + clean-`PATH` extraction smoke (`--playback-smoke`) in `rust-ci.yml` & `rust-release.yml` | **Closed in CI `50095788167`** (`windows-latest` PATH-stripped `--probe`/`--playback-smoke` PASS; ZIP SHA `c2b3e280…`) |
| **B-4** | Zenkai Vision `2560×1440` output cropped to `1280×720` canvas | Fixed `NativePlayerView.tsx` / `nativePlayer.ts` canvas sizing & kept request at `1280×720`                       | **Closed locally** (Vitest + AppImage Xvfb 4-quadrant 720p→1440p→720p PASS)                                            |

### Non-blocking defects, missing verification & distribution limitations

- **Resolved P2 (`R-7`):** Natural EOF spurious `"Playback did not start..."` banner replaced by `"Playback finished"` + `"Replay"` (`bridge.rs` + `NativePlayerView.tsx`), verified in Vitest + live AppImage GUI.
- **Product enhancements (not in Rust UI):** Fullscreen toggle, volume slider (`player:setVolume` exists in `mpv.rs` only), Downloads external subtitle picker, CinePlayer split-compare UI.
- **Updater scope note:** archive OTA installs the portable layout (executable + sibling `renderer/`). A `.deb` install (`/usr/bin` + `/usr/share/zenkai-desktop/renderer`) fails the layout/health check safely without modifying the install, but cannot self-update via archive OTA.
- **Missing verification:** `WatchPage`/`MovieWatchPage` native player click-through, `directSubtitles` UI click-through, Downloads OS-launcher fallback click-through, Windows/macOS interactive GUI playback, 2h/6h/4K endurance profiles. (Remote CI on candidate is complete: run `50095788167`.)
- **Distribution & signing notes:** `ZENKAI_DEV_FALLBACK_KEY_B64` in CI logs was the 32-byte Ed25519 **public** key only (benign). `v1.2.0` is already tagged/published on `main`; next release requires merging to `main`, bumping version (`> 1.2.0`), and supplying release ceremony secrets (`ZENKAI_UPDATE_PUBLIC_KEY_B64`).

## 6. Artifact inventory & checksums

- **Candidate CI `50095788167` (`5db771df`) artifacts:**
  - `zenkai-desktop_1.2.0_amd64-devtrust.deb` — `a1f70ee7eea5becde840e2a752c9415b304bd19672f93dc1b26ce7176c337aef` (`Depends:` verified)
  - `zenkai-desktop-1.2.0-linux-x86_64-devtrust.tar.gz` — `975b639c7c2fd8130cb6451468245fa809a11417e9f31ac1a798d07d20270427`
  - `Zenkai-Desktop-1.2.0-x86_64-devtrust.AppImage` — `ff8f62c239f1f888860342a26af7c2568317f4b42f5e24638c5de46f4a7e9fb8`
  - `zenkai-desktop-1.2.0-windows-x64-ci.zip` — `c2b3e28018b6e0a5faf2469a7cd4c640814324050cbd0b177213a2fd6ed76e5e` (includes `libmpv-2.dll`, PATH-stripped smoke PASS)
  - `zenkai-desktop-1.2.0-macos-arm64-ci.tar.gz` — `23af76fccdb0f7b6525b717bea8310daf48ec2e72e5e76fc3bcd3d56d2dad91d` (arm64, unsigned, 0 `.dylib`s)
- **Local Linux artifacts (`package_linux.sh` 27/27 PASS, `-devtrust` builds; built from `9704823` before the Windows-only F-1 and bridge-channel F-2 follow-up edits):**
  - `zenkai-desktop_1.2.0_amd64-devtrust.deb` — `09006294ba91154998bd8de6b08f038077b8143ff9f4d7370a53001a1f1f2edf` (verified in clean `ubuntu:24.04` Docker via `apt-get`)
  - `zenkai-desktop-1.2.0-linux-x86_64-devtrust.tar.gz` — `b5d9ba0a0620b6dbf056b9ad44ddf21b812d44181e904009bd04fe7b32a3a8f2`
  - `Zenkai-Desktop-1.2.0-x86_64-devtrust.AppImage` — `dd55d02f8a44804a0fa175d114f24d7738dfc0f18ce0404ae71055968f169524` (GUI Vision + EOF/Replay verified)
- **Superseded CI `50065240276` (`820a8455`) artifacts:**
  - `zenkai-desktop-1.2.0-windows-x64-ci.zip` — `0453d4008b3baaa1fc4733c57d93c62f958a5a53ec23a7afd47f2e94e823c7ff` (missing `libmpv-2.dll`; superseded by candidate CI `50095788167`)
  - `zenkai-desktop-1.2.0-macos-arm64-ci.tar.gz` — `9f4c0a87296f043b73027c207457c5ac6113d9c7d06eda5ce0bae54a9ac0a6ae` (unsigned, 0 `.dylib`s; superseded by candidate CI `50095788167`)
- **Electron baseline:** untouched outside the WebView-only `NativePlayerView.tsx` / `nativePlayer.ts` / `tests/unit/native-player.test.ts` bridge helpers (main/preload/server/HTML5 player preserved).
