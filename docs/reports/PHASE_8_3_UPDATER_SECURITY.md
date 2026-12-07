# Phase 8.3 — Secure Updater Acceptance

**Branch:** `feat/rust-poc` · **Electron baseline:** `v1.1.1`, `ce68f2a` (unmodified)
**Date:** 2026-12-07 · **Scope:** Task 2 of Phase 8.3 — Ed25519 updater acceptance for the Rust application.

---

## 1. Audit findings and fixes

| ID | Severity | Finding | Root cause | Status |
|---|---|---|---|---|
| U-1 | **Critical** | `EMBEDDED_UPDATE_PUBLIC_KEY_B64` was a fabricated placeholder string | A placeholder constant was committed as if it were a real key | **VERIFIED_FIXED** — replaced with a real generated Ed25519 public key (`YIo9ZMIlvqw3XRU0gcPVUSaxEv+FfmO/bhllUHljSYc=`); the matching private key was generated, used for dev-fallback testing, then **destroyed** and never stored |
| U-2 | High | No end-to-end update workflow — verification existed only as unit-level manifest checks | Updater was unwired from a CLI path | **VERIFIED_FIXED** — new `--apply-update --manifest --signature --asset --data-dir` CLI in `zenkai-ui/src/main.rs` |
| U-3 | High | No offline signing ceremony tooling | — | **VERIFIED_FIXED** — `examples/update_keygen.rs` and `examples/update_sign.rs` added |

## 2. Verification pipeline (order is enforced)

`--apply-update` executes, in order:

1. **Signature verification** (`verify_signed_manifest` with the **embedded** public key) — happens **before** any artifact handling.
2. **Manifest checks:** platform + architecture match the running binary, version ordering, expiry, anti-replay sequence number.
3. **Artifact SHA-256** verified against the signed manifest.
4. **Stage/activate** the new binary; run a **health check** by spawning `<new binary> --self-check --data-dir <dir>`.
5. **Rollback** to the previous binary on any failure (health check non-zero, crash, timeout).
6. **Anti-replay sequence persisted only after a fully successful install.**

## 3. End-to-end test — two real release builds

`rust/scripts/updater_e2e.sh` builds **two actual release binaries** (`ZENKAI_BUILD_VERSION=1.2.2` and `1.2.3`, ceremony key embedded via `ZENKAI_UPDATE_PUBLIC_KEY_B64`), then exercises the full installed-app workflow. **Result: 25/25 checks PASS, exit 0.**

| Scenario | Expected | Result |
|---|---|---|
| Tampered manifest signature | Reject before install | ✅ |
| Asset SHA-256 mismatch | Reject | ✅ |
| Downgrade (older version signed validly) | Reject | ✅ |
| Replay of a previously applied sequence | Reject | ✅ |
| Successful upgrade 1.2.2 → 1.2.3 | Install + health check pass | ✅ |
| Restart survival | `--version` reports 1.2.3 after relaunch | ✅ |
| Failed upgrade rollback (asset replaced by `/bin/false`) | Previous binary restored, app runs | ✅ |
| Application data integrity after every step | SQLite `PRAGMA quick_check` ok + watchlist row intact | ✅ |

**No secrets in repository or binaries:** `strings` scan of the release binary shows the embedded **public** key and no private key material; `git grep` over the repo finds no Ed25519 secret.

## 4. Offline signing-key ceremony (documented procedure)

1. **Generation:** on an **air-gapped** machine, run `cargo run --release --example update_keygen` in `rust/crates/zenkai-core`. Output: `signing.key` (private, stays on the air-gapped host) and a base64 public key.
2. **Embedding:** release CI builds with `ZENKAI_UPDATE_PUBLIC_KEY_B64=<ceremony public key>`; the constant is baked into the binary at compile time via `option_env!`. Builds without the variable fall back to the dev key and **must not be shipped** (documented on the constant).
3. **Signing:** on the air-gapped host, `update_sign --manifest manifest.json --key signing.key` produces the detached signature shipped alongside the manifest and asset.
4. **Storage:** private key on encrypted removable media in offline storage; public key fingerprint recorded in the release runbook.
5. **Dev vs production separation:** the dev-fallback key exists only for local test builds and its private half is destroyed; it can never sign a production artifact that a production binary (ceremony key embedded) would accept.

## 5. Key-rotation strategy

- Ship a release whose binary embeds the **new** public key (and still accepts the old key during a transition window, ordered: new key first, then old) — signature chain-verified against either.
- Once telemetry shows ≥99% of installs on the new-embedding release, retire the old key: destroy old private key material, update the runbook fingerprint record.
- Compromise response: generate a new key pair immediately, ship the new-embedding release through the **still-trusted** channel (direct download; the compromised key cannot forge a valid update to a binary that does not embed it), then rotate as above.
- Anti-replay sequence numbers are stored in the destination database, so rotation does not reset replay protection.

## 6. Verification evidence

| Command | Result | Exit code |
|---|---|---|
| `cargo test -p zenkai-core --test updater_acceptance` | 2 passed, 0 failed | 0 |
| `bash rust/scripts/updater_e2e.sh` | 25/25 PASS | 0 |
| `strings rust/target/release/zenkai-ui \| grep -c YIo9ZMIl` | 1 (public key embedded) | 0 |
| Repo-wide private-key grep | no matches | 0 |

**Remaining limitations:** (a) the Electron GUI's in-app "Check for updates" button still drives the Electron `autoUpdater` (GitHub-only, unsigned flow) — the signed Rust updater is currently CLI-driven and will be wired into the Rust UI in a later phase; (b) production signing keys do not exist yet — the ceremony must be executed by the release owner before any public release (see acceptance report decision table).
