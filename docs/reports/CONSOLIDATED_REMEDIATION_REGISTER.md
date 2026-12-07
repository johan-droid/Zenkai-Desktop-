# Zenkai Desktop — Consolidated Remediation Register (Phases 1–8.1 Baseline -> 8.2 -> 8.3 -> 8.4)

**Branch:** `feat/rust-poc` | **Protected Electron Baseline:** `main` (`v1.1.1`, `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1`, `0` modified lines in `src/` or `tests/`)
**Date:** `2026-12-07` (updated with Phase 8.4 dispositions; see `PHASE_8_4_ACCEPTANCE.md` + `PHASE_8_4_DEFECT_REGISTER.md`)

Status vocabulary: `VERIFIED_FIXED` | `REQUIRES_RETEST` | `OPEN` | `REGRESSED` | `BLOCKED` | `ACCEPTED_LIMITATION`.

Every Phase 8.3 disposition below carries: severity, root cause, implementation status, test command, exit code, evidence, and remaining limitation (full detail in the referenced Phase 8.3 reports).

| ID | Sev | Area / Subsystem | Finding / Defect | Status (Entering 8.2) | Phase 8.2 Disposition / Target | Phase 8.3 Disposition |
|---|---|---|---|---|---|---|
| **R-01** | High | `zenkai-gpu` / `zenkai-ui` (`Anime4K`) | `1080p→4K CNNx2M` unviable on AMD RADV RENOIR iGPU. | **OPEN** | Rem A / WS-6: adaptive fallback. | **VERIFIED_FIXED + DOCUMENTED** — physical run: manual override **12.79 FPS / 128 drops** (8.2's 22.92 FPS not reproducible; root cause: shader+readback ≈66 ms > 41.7 ms 24-fps budget); adaptive bypass labeled `NOT AI-upscaled`; manual override warns (label + `player_perf_note`, unit-tested); known-good 720p→1440p CNNx2M preserved (29.65 FPS soak, 0 drops). Cmd: `./rust/target/release/zenkai-ui --playback-matrix 10` (exit 0). Evidence: `PHASE_8_3_PERFORMANCE.md`, `PHASE_8_3_PLAYBACK_MATRIX.json`. Limitation: no per-row GPU-temp telemetry. |
| **R-02** | Med | `zenkai-ui` / `zenkai-gpu` (Endurance) | 720p→1440p CNNx2M soak telemetry. | **REQUIRES_RETEST** | Rem B. | **VERIFIED_FIXED** — re-run on physical Wayland: 29.65 FPS, 1% low 24.58, **0 drops**, RSS 317 MB (stable). Cmd: `--playback-matrix 10`. Evidence: playback matrix JSON. Limitation: none observed. |
| **R-03** | High | `zenkai-ui` (`novel.rs`) | Parser needed real fuzzing. | **REQUIRES_RETEST** | Rem C / WS-3. | **VERIFIED_FIXED** — real libFuzzer+ASan target `rust/fuzz/novel_parser`; **1 real crash found & fixed** (`&lt;` decode reintroduced raw `<` after tag strip; root cause: single-pass decode ordering). 180 s / 17,207 execs / 0 crashes post-fix; cov 977 edges, corpus 533 incl. regression input. Cmd: `cd rust/fuzz && cargo +nightly fuzz run novel_parser -- -max_total_time=180` (exit 0). Evidence: `PHASE_8_3_FUZZING.md`, `corpus/novel_parser/regression_fuzz_crash_001.bin`. Limitation: fixed-time campaign ≠ exhaustive security. |
| **R-04** | High | `zenkai-core` (`migration.rs`, `chromium.rs`, `storage.rs`) | Electron localStorage/IndexedDB/JSON not fully migrated. | **OPEN** | Rem D / WS-1. | **VERIFIED_FIXED** — root cause: 3 V8 ValueSerializer decoder bugs (kEndDenseJSArray double varint; kTwoByteString byte-length; missing diagnostics) + LevelDB CRC rotate_left(15). Full path: dry-run, verified backup (`quick_check`), duplicate/malformed/unsupported reporting, idempotent, exact counts, post-import integrity. settings.json (`installationId`, `updateServerUrl`) now imported. Cmd: `cargo test --workspace` → 50/50 (exit 0); electron_chromium_migration 4/4. Evidence: `PHASE_8_3_DATA_MIGRATION.md`. Limitation: exotic future ValueSerializer tags surface as reported malformed records. |
| **R-05** | High | `zenkai-media` (`mpv.rs`) & `zenkai-ui` | Fixed audio/sub track choices. | **OPEN** | Rem E / WS-2. | **VERIFIED_FIXED** — runtime `track-list` discovery; `dynamic_track_regression` (6 tests) covers multi audio/sub, external subs, missing lang metadata, silent video, track changes, restart, preference restoration. Cmd: `cargo test -p zenkai-media` (12 pass, exit 0). Evidence: test output. Limitation: none. |
| **R-06** | Med | Physical COSMIC Wayland | Synthetic input blocked by compositor. | **BLOCKED / REQUIRES_RETEST** | Rem F / WS-4. | **ACCEPTED_LIMITATION** — physical COSMIC Wayland (cosmic-comp 2716) acceptance run: clean launch (Wayland EGL + RADV), SQLite + `quick_check` ok, window-geometry persistence across restart verified at data level, playback pipeline verified. Manual-only items (focus steal, fullscreen visuals, PiP positioning, key feel) documented; state machine covered by 9/9 zenkai-ui bin tests. Xvfb kept separate. Evidence: `PHASE_8_3_ACCEPTANCE.md` §1. Limitation: Wayland security forbids automated cross-client input. |
| **R-07** | High | `zenkai-core` (`updater.rs`) | No detached Ed25519 signing; **embedded public key was a fabricated placeholder (Critical, new ID N-1)**. | **OPEN** | Rem G / WS-5. | **VERIFIED_FIXED** — real generated key embedded (dev private key destroyed); `--apply-update` CLI enforces signature→platform/arch→sha256→health-check→rollback→anti-replay; E2E on two real release builds: **25/25 PASS** (tamper/sha/downgrade/replay reject, upgrade, restart survival, rollback, data intact). Ceremony + rotation documented. Cmd: `bash rust/scripts/updater_e2e.sh` (exit 0); `cargo test -p zenkai-core --test updater_acceptance` (2 pass). Evidence: `PHASE_8_3_UPDATER_SECURITY.md`. Limitation: Electron GUI button still GitHub/unsigned; production ceremony key not yet generated. |
| **R-08** | Med | Linux Packaging | AppImage blocked; install/upgrade re-check. | **REQUIRES_RETEST / BLOCKED** | Rem H. | **REQUIRES_RETEST** — Electron `dist:linux` not rebuilt this phase (`src/`/`tests/` byte-identical to baseline whose `.deb`/`.tar.gz` packaging was accepted in P7.1; AppImage still blocked by missing `appimagetool`). Rust-app install/upgrade E2E-verified via `updater_e2e.sh` (upgrade + rollback + restart + data integrity). Limitation: no new Electron package artifact this phase. |
| **R-09** | High | Windows x64 & macOS | CI unpushed; no local toolchains. | **BLOCKED** | Rem I. | **BLOCKED** (unchanged) — release decision: BLOCKED for both targets. |
| **R-10** | Med | Electron v1.1.1 Baseline & Parity | `pnpm test` flake; parity delegation. | **ACCEPTED_LIMITATION / REQUIRES_RETEST** | Rem J. | **ACCEPTED_LIMITATION** — re-run independently: 293 passed / 1 failed (`upstream-parity-sync.test.ts > syncAscensionWithCloud`, date-rollover flake; observed 3→1 across runs, suite untouched: `git diff ce68f2a -- tests/ src/` empty). `pnpm release:check` GATE PASSED (exit 0). Limitation: pre-existing flake + delegated pages remain. |
| **R-11** | Med | Accessibility & UI Regression | Disabled/focus/empty/error/small-window states. | **REQUIRES_RETEST** | Rem K. | **REQUIRES_RETEST** (unchanged this phase; perf-override warning label added and unit-tested). |
| **R-12** | High | Security & Core Fixes (P7–P8.1) | rusqlite advisory, SSRF, hardening set. | **VERIFIED_FIXED** (Retest) | Rem L. | **VERIFIED_FIXED** — final gate re-confirmed: `cargo test --workspace` 50/50, `cargo audit` **0 vulnerabilities** (12 unmaintained transitive warnings: `instant`, `paste`/RUSTSEC-2026-0002, `pin-utils`, `rustybuzz`, `ttf-parser` ×3, `zbus_names`, `zvariant` ×2 — exit 0, documented). |
| **N-1** | **Critical** (8.3) | `zenkai-core` (`updater.rs`) | Fabricated `EMBEDDED_UPDATE_PUBLIC_KEY_B64` placeholder presented as real key. | — | — | **VERIFIED_FIXED** — replaced with real generated Ed25519 key (`YIo9ZMIlvqw3XRU0gcPVUSaxEv+FfmO/bhllUHljSYc=`); dev private key destroyed, never stored; production ceremony key via `ZENKAI_UPDATE_PUBLIC_KEY_B64`; binary `strings` shows public key only. Cmd: E2E above. Evidence: `PHASE_8_3_UPDATER_SECURITY.md` §1. Limitation: production key ceremony still to be executed by release owner. |
| **N-2** | High (8.3) | Phase 8.2 report accuracy | 22.92 FPS 1080p→4K claim not reproducible. | — | — | **DOCUMENTED** — real measured value 12.79 FPS / 78.13 ms / 128 drops on physical Wayland; adaptive bypass justified; report corrected. Cmd: `--playback-matrix 10` (exit 0). Evidence: `PHASE_8_3_PERFORMANCE.md`. Limitation: none (claim withdrawn). |

## Final release decisions (Phase 8.3)

Linux development preview **GO** · Linux public preview **CONDITIONAL GO** · Linux production **NO-GO** · Windows **BLOCKED** · macOS **BLOCKED** · Full Electron replacement **NO-GO** — rationale in `PHASE_8_3_ACCEPTANCE.md` §4. Nothing published.

---

# Phase 8.4 dispositions (2026-12-07)

Full per-defect detail (root cause, code change, regression test, evidence, remaining risk) in `PHASE_8_4_DEFECT_REGISTER.md` (D-01…D-15). Summary deltas:

| Prior ID | 8.3 status | Phase 8.4 disposition | Evidence |
|---|---|---|---|
| R-01 (Anime4K 4K perf) | VERIFIED_FIXED/DOCUMENTED | **Re-verified on idle machine with warm-up-excluded telemetry + 300 s soak.** 1080p→4K CNNx2M steady state = 22.83 FPS (borderline, still below realtime budget; 8.2's withdrawn 22.92 explained: warm-up included in 8.3's 12.79, excluded now). Known-good 720p→1440p: 30.13 FPS soak, RSS flat, GPU ≤73 °C. | `PHASE_8_4_PERFORMANCE.md`, `PHASE_8_4_PLAYBACK_MATRIX.json` |
| R-03 (novel fuzz) | VERIFIED_FIXED | **Independently re-validated**: 600 s / 53,982 execs / cov 987 / 0 crashes; original crash artifact clean after hardening; regression test pinned. | `PHASE_8_4_REGRESSION.md` gate 15 |
| R-04 (migration) | VERIFIED_FIXED | **Completed**: 9 UI/player pref keys migrate (`electron_pref:*`); real-profile dry run (5 downloads, settings, identifier; 4 unsupported keys = caches, explicitly reported); fixture-generator bug fixed. | `PHASE_8_4_DATA_MIGRATION.md` |
| R-05 (media tracks) | VERIFIED_FIXED | Re-confirmed: 12/12 zenkai-media tests. | gate 12 |
| R-06 (Wayland input) | ACCEPTED_LIMITATION | Unchanged (compositor security; manual procedure documented). | — |
| R-07 / N-1 (updater) | VERIFIED_FIXED | **Hardened**: strict trust-anchor guard (unkeyed release builds fail to compile — 4-way matrix), rotation keyring, offline revocation documented, install lock vs concurrency. E2E extended to **35/35**. Production key ceremony still **BLOCKED** (human). | `PHASE_8_4_UPDATER_SECURITY.md` |
| R-08 (packaging) | REQUIRES_RETEST | **Reproduced & extended**: .deb/tar.gz/AppImage 23/23 incl. real AppImage runtime test (official appimagetool, no FUSE/root). Root-level `dpkg -i` smoke remains for the release owner. | `PHASE_8_4_RELEASE_PACKAGING.md` |
| R-09 (Win/macOS) | BLOCKED | **Still BLOCKED** (no push authorization, no executed CI). Workflow remediated (trust-key wiring + updater E2E step) and locally validated. | `PHASE_8_4_CROSS_PLATFORM.md` |
| R-10 (Electron baseline) | ACCEPTED_LIMITATION | Re-run: 293/294, same pre-existing date-rollover flake, 0 lines of Electron diff. Not fixed, not hidden. | `PHASE_8_4_REGRESSION.md` gate 7–8 |
| R-11 (a11y sweep) | REQUIRES_RETEST | Unchanged (out of 8.4 scope). | — |
| R-12 (security set) | VERIFIED_FIXED | Final gate re-confirmed (audit 0 vulns, 61/61 tests). | gate 3, 5 |
| N-1 (fabricated key) | VERIFIED_FIXED | **Permanently closed by construction**: dev key cannot anchor a release build (compile-time guard); ceremony procedure + fingerprint verification prepared, execution BLOCKED. | D-01 |

## Final release decisions (Phase 8.4)

| Target | Decision |
|---|---|
| Linux development preview | **GO** |
| Linux public preview | **CONDITIONAL GO** (signing ceremony + ceremony-key rebuild + authorized release run) |
| Linux production | **NO-GO** |
| Windows | **BLOCKED** |
| macOS | **BLOCKED** |
| Full Electron replacement | **NO-GO** |

Rationale in `PHASE_8_4_ACCEPTANCE.md` §6. **Nothing published; no commits/pushes/tags/releases performed. The working tree is safe for commit review** (change set = `rust/`, `docs/reports/`, `.github/workflows/rust-poc.yml`, `.gitignore`; no secrets; dist artifacts under gitignored `rust/target/`).

---

# Phase 8.5 dispositions (2026-12-08)

Full detail in `PHASE_8_5_ACCEPTANCE.md` (§2 review-finding table, §8 gate table). Independent adversarial diff review of the Phase 8.4 tree produced 12 findings (1 High, 5 Medium, 5 Low, 1 Info); all High/Medium fixed with regression tests, Lows fixed, one Info accepted-documented.

| ID | Severity | Root cause | Actual change | Regression test | Evidence | Remaining risk |
|---|---|---|---|---|---|---|
| P85-01 | High | No `rerun-if-env-changed` for trust-key env vars; stale cargo cache could anchor a release build to the dev key. | `build.rs` in zenkai-ui + zenkai-core; CI post-build assertion (ceremony key present AND dev key absent). | Compile-time path + workflow assertion (CI execution BLOCKED) | `PHASE_8_5_ACCEPTANCE.md` §2.1 | Assertion unexecuted until CI runs. |
| P85-02 | Medium | CI packaged/uploaded dev-key artifacts when repo var unset. | Packaging + upload gated on `vars.ZENKAI_UPDATE_PUBLIC_KEY_B64 != ''`. | Workflow-conditional (BLOCKED until CI) | §2.2 | CI execution outstanding. |
| P85-03 | Medium | Install lock dropped before health-check/rollback; fixed backup name clobberable. | Lock held across activate→check→rollback→cleanup; unique per-attempt backup names; Windows rename-aside path. | 3 new zenkai-core tests (lock scope, unique backups, rollback restore) | 35/35 updater E2E | Windows path structurally implemented, Not tested on Windows. |
| P85-04 | Medium | Migration dry-run wrote `electron_pref:*` rows to the real DB. | `save_kv_raw` guarded by `dry_run`; fixture extended. | Dry-run fixture asserts destination untouched + real run persists | Real-profile dry-run: all destination counts 0 | None known. |
| P85-05 | Medium | appimagetool "continuous" unpinned, SHA recorded but never checked. | Pinned 1.9.0 (`46fdd785…`), hard mismatch abort; AppDir root icon for 1.9.0 validation; "reproducible" claim removed. | 24/24 package_linux.sh incl. pin gate | `PHASE_8_5_ACCEPTANCE.md` §6 | dpkg/tar timestamp non-determinism documented. |
| P85-06 | Low | Dev-trust artifacts persisted under release names. | `-devtrust` suffix; stale unmarked artifacts deleted. | 24/24 run | `rust/target/dist/` listing | None. |
| P85-07 | Low | Anti-replay seq fail-open + non-atomic write. | Fail-closed read (corrupt ⇒ abort); temp+rename+fsync write; shared by GUI+CLI. | `update_state_seq_round_trips_and_is_fail_closed` | zenkai-ui tests | None. |
| P85-08 | Low | Staged-artifact verify read whole file into memory. | Streaming 64 KiB-chunk SHA-256 (`verify_file_sha256_hex`). | `staged_artifact_verification_is_streaming_and_size_bounded_in_memory` | zenkai-core tests | None. |
| P85-09 | Low | `ALLOW_DEV_KEY` accepted any non-`"0"` value. | Only `1`/`true` opt in; else compile fails. | Compile-time guard (debug/release matrix from 8.4) | `main.rs` const | None. |
| P85-10 | Low | Windows SHA256SUMS format; hardcoded version ×3. | `sha256sum -c`-compatible lines; single `PKG_VERSION`. | Workflow-conditional | §2.11 | CI execution outstanding. |

**Phase 8.5 objective status:** ceremony **BLOCKED** (human) · GUI updater **Implemented+Tested** (35/35 shared-path E2E, 69/69 workspace tests; live-server round trip Not tested — needs ceremony + real server) · migration reconciliation **Verified** (real-profile re-run, explicit category boundary) · Linux packaging **24/24** (root-level `dpkg -i` BLOCKED: no passwordless sudo) · Windows/macOS CI **BLOCKED** (no push authorization).

## Final release decisions (Phase 8.5)

| Target | Decision |
|---|---|
| Linux development preview | **GO** |
| Linux public preview | **CONDITIONAL GO** (ceremony + signed GUI update path + authorized release run) |
| Linux production | **NO-GO** |
| Windows | **BLOCKED** |
| macOS | **BLOCKED** |
| Full Electron replacement | **NO-GO** |

**Nothing published; no commits/pushes/tags/releases. Working tree safe for commit review** (change set: `rust/`, `docs/reports/`, `.github/workflows/rust-poc.yml`, `.gitignore`; Electron `src/`, `tests/`, `package.json` byte-identical to `ce68f2a`; no secrets; artifacts under gitignored `rust/target/`).

---

# Phase 9.0 dispositions (2026-12-08)

Full audit & defect table in `PHASE_9_0_DEFECT_REGISTER.md`, `PHASE_9_0_REPOSITORY_AUDIT.md`, and `PHASE_9_0_FINAL_ACCEPTANCE.md`. Summary deltas:

| ID | Sev | Area | Finding | Fix & Regression | Final Disposition |
|---|---|---|---|---|---|
| **P9-01** | High | Repo Hygiene (`.gitignore`, `rust/fuzz/`, `rust/validation/`) | `4.3 GB` unignored generated fuzz build/corpus & RGBA dumps; `0600` perms on reports | `.gitignore` updated, disposable dumps removed, perms normalized (`0644`/`0755`); `115` clean untracked files | **VERIFIED_FIXED** |
| **P9-02** | High | Fixtures (`generate_chromium_profile.mjs`, `LOG`) | Hardcoded developer Chrome path & Chromium `LOG` files | Parameterized `PLAYWRIGHT_CHROMIUM_PATH`; removed `LOG`/`LOCK` runtime files; `electron_chromium_migration` `4/4` | **VERIFIED_FIXED** |
| **P9-03** | High | `zenkai-gpu/src/lib.rs` | `.unwrap()` in `bench_cnn_on_gpu` & `process_rgba` | Replaced with `anyhow::Context`; added `empty_frames_bench_returns_error_instead_of_panicking` (`4/4` PASS) | **VERIFIED_FIXED** |
| **P9-04** | Med | `zenkai-ui/src/main.rs` | Silent SQLite fallback to in-memory DB | Surfaced `storage_notice` banner + `DismissStorageNotice` + unit test (`16/16` PASS) | **VERIFIED_FIXED** |
| **P9-05** | High | Production Signing Ceremony | Air-gapped Ed25519 key ceremony required from release owner | Tools & CI guards verified (`35/35` E2E PASS); ceremony awaits human release owner | **BLOCKED** |
| **P9-06** | Med | External Targets | Live HTTPS GUI updater round-trip, `sudo dpkg -i`, Windows/macOS CI push | Local equivalents verified (`24/24` packaging, `35/35` updater E2E); external runs await infra/push | **BLOCKED** |
| **P9-07** | Critical | `.gitignore` (`*.log`) | Global `*.log` shadowed Chromium LevelDB `000003.log` test fixtures | Added `!rust/crates/zenkai-core/tests/fixtures/**/*.log` exception; verified un-ignored for clean CI checkouts | **VERIFIED_FIXED** |

**Phase 9.0 Final Verdict:** **READY FOR COMMIT REVIEW / MAIN INTEGRATION** (`71/71` workspace tests, `35/35` updater E2E, `24/24` packaging, `0` `cargo audit` vulns, `0` Electron baseline diff).
