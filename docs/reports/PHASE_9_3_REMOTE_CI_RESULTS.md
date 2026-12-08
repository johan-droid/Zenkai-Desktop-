# Phase 9.3 — Remote GitHub Actions CI Validation Results

- **Target Branch**: `main`
- **Final Validated Commit**: `d0eef87` (`fix(phase-9.3): support ZENKAI_MPV_AO=null on headless CI runners`)
- **Primary Validation Run**: [`47928652003`](https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47928652003)
- **Protected Electron Baseline Diff**: `0` lines changed under `src/`, `tests/`, `package.json`, `pnpm-lock.yaml` vs `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`
- **Final Phase 9.3 Status**: **CONDITIONAL PASS**

---

## 1. Remote CI Progression & Remediated Defects

| Run ID | Commit | Trigger | Outcome & Findings |
|---|---|---|---|
| [`47908389517`](https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47908389517) | `f41359d` | Initial push | `Job A, B, D` **PASS**; `Job C, E, G, H` failed `apt-get install libmpv2` on `ubuntu-22.04` (only `libmpv1` on 22.04); `Job I` & `Job J (arm64)` failed `zenkai-gpu` missing `.gitignore`d `test-720p.mp4`; `Job J (macos-13)` hung in queue (Intel runner pool retired). |
| [`47910940765`](https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47910940765) | `08ebcd8` | `ubuntu-24.04`, `ffmpeg` `zenkai-gpu` fallback, `macos-13` removed | `Job A, B, D, G` **PASS** (`Job G` Xvfb GUI 8m05s); `Job H` failed missing `desktop-file-utils`; `Job I` failed missing `libmpv-2.dll` (`choco install mpv` lacks DLL); `Job C, J` failed `zenkai-media` missing `test-720p.mp4` / headless ALSA. |
| [`47914297120`](https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47914297120) | `a6758be` | Added `desktop-file-utils`, `libmpv-2.dll`, `zenkai-media` `ffmpeg` fallback | `Job A, B, D, E, G, H` **PASS** (`Job E` 12m30s, `Job H` 7m50s); `Job C, G` hit 25m timeout on cold cache; `Job I` caught Windows `C:\` path rejection in `validate_media_url` & WASAPI no-audio deselect; `Job J (arm64)` caught macOS `hwdec_current() == None` on `hwdec=no`. |
| [`47928652003`](https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47928652003) | `d0eef87` | Fixed Windows `validate_media_url`, macOS `hwdec_current`, `ZENKAI_MPV_AO=null`, `40m` cold-cache timeouts | **All 9 Rust + cross-platform jobs (`A, B, C, D, E, G, H, I, J`) PASSED**, including native Linux, native Windows (`windows-latest`), and native macOS (`macos-latest` arm64). `Job F` failed solely on the protected Electron calendar-rollover test (`upstream-parity-sync.test.ts:719`), and `Job K` accurately reported **FAIL** without masking it. |

---

## 2. Final Run `47928652003` Job-by-Job Matrix

| Job | Runner | Result | Duration | Uploaded Artifact (ID / Size) | Notes |
|---|---|---|---|---|---|
| **Job A — Repository & Source Validation** | `ubuntu-24.04` | **PASS** | `5s` | — | `git fsck`, secret scan, tracked-binary check, YAML & lockfile validation |
| **Job B — Rust Static Validation** | `ubuntu-24.04` | **PASS** | `1m 43s` | — | Warm cache hit (`1m 43s` vs `13m 44s` cold); `fmt --check` + `clippy -D warnings` |
| **Job C — Rust Unit & Integration Tests** | `ubuntu-24.04` | **PASS** | `5m 16s` | `rust-tests-logs-47928652003` (`16108227709`, 14.7 KB) | All 5 crates (`api`, `core`, `gpu`, `media`, `ui`) passed with `ZENKAI_MPV_AO=null` |
| **Job D — Rust Security Audit** | `ubuntu-24.04` | **PASS** | `15s` | `rust-audit-logs-47928652003` (`16108602332`, 1.7 KB) | `taiki-e/install-action@cargo-audit` + `unsafe` inventory |
| **Job E — Updater Security & E2E Tests** | `ubuntu-24.04` | **PASS** | `6m 27s` | `updater-security-logs-47928652003` (`16109218228`, 3.5 KB) | Fail-closed trust guard, `updater_acceptance`, live HTTPS GUI rollback, `updater_e2e.sh` (35/35) |
| **Job F — Electron Regression Protection** | `ubuntu-24.04` | **FAIL** | `35s` | `electron-regression-logs-47928652003` (`16109720299`, 6.5 KB) | `verify-zero-mock.mjs`, `typecheck`, `lint` PASS; `vitest` failed on protected `upstream-parity-sync.test.ts:719` (`2026-W49` -> `W50`) |
| **Job G — Linux Native GUI Tests (Xvfb)** | `ubuntu-24.04` | **PASS** | `1m 48s` | `linux-gui-logs-47928652003` (`16108654347`, 2.6 KB) | `--version`, `--probe`, `--self-check`, SQLite `PRAGMA quick_check`, `xvfb-run -a cargo test -p zenkai-ui` |
| **Job H — Linux Packaging** | `ubuntu-24.04` | **PASS** | `4m 25s` | `linux-packaging-ci-47928652003` (`16109396306`, 34.7 MB) | `package_linux.sh` 24/24 (`.deb`, `.tar.gz`, `.AppImage`, `SHA256SUMS`) |
| **Job I — Windows Build & Acceptance** | `windows-latest` | **PASS** | `15m 32s` | `windows-acceptance-47928652003` (`16109542314`, 10.6 MB) | `libmpv-2.dll` + `ffmpeg`, all Rust workspace tests, `--version`, `--probe`, `.zip` + `SHA256SUMS` |
| **Job J — macOS Build & Acceptance** | `macos-latest` (`arm64`) | **PASS** | `4m 31s` | `macos-acceptance-macos-arm64-47928652003` (`16108684159`, 9.1 MB) | Warm cache hit (`4m 31s` vs `16m 25s` cold); all Rust tests, `--probe`, `.app` + `.tar.gz`, `codesign`/`notarytool` check |
| **Job J — macOS Intel** | `macos-13` | **BLOCKED** | — | — | GitHub `macos-13` runner pool retired/unavailable (queued indefinitely in `47908389517`) |
| **Job K — Final Acceptance Aggregator** | `ubuntu-24.04` | **FAIL** | `3s` | — | Accurately failed because `Job F` failed (proves failing test is never masked as PASS) |

---

## 3. Runner Resource & Cache Measurements
- **Ubuntu 24.04 Runner (`Job B` `147010848592`)**: `4` CPUs, `15 GiB` RAM; `rust/target` footprint with `CARGO_INCREMENTAL=0` = **`936 MB`** (down from 28.5 GB on unbounded local builds).
- **Cache Miss vs Cache Hit**:
  - `Job B` (`rust-static`): `13m 44s` (cold) -> `1m 43s` (warm)
  - `Job E` (`updater-security`): `12m 30s` (cold) -> `6m 27s` (warm)
  - `Job G` (`linux-gui`): `9m 28s` (cold) -> `1m 48s` (warm)
  - `Job J` (`macos-arm64`): `16m 25s` (cold) -> `4m 31s` (warm)

---

## 4. Unresolved External / Baseline Defects (Why Status Is CONDITIONAL PASS)
1. **Electron `upstream-parity-sync.test.ts:719` (`Job F`)**: Fails on `2026-W49` -> `2026-W50` calendar rollover in the protected Electron `v1.1.1` baseline. Intentionally not suppressed or modified (`0` diff preserved).
2. **`macos-13` Intel Runner Pool**: Retired/unavailable on GitHub Actions; `macos-intel` (`x86_64-apple-darwin`) is explicitly reported `BLOCKED`.
3. **Production Release Signing (`rust-release.yml`)**: Production Ed25519 key ceremony (`vars.ZENKAI_UPDATE_PUBLIC_KEY_B64`) and release publication remain gated on human maintainer authorization.
