# Zenkai Desktop — Test Execution Log (ZD-QA)

**Date**: 2026-12-14  
**Host**: Linux x86_64 (`AMD Ryzen 5 5500U / RADV RENOIR 1002:164c`), Node `v24.22.1`, pnpm `12.29.0`.

---

## Executed Verification Runs

| Suite / Command | Result | Scope & Observed Counts |
|---|---|---|
| `COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm install --frozen-lockfile` + `node node_modules/electron/install.js` | **PASS** | 456 packages installed from lockfile; Electron `v45.3.2` binary installed after pnpm build-script skip was diagnosed |
| `COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm typecheck` | **PASS** | `tsc --noEmit` — 0 errors |
| `COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm lint` | **PASS** | `eslint .` — 0 errors |
| `COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm build` | **PASS** | `electron-vite build` (`out/main/index.js`, `out/preload/index.js`, `out/renderer/`) |
| `COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm test` | **PASS** | Vitest `v5.1.0`: **43/43** files, **298/298** tests passed in 3.55s |
| `node scripts/verify-zero-mock.mjs` | **PASS** | 311 production source & build files inspected |
| `COREPACK_ENABLE_DOWNLOAD_PROMPT=0 pnpm audit --prod` | **PASS** | `No known vulnerabilities found` |
| Playwright Electron Core (`app`, `shell`, `home-layout`, `integrated-renderer`, `qa-workflows`) | **PASS** | **20/20** passed (1.1m) under `xvfb-run` |
| Playwright Electron GPU & Media (`webgpu-hardware`, `webgpu-benchmark`, `decoder-benchmark`, `sustained-playback`, `device-loss-recovery`) | **PASS** | **7/7** passed (1.2m) on AMD RADV / VA-API |
| Playwright Electron Updater (`ota-updater-lifecycle`, `update-notification`, `windows-ota-lifecycle`) | **PASS** | **15/15** passed (13.7s); note live v1.0.4 discovery telemetry showed `Update Available: false` |
| `cargo test --manifest-path rust/Cargo.toml --workspace` | **PASS** | **78/78** tests passed (0 failed, 0 ignored) across `zenkai-api`, `zenkai-core`, `zenkai-gpu`, `zenkai-media`, `zenkai-ui` |
| `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | **PASS** | 0 errors, 0 warnings |
| `bash rust/scripts/package_linux.sh` | **PASS** | **24/24** packaging checks passed (`.deb`, `.tar.gz`, `.AppImage` built & verified in `rust/target/dist`) |
| `node scripts/qa-doctor.mjs` | **PASS (WARN)** | Host toolchain & registries pass; warns `release-test/linux-unpacked` missing & `0` screenshots in `qa/screenshots/` |
| `node scripts/validate-qa-registry.mjs` (Phase 1 Before) | **FAIL (20 errors)** | 20 referenced `qa/screenshots/*.png` files did not exist on disk |
| `env -u ELECTRON_RUN_AS_NODE xvfb-run -a node scripts/qa/capture-registry-screenshots.mjs` | **PASS** | Captured 14 real Electron `1280x800` screenshots in `qa/screenshots/` |
| `node scripts/validate-qa-registry.mjs` (Phase 2 After) | **PASS** | **37/37** features, **58/58** components, **20/20** gates validated (0 errors) |
| `node scripts/qa/zd-qa-controller.mjs --fixture-demo` | **PASS** | 2 iterations, 1 fixture-only repair, targeted+related pass, unexplained `UNKNOWN` escalated, 500ms timeout cleanup verified |
| `tests/e2e/gpu-lifecycle-verification.spec.ts` | **PASS** | 5/5 init→shader→display→dispose cycles (`[64, 191, 128, 255]`) on AMD RADV RENOIR + unsupported `requiredLimits` rejected |
| `scripts/qa/run-endurance.mjs` (`30m-4k-anime4k`, `30m-switch` @ 15s) | **PASS (Sample)** | 15s bounded AMD RADV runs completed (`0` dropped, `0` crashes, `resourceCleanup: true`); full 30m–6h runs `NOT TESTED` |
| `node scripts/qa/zd-qa-controller.mjs --dry-run` | **PASS** | Emitted `qa/reports/zd-qa-evidence.json` |
| `node scripts/qa/validate-controller-real-repo.mjs` (Phase 3) | **PASS** | Disposable git repo: 10-step fault→diff→repair→regression→gate loop + 7 guardrails (`UNKNOWN`, duplicate, timeout+`ESRCH` cleanup, budget exhaustion, post-repair regression revert) |
| `scripts/qa/run-endurance.mjs` (`30m-4k-anime4k` @ 10s, Phase 3) | **PASS (Sample)** | Real WGSL output readback (`606/606` frames, `[64, 191, 128, 255]`) + thermals (`amdgpu_temp1: 49–50°C`); full 30m–6h runs `NOT TESTED` |
| `node scripts/qa/generate-release-certification.mjs` (Phase 3) | **PASS** | Generated machine-readable `qa/reports/release-certification.json` (verdict: `NOT READY`) |
| `cargo check --release -p zenkai-ui` (no keys) + ephemeral `ZENKAI_UPDATE_PUBLIC_KEY_B64` check (Phase 5) | **PASS** | Fails closed (`E0080`) without keys; compiles with 32-byte Ed25519 key; `updater_acceptance` 2/2 passed |
| `node scripts/qa/test-certification-invariants.mjs` (Phase 5) | **PASS** | 6/6 negative invariant tests + positive baseline validation passed |
| Full Playwright Electron E2E (`playwright test`, Phase 5) | **PASS** | **43/43** passed (1.4m) under `xvfb-run` |
