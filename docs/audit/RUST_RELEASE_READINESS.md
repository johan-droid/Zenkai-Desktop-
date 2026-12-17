# Zenkai Desktop — Native Rust Release Readiness

**Date:** 2026-12-17
**Revision qualified:** `78df7188d34d31d04d143581f2e61c0cd8a9c9e5` (audit branch `audit/rust-deep-qualification`)
**Decision:** **`CONDITIONAL_GO`** — see §1.

---

## 1. Final acceptance decision: CONDITIONAL_GO

The engineering foundation is release-grade on Linux: zero security vulnerabilities, all mandatory gates green (90/90 automated tests ×3 consecutive runs, strict clippy/fmt, fuzz clean, release build + self-check on real AMD hardware), updater security cryptographically verified including anti-replay and rollback, database migration integrity proven against real historical schemas including a captured Chromium profile, and honest live-hardware GPU benchmarks with a correct fail-safe fallback posture.

It is **not** `READY_FOR_RELEASE` because one **High** product-parity blocker (F-2) and several **BLOCKED** qualification profiles remain. It is **not** `NOT_READY` because none of those items are correctness, security, or stability defects in what ships.

### Conditions to reach READY_FOR_RELEASE

| # | Condition | Severity | Reference |
|---|---|---|---|
| C-1 | Native player reachability from the shipped UI (F-2): **largely resolved** — `zenkai.player.*` is now wired into Watch/Movie/Downloads pages (see `RUST_REMEDIATION_PLAN.md` O-1 resolution). Remaining: interactive Xvfb click-through capture to upgrade parity rows from `IMPLEMENTED_UNVERIFIED` to `IMPLEMENTED_AND_VERIFIED`. | High (product) | `RUST_DEEP_AUDIT.md` §3.5, `RUST_PRODUCT_PARITY.md` #8 |
| C-2 | Endurance qualification (O-2): 30-min profiles per resolution, 2 h continuous, 6 h extended, plus concurrent playback+enhancement. Executed subset (4-min 1080p, flat RSS, vaapi hwdec) is healthy. | Medium | `RUST_TEST_MATRIX.md` §D/§E |
| C-3 | Repackage at final HEAD and re-run installed-artifact acceptance (`.deb`/`.AppImage`/`.tar.gz`, isolated HOME, Xvfb captures) — historical PASS is pinned to `ca6b03b`, not this revision. | Medium | `RUST_TEST_MATRIX.md` §G |
| C-4 | Remote-platform CI certification (Windows/macOS runners) for any non-Linux release claim. | Medium (per-platform) | `RUST_TEST_MATRIX.md` §F-20 |

Non-blocking tracked debt: AniList 429 backoff (O-3), unmaintained transitive crates (O-4), `cargo deny` config (O-5).

## 2. Final verification evidence (executed 2026-12-17)

```
cargo fmt --all --check                     → PASS (exit 0)
cargo clippy --workspace --all-targets -- -D warnings → PASS (0 warnings)
cargo test --workspace                      → 90 passed, 0 failed (×3 consecutive runs)
cargo build --release -p zenkai-ui          → dev-key policy enforced (fails without key;
                                              ZENKAI_UPDATE_ALLOW_DEV_KEY=1 build succeeds)
target/release/zenkai-ui --self-check       → "self-check ok version=1.2.0 … recovered=false"
target/release/zenkai-ui --probe            → RADV RENOIR Vulkan IntegratedGpu selected;
                                              libmpv_available=true
cargo audit --file rust/Cargo.lock          → 0 vulnerabilities (serde yank fixed → 1.0.230)
cargo +nightly fuzz run novel_parser        → 2000 runs, no findings
Electron suite (unmodified tree)            → 45 files, 320/320 tests PASS
Electron baseline protection                → 0 uncommitted changes in src/tests/server/package.json;
                                              audit changes confined to rust/ + docs/audit/
```

## 3. Platform certification

| Platform | Status | Basis |
|---|---|---|
| Linux x86_64 (AMD RADV RENOIR iGPU) | **Tested on physical hardware** | All gates + live GPU benchmark (§4) + 4-min 1080p playback endurance (vaapi-copy hwdec, flat RSS) + Xvfb self-check. "Physically Verified" applies to this machine only. |
| Linux x86_64 (NVIDIA / other AMD) | Structurally tested | wgpu/libmpv are vendor-agnostic; no physical run here. |
| Windows x86_64 | Unit tested | Cross-platform paths present (mpv-2.dll, path handling); CI workflow configured, not run remotely this session. |
| macOS (Intel) | Unit tested | CI workflow configured (`macos-15-intel`); not run remotely this session. |

## 4. Real-hardware GPU enhancement measurements (AMD Lucienne / RADV RENOIR, Mesa 26.1.6)

| Input | fps | Verdict |
|---|---|---|
| 1280×720 | 62.8 | Real-time |
| 1920×1080 | 30.4 | Marginal real-time |
| 2560×1440 | 9.6 | **Not real-time** |
| 3840×2160 | 4.1 | **Not real-time** |

**No real-time 4K/8K enhancement claim is supportable on this hardware.** The production path is fail-safe (shader/device failure falls through to the unenhanced frame), which is the correct behavior; user-facing copy must not promise real-time 4K enhancement.

## 5. Remaining blockers & how to clear them

- F-2 (High): native player UI reachability — **wired** (O-1 resolved at bridge + UI level); interactive Xvfb capture remains.
- Endurance profiles — procedure in `RUST_REMEDIATION_PLAN.md` O-2 (harnesses kept in-tree: `crates/zenkai-media/examples/endurance.rs`, `crates/zenkai-gpu/examples/gpu_bench.rs`).
- Packaging re-run — `rust/scripts/package_linux.sh` + acceptance steps from `docs/reports/FINAL_PLATFORM_ACCEPTANCE.md`, re-pinned to final HEAD.
- Production updater signing: development trust was used **only** for the local verification build (`ZENKAI_UPDATE_ALLOW_DEV_KEY=1`, debug-only by policy). Production release requires the ceremony key via `ZENKAI_UPDATE_PUBLIC_KEY_B64`; the compile-time policy (verified in both directions this audit) makes accidental dev-trust release builds impossible.

## 6. Regression protection

- New regression test: `zenkai-media::tests::add_external_subtitle_rejects_idle_core_with_descriptive_error`.
- Hardened E2E: subtitle attach retry/re-arm in `crates/zenkai-ui/tests/stremio_remote_e2e.rs`.
- No tests were deleted or weakened; no security checks disabled; no mocks added to production code.
- Electron production baseline: untouched (0 working-tree changes in protected paths; audit diffs confined to `rust/`, `docs/audit/`).
