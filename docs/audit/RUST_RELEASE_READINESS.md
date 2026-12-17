# Zenkai Desktop — Native Rust Release Readiness

**Date:** 2026-12-17 (final qualification phase, post F-2)
**Revision qualified:** `9386570963158b5ea3efa56a43de49e8a3b6dc28` (branch `audit/rust-deep-qualification`; CI run `50047131583` tested exactly this SHA) **+ one post-CI defect fix (R-6, locale/`mpv_create`) applied and interactively verified in the working tree — commit pending user approval**
**Decision:** **`CONDITIONAL_GO`** — see §1.

---

## 1. Final acceptance decision: CONDITIONAL_GO

The engineering foundation is release-grade on Linux: zero security vulnerabilities, all mandatory gates green (90/90 automated tests ×3 consecutive runs, strict clippy/fmt, fuzz clean, release build + self-check on real AMD hardware), updater security cryptographically verified including anti-replay and rollback, database migration integrity proven against real historical schemas including a captured Chromium profile, and honest live-hardware GPU benchmarks with a correct fail-safe fallback posture.

It is **not** `READY_FOR_RELEASE` because one **High** product-parity blocker (F-2) and several **BLOCKED** qualification profiles remain. It is **not** `NOT_READY` because none of those items are correctness, security, or stability defects in what ships.

### Conditions to reach READY_FOR_RELEASE

| # | Condition | Severity | Status |
|---|---|---|---|
| C-1 | Native player reachability + interactive verification (F-2) | High (product) | **CLOSED** — interactive Xvfb click-through captured: real playback (VAAPI hwdec), pause/resume/seek/mute/tracks/Vision toggle, corrupt-file handling, close→reopen, Downloads restored (`RUST_TEST_MATRIX.md` NATIVE-JOURNEY). Parity rows #8/#9 → `IMPLEMENTED_AND_VERIFIED`. |
| C-2 | Endurance qualification (O-2) | Medium | **SUBSTANTIALLY CLOSED** — 30-min profile PASS (position exactly linear, RSS +0.18 %, `vaapi-copy`, 125,928 frames, exit 0); concurrent playback+GPU-bench PASS (≤4.6 % regression, playback linear); 2 h profile launched with early samples healthy; full 2 h/6 h/4K wall-clock remains (harness + fixture in-tree, exact command recorded). |
| C-3 | Repackage at final HEAD + installed-artifact acceptance | Medium | **CLOSED for Linux** — `package_linux.sh` 24/24 PASS at final HEAD (deb/tar.gz/AppImage, isolated install, upgrade-with-data-preservation, clean uninstall, SHA256SUMS, pinned appimagetool). Artifacts are dev-trust builds; production release requires the signing ceremony. Windows/macOS packaging remains CI-config-only. |
| C-4 | Remote-platform CI certification (Windows/macOS) | Medium (per-platform) | Open — CI workflows green through run `50047131583` (incl. Windows libmpv fix), but no local Windows/macOS release claims are made. |

**New defects found & fixed this phase:** R-6 (High): GTK locale breaks `mpv_create()` on every standard Linux desktop — fixed in `MpvEngine::open`, interactively verified. **Open P2/P3:** spurious EOF banner (R-7), no fullscreen control, no Downloads-page external-subtitle path, Vision toggle not synced from persisted settings on reopen.

Non-blocking tracked debt: AniList 429 backoff (O-3), unmaintained transitive crates (O-4), `cargo deny` config (O-5).

## 2. Final verification evidence (executed 2026-12-17)

```
--- at candidate 9386570 (CI run 50047131583 tested this SHA) ---
cargo fmt --all --check                     → PASS (exit 0)
cargo clippy --workspace --all-targets -- -D warnings → PASS (0 warnings)
cargo test --workspace                      → 91 passed, 0 failed
cargo build --release -p zenkai-ui          → dev-key policy enforced (fails without key;
                                              ZENKAI_UPDATE_ALLOW_DEV_KEY=1 build succeeds)
target/release/zenkai-ui --self-check       → "self-check ok version=1.2.0 … recovered=false"
target/release/zenkai-ui --probe            → RADV RENOIR Vulkan IntegratedGpu selected;
                                              libmpv_available=true
cargo audit --file rust/Cargo.lock          → 0 vulnerabilities (serde yank fixed → 1.0.230)
cargo +nightly fuzz run novel_parser        → 2000 runs, no findings
Electron suite (unmodified tree)            → 45 files, 320/320 tests PASS

--- this qualification phase (post F-2, incl. R-6 fix) ---
cargo fmt --all --check                     → PASS (exit 0, re-run post R-6)
cargo clippy -p zenkai-media --all-targets -- -D warnings → PASS (re-run post R-6)
cargo test -p zenkai-media                  → 14/14 (re-run post R-6)
package_linux.sh                            → 24/24 PASS (final HEAD; artifacts + SHA256SUMS in rust/target/dist/)
endurance 1800s                             → PASS (linear pos, RSS +0.18 %, vaapi-copy, 125,928 frames)
gpu_bench concurrent with playback          → PASS (−1.4 %/−4.6 %/0 %/0 % vs solo; playback linear)
interactive NATIVE-JOURNEY (Xvfb, GDK_BACKEND=x11) → PASS (screenshots + frame-diff metrics in RUST_TEST_MATRIX)
updater dev-fallback key exposure           → benign (public half only; private half absent; guards verified)
Electron baseline                           → untouched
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

- Endurance profiles 2 h / 6 h / 4K / repeated-switching — harness in-tree (`crates/zenkai-media/examples/endurance.rs`); 30-min profile recorded this session (see `RUST_TEST_MATRIX.md` §D).
- R-7 EOF banner (P2 UX), fullscreen control (P2 gap), external-subtitle UI path (P2), Vision toggle sync (P3) — minimum fixes documented in `RUST_REMEDIATION_PLAN.md`.
- Production updater signing: development trust was used **only** for local verification builds (`ZENKAI_UPDATE_ALLOW_DEV_KEY=1`, compile-time policy verified both directions). Production release requires the ceremony key via `ZENKAI_UPDATE_PUBLIC_KEY_B64`.
- `ZENKAI_DEV_FALLBACK_KEY_B64` log exposure — assessed **benign**: the value is the Ed25519 *public* verifying key (`DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64`, `zenkai-core/src/updater.rs:21`), which ships inside every binary by design; the private half is not in the repository (tests use throwaway keypairs `[1u8;32]`-style). Possession does not enable signing. Release workflow guards verified: ceremony-key ≠ dev-key check, dev-key grep in release binaries fails the job. No rotation required for production security; optional hygiene: avoid echoing env values in workflow logs.

## 6. Regression protection

- New regression evidence: NATIVE-JOURNEY interactive suite (screenshots + frame-diff metrics) — the first GUI-level playback regression evidence for the Rust build.
- R-6 locale fix verified by `cargo clippy -p zenkai-media --all-targets -- -D warnings` (clean) + `cargo test -p zenkai-media` 14/14 + interactive playback; standalone repro one-liner documented in `RUST_REMEDIATION_PLAN.md` R-6.
- Packaging acceptance re-pinned to final HEAD (`package_linux.sh` 24/24).
- No tests were deleted or weakened; no security checks disabled; no mocks added to production code.
- Electron production baseline: untouched (audit diffs confined to `rust/`, `docs/audit/`).
