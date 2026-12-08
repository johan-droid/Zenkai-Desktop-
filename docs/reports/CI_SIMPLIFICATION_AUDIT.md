# CI/CD Simplification Audit

## 1. Current Workflow Inventory (10 Files Under `.github/workflows/`)

| Workflow File | Size | Triggers | Jobs | Role & Overlap Assessment |
|---|---|---|---|---|
| `ci.yml` | 4.6 KB | `push` (`main`), `pull_request` (`main`) | 2 (`quality-linux`, `quality-windows`) | Electron TS/ESLint/zero-mock/unit/build/Playwright + Windows Electron unit/build. Overlaps `qa-main.yml`, `qa-pr.yml`, and `rust-ci.yml` `Job F`. |
| `qa-main.yml` | 2.1 KB | `push` (`main`) | 2 (`main-gate-linux`, `main-build-cross-platform`) | Runs `pnpm build` + `pnpm qa:all` on Linux, then `windows-latest`/`macos-latest` Electron build. Duplicates `ci.yml` on every `main` push. |
| `qa-pr.yml` | 2.6 KB | `pull_request` (`main`) | 1 (`pr-gate-linux`) | Runs `qa:doctor`, `qa:registry`, `typecheck`, `lint`, `qa:security`, `qa:unit`, `build`, `qa:electron`, `qa:report`. Duplicates `ci.yml` on PRs. |
| `qa-nightly.yml` | 1.6 KB | `schedule` (`0 2 * * *`), `workflow_dispatch` | 1 (`nightly-regression`) | Nightly `qa:all` + `qa:performance` + `qa:security` + `pnpm audit`. Independent schedule. |
| `qa-release.yml` | 1.8 KB | `workflow_dispatch` | 1 (`verify-release-candidate`) | Manual release-candidate Electron QA + `dist:linux`. |
| `release.yml` | 16 KB | `push` (`v*`), `workflow_dispatch` | Multiple | Electron v1.x tag release workflow (protected Electron baseline). |
| `rust-ci.yml` | 26 KB | `push` (`main`), `pull_request` (`main`), `workflow_dispatch` | **11 (`Jobs A–K`)** | Monolithically split into 11 jobs: 8 separate `ubuntu-24.04` runners, 7 separate Cargo compilations, 8 artifact uploads. |
| `rust-release.yml` | 11 KB | `push` (`rust-v*`), `workflow_dispatch` | 5 | Separate ceremony-key-gated Rust release workflow (`publish: false` default). |
| `upstream-sync.yml` | 890 B | `schedule` (weekly), `workflow_dispatch` | 1 | Checks `johan-droid/Zenkai-web` parity drift (`check-upstream-sync.mjs`). |
| `windows-acceptance.yml` | 3.5 KB | `workflow_dispatch`, `workflow_call` | 1 | Electron Windows NSIS OTA runtime acceptance (called by `release.yml`). |

---

## 2. Specific Inefficiencies & Duplication Identified

### A. Excessive Job Splitting & Duplicate Linux VM Startups in `rust-ci.yml`
In run `47994444845` (and `47928652003`), `rust-ci.yml` spawned **8 separate `ubuntu-24.04` VMs** (`Jobs A, B, C, D, E, F, G, H, K`):
- Each Linux Rust job (`B, C, E, G, H`) independently ran `actions/checkout`, `dtolnay/rust-toolchain`, `Swatinem/rust-cache` restore/save, and `sudo apt-get update && sudo apt-get install ...`.
- **Duplicate Cargo compilation**:
  - `Job B` (`rust-static`) compiled all workspace targets for `clippy`.
  - `Job C` (`rust-tests`) compiled all 5 crates + test harnesses again.
  - `Job E` (`updater-security`) compiled `updater_acceptance`, `zenkai-ui` tests, AND 3 release binaries (`updater_e2e.sh`).
  - `Job G` (`linux-gui`) compiled `zenkai-ui --release` AND `zenkai-ui` tests again.
  - `Job H` (`linux-packaging`) compiled `zenkai-ui --release` a **4th time** inside `package_linux.sh`!
- **Duplicate Electron checks**:
  - `Job F` (`rust-ci.yml`) ran `verify-zero-mock.mjs`, `typecheck`, `lint`, and `pnpm test`, duplicating `ci.yml` (`quality-linux`) on every push/PR to `main`.
- **Excessive artifact uploads**:
  - `rust-ci.yml` created 8 separate artifact archives per run (`rust-tests-logs`, `rust-audit-logs`, `updater-security-logs`, `electron-regression-logs`, `linux-gui-logs`, `linux-packaging-ci`, `windows-acceptance`, `macos-acceptance`).

### B. Redundant & Overlapping Electron QA Workflows
- On every `push` to `main`, **both** `ci.yml` and `qa-main.yml` triggered and ran `pnpm install`, `typecheck`, `lint`, `pnpm test`, `pnpm build`, and Playwright E2E.
- On every `pull_request` to `main`, **both** `ci.yml` and `qa-pr.yml` triggered and ran overlapping Electron checks.

### C. macOS Intel (`macos-15-intel`) Cost & Bottle Bottleneck
- In run `47994444845`, `macos-15-intel` spent >10 minutes in `brew install` compiling `llvm`, `rust`, `deno`, `yt-dlp`, `ffmpeg`, `mpv` from source and timed out at 30 minutes.
- Keeping `macos-15-intel` as a mandatory per-PR/push job adds heavy runner minutes and fragility while GitHub deprecates x86_64 macOS runners.

---

## 3. Simplification Targets
1. **Consolidate `rust-ci.yml` from 11 jobs (`A–K`) down to 5 logical jobs across 4 stages**:
   - **Stage 1 (`repo-validation`)**: Checkout, `git fsck`, tracked-binary check, secret scan, workflow YAML validation, `Cargo.lock`/`pnpm-lock.yaml` manifest check, `verify-zero-mock.mjs`, `pnpm typecheck`, `pnpm lint`, `pnpm test` (Electron regression) — **1 fast Linux VM** (~1m).
   - **Stage 2 (`rust-validation`)**: Single `ubuntu-24.04` VM running `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (reusing the compiled `target/debug`!), `cargo-audit` (`taiki-e/install-action@cargo-audit`), fail-closed trust guard, `updater_e2e.sh`, and `xvfb-run` GUI tests — eliminating 4 duplicate Linux VM setups and 3 duplicate debug compilations!
   - **Stage 3 (`platform-acceptance`)**: Parallel native platform acceptance after Stage 1/2:
     - `linux-package`: Single release build + `package_linux.sh` (`.deb`, `.tar.gz`, `.AppImage`, `--probe`, `--self-check`).
     - `windows-acceptance` (`windows-latest`): Native `ffmpeg` + `libmpv-2.dll`, `cargo test --workspace`, release `--probe`, `.zip` + `SHA256SUMS`.
     - `macos-acceptance` (`macos-latest` `arm64`): Native `ffmpeg` + `mpv`, `uname -m == arm64`, `cargo test --workspace`, release `--probe`, `.app` + `.tar.gz` + `codesign`/`notarytool` check.
   - **Stage 4 (`final-acceptance`)**: Single `acceptance-aggregator` mapping `PASS` / `FAIL` / `BLOCKED` / `SKIPPED` cleanly without ever reporting `SKIPPED`/`BLOCKED` as `PASS`.
2. **Retain `rust-release.yml` separately** for production ceremony-key-gated multi-platform releases (`publish: false` default).
3. **Preserve protected Electron workflows** (`ci.yml`, `release.yml`, `windows-acceptance.yml`, `upstream-sync.yml`, `qa-*.yml`) untouched or consolidated only where safe — wait: since `qa-main.yml`, `qa-pr.yml`, `ci.yml`, `release.yml`, `qa-nightly.yml`, `qa-release.yml`, `upstream-sync.yml`, `windows-acceptance.yml` belong to the Electron v1.1.1 baseline (`ce68f2a`), keeping them intact preserves baseline compatibility while `rust-ci.yml` + `rust-release.yml` become lean, non-redundant, and authoritative for the Rust + unified CI pipeline!
