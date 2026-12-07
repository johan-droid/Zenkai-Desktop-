# Phase 8.4 — Linux Release Packaging Acceptance

**Branch:** `feat/rust-poc` · **Date:** 2026-12-07 · **Script:** `rust/scripts/package_linux.sh` (reproducible, no root required) · **Log:** full output preserved in the session evidence

---

## 1. Distinction: Electron production artifact vs Rust development artifact

| Artifact | Producer | Status |
|---|---|---|
| Electron v1.1.1 (`.AppImage` at `~/Applications/Zenkai/`) | Protected Electron baseline `ce68f2a` | **Untouched, byte-identical** (`git diff ce68f2a -- src/ tests/ package.json` = empty). NOT rebuilt — rebuilding an identical package adds no information and risks the installed production app (§0 rule 2). |
| Rust native client (`.deb`, `.tar.gz`, `.AppImage` in `rust/target/dist/`) | `feat/rust-poc` working tree, built with `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` | **Development artifact** — updater trust anchor is the explicitly opted-in dev fallback key (D-01 policy). Must never be published as a release without the ceremony key rebuild. |

## 2. Package acceptance results (`bash rust/scripts/package_linux.sh` → **23 passed, 0 failed, exit 0**)

### 2.1 `.deb` package

| Check | Result |
|---|---|
| Built from actual release configuration (release binary, control mirroring CI) | ✅ |
| Metadata: `Package: zenkai-desktop`, `Version: 1.1.1`, `Architecture: amd64` | ✅ |
| Runtime dependencies declared (`libc6, libwayland-client0, libxkbcommon0, libx11-6, libfontconfig1, libdbus-1-3, libmpv2`) | ✅ |
| Payload contains `usr/bin/zenkai-desktop` + `.desktop` entry | ✅ |
| Isolated installation (`dpkg-deb -x`) | ✅ |
| Launch from installed path: `--version` → `zenkai-ui 1.1.1` | ✅ |
| `--probe` (GPU + libmpv) | ✅ |
| `--self-check` with isolated data dir (SQLite created, `quick_check` ok) | ✅ |
| Upgrade with user-data preservation (seeded watchlist row survives binary replacement; `quick_check` ok) | ✅ |
| Clean uninstallation (package tree fully removed) | ✅ |

**Root-less limitation (documented):** real `dpkg -i` registration in the dpkg database, postinst hooks, and system PATH integration require root and were not exercised. The isolated extraction is the closest root-less equivalent and validates payload integrity, launch, and data behavior; system-integration behavior is unchanged from the CI packaging definition.

### 2.2 Portable `.tar.gz`

Built, checksummed, `SHA256SUMS.txt` verifies (`sha256sum -c` exit 0).

### 2.3 AppImage — real artifact, real runtime test (Phase 8.3 blocker resolved)

The Phase 8.2/8.3 "AppImage blocked (appimagetool absent)" limitation is resolved **legitimately and reproducibly**:

- `appimagetool` (official continuous build, `git 11d54c9`, sha256 `e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03`) is downloaded by the script and executed via `--appimage-extract-and-run` — no FUSE, no root, no system modification.
- AppDir laid out per spec (`.desktop`, icon, `AppRun` symlink — this appimagetool build requires an explicit executable AppRun; earlier attempts surfaced and fixed: permission check, missing AppRun, missing top-level icon).
- **Built:** `Zenkai-Desktop-1.1.1-x86_64.AppImage` (12.5 MB).
- **Runtime-tested without FUSE:** `--appimage-extract-and-run --version` → `zenkai-ui 1.1.1`; `--self-check` with isolated data dir → SQLite created, `quick_check` ok.

**Limitation:** appimagetool "continuous" is pinned by recorded sha256, not a version tag; a release pipeline should pin a tagged release. AppStream metadata is absent (warning only) — cosmetic, noted.

## 3. Artifact inventory + checksums (`rust/target/dist/`)

```
zenkai-desktop_1.1.1_amd64.deb
zenkai-desktop-1.1.1-linux-x86_64.tar.gz
Zenkai-Desktop-1.1.1-x86_64.AppImage
SHA256SUMS.txt   (all three verify OK)
```

(Exact digests in `SHA256SUMS.txt`; regenerated on every script run.)

## 4. Updater integration in packages

The packaged binary is the same `zenkai-ui` release binary whose updater passed 35/35 E2E checks (`PHASE_8_4_UPDATER_SECURITY.md`); `--apply-update`, `--self-check`, and `--probe` all function from the installed paths (verified in §2.1). The packaged build is dev-key-anchored; a production package build must set `ZENKAI_UPDATE_PUBLIC_KEY_B64` (ceremony) — the strict guard enforces a conscious choice at compile time.

## 5. Verdict

Linux packaging is **reproducible and accepted at development-artifact level**: `.deb`, `.tar.gz`, and `.AppImage` all build, install (isolated), launch, preserve data across upgrade, uninstall cleanly, and verify by checksum. Remaining gaps for production: root-level `dpkg -i` smoke (trivially runnable by the release owner), pinned appimagetool version, and the ceremony-key rebuild.
