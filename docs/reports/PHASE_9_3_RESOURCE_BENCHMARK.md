# Phase 9.3 — Resource Benchmark & Controls

## 1. Local Empirical Measurements
Measured on the development host (`Pop!_OS 24.04`, 12 logical CPUs, 14 GiB RAM, 14 GiB Swap, 146 GiB root disk with 20 GiB free):

| Artifact / Directory | Measured Size | Implication for GitHub-Hosted Runners (~14–20 GiB Free Disk) |
|---|---|---|
| `rust/target/debug` | **25 GB** | Exceeds standard runner free disk if combined with release builds and multi-binary E2E in a single job. |
| `rust/target/release` | **3.5 GB** | Manageable when isolated into dedicated release/packaging jobs with `CARGO_INCREMENTAL=0`. |
| `rust/target/dist` | **34 MB** | Final `.deb` + `.tar.gz` + `.AppImage` deliverables are compact once intermediate build dirs are not duplicated. |

---

## 2. Resource Controls Implemented in `rust-ci.yml` & `rust-release.yml`

1. **Bounded Parallelism (`CARGO_BUILD_JOBS=2`)**:
   - Caps simultaneous `rustc` / LLVM codegen workers at 2 to prevent OOM `SIGKILL` (exit `137`) on 7–16 GiB RAM runners.
2. **Incremental Cache Disabled (`CARGO_INCREMENTAL=0`)**:
   - Eliminates multi-GB `target/*/incremental` directories in ephemeral CI jobs and prevents cache bloat past GitHub's 10 GB cache limit.
3. **Workload Isolation**:
   - Separated static checks (`Job B`), unit/integration tests (`Job C`), security audit (`Job D`), updater E2E (`Job E`), GUI tests (`Job G`), and packaging (`Job H`) into independent jobs so no single runner accumulates debug + 3x release + `cargo-audit` source builds simultaneously.
4. **Pre-Built Security Tooling**:
   - Replaced `cargo install cargo-audit --locked` (compiling ~150 crates from source on every run) with `taiki-e/install-action@cargo-audit`.
5. **Process & Disk Hygiene**:
   - `if: always()` cleanup kills lingering `zenkai-ui` / `Xvfb` child processes and prunes disposable `incremental/` directories; `df -h /` and `free -h` are logged before/after heavy steps.
6. **Explicit Timeouts**:
   - `10m` (Job A), `15m` (Job D), `20m` (Jobs B, F), `25m` (Jobs C, G, H), `30m` (Jobs E, I, J), `5m` (Job K).
