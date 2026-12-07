# Phase 8.5 — Release Integration Closure — Final Acceptance Report

**Date:** 2026-12-08
**Branch:** `feat/rust-poc` · **HEAD:** `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` (unchanged; nothing committed)
**Scope:** exactly the five Phase 8.5 objectives; no unrelated features.

**Verification status legend:** Implemented / Tested / Independently verified / Blocked / Not tested are labeled per item. "Independently verified" = executed in this phase by this agent with recorded output; a separate adversarial review subagent additionally reviewed the Phase 8.4 working-tree diff.

---

## 1. Baseline verification

- Branch `feat/rust-poc`, HEAD `ce68f2a` (the protected baseline). Working tree uncommitted, as instructed.
- **Electron production baseline untouched:** `git diff ce68f2a -- src/ tests/ package.json pnpm-lock.yaml` = **empty** (0 lines). Independently re-verified this phase.
- Phase 8.4 reports re-read before changes; all Phase 8.4 functionality preserved (all gates re-run below).

## 2. Independent adversarial diff review of the Phase 8.4 working tree

A separate read-only reviewer examined the six areas the release owner flagged (`.github/workflows/rust-poc.yml`, updater signing/keyring, `rust/scripts/package_linux.sh`, migration changes + fixtures, `.gitignore`, all nine Phase 8.4 reports). Findings and dispositions:

| # | Severity | Finding | Disposition in 8.5 |
|---|---|---|---|
| 1 | **High** | No `cargo:rerun-if-env-changed` for the trust-key env vars; a stale cargo cache (CI `rust-cache`) could re-use a binary compiled with the dev fallback key even after the ceremony key is configured. | **FIXED** — `rust/crates/zenkai-ui/build.rs` and `rust/crates/zenkai-core/build.rs` emit `rerun-if-env-changed` for `ZENKAI_UPDATE_PUBLIC_KEY_B64`, `..._PREVIOUS_PUBLIC_KEY_B64`, `ZENKAI_UPDATE_ALLOW_DEV_KEY`, `ZENKAI_BUILD_VERSION`. Workflow gained a post-build assertion: when the ceremony key is configured the release binary must contain it **and must not contain the dev fallback key** (build fails otherwise). |
| 2 | Medium | CI defaulted to `ALLOW_DEV_KEY=1` whenever the repo variable was unset and still packaged/uploaded those dev-trust artifacts under release names. | **FIXED** — all packaging and upload steps now run only when `vars.ZENKAI_UPDATE_PUBLIC_KEY_B64 != ''`. Dev-key builds compile/test but are never packaged or uploaded. |
| 3 | Medium | Install lock was dropped before health-check/rollback; fixed-name rollback backup could be clobbered by a concurrent second install, destroying the rollback chain. | **FIXED** — `run_staged_update_with_health_check` now holds `UpdateInstallLock` across activation → health check → rollback → backup deletion; backup names are unique per attempt (`<target>.prev-<pid>-<seq>.bak`). Regression tests: `health_check_runs_under_the_install_lock`, `rollback_backup_names_are_unique_per_attempt`, `failed_health_check_rolls_back_under_lock_and_restores_binary` (all pass). |
| 4 | Medium | Self-update renames over the running executable — broken on Windows. | **Implemented (structurally; Not tested on Windows)** — `replace_binary()` renames the running image aside (`<target>.running.old`) before swapping, then deletes it; used by both activation and rollback. Linux path unchanged (rename is atomic there) and covered by the 35/35 E2E. |
| 5 | Medium | Migration dry-run wrote `electron_pref:*` rows to the destination DB unconditionally. | **FIXED** — `save_kv_raw` now guarded by `if !options.dry_run`; dry-run test fixture extended with a `zp-ar` key asserting (a) count reported, (b) destination untouched, (c) real run persists it. Re-verified against the real profile (below). |
| 6 | Medium | `appimagetool` "continuous" downloaded unpinned; recorded SHA-256 never checked. | **FIXED** — pinned to versioned release **1.9.0** (git 81ee1db, build 172), SHA-256 `46fdd785094c7f6e545b61afcfb0f3d98d8eab243f644b4b17698c01d06083d1`, mismatch aborts. "Reproducible" claim removed from header (dpkg/tar timestamps still prevent byte-reproducibility — documented). |
| 7 | Low | Dev-key artifacts persisted under release-sounding names. | **FIXED** — packaging script artifacts now suffixed `-devtrust`; stale unmarked Phase 8.4 artifacts deleted from `rust/target/dist/`. |
| 8 | Low | `update-state.json` anti-replay seq fail-open on corruption + non-atomic write. | **FIXED** — read is fail-closed (corrupt file ⇒ update aborted with explicit error, never resets to 0); write is temp-file + `rename` with `sync_all`. Test: `update_state_seq_round_trips_and_is_fail_closed`. |
| 9 | Low | `verify_staged_binary_sha256` read whole file into memory. | **FIXED** — streaming SHA-256 in 64 KiB chunks (`verify_file_sha256_hex` in `security.rs`, new `SecurityError::Io` variant). Test: `staged_artifact_verification_is_streaming_and_size_bounded_in_memory` (200 KB payload, > chunk size). |
| 10 | Low | `ZENKAI_UPDATE_ALLOW_DEV_KEY` accepted any non-`"0"` value. | **FIXED** — only `1` or `true` opt in; anything else fails the build (compile-time `panic!`). |
| 11 | Low | Windows `SHA256SUMS.txt` used `Format-List` (not `sha256sum -c` compatible); version `1.1.1` hardcoded in 3 steps. | **FIXED** — PowerShell now emits `hash  filename` lowercase lines; single job-level `PKG_VERSION` env feeds .deb control, .plist and archive names. |
| 12 | Info | `electron_pref` branch didn't count duplicates and upserts on re-run; keyring assembly duplicated between core and UI. | **Accepted** — source-fingerprint gate prevents re-run overwrite (documented); keyring duplication is intentional (different primary-key policy) and pinned by tests on both sides. |

Reviewed-and-clean (no action): dev fallback key is public-half only; compile-time trust guard fail-closed as designed; manifest verification order (signature → parse → platform → expiry → anti-downgrade → anti-replay → digest → SSRF URL); `.part`-atomic download; stale-lock stealing; `.gitignore` additions (no tracked `.db` files shadowed — 826 tracked files checked); workflow permissions `contents: read`.

## 3. Objective 1 — Ed25519 signing-key ceremony: **BLOCKED (unchanged)**

Requires human authorization in a secure environment. Not bypassed. Prepared artifacts remain: ceremony procedure, key-generation script (`examples/update_keygen.rs`), signing tool (`examples/update_sign.rs`), fingerprint-verification procedure, key-rotation policy (previous-generation keyring verified by test), CI ceremony-key wiring (now hardened per finding 1–2). No production key was generated or substituted.

## 4. Objective 2 — Rust GUI updater: **Implemented + Tested; live-server round trip Not tested**

The GUI previously only *listed* GitHub releases; installation existed solely as the CLI `--apply-update` path. Implemented in `rust/crates/zenkai-ui/src/main.rs`:

**Flow** (`Updates` route → "Signed update server" panel):
1. `CheckSignedUpdate` — fetch `{update_server_url}/latest-manifest.json` + `.sig` via SSRF-safe bounded GET (`fetch_url_bounded`, 1 MiB manifest bound).
2. Verify detached Ed25519 signature against this binary's embedded trust keyring, plus platform/arch, expiry, anti-downgrade and anti-replay (shared anti-replay state file with the CLI).
3. Offer UI state → user-initiated `InstallSignedUpdate`; **deferred during active playback** (`can_install_update_now`) — no download is started while media plays.
4. Digest-verified download (`.part` → atomic rename, `MAX_UPDATE_BYTES` bound).
5. Install via `install_verified_update` — **the exact function the E2E-tested CLI path uses**: digest re-verification, `--self-check` health check, automatic rollback on failure, anti-replay sequence persisted only after healthy activation. Install runs on `spawn_blocking`; UI never stalls.

**UI states:** Idle / Checking / Offered / Deferred / Downloading / Installing / Updated / RolledBack / Failed — all rendered with accurate labels (AI-style overclaim risk n/a; failures and rollbacks are shown verbatim).

**Verification:**
- Tested: 5 new unit/regression tests in `zenkai-ui` (state-machine transitions, playback deferral with no download started, outcome mapping incl. rollback, seq fail-closed round-trip) + 5 new `zenkai-core` tests (lock scope, unique backups, rollback restore, streaming hash). Workspace: **69 tests, 0 failures**.
- Independently verified: `rust/scripts/updater_e2e.sh` — **35/35 PASS** — now exercises the *same* shared `install_verified_update` code path the GUI button calls (real signed builds, upgrade/rollback/replay/concurrency/data-integrity).
- **Not tested (honest boundary):** a live HTTPS round-trip from the GUI to a real signed update server. The SSRF filter correctly blocks loopback/private hosts, so a local HTTP server cannot exercise the fetch path; a genuine server + ceremony-signed manifest is required. The fetch function is a thin bounded GET over already-verified primitives; the missing coverage is recorded as a remaining limitation, not silently dropped.

## 5. Objective 3 — Migration reconciliation: **Verified (explicit boundary documented)**

Re-ran the corrected dry-run against the isolated copy of the real Electron profile (`/tmp/zenkai_profile_copy`) with the Phase 8.5 binary (`rust/target/release/examples/migrate_dry_run`, exit 0, report `/tmp/migration_dryrun_85.json`):

| Category | Real-profile source records | Disposition |
|---|---|---|
| settings.json (incl. installationId, updateServerUrl) | 1 | Supported → migrated |
| downloads.json | 5 | Supported → migrated (duplicate rules tested) |
| window state | 1 | Supported → migrated |
| user identifier (`zk:client_id`) | 1 | Supported → migrated |
| Chromium Local Storage (LevelDB) | 5 keys decoded (8 compaction warnings preserved) | Supported → migrated |
| Watchlist / history / continue-watching | **0 source records — genuinely absent from this profile** | No reconciliation possible where no data exists; supported paths + exact-equality fixture test cover them (`zk:list`, `zk:history`, `zk:reading:v1` → watchlist/progress/manga/novel) |
| Manga/novel progress + bookmarks | 0 source records | As above |
| UI/player prefs (`zp-*`, `zk_*`) | 0 in real profile; 9/9 in fixture | Supported → migrated (dry-run non-mutation now guaranteed — was the Phase 8.5 bug) |
| Release cache, TMDB cache, daily-activity keys | 4 | Caches/time-bound state — explicitly reported in `unsupported_records`, never silently dropped; recovery = automatic re-fetch/re-claim |
| IndexedDB offline chapters | absent on this machine | Fixture-verified genuine Chromium-written records migrate (3 records, exact equality) |

**Boundary statement:** this reconciles every category that exists in the real profile; categories absent from the profile are covered by exact source/destination-equality tests against generated Chromium fixtures, not by real-profile spot checks. Destination counts all 0 in dry-run (nothing written, including `electron_pref` — regression confirmed post-fix).

## 6. Objective 4 — Linux installation testing: **24/24 PASS (root-level `dpkg -i` remains blocked)**

`rust/scripts/package_linux.sh`: **24 passed, 0 failed** (exit 0) — .deb build/metadata/isolated extraction/launch/`--probe`/self-check, upgrade with user-data preservation, clean uninstall, tar.gz, checksums, **pinned appimagetool 1.9.0 (SHA-256 gate passed)**, real AppImage build + launch + identity + self-check. Persisted artifacts now carry the `-devtrust` suffix (dev-key builds are never release-named).

- Root-level `dpkg -i` install/upgrade/uninstall: **BLOCKED** — no passwordless sudo on this machine; the `dpkg-deb -x` isolated-install equivalent plus upgrade/uninstall/data-preservation tests pass. Remains for the release owner.
- GUI updater integration inside the installed package: covered by the shared-path argument in §4; live-server round trip not yet possible (see §4 boundary).

## 7. Objective 5 — Windows/macOS CI: **BLOCKED (unchanged)**

No push authorization → no CI execution. Workflow syntax validated (`yaml.safe_load` OK); trust-anchor hardening (findings 1, 2, 11) and the packaging gate are in place so that when CI does run, dev-trust artifacts cannot be produced or uploaded. Windows self-update is now structurally implemented (finding 4) but **Not tested on Windows** — it requires executed CI. No cross-platform claims made.

## 8. Final gates (after the last modification)

| Gate | Result |
|---|---|
| `cargo fmt --all --check` | PASS (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS (0 warnings) |
| `cargo test --workspace` | PASS — 69 tests, 0 failed (was 61; +8 regression tests) |
| `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo build --release --workspace` | PASS (exit 0) |
| `cargo audit --file rust/Cargo.lock` | 0 vulnerabilities (unmaintained-advisory warnings only, as accepted in 8.4) |
| `rust/scripts/updater_e2e.sh` | **35/35 PASS** (exit 0) on real signed builds via the shared GUI/CLI install path |
| `rust/scripts/package_linux.sh` | **24/24 PASS** (exit 0) |
| `pnpm release:check` | **PASS** (exit 0; zero-mock gate) |
| `pnpm test` (Electron baseline) | 291/294 first run: 1 pre-existing `upstream-parity-sync` date-rollover flake (accepted, unchanged) + 2 live-network timeout failures (`api.test.ts` getMapping, `stream-proxy.test.ts` sub id — 5 s timeouts against `zenkaii.pages.dev`). **Both passed on immediate re-run** (9/9) — latency flakes, not regressions; Electron source diff vs `ce68f2a` is 0 lines. |
| Real-profile migration dry-run | exit 0; counts identical to 8.4; destination untouched |

## 9. Remaining release blockers (unchanged + narrowed)

1. **Signing ceremony** (human-authorized, air-gapped) → then ceremony-key rebuild + CI trust-anchor assertion turns green.
2. **GUI updater live round trip** against a real signed update server (needs ceremony + infrastructure).
3. **Windows/macOS CI execution** (needs push authorization).
4. **Root-level .deb install smoke** (needs sudo/release owner).

## 10. Final release decisions (Phase 8.5)

| Target | Decision | Change vs 8.4 |
|---|---|---|
| Linux development preview | **GO** | unchanged |
| Linux public preview | **CONDITIONAL GO** | conditions narrowed: ceremony + signed GUI update path + authorized release run (CI execution folds into the latter) |
| Linux production | **NO-GO** | unchanged |
| Windows | **BLOCKED** | unchanged (CI not executed) |
| macOS | **BLOCKED** | unchanged (CI not executed) |
| Full Electron replacement | **NO-GO** | unchanged |

**Nothing published. No commits, pushes, merges, tags or releases performed.** Working-tree change set for commit review: `rust/` (core + ui + scripts), `.github/workflows/rust-poc.yml`, `.gitignore`, `docs/reports/`. No secrets; no private keys; artifacts under gitignored `rust/target/`.
