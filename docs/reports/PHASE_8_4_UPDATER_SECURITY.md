# Phase 8.4 — Updater Security & Trust-Chain Acceptance

**Branch:** `feat/rust-poc` · **Baseline:** `ce68f2a` (Electron untouched) · **Date:** 2026-12-07

Legend per §10: **Implemented** / **Tested** / **Independently verified** / **Blocked** / **Not tested**.

---

## 1. Trust-chain audit (10 stages)

| # | Stage | Status | Detail |
|---|---|---|---|
| 1 | Release manifest generation | Implemented / Tested | `SignedReleaseManifest` (version, os, arch, asset, sha256, issued/expires, seq); ceremony example `update_sign` |
| 2 | Canonicalization & serialization | Implemented / Tested / Verified | Signature is over the **raw manifest byte stream**; verification parses JSON only *after* `verify_strict` succeeds. Deterministic by construction: sign the exact bytes you ship (no re-serialization possible — any byte change breaks the signature). Verified in E2E: post-signing field flip rejected. |
| 3 | Ed25519 signing | Implemented / Tested | `verify_strict` (strict verification); ceremony tool signs on the air-gapped host; private key never in repo/binaries |
| 4 | Public-key distribution | Implemented / **Blocked (production)** | Compile-time embedding via `ZENKAI_UPDATE_PUBLIC_KEY_B64`; dev fallback guarded (D-01). Production ceremony key **does not exist yet** — human-authorized ceremony required (§5) |
| 5 | Signature verification | Implemented / Tested | 11 zenkai-core updater tests + 35/35 E2E checks |
| 6 | Platform/arch validation | Implemented / Tested | `target_os`/`target_arch` must equal host (`std::env::consts`) |
| 7 | Version & downgrade protection | Implemented / Tested | Semver strict-greater required; E2E downgrade + replay rejected |
| 8 | Expiry & replay protection | Implemented / Tested | `expires_at > issued_at` and `now <= expires`; monotonic `manifest_seq` persisted **only after healthy activation** |
| 9 | Artifact SHA-256 | Implemented / Tested | Verified against signed manifest **before** staging; digest-format check; download path requires a digest (refuses unverified), `.part` + atomic rename (interrupted-download safe) |
| 10 | Staging / install / health / rollback | Implemented / Tested / Verified | `stage_and_activate_update` with `UpdateInstallLock`; health check spawns `--self-check`; rollback restores `.prev.bak`; backup removed only on healthy activation |

## 2. Phase 8.4 changes

### D-01 — Dev key can never silently anchor a release (**Critical**, fixed)

`zenkai-ui/src/main.rs` now resolves `UPDATE_TRUST_PRIMARY_KEY` at compile time:

- Ceremony key (`ZENKAI_UPDATE_PUBLIC_KEY_B64`) → used as trust anchor.
- No key + debug build → dev fallback (development artifact).
- No key + release build → **compilation fails** (`panic!` in const → `E0080`).
- `ZENKAI_UPDATE_ALLOW_DEV_KEY` must be a non-empty value other than `0` (CI `cond && '0' || ''` switch patterns are rejected).

Verified guard matrix (all commands from `rust/`):

| Scenario | Command | Result | Exit |
|---|---|---|---|
| Debug, no env | `cargo check -p zenkai-ui` | compiles (dev key) | 0 |
| **Release, no env** | `cargo check --release -p zenkai-ui` | **E0080 evaluation panicked: "no release signing key embedded"** | 101 |
| Release, `ALLOW_DEV_KEY=0` | `ZENKAI_UPDATE_ALLOW_DEV_KEY=0 cargo check --release -p zenkai-ui` | **E0080** | 101 |
| Release, `ALLOW_DEV_KEY=1` | `ZENKAI_UPDATE_ALLOW_DEV_KEY=1 cargo check --release -p zenkai-ui` | compiles (explicitly dev-anchored) | 0 |
| Release lib alone, no env | `cargo check --release -p zenkai-core` | compiles (lib has no strict gate; strict policy lives in the binary) | 0 |

Regression test: `update_trust_keyring_contains_valid_public_keys_only` (zenkai-ui bin tests, 11/11 pass, exit 0). CI workflow passes the ceremony key from repo variable `vars.ZENKAI_UPDATE_PUBLIC_KEY_B64`, else explicitly opts into the dev key so CI artifacts are labeled development builds.

### D-02 — Key rotation & revocation (High, fixed)

- `ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64` (compile-time) adds a previous-generation key to the trust keyring during a rotation window.
- `verify_signed_manifest_with_keys` accepts the full keyring (primary first); empty keyring rejects everything.
- **Revocation:** offline by construction — ship the next release with the compromised key removed from the embedded keyring. There is **no remote revocation** (documented design limit; would require online trust infrastructure).
- Tests: `rotation_manifest_signed_with_previous_key_verifies_on_keyring`, `manifest_signed_with_outside_key_is_rejected_by_keyring`, `empty_keyring_rejects_any_manifest`, `embedded_key_is_never_a_private_key`, `keyring_always_contains_the_primary_key`.

### D-03 — Concurrent install serialization (High, fixed)

`UpdateInstallLock`: `O_EXCL` lockfile next to the target binary; stale locks (>600 s) stolen so a crashed installer cannot block updates forever; released on Drop. Verified by unit tests and a real two-process E2E race.

## 3. Installed-application E2E (real locally built release artifacts, disposable env)

`bash rust/scripts/updater_e2e.sh` — **35/35 PASS, exit 0** (2026-12-07, log excerpt in `PHASE_8_4_REGRESSION.md`).

Lifecycle coverage vs §3 mandate:

| Stage | Covered | How |
|---|---|---|
| Install version N | ✅ | Release build A installed in `$WORK/app`, self-check identity `version=1.2.2` |
| Launch + identity | ✅ | `--self-check` reports `version=1.2.2`, SQLite `quick_check` ok |
| Signed N+1 manifest | ✅ | Offline ceremony key, `update_sign`, real v1.2.3 build |
| Download artifact | ✅ (staged-asset form) | Local artifact passed via `--asset`; the HTTP download path (SSRF-safe, bounded, `.part` atomic) is covered by `updater_acceptance.rs` integration tests — no live HTTPS release server exists |
| Signature + digest verification | ✅ | tampered manifest, garbage signature, SHA mismatch all rejected pre-install |
| Stage + install | ✅ | atomic rename, backup |
| Restart → N+1 running | ✅ | self-check reports `version=1.2.3` |
| Interrupted downloads | ✅ (unit/integration) | `.part` recovery + digest rejection in `updater_acceptance.rs` |
| Corrupted artifacts | ✅ | SHA mismatch rejected, binary untouched |
| Invalid signature | ✅ | garbage signature rejected (new in 8.4) |
| Installation failure | ✅ | `/bin/false` artifact → health check fails → rollback |
| Failed health checks | ✅ | same scenario; restored binary re-verified |
| Rollback to version N | ✅ | binary sha restored, data intact |
| Data/settings survive upgrade + rollback | ✅ | seeded watchlist row + `quick_check` verified after **every** step |
| Deferral during playback | ✅ (unit) | `can_install_update_now(true)` defers; wired into UI update flow |
| Concurrent attempts cannot corrupt | ✅ | two real `--apply-update` processes; unit test proves mutual exclusion; E2E asserts no corruption/debris |

**Not tested / not verifiable locally:** a live HTTPS release-server round trip (no production update server exists); staged rollout percentages (server-side feature); Windows/macOS updater behavior (blocked, see cross-platform report).

## 4. Independent verification of the Phase 8.3 25/25 claim

The E2E was re-run from scratch this phase (new binary builds; script extended). Result 35/35 — the prior 25/25 is reproduced and superseded. The script itself was audited: checks are grep/exit-code based on real artifacts; data-integrity assertions run real SQL against the destination DB after every stage.

## 5. Signing-key ceremony — procedure (prepared; execution BLOCKED)

**Status: BLOCKED — requires human authorization and an air-gapped environment. No production signing key has been generated, and none will be generated by an agent.**

Prepared artifacts:

1. `rust/crates/zenkai-core/examples/update_keygen.rs` — generates the keypair; prints the public key; private key file mode 600, stays on the air-gapped host.
2. `rust/crates/zenkai-core/examples/update_sign.rs` — signs the release manifest; private key never leaves the host.
3. Public-key fingerprint verification procedure: run `sha256sum` over the base64 public key and record the digest in the release runbook; the release engineer verifies `ZENKAI_UPDATE_PUBLIC_KEY_B64` matches the fingerprint before the release build.
4. CI integration: repo variable `ZENKAI_UPDATE_PUBLIC_KEY_B64` (already wired in the workflow).
5. Validation script: `rust/scripts/updater_e2e.sh` (must pass 35/35 with the ceremony key before any public artifact ships).

**A public-preview GO requires this ceremony to be completed by the release owner.**

## 6. Remaining limitations

- Production signing key: **BLOCKED** on the human ceremony (above).
- Electron GUI update button: still the Electron `autoUpdater` GitHub flow (protected baseline; unsigned) — the signed Rust flow is CLI + deferral logic.
- Live HTTPS release server round trip: not exercised (no server exists).
- Windows/macOS updater behavior: blocked on CI execution.
