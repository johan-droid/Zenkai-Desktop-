# CI/CD Simplification Architecture

## 1. Design Summary
`.github/workflows/rust-ci.yml` has been streamlined from **11 jobs** (8 separate Linux VMs, 7 separate Cargo compilations, 8 artifact uploads) into **6 focused jobs across 4 stages**, while keeping `.github/workflows/rust-release.yml` cleanly separated for ceremony-key-gated release packaging.

```mermaid
flowchart LR
    S1["Stage 1: repo-validation\n(Git, Secrets, YAML, Lockfiles, Electron Suite)"] --> S2["Stage 2: rust-validation\n(fmt, clippy, 5-crate tests w/ Xvfb, cargo-audit, trust guard, updater_e2e)"]
    S1 --> S3W["Stage 3: windows-acceptance\n(windows-latest)"]
    S1 --> S3M["Stage 3: macos-acceptance\n(macos-latest arm64)"]
    S2 --> S3L["Stage 3: linux-packaging\n(package_linux.sh .deb/.tar.gz/.AppImage)"]
    S2 --> S4["Stage 4: final-acceptance\n(Aggregator: PASS / FAIL / BLOCKED / SKIPPED)"]
    S3L --> S4
    S3W --> S4
    S3M --> S4
```

---

## 2. Stage-by-Stage Responsibilities

| Stage | Job ID | Runner | Timeout | Consolidated Checks |
|---|---|---|---|---|
| **Stage 1** | `repo-validation` | `ubuntu-24.04` | 15m | `git fsck`, tracked-binary check, secret scan, YAML check, `Cargo.lock`/`pnpm-lock.yaml` validation, `verify-zero-mock.mjs`, `pnpm typecheck`, `pnpm lint`, `pnpm test` (298 Electron tests) |
| **Stage 2** | `rust-validation` | `ubuntu-24.04` | 40m | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, per-crate `cargo test` (`zenkai-ui` under `xvfb-run -a`), `cargo-audit` + `unsafe` inventory, fail-closed trust guard, `updater_e2e.sh` |
| **Stage 3** | `linux-packaging` | `ubuntu-24.04` | 25m | Single release build + `package_linux.sh` (24 checks: `.deb`, `.tar.gz`, `.AppImage`, `SHA256SUMS`, `--version`, `--probe`, `--self-check`, upgrade/uninstall) |
| **Stage 3** | `windows-acceptance` | `windows-latest` | 30m | `ffmpeg` + `libmpv-2.dll`, `cargo test --workspace`, release `--probe`, `.zip` + `SHA256SUMS` |
| **Stage 3** | `macos-acceptance` | `macos-latest` (`arm64`) | 30m | `uname -m == arm64`, `pkg-config`/`ffmpeg`/`mpv`, `cargo test --workspace`, release `--probe`, `.app` + `.tar.gz`, `codesign`/`notarytool` check |
| **Stage 4** | `final-acceptance` | `ubuntu-24.04` | 5m | Maps `success -> PASS`, `failure -> FAIL`, `cancelled -> BLOCKED`, `skipped -> SKIPPED`; documents macOS Intel (`x86_64`) explicitly as `BLOCKED` |

---

## 3. Resource & Cache Optimizations
- `CARGO_INCREMENTAL=0` and `CARGO_BUILD_JOBS=3` (Linux/Windows) / `4` (`macos-latest`) prevent >10 GB incremental cache bloat and OOM spikes.
- `Swatinem/rust-cache@v2` (`cache-on-failure: false`) and `actions/cache@v4` (pnpm store) remain bypassable via `workflow_dispatch` `inputs.bypass_cache: true`.
- `taiki-e/install-action@cargo-audit` installs a pre-built binary instead of compiling `cargo-audit` from source.
- Least-privilege `permissions: contents: read` and `concurrency: cancel-in-progress: true` are preserved on CI; `rust-release.yml` keeps `cancel-in-progress: false` and `publish: false` default.
