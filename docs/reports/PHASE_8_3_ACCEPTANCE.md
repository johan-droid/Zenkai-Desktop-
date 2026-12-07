# Phase 8.3 — Final Acceptance Report

**Branch:** `feat/rust-poc` · **Protected Electron baseline:** `main` `v1.1.1` @ `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` — **0 modified lines in `src/` or `tests/`** (`git diff ce68f2a -- src/ tests/` = empty).
**Date:** 2026-12-07 · **Status:** Acceptance complete. **Nothing published; no commits, tags, or releases performed.**

Sub-reports:
- [`PHASE_8_3_DATA_MIGRATION.md`](PHASE_8_3_DATA_MIGRATION.md) (Task 1)
- [`PHASE_8_3_UPDATER_SECURITY.md`](PHASE_8_3_UPDATER_SECURITY.md) (Task 2)
- [`PHASE_8_3_PERFORMANCE.md`](PHASE_8_3_PERFORMANCE.md) (Task 3, artifact: `PHASE_8_3_PLAYBACK_MATRIX.json`)
- [`PHASE_8_3_FUZZING.md`](PHASE_8_3_FUZZING.md) (Task 4)
- Consolidated register: [`CONSOLIDATED_REMEDIATION_REGISTER.md`](CONSOLIDATED_REMEDIATION_REGISTER.md) (updated with Phase 8.3 dispositions)

---

## 1. Task outcomes summary

| Task | Outcome |
|---|---|
| 1. Electron data migration | **Complete.** Local Storage (8 `zk:*` key families), Zenkai IndexedDB (`offline_chapters`), and `settings.json` (incl. `installationId`, `updateServerUrl`) migrate with dry-run, verified backup, duplicate/malformed/unsupported reporting, idempotency, exact counts, post-import `quick_check`. Root cause of the 8.2 "unsupported" gap = 3 ValueSerializer decoder bugs (fixed). |
| 2. Secure updater | **Complete for the Rust app.** Real Ed25519 key embedded (placeholder fabrication removed, dev private key destroyed); `--apply-update` CLI enforces signature → platform/arch → sha256 → health-check → rollback → anti-replay persistence; 25/25 E2E checks on two real release builds; ceremony + rotation documented. Electron GUI button still GitHub/unsigned (limitation). |
| 3. Anime4K performance | **Clarified with a real physical run.** 1080p→4K CNNx2M = **12.79 FPS, 128 drops** — Phase 8.2's 22.92 FPS not reproducible; adaptive bypass justified and honestly labeled. Known-good 720p→1440p CNNx2M preserved: **29.65 FPS soak, 0 drops**. Manual override warns via label + persistent perf note (unit-tested). |
| 4. Novel fuzzing | **Real libFuzzer+ASan target created.** Found and fixed 1 real crash (`&lt;` decode reintroduced raw `<`); regression input in corpus. 180 s / 17,207 execs / 0 crashes post-fix; cov 977 edges. Exhaustiveness explicitly not claimed. |
| 5. Dynamic media tracks | **Verified.** 12 zenkai-media tests incl. `dynamic_track_regression` (6): multi audio/sub tracks, external subs, missing language metadata, silent video, track-list changes, playback restart, preference restoration from runtime `track-list` — not fixed choices. |
| 6. Physical Linux acceptance | **Done on physical COSMIC Wayland** (cosmic-comp 2716, `wayland-1`): launch clean (no panic, Wayland EGL + RADV), SQLite created + `quick_check` ok, window geometry persisted and restored across restart, playback pipeline verified. Manual-only items (focus steal, fullscreen visuals, PiP positioning, key feel) documented — Wayland blocks synthetic input; state machine covered by 9/9 zenkai-ui bin tests. Xvfb results kept separate. |
| 7. Final regression | See §2. |

## 2. Final regression battery (all re-run after the last code modification)

| Gate | Command | Result | Exit code |
|---|---|---|---|
| Formatting | `cargo fmt --all --check` | clean | 0 |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | clean | 0 |
| Unit/integration | `cargo test --workspace` | **50 passed, 0 failed** (10 binaries: api 3, core 14+4+1+2, gpu 3, media 6+6, ui 2+9) | 0 |
| Release build | `cargo build --release --workspace` | ok | 0 |
| Advisories | `cargo audit` | **0 vulnerabilities**; 12 unmaintained warnings (transitive: `instant`, `paste` w/ RUSTSEC-2026-0002, `pin-utils`, `rustybuzz`, `ttf-parser` ×3, `zbus_names`, `zvariant` ×2) | 0 |
| Zero-mock gate | `pnpm release:check` | GATE PASSED (509 files) | 0 |
| Electron baseline | `pnpm test` (untouched) | **293 passed, 1 failed** — pre-existing `upstream-parity-sync.test.ts > syncAscensionWithCloud` (date-rollover flake; one run showed 3 flaky failures, a repeat showed 1; suite untouched by this branch). `release:check` passed. | 1 (documented pre-existing) |
| Linux install/upgrade | Electron `dist:linux` **not rebuilt**: `src/`/`tests/` identical to the baseline whose packaging was already accepted (`.deb`/`.tar.gz` P7.1; AppImage blocked by `appimagetool`). The **Rust app** install/upgrade is E2E-verified by `updater_e2e.sh` (two real release builds, upgrade + rollback + restart). | n/a (documented) | — |
| Data migration tests | `cargo test -p zenkai-core` | 14 + 4 + 1 pass | 0 |
| Updater E2E | `bash rust/scripts/updater_e2e.sh` | 25/25 PASS | 0 |
| Playback reference | `./rust/target/release/zenkai-ui --playback-matrix 10` | see performance report | 0 |
| Dynamic track tests | `cargo test -p zenkai-media` | 12 pass | 0 |
| Novel fuzzing | `cargo +nightly fuzz run novel_parser -- -max_total_time=180` | 0 crashes post-fix | 0 |
| Physical desktop | release binary on COSMIC Wayland | see §1 Task 6 | 0 |

## 3. Consolidated findings register (Phase 8.3 additions — full detail in the updated register)

| ID | Sev | Finding | Status |
|---|---|---|---|
| R-04 | High | Local Storage/IndexedDB/JSON unsupported → decoder bugs fixed, full migration path delivered | **VERIFIED_FIXED** |
| R-07 | High | Updater unsigned/unwired; fabricated embedded key | **VERIFIED_FIXED** (CLI flow; GUI wiring open) |
| R-05 | High | Fixed track choices | **VERIFIED_FIXED** |
| R-01 | High | 1080p→4K AI unviable on iGPU; adaptive bypass; manual override warning | **VERIFIED_FIXED / ACCEPTED_LIMITATION** |
| R-03 | High | Novel parser fuzzing | **VERIFIED_FIXED** (1 crash found & fixed) |
| R-06 | Med | Physical Wayland input automation | **ACCEPTED_LIMITATION** (documented manual procedure) |
| R-10 | Med | Electron baseline test flake | **ACCEPTED_LIMITATION** (pre-existing, untouched) |
| R-08/R-09/R-11 | — | Packaging AppImage, Windows/macOS CI, a11y sweep | unchanged (BLOCKED / REQUIRES_RETEST) |
| N-1 | **Critical (new)** | Fabricated embedded updater public key | **VERIFIED_FIXED** |
| N-2 | High (new) | 22.92 FPS 1080p→4K claim not reproducible | **DOCUMENTED** (real: 12.79 FPS) |

## 4. FINAL RELEASE DECISIONS

| Target | Decision | Rationale |
|---|---|---|
| **Linux development preview** | **GO** | Full regression battery green (50 Rust tests, zero-mock gate, updater E2E 25/25, fuzz clean post-fix, physical launch/playback/persistence verified). Known limitations documented and non-blocking for dev use. |
| **Linux public preview** | **CONDITIONAL GO** | Conditions: (1) execute the offline signing-key ceremony and ship a build with the ceremony key (not the dev-fallback key); (2) publish `.deb`/`.tar.gz` from an authorized release run (AppImage still blocked by `appimagetool`); (3) include the manual-check sheet from the physical acceptance for first-run feedback. Data-migration dry-run recommended on a copy of any real profile before public exposure. |
| **Linux production** | **NO-GO** | GUI updater not wired to the signed flow (CLI-only); no production signing key exists; AppImage channel blocked; Windows/macOS CI unexecuted so no cross-platform parity evidence; a11y sweep (R-11) outstanding. |
| **Windows** | **BLOCKED** | `rust-poc.yml` unpushed/unexecuted; no local MinGW toolchain; zero Windows runtime evidence exists. |
| **macOS** | **BLOCKED** | Same CI blocker; no macOS SDK or any arm64/x64 runtime evidence. |
| **Full Electron replacement** | **NO-GO** | Rust app has feature parity gaps still delegated to Electron fallback (watch party, calls, embed pages, browser OAuth per R-10), and the Electron baseline must remain canonical until the signed in-app updater ships and physical acceptance covers compositor-interaction items automatically. Electron `v1.1.1` remains the production desktop app. |

**Nothing has been published.** Per instructions this phase stops at final acceptance and waits for explicit authorization before any commit, push, tag, release, or publishing action.
