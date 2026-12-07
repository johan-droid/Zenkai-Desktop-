# Phase 8.4 — Full Regression & Quality Gates

**Branch:** `feat/rust-poc` · **HEAD:** `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` · **Date:** 2026-12-07
**All gates were re-run after the last code modification** (trust-anchor guard, keyring, install lock, pref-key migration, warm-up telemetry, packaging script).

---

## 1. Gate results

| # | Gate | Command | Exit | Result |
|---|---|---|---|---|
| 1 | Formatting | `cargo fmt --all --check` (in `rust/`) | 0 | clean (auto-fix applied once for edit drift, then re-verified) |
| 2 | Lints | `cargo clippy --workspace --all-targets -- -D warnings` | 0 | clean |
| 3 | Unit + integration | `cargo test --workspace` | 0 | **61 passed, 0 failed** (was 50 in 8.3; +6 updater trust-chain/lock tests, +1 ui keyring test, +3 ui lib tests incl. fuzz regression pin, +1 media/gpu unchanged) |
| 4 | Release build | `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo build --release --workspace` | 0 | ok. (Without the env var, the strict trust-anchor guard intentionally fails the `zenkai-ui` release build — see updater report §2.) |
| 5 | Advisories | `cargo audit` | 0 | **0 vulnerabilities**; 12 unmaintained transitive warnings (unchanged set: `instant`, `paste`/RUSTSEC-2026-0002, `pin-utils`, `rustybuzz`, `ttf-parser` ×3, `zbus_names`, `zvariant` ×2) |
| 6 | Zero-mock gate | `pnpm release:check` | 0 | **GATE PASSED** — "Zero mock datasets, fake APIs, or bundled test fixtures detected." |
| 7 | Electron baseline | `pnpm test` | 1 | **293 passed, 1 failed (294)** — the identical pre-existing `upstream-parity-sync.test.ts > syncAscensionWithCloud` failure. **Not fixed, not hidden:** the suite is protected; `git diff ce68f2a -- src/ tests/` is empty (0 lines), so the failure cannot originate from this branch. Date-rollover dependence observed in 8.3 (3 → 1 failures across runs). |
| 8 | Electron integrity vs baseline | `git diff ce68f2a --stat -- src/ tests/` | 0 | **0 modified lines** |
| 9 | Linux package acceptance | `bash rust/scripts/package_linux.sh` | 0 | **23/23** — .deb metadata/install/launch/`--probe`/self-check/upgrade-data-preservation/clean-uninstall, tar.gz + checksums, real AppImage build + runtime test (`PHASE_8_4_RELEASE_PACKAGING.md`) |
| 10 | Updater E2E | `bash rust/scripts/updater_e2e.sh` | 0 | **35/35** — two real signed release builds + concurrency + invalid-signature scenarios (`PHASE_8_4_UPDATER_SECURITY.md` §3) |
| 11 | Data migration | `cargo test -p zenkai-core --test electron_chromium_migration` (+ full workspace) | 0 | 4/4 real-Chromium fixture; real-profile dry run exit 0 (`PHASE_8_4_DATA_MIGRATION.md` §3–4) |
| 12 | Media tracks | `cargo test -p zenkai-media` | 0 | 12/12 (6 lib incl. dynamic `track-list` discovery + 6 dynamic-track regression: multi audio/sub, external subs, missing metadata, silent video, track changes, restart, preference restoration) |
| 13 | GPU | `cargo test -p zenkai-gpu` | 0 | 3/3 |
| 14 | Playback matrix | `./rust/target/release/zenkai-ui --playback-matrix 300` (physical Wayland, RADV RENOIR) | 0 | 8 rows + 300 s soak with per-checkpoint temps/RSS (`PHASE_8_4_PERFORMANCE.md`, `PHASE_8_4_PLAYBACK_MATRIX.json`) |
| 15 | Novel fuzzing | `cargo +nightly fuzz run novel_parser -- -max_total_time=600` + 180 s crash-artifact validation | 0 | 53,982 execs / cov 987 / 0 crashes; original 8.3 crash artifact re-validated clean (independent subagent campaign) |
| 16 | Trust-anchor guard matrix | 4× `cargo check` variants | 0 / 101 | see `PHASE_8_4_UPDATER_SECURITY.md` §2 |

## 2. Electron baseline statement (per §9)

- No changes under protected Electron source/tests (gate 8: 0 lines).
- The known `upstream-parity-sync` date-rollover failure **remains and is reported as failing** — it is classified as `ACCEPTED_LIMITATION` (pre-existing, protected), not fixed.
- `pnpm release:check` passes independently.

## 3. Notes

- Test count deltas vs Phase 8.3 are all additive (new regression tests for this phase's changes); no existing test was weakened or deleted.
- Gate 3 covers zenkai-core sqlite_v5_migration (1/1) and updater_acceptance (2/2) integration suites as before.
- GUI E2E (`pnpm e2e`, Playwright Electron) targets the Electron app, whose baseline is untouched; the Rust app's GUI-level verification is covered by the physical-Wayland acceptance and bin-level state tests, as in Phase 8.3.
