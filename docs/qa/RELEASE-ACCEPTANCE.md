# Zenkai Desktop — Release Acceptance Report (ZD-QA Phase 2)

**Date**: 2026-12-14  
**Host Baseline**: Linux x86_64 (`AMD Ryzen 5 5500U / Radeon Graphics RADV RENOIR 1002:164c`)

---

## 1. Release Gate Summary

| Gate | Status | Evidence |
|---|---|---|
| Static Analysis (`pnpm typecheck`, `pnpm lint`, `cargo clippy -D warnings`) | **PASS** | 0 TypeScript/ESLint errors; 0 Clippy warnings |
| Zero-Mock & Supply Chain (`verify-zero-mock.mjs`, `pnpm audit --prod`) | **PASS** | 311 production files clean; 0 known npm prod vulnerabilities |
| QA Registry Traceability (`node scripts/validate-qa-registry.mjs`) | **PASS** | **Before**: FAIL (20 errors). **After**: PASS (**37/37** features, **58/58** components, **20/20** gates) with genuine Electron screenshots in `qa/screenshots/` |
| Autonomous Controller Validation (`zd-qa-controller.mjs --fixture-demo` & `validate-controller-real-repo.mjs`) | **PASS** | Verified 10-step detect→classify→repair→regression→gate loop in disposable git repo (`qa/reports/zd-qa-real-repo-validation.json`), `UNKNOWN` escalation, duplicate/budget guards, timeout + `ESRCH` process cleanup, and post-repair regression `git checkout` revert |
| Unit & Integration (`pnpm test`, `cargo test --workspace`) | **PASS** | Vitest **43/43** files (**298/298** tests); Rust **78/78** tests |
| Electron Core E2E (`app`, `shell`, `home-layout`, `integrated-renderer`, `qa-workflows`) | **PASS** | **20/20** Playwright tests passed under `xvfb-run` |
| Hardware GPU & Media E2E (`webgpu-hardware`, `webgpu-benchmark`, `decoder-benchmark`, `sustained-playback`, `device-loss-recovery`, `gpu-lifecycle-verification`) | **PASS** (AMD Linux) | **8/8** passed (`VaapiVideoDecoder` 720p–4K, `FFmpegVideoDecoder` fallback, RADV WebGPU + Anime4K, 5-cycle init→shader→display→dispose pixel readback `[64, 191, 128, 255]`, unsupported `requiredLimits` rejection, device-loss recovery) |
| Hardware Endurance (`scripts/qa/run-endurance.mjs`) | **DEFERRED** (30m–6h) | Short 10s–17s AMD RADV samples (`30m-4k-anime4k`, `30m-switch`, `30m-idle`) **PASS** (`0` dropped frames, `0` crashes); all 7 long-duration profiles (`30m-idle`, `30m-1080p`, `30m-4k`, `30m-4k-anime4k`, `30m-switch`, `2h-continuous`, `6h-endurance`) are **DEFERRED** (engineering time redirected toward functional release qualification; partial diagnostic `qa/reports/endurance-30m-idle-1800s.json` preserved). |
| OTA Updater E2E (`ota-updater-lifecycle`, `update-notification`, `windows-ota-lifecycle`) | **PASS** | **15/15** passed (note: live v1.0.4 discovery returned `Update Available: false`) |
| Security Audit (`docs/qa/SECURITY-AUDIT.md`) | **PASS** | 0 open Critical/High findings; SSRF, IPC, CSP, navigation, secret isolation verified |
| CI Electron Provisioning & Hardening (`package.json`, `ci.yml`, `ensure-electron-binary.mjs`) | **PASS** | `postinstall` + `ci.yml` verify `node_modules/electron/dist/electron` and run `validate-qa-registry.mjs` |
| Linux Packaging & Exact Artifact Install/Launch (`rust/scripts/package_linux.sh`, `validate-linux-artifacts.mjs`) | **PASS** (`-devtrust`) | **24/24** packaging checks + SHA-256 verified install, `--version`, `--self-check`, `--probe` (`libmpv_available=true`, RADV Vulkan), uninstall & reinstall for `.deb`, `.tar.gz`, `.AppImage` (`qa/reports/linux-artifact-validation.json`). **Note**: `-devtrust` uses `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` (development trust fallback key), **NOT** production-signed (`ZENKAI_UPDATE_PUBLIC_KEY_B64`). |
| Windows & macOS Packaging / Runtime | **BLOCKED BY ENVIRONMENT** | `.github/workflows/windows-acceptance.yml` audited (historical GH run `45167443559` passed on `2026-11-23` for older SHA `39d03e3`, NOT current `HEAD=061c8c3`); cannot run Windows NSIS/WebView2 on this Linux host. Note: Windows CI on `windows-latest` does **not** certify Windows AMD GPU acceleration (requires separate physical validation). |
| Production-Signed Artifacts & Updater | **NOT TESTED** | Local packages are `-devtrust` (`ZENKAI_UPDATE_ALLOW_DEV_KEY=1`); production ceremony key (`ZENKAI_UPDATE_PUBLIC_KEY_B64`), dev-key rejection, and E2E production-signed updater install/rollback remain to be executed. |
| Intel & NVIDIA Physical GPUs | **DEFERRED (Post-v1.1.1)** | Deferred to a subsequent GPU compatibility milestone per v1.1.1 scope decision; not a v1.1.1 release blocker and **not advertised as certified**. |

---

## 2. First-Release Scope (`v1.1.1`) & Explicit Release Claims

- **Scoped Targets**: **Linux x86_64 (AMD Radeon RADV/VA-API)** + **Windows x86_64**.
- **Explicit Claims Policy**:
  - **Linux**: AMD RADV hardware acceleration validated on tested configuration (`1002:164c`).
  - **Windows**: Supported only after actual Windows runtime acceptance on the release candidate; Windows GPU acceleration advertised only after physical Windows GPU validation.
  - **Intel / NVIDIA GPUs**: Experimental / unverified until physical testing in the post-v1.1.1 compatibility milestone.
  - **Software Fallback**: Verified on Linux (`FFmpegVideoDecoder`); must be verified on Windows during Windows runtime acceptance.
  - **Never ship `-devtrust` artifacts as public production releases.**

---

## 3. Machine-Readable Certification & Final Verdict

- **Machine-Readable Report**: `qa/reports/release-certification.json` (`schemaVersion: 1.2.0`, generated by `scripts/qa/generate-release-certification.mjs`)

**VERDICT: `NOT READY`**

All locally runnable Linux Electron (`43/43` E2E, `43/43` Vitest / `298/298` tests), Rust (`78/78` tests, 0 Clippy warnings), Security, QA Registry, Autonomous Controller, AMD GPU/Media, and Linux `-devtrust` Packaging gates **PASS**. Long-duration endurance (`30m`/`2h`/`6h`) is **DEFERRED**. However, v1.1.1 release certification remains **`NOT READY`** until these **2 remaining mandatory blockers** are closed:
1. **Windows x86_64 Runtime Certification (`BLOCKED`)**: Execute `.github/workflows/windows-acceptance.yml` on `windows-latest` against the release candidate (NSIS install/launch/uninstall, WebView2, media playback + software decoder fallback, OTA update/signature/install/rollback).
2. **Production-Signed Release Artifacts & Updater (`NOT TESTED`)**: Build with `ZENKAI_UPDATE_PUBLIC_KEY_B64` (never `-devtrust`), verify production signature validation rejects dev fallback keys, and test the updater end-to-end with production-signed artifacts (signature verification, update installation, rollback).
