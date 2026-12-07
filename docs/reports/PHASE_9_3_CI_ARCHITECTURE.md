# Phase 9.3 — CI/CD Pipeline Architecture

## 1. Overview
The monolithic `.github/workflows/rust-poc.yml` (which combined static checks, unit tests, release builds, updater E2E, `cargo install cargo-audit`, and multi-platform packaging into a single job per OS) has been replaced by two cleanly separated workflows:

1. **[.github/workflows/rust-ci.yml](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/.github/workflows/rust-ci.yml)** — Modular 11-job CI pipeline (`Jobs A–K`) with `contents: read` least-privilege permissions, `concurrency` cancellation, explicit `timeout-minutes`, `CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0`, bypassable OS/arch/toolchain-keyed caches, and `if: always()` failure diagnostic uploads.
2. **[.github/workflows/rust-release.yml](file:///home/ashutoshsahoo/Downloads/Zenkai%20Desktop/.github/workflows/rust-release.yml)** — Separate tag/dispatch release workflow gated on `vars.ZENKAI_UPDATE_PUBLIC_KEY_B64` (never dev-trust), branch ancestry on `origin/main`, `cancel-in-progress: false`, and explicit opt-in `publish: true` (defaults to `false`).

---

## 2. Job Dependency Graph (`rust-ci.yml`)

```mermaid
flowchart LR
    A["Job A: repo-validation"] --> B["Job B: rust-static"]
    A --> C["Job C: rust-tests"]
    A --> D["Job D: rust-audit"]
    A --> F["Job F: electron-regression"]
    A --> I["Job I: windows-acceptance"]
    A --> J["Job J: macos-acceptance"]

    B --> E["Job E: updater-security"]
    B --> G["Job G: linux-gui (Xvfb)"]
    B --> H["Job H: linux-packaging"]

    B --> K["Job K: acceptance-aggregator"]
    C --> K
    D --> K
    E --> K
    F --> K
    G --> K
    H --> K
    I --> K
    J --> K
```

---

## 3. Job Inventory & Responsibilities

| Job | Name | Runner | Timeout | Core Coverage |
|---|---|---|---|---|
| **A** | `repo-validation` | `ubuntu-22.04` | 10m | `git fsck`, tracked-binary check, secret scan, YAML validation, `Cargo.lock` / `pnpm-lock.yaml` & `cargo metadata --locked` |
| **B** | `rust-static` | `ubuntu-22.04` | 20m | `rustc 1.98.1`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` |
| **C** | `rust-tests` | `ubuntu-22.04` | 25m | Per-crate `cargo test` logs (`zenkai-api`, `zenkai-core`, `zenkai-gpu`, `zenkai-media`, `zenkai-ui`), resource logging, subprocess cleanup |
| **D** | `rust-audit` | `ubuntu-22.04` | 15m | Pre-built `cargo-audit` binary via `taiki-e/install-action@cargo-audit`, `unsafe` inventory |
| **E** | `updater-security` | `ubuntu-22.04` | 30m | Fail-closed trust guard, `updater_acceptance`, `gui_updater_live_https_server_roundtrip_and_rollback`, `rust/scripts/updater_e2e.sh` |
| **F** | `electron-regression` | `ubuntu-22.04` | 20m | `verify-zero-mock.mjs`, `pnpm typecheck`, `pnpm lint`, `pnpm test` (preserves honest failure reporting) |
| **G** | `linux-gui` | `ubuntu-22.04` | 25m | Release build `--version` / `--probe` / `--self-check`, SQLite `PRAGMA quick_check`, `xvfb-run -a` UI tests |
| **H** | `linux-packaging` | `ubuntu-22.04` | 25m | `rust/scripts/package_linux.sh` (`.deb`, `.tar.gz`, pinned `appimagetool` `.AppImage`, `SHA256SUMS`, root-less install/launch) |
| **I** | `windows-acceptance` | `windows-latest` | 30m | Native Windows `ffmpeg`/`mpv`, `cargo test --workspace`, release `--probe`, `.zip` + `SHA256SUMS-windows.txt` |
| **J** | `macos-acceptance` | `macos-latest` (`arm64`) / `macos-13` (`x64`) | 30m | Native macOS `ffmpeg`/`mpv`, `cargo test --workspace`, release `--probe`, `.app` + `.tar.gz`, `codesign`/`notarytool` check |
| **K** | `acceptance-aggregator` | `ubuntu-22.04` | 5m | Maps `needs.*.result` to `PASS` / `FAIL` / `BLOCKED` / `SKIPPED`; never reports `SKIPPED` or `BLOCKED` as `PASS` |

---

## 4. Cache & Recovery Strategy
- **Rust Cache**: `Swatinem/rust-cache@v2` scoped per job role (`shared-key: <job>-<os>-<arch>`), keyed automatically on `Cargo.lock` + Rust toolchain `1.98.1`, with `cache-on-failure: false` to avoid poisoning caches on broken runs.
- **Node/pnpm Cache**: `actions/cache@v4` keyed on `${{ runner.os }}-${{ runner.arch }}-pnpm-store-${{ hashFiles('**/pnpm-lock.yaml') }}`.
- **Cache-Bypass Recovery**: `workflow_dispatch` exposes `inputs.bypass_cache` (`true`/`false`) to force clean cache-miss builds whenever cache corruption is suspected.
