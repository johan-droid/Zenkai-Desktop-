# Desktop Baseline — Zenkai v1.3.1 Integration Branch

**Integration branch**: `integration/web-upstream-202612`
**Created from**: `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c` (HEAD, tag `v1.3.0`, `origin/main`, `maintenance/v1.3.1`)
**Upstream web repository**: `nyyrox2/Zenkai` at `https://github.com/nyyrox2/Zenkai`
**Upstream web HEAD**: `ddd772682061a7ff6a618b185a25f22ca9b294dd` (branch `main`, tagless)
**Upstream web previously inspected snapshot**: `9d3bd2330f75367ffa288b5e96f9061b3d8b2202` (version `1.0.6`) — historical reference only

## Production Baseline

- **Production release**: v1.3.0 (`fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`)
- **Installed production AppImage**: `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage` — must not be overwritten, uninstalled, replaced, or modified during development or testing.
- **Protected**: Do not commit, push to `main`, create git tags, or trigger GitHub releases without explicit user approval.

## Git State

| Item | Value |
|---|---|
| Current branch | `integration/web-upstream-202612` (newly created) |
| HEAD commit | `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c` |
| Tracked branches | `maintenance/v1.3.1` (upstream `origin/main`) |
| Untracked files | `docs/releases/MACOS_RELEASE_READINESS.md`, `docs/releases/V1.3.1_FINAL_QUALIFICATION.md` |
| Modified files (working tree) | 23 files across docs/, rust/, src/, tests/ |
| Staged changes | None |
| Git remotes | `origin` → `https://github.com/johan-droid/Zenkai-Desktop-.git` |

## Desktop Workspace Structure

```
src/main/              — Electron main process: lifecycle, window, tray, GPU switches, HLS proxy, downloads
src/preload/           — Context isolation bridge exposing window.zenkai (9 namespaces)
src/renderer/          — React 19 web app: 36 pages, components, lib, shaders
src/shared/            — Cross-process types, Zod schemas, IPC contracts
server/                — Standalone streaming resolvers, SSRF defense, provider adapters
services/update-control/ — Update control backend microservice
tests/unit/            — 37 Vitest test suites (236 tests)
tests/e2e/             — Playwright Electron test suites & screen detectors
qa/                    — Registries, gates, reports, screenshots, historical audits
docs/                  — Modular documentation portal
```

### Key Subsystems

| Subsystem | Location | Notes |
|---|---|---|
| **Rust core** | `rust/crates/zenkai-core/` | Core logic, updater, configuration |
| **Rust GPU** | `rust/crates/zenkai-gpu/` | GPU processing shaders and pipelines |
| **Rust media** | `rust/crates/zenkai-media/` | Media pipeline, libmpv integration, hardware decoding |
| **Rust UI** | `rust/crates/zenkai-ui/` | Bridge between Rust and React, webview management |
| **Renderer** | `src/renderer/` | React components, pages, UI logic |
| **IPC contract** | `src/shared/ipc-contract.ts` | Typed bridge between main and renderer |
| **Updater** | `rust/crates/zenkai-core/src/updater.rs` | Sparkle-style auto-update |
| **GPU processing** | `rust/crates/zenkai-gpu/src/lib.rs` | Video processing shaders |
| **Native player** | `src/renderer/src/lib/nativePlayer.ts`, `rust/crates/zenkai-media/` | libmpv-based playback with hardware decoding |
| **HLS proxy** | `src/main/` and `src/renderer/src/lib/nativePlayer.ts` | Secure relay for HLS manifests and media resources |

## Baseline Test Results

- **Typecheck**: Run `pnpm typecheck` — status to be recorded after phase implementation
- **Lint**: Run `pnpm lint` — status to be recorded after phase implementation
- **Unit tests**: Run `pnpm test` — 37 test suites, 236 tests — status to be recorded
- **E2E tests**: Run `pnpm qa:electron` — 20 Playwright tests — status to be recorded
- **QA registry**: Run `pnpm qa:registry` — traceability validation — status to be recorded

## Integration Branch Purpose

This branch (`integration/web-upstream-202612`) is the safe development target for all Zenkai Web upstream integration work. All changes MUST be made on this branch or its sub-branches. No changes should be committed to `main` or `master` without completing the full integration qualification process and obtaining a GO verdict.

## Rollback Checkpoint

The integration branch was created from `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`. If any phase introduces a regression that cannot be surgically fixed, revert changes to this commit and the application returns to its last known-good state (v1.3.0 production release).

---
*Document generated as part of Phase 0 — Repository Baseline and Preservation*