# Zenkai Desktop — Architecture and Coverage Baseline (ZD-QA Stage 1)

**Date**: 2026-12-14  
**Scope**: ZD-QA Phase 1 (Skill Discovery) & Phase 2 (Repository Audit)  
**Status**: Initial evidence-based baseline (no application source modified)

---

## 1. Phase 1 — Skill Discovery

### 1.1 Environment Skills Discovered & Loaded
The following installed agent skills in `/home/ashutoshsahoo/.gemini/config/skills/` were inspected and loaded for Stage 1 and subsequent ZD-QA phases:

| Skill | Status | ZD-QA Responsibility |
|---|---|---|
| `codebase-explorer` | **Loaded** | Repository audit, entrypoint & boundary mapping |
| `browser-testing` | **Loaded** | Playwright real-UI, console, and E2E verification |
| `security-audit` | **Loaded** | Electron IPC, CSP, filesystem, SSRF, and supply-chain audit |
| `performance-debugging` | **Loaded** | Baseline profiling, memory/CPU/GPU endurance checks |
| `release-engineering` | **Loaded** | Packaging, updater integrity, rollback, and release gates |
| `opus-style-engineering` | Available | Rigorous verification & delivery discipline |
| `api-engineering` | Available | HTTP/IPC contract and resolver verification |
| `architecture-review` | Available | System boundary and dependency evaluation |
| `code-review` | Available | Regression and correctness review |
| `dependency-audit` | Available | Lockfile and vulnerability checks |
| `web-perf` | Available | Renderer loading and Core Web Vitals profiling |
| `workspace-safety` | Available | Pre-flight git and non-destructive execution checks |

> Note: Dedicated project-local `.agents/skills/`, `.claude/skills/`, and `.cursor/rules/` directories do **not** exist in this repository. External/third-party skills mentioned as examples (such as Vercel React Best Practices or Vercel Full-Story Verification) are not installed in this environment and are not claimed as loaded.

### 1.2 Repository-Local Instructions & Tooling Inspected
- `AGENTS.md`: Mandatory invariants (zero-mock production gate, honest hardware verification labels, Electron security flags, fail-safe WebGPU playback, no unauthorized commits/pushes/releases, never overwrite installed production AppImage).
- `.github/workflows/`: `ci.yml`, `qa-pr.yml`, `qa-main.yml`, `qa-nightly.yml`, `qa-release.yml`, `release.yml`, `rust-ci.yml`, `rust-release.yml`, `upstream-sync.yml`, `windows-acceptance.yml`.
- `qa/`: `FEATURE_INVENTORY.md`, `COMPONENT_INVENTORY.md`, `ACCEPTANCE_GATES.md`, `FINAL_AUDIT_REPORT.md`, `registry/{features,components,gates}.json`, `gates/*.md`.
- `scripts/`: `qa-doctor.mjs`, `validate-qa-registry.mjs`, `verify-zero-mock.mjs`, `verify-artifacts.mjs`, `qa-runner.mjs`, `windows-ota-acceptance.mjs`, `t3-*-t11-check.mjs`.

---

## 2. Phase 2 — Architecture Overview

Zenkai Desktop currently contains **two desktop shell implementations** sharing the React 19 + TypeScript renderer (`src/renderer/`) and backend/streaming logic:

1. **Electron Shell (`src/main/`, `src/preload/`, `src/shared/`, `server/`)**:
   - **Main Process (`src/main/`)**: Entrypoint `index.ts` configuring GPU switches (`gpu.ts`), single-instance & `zenkai://` deep-link protocol (`protocol.ts`), security lockdown (`security.ts`), window lifecycle (`window.ts`), tray & menu (`tray.ts`, `menu.ts`), notifications (`notify.ts`), power monitor (`power.ts`), playback tracking (`playback.ts`), Discord RPC (`discord-rpc.ts`), downloads/HLS (`downloads/`), OTA updater (`updater.ts`, `renderer-updater.ts`), and typed IPC handlers (`ipc/`).
   - **Preload & Contracts (`src/preload/index.ts`, `src/shared/`)**: `contextIsolation` bridge exposing `window.zenkai` backed by Zod schemas (`settings.schema.ts`) and `ipc-contract.ts`.
   - **Renderer (`src/renderer/`)**: React 19 + TypeScript + Tailwind CSS v4 + Vite (`electron.vite.config.ts`) with 39 page components in `src/renderer/src/pages/`.
   - **Standalone Streaming & Security Modules (`server/`)**: Provider resolvers (`handler.js`, `moviebox.js`, `novel.js`, `acdn.js`, `flixcloud.js`, `direct-stream.js`, `mangadex.js`, `tmdb.js`, etc.), SSRF defense (`ssrf.js`), and Shield (`shield.js`).
   - **Microservice (`services/update-control/`)**: Isolated workspace package for update rollout control and webhooks.

2. **Rust + Wry/Tao/WebKitGTK Native Shell (`rust/crates/`)**:
   - `zenkai-core`: SQLite v5 persistence, Chromium/Electron userdata migration, OS keyring, single-instance socket, Linux tray, XDG portal, Discord RPC, Ed25519-signed OTA updater & rollback.
   - `zenkai-api`: Rust-native anime, manga, novel, movie/TMDB, social, and Stremio extension clients, plus SSRF-hardened redirect/asset proxy.
   - `zenkai-media`: `libmpv` playback engine, dynamic audio/subtitle track switching, resumable HTTP & HLS VOD downloader.
   - `zenkai-gpu`: `wgpu` + Anime4K shader pipeline (`LiveGpuUpscaler`).
   - `zenkai-ui`: Wry + Tao + WebKitGTK desktop shell (`webview.rs`, `bridge.rs`, `main.rs`) hosting the built React frontend (`out/renderer/`) over `zenkai-app://localhost/` with a typed `window.zenkai` IPC compatibility bridge.

---

## 3. Feature Inventory & Existing Test Infrastructure

### 3.1 Registry & Documentation Inventory
- `qa/registry/features.json`: **37** registered features.
- `qa/registry/components.json`: **58** registered interactive components.
- `qa/registry/gates.json`: **20** acceptance gates.
- `qa/FEATURE_INVENTORY.md`: **38** feature rows documented.

### 3.2 Existing Test Suites
- **Vitest Unit & Subsystem Tests (`tests/unit/` — 42 files; `services/update-control/tests/`)**:
  - Covers IPC validation, SSRF/Shield security, settings schema, GPU switch synthesis, HLS parsing, subtitles, updater logic, and upstream parity checks.
  - **20 of 42** files in `tests/unit/` use `vi.mock` / `vi.fn` / mock stubs.
- **Playwright E2E Tests (`tests/e2e/` — 14 spec files + `fixtures/screen-detector.ts`)**:
  - Real Electron launch specs (`_electron.launch` in `app.spec.ts`, `shell.spec.ts`, `ota-updater-lifecycle.spec.ts`, `qa-workflows.spec.ts`, etc.) and hardware/media specs (`webgpu-hardware.spec.ts`, `webgpu-benchmark.spec.ts`, `decoder-benchmark.spec.ts`, `sustained-playback.spec.ts`, `device-loss-recovery.spec.ts`).
  - Local MP4 fixtures present in `tests/e2e/fixtures/`: `tiny.mp4`, `test-720p.mp4`, `test-1080p.mp4`, `test-1440p.mp4`, `test-4k.mp4`.
- **Rust Workspace Tests (`rust/crates/*`)**:
  - Unit tests across all 5 crates (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`) plus integration suites: `provider_acceptance.rs`, `security_regression.rs`, `electron_chromium_migration.rs`, `sqlite_v5_migration.rs`, `updater_acceptance.rs`, `dynamic_track_regression.rs`, and `stremio_remote_e2e.rs`.
- **QA & Packaging Automation (`scripts/`, `rust/scripts/`)**:
  - `scripts/verify-zero-mock.mjs`, `scripts/qa-doctor.mjs`, `scripts/validate-qa-registry.mjs`, `scripts/verify-artifacts.mjs`, `scripts/qa-runner.mjs`, `rust/scripts/package_linux.sh`.

---

## 4. Direct Baseline Verification (Observed Today)

Checks executed directly against the workspace on **2026-12-14**:

| Check | Command | Observed Result | Notes |
|---|---|---|---|
| Zero-Mock Gate | `node scripts/verify-zero-mock.mjs` | **PASS** | Inspected 311 production source & build files |
| QA Doctor | `node scripts/qa-doctor.mjs` | **PASS (with 3 WARNs)** | Node `v24.22.1`, pnpm `12.29.0`, Git `2.43.0`, `agent-browser 0.45.0`, `Xvfb`, `vainfo`, Vulkan ICD present; warns `out/main` missing, `release-test/linux-unpacked` missing, `0 screenshots` in `qa/screenshots/` |
| QA Registry Validator | `node scripts/validate-qa-registry.mjs` | **FAIL (20 errors)** | `37/37` features, `58/58` components, `20/20` gates parsed, but 20 referenced `qa/screenshots/*.png` files do not exist on disk |
| Node/Electron Workspace State | `ls node_modules out` | **NOT INSTALLED / NOT BUILT** | `node_modules/` and `out/` (`out/main`, `out/preload`, `out/renderer`) do not exist on disk; `pnpm` via Corepack prompts interactively to download `pnpm-12.29.0.tgz` |
| Rust Dist Artifacts | `ls rust/target/dist` | **NOT PRESENT** | `rust/target/dist/` does not currently exist on disk |

---

## 5. Hardware & Platform Dependencies

- **Linux Host Baseline**: Pop!_OS / Ubuntu-class Linux x86_64 with `Xvfb`, `vainfo` (VA-API), Vulkan ICD, and `libmpv2` / WebKitGTK.
- **Electron E2E**: Requires `pnpm install --frozen-lockfile`, `pnpm build`, `xvfb-run -a`, and `ELECTRON_RUN_AS_NODE` unset.
- **Rust Native (`zenkai-ui` / `zenkai-media` / `zenkai-gpu`)**: Requires `libmpv2`, WebKitGTK, Vulkan/WGPU adapter, and `ZENKAI_UPDATE_PUBLIC_KEY_B64` (or `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` for dev builds).
- **Windows & macOS**: Configured in `electron-builder.yml` and `.github/workflows/{windows-acceptance.yml,release.yml,rust-release.yml}`, but cannot execute natively on this Linux host.

---

## 6. Known Limitations & Baseline Answers

### Q1. What functionality actually works today?
- **Verified on disk without build**: `scripts/verify-zero-mock.mjs` passes (311 files); `scripts/qa-doctor.mjs` confirms system toolchain (`node`, `git`, `Xvfb`, `vainfo`, Vulkan ICD, `agent-browser`).
- **Rust backend & native crates** (verified in prior workspace runs, source intact): `zenkai-core` (SQLite v5, migrations, Ed25519 updater/rollback, SSRF/path containment), `zenkai-api` (provider parsers, Stremio, TMDB), `zenkai-media` (`libmpv` playback, dynamic tracks, resumable HTTP/HLS downloader), `zenkai-gpu` (`wgpu` + Anime4K shaders), and `zenkai-ui` (Wry bridge/novel parser).
- **Electron source & test definitions**: Main process, preload bridge, React 19 renderer (39 pages), 42 Vitest suites, and 14 Playwright E2E specs are present in source, **but cannot currently run until `node_modules/` is installed and `out/` is built**.

### Q2. What functionality is only mocked or superficially tested?
- **Electron Unit Tests**: 20 of 42 Vitest files in `tests/unit/` use `vi.mock`/`vi.fn` stubs (e.g., mocked Electron `app`/`BrowserWindow`/network calls) rather than real IPC or live runtime execution.
- **QA Registry Evidence Drift**: `qa/FINAL_AUDIT_REPORT.md` and `qa/registry/{features,gates}.json` reference 19 screenshots in `qa/screenshots/` that are **missing** on disk, causing `validate-qa-registry.mjs` to fail with 20 errors.
- **Community & Watch Party (`GATE-COMM`)**: Marked `STRUCTURAL ONLY` in `qa/FINAL_AUDIT_REPORT.md` (no multi-peer live WebRTC/Supabase Realtime verification).
- **External Providers Behind Anti-Bot / Missing Secrets**:
  - `novelfire.net` cover assets return `HTTP/2 403` (`cf-mitigated: challenge`).
  - Authenticated TMDB / MovieBox paths depend on user-supplied credentials / authorized access.
- **Wry WebView Runtime Coverage**: Playwright E2E tests (`tests/e2e/`) target Electron (`_electron.launch`), not the Wry/WebKitGTK `zenkai-ui` desktop binary; `zenkai-ui` currently has unit/bridge tests and packaging smoke checks (`--version`, `--probe`, `--self-check`), not full Playwright/WebDriver UI automation.

### Q3. What functionality has never been tested on real hardware?
- **Non-AMD GPUs**: NVIDIA (D3D11/Vulkan/NVDEC), Intel (VA-API/QuickSync), and Apple Silicon (Metal/VideoToolbox) have **never** been physically verified here (only structural flag/unit tests exist).
- **Windows & macOS Desktop Targets**: Windows NSIS/portable installers, Windows WebView2, Windows OTA update lifecycle, and macOS DMG/WKWebView have **never** been executed on real Windows/macOS hardware in this environment.
- **Long-Duration Endurance & Memory-Leak Profiling**: 30-minute, 2-hour, and 6-hour continuous playback, repeated open/close leak detection, and GPU device-loss recovery under sustained load have not been benchmarked against calibrated hardware baselines on this host.
- **Physical Peripheral / Service Integrations**: Live Discord Desktop RPC client handshakes (when Discord is running/reconnecting) and real OS keyring / tray interactions across desktop environments (GNOME/KDE/COSMIC) lack automated real-desktop E2E coverage.
