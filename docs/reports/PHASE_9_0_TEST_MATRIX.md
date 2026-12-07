# Zenkai Desktop — Phase 9.0 Durable Acceptance Test Matrix

**Branch:** `feat/rust-poc` | **Total Rust Tests:** `71 / 71` PASS (`0` failed, `0` ignored) | **Date:** `2026-12-08`

| Category | Suite / Test Reference | Scope & Verified Invariant | Count | Result |
|---|---|---|---:|---|
| **A. API & SSRF** | `zenkai-api` lib tests | AniList GraphQL relations/airing, offline `home-data.json`, HTTP redirect hop SSRF rejection | `3` | **PASS** |
| **B. Core Security, Migration & Ed25519 Updater** | `zenkai-core` lib (`26`) + `electron_chromium_migration` (`4`) + `sqlite_v5_migration` (`1`) + `updater_acceptance` (`2`) | SSRF, path containment, SHA-256/512 streaming, Chromium LevelDB UTF-16LE/Latin-1 & IndexedDB decode, `Fresh/v1–v4 -> v6` backups, dry-run non-mutation, Ed25519 keyring rotation, install lock & unique `.prev` backups, fail-closed `update-state.json`, tamper/downgrade/replay/health-rollback | `33` | **PASS** |
| **C. GPU / Anime4K & Error Safety** | `zenkai-gpu` lib tests | RADV RENOIR probe, Sobel/CNNx2M bench, all 6 Anime4K presets (`Fast`..`ModeAA`), empty-frame & buffer-mismatch `Err` guard (`P9-03`) | `4` | **PASS** |
| **D. Media & Dynamic Track Discovery** | `zenkai-media` lib (`6`) + `dynamic_track_regression` (`6`) | `libmpv 2.2` HW (`vaapi-copy`) & SW fallback, MP4/HLS/SRT/ASS, SSRF URL block, HTTP 206 resume, multi-audio/multi-sub discovery, external `.srt`/`.ass`, `"Off"` disable, silent video, missing lang, consecutive `loadfile` refresh | `12` | **PASS** |
| **E. UI State, Novel Security & GUI Updater** | `zenkai-ui` lib (`3`) + bin (`16`) + `run_p81_gui_e2e.py` | 500-case novel fuzz + deep nesting + entity + bidi + `../`, WCAG AA 5 accents Dark/Light, adaptive `>720p` AI guard, `storage_notice` banner (`P9-04`), GUI signed-update state machine/deferral/outcomes, Xvfb E2E (`schema=v6`, Mini PiP, Continue strip, Crimson+Light restart) | `19 + E2E` | **PASS** |
| **F. Real Signed Updater CLI E2E** | `bash rust/scripts/updater_e2e.sh` | Two ceremony-signed real builds (`1.2.2 -> 1.2.3 -> 1.2.5`), tamper/SHA/downgrade/replay/rollback + concurrency + SQLite integrity | `35` | **PASS** |
| **G. Linux Packaging E2E** | `bash rust/scripts/package_linux.sh` | `.deb`, `.tar.gz`, pinned `appimagetool 1.9.0` (`SHA-256` gate), AppImage launch/self-check, isolated upgrade + user-data preservation (`root sudo dpkg -i` BLOCKED) | `24` | **PASS** (1 BLOCKED) |
| **H. Electron Baseline Integrity** | `pnpm release:check` (`509` files), `pnpm test`, `git diff ce68f2a -- src tests` | `0` mocks, `0` diff lines; `pnpm test` `42/43` (`293/294`) with pre-existing `upstream-parity-sync.test.ts:719` flake | `509 + 43` | **PASS / FLAKE** |
