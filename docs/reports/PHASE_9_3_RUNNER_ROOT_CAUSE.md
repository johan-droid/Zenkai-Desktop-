# Phase 9.3 — GitHub Actions Runner Root Cause Analysis

## 1. Investigation Scope & Methodology
All workflow definitions under `.github/workflows/` (`ci.yml`, `qa-main.yml`, `qa-nightly.yml`, `qa-pr.yml`, `qa-release.yml`, `release.yml`, `rust-poc.yml`, `upstream-sync.yml`, `windows-acceptance.yml`) and live GitHub Actions run/job/log history for `johan-droid/Zenkai-Desktop-` were inspected via `gh api` and `gh run view --log-failed`.

---

## 2. Observed Failed, Cancelled, and Missing Workflow Runs

| Run ID | Workflow | Event / Branch | Conclusion | Failed / Skipped Jobs | Failed Step & Exit Code | URL |
|---|---|---|---|---|---|---|
| `47904781163` | CI (`ci.yml`) | `push` / `main` | `failure` | `Quality Gates & Tests (Linux)` (`146926537876`), `Quality Gates & Tests (Windows)` (`146926537516`) | Linux: `Gate A — ESLint analysis` (exit `1`); Windows: `Gate C — Unit tests (Windows)` (exit `1`) | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47904781163 |
| `47904781671` | QA — Main Branch Integration (`qa-main.yml`) | `push` / `main` | `failure` | `Full Release Gate (Linux)` (`146926479454`); `Build Verification (windows-latest, macos-latest)` (`skipped`) | `Execute Full QA Release Gate (qa:all)` -> `4. Code Quality & Linting` (exit `1`) | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47904781671 |
| `47904624458` | CI (`ci.yml`) | `push` / `main` | `cancelled` | Cancelled mid-run | Cancelled by `concurrency: cancel-in-progress: true` on follow-up push 41s later | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47904624458 |
| `47904622617` | QA — Main Branch Integration (`qa-main.yml`) | `push` / `main` | `failure` | `Full Release Gate (Linux)` (`146925921424`) | `Execute Full QA Release Gate (qa:all)` -> `4. Code Quality & Linting` (exit `1`) | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47904622617 |
| `47802328677` | QA — Nightly Deep Regression (`qa-nightly.yml`) | `schedule` / `main` | `failure` | `Nightly Deep Regression & Performance` (`146571312636`) | `Execute Complete QA Suite` -> `5. Unit & Subsystem Test Suite` (exit `1`) | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47802328677 |
| `47634019950` | QA — Nightly Deep Regression | `schedule` / `main` | `failure` | `Nightly Deep Regression & Performance` | `Execute Complete QA Suite` (exit `1`) | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47634019950 |
| `47506682950` | QA — Nightly Deep Regression | `schedule` / `main` | `failure` | `Nightly Deep Regression & Performance` | `Execute Complete QA Suite` (exit `1`) | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/47506682950 |
| `46827150245` | Release (`release.yml`) | `push` / `v1.1.0` | `failure` | `Build Windows Packages` | `tests/unit/desktop-integration.test.ts:350` path-error assertion (exit `1`; resolved prior to `v1.1.1` `47111694495` success) | https://github.com/johan-droid/Zenkai-Desktop-/actions/runs/46827150245 |
| *(none)* | Rust Native CI (`rust-poc.yml`) | *(0 runs)* | *never triggered* | N/A | Workflow previously triggered only on `feat/rust-poc` and never executed on `main` | — |

---

## 3. Exact Log Evidence & Root Causes

### Root Cause 1 — Rust Migration `.mjs` Scripts Broke `pnpm lint` on `main` (Runs `47904781163`, `47904781671`, `47904622617`)
- **Log Evidence (`47904781163` / `47904781671`)**:
  - `rust/crates/zenkai-core/tests/fixtures/generate_chromium_profile.mjs:85:19`: `error 'indexedDB' is not defined  no-undef`
  - `rust/validation/run_reference.mjs:16:50`: `error 'existsSync' is defined but never used  no-unused-vars`
  - `rust/validation/run_reference.mjs:21:7`: `error 'REPO' is assigned a value but never used  no-unused-vars`
- **Impact**: Failed both `CI` (`Gate A — ESLint analysis`) and `QA — Main Branch Integration` (`qa:all`), causing `Build Verification (windows-latest, macos-latest)` to be `skipped`.
- **Corrective Action**: Declared `/* global indexedDB */` in `generate_chromium_profile.mjs` and removed unused `existsSync` / `REPO` in `run_reference.mjs`. Verified locally: `pnpm lint` exits `0`.

### Root Cause 2 — Electron `upstream-parity-sync.test.ts:719` Calendar Rollover (Runs `47904781163`, `47802328677`, `47634019950`, `47506682950`)
- **Log Evidence (`47904781163` & `47802328677`)**:
  - `FAIL tests/unit/upstream-parity-sync.test.ts > ... > syncAscensionWithCloud merges user_quests monotonically without losing local progress`
  - `AssertionError: expected +0 to be 6 // Object.is equality` at `tests/unit/upstream-parity-sync.test.ts:719:56`.
- **Root Cause**: Line 692 hardcodes `period_key: "2026-W49"` without freezing `Date`; starting ISO week `2026-W50` (`2026-12-05` onward), `syncAscensionWithCloud` resets `weekly_watch_10` from `6` to `0`.
- **Policy**: Protected Electron `tests/` baseline is kept untouched (`0` diff); CI must report this failure honestly rather than hiding it.

### Root Cause 3 — Windows Electron Binary Installation Failure in `ci.yml` (`47904781163`)
- **Log Evidence (`47904781163`, `Quality Gates & Tests (Windows)`)**:
  - `FAIL tests/unit/gpu.test.ts`: `Error: Electron failed to install correctly. Please delete node_modules/electron and run "npx install-electron --no" manually.`
- **Root Cause**: `ci.yml` `quality-windows` runs `pnpm install --frozen-lockfile` without verifying or caching the Electron binary postinstall step cleanly on Windows.

### Root Cause 4 — Monolithic `rust-poc.yml` Pipeline Design & Resource Exhaustion Risk
- **Architectural & Resource Evidence**:
  - Local empirical workspace measurements show `rust/target/debug` = **25 GB** and `rust/target/release` = **3.5 GB** (28.5 GB combined).
  - `rust-poc.yml` combined formatting, clippy, all debug unit/integration tests, release build, `--probe`, `updater_e2e.sh` (which compiles two *additional* release binaries v1.2.2 and v1.2.3), packaging (`.deb`/`.tar.gz`/`.zip`/`.app`), AND `cargo install cargo-audit --locked` (compiling `cargo-audit` from source) inside a single 35-minute job per OS without `CARGO_BUILD_JOBS` limits, without `CARGO_INCREMENTAL=0`, without disk/memory telemetry, without cache-bypass recovery, and without an acceptance aggregator.
  - Standard GitHub-hosted runners (`ubuntu-22.04` / `windows-latest` / `macos-latest`) have limited root disk (~14–20 GB free) and 7–16 GB RAM; unrestricted parallel Rust LTO/codegen + debug+release accumulation in a single job risks disk exhaustion, OOM `SIGKILL` (exit `137`), cache bloat (>10 GB GitHub cache limit), and timeout termination.
  - `rust-poc.yml` also lacked `concurrency` cancellation, failure artifact/diagnostic upload, and separation between CI verification and release publication.
- **No Raw Runner SIGKILL (`137`) / Disk-Full Crashes Observed in Recent History**: Note that none of the inspected runs (`47904781163`..`46827150245`) terminated with exit `137` or `143` because `rust-poc.yml` had `0` runs prior to `main` branch wiring; the resource-exhaustion defects were caught proactively by inspecting `rust-poc.yml` and measuring the 28.5 GB `rust/target` footprint.

---

## 4. Verification Method
1. `pnpm lint` verified locally (exit `0`, 0 errors).
2. Rebuilt `.github/workflows/rust-ci.yml` (Jobs A–K) and `.github/workflows/rust-release.yml` (replacing monolithic `rust-poc.yml`) validated via YAML parser (`yaml.safe_load`) and local execution of equivalent job commands (`cargo fmt --check`, `cargo clippy`, `cargo test --workspace`, `cargo audit`, `updater_e2e.sh`, `package_linux.sh`, `verify-zero-mock.mjs`).
3. Remote GitHub Actions acceptance runs await explicit user authorization to push to `main` (or a controlled test branch).
