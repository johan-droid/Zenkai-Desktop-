# Zenkai Desktop — macOS Native Rust Release Readiness

**Date:** 2026-12-18  
**Branch:** `maintenance/v1.3.1`  
**Scope:** Repository inspection of the native Rust (`zenkai-ui`) macOS build and distribution pipeline against official Apple, Rust, Tauri, and Homebrew documentation.  
**Status:** **EXPERIMENTAL — NOT PRODUCTION-READY FOR GENERAL DISTRIBUTION**

> **Important Scope Notice:** No physical macOS host was used in this assessment. No macOS runtime, GUI, playback, updater, signing, or notarization tests were executed locally. All statements below about repository configuration are verified directly from repository source files and workflows; distribution requirements are grounded in official Apple, Rust, and Homebrew documentation accessed on 2026-12-18.

---

## 1. Executive Summary

Zenkai Desktop's native Rust macOS artifact (`zenkai-desktop-rust-<version>-macos-arm64.tar.gz`) is **experimental only** and **must not** be advertised as a production-supported macOS installer.

Specifically, the shipped macOS artifact:
1. Targets **`aarch64-apple-darwin` (Apple Silicon `arm64`) only** — Intel (`x86_64`) is neither built nor tested on the native Rust track.
2. Is **unsigned, unnotarized, and unstapled**, and omits Hardened Runtime configuration.
3. Bundles **zero `.dylib` dependencies** (relies on an external Homebrew `mpv` installation and `DYLD_FALLBACK_LIBRARY_PATH` resolution rather than self-contained `Contents/Frameworks/` bundling).
4. Has **no interactive macOS GUI, playback, or Gatekeeper acceptance test evidence**.

---

## 2. Repository Implementation Inspection

### 2.1 Architectures & Rust Toolchain
- **CI & Release Workflows:** Both [`.github/workflows/rust-ci.yml`](../../.github/workflows/rust-ci.yml) (`macos-acceptance`, lines 463–474) and [`.github/workflows/rust-release.yml`](../../.github/workflows/rust-release.yml) (`build-macos`, lines 376–405) target **`aarch64-apple-darwin`** exclusively on `macos-latest` with Rust toolchain `1.98.1`.
- **Intel (`x86_64-apple-darwin`):** Excluded from both native Rust workflows. (Note: legacy Electron [`electron-builder.yml`](../../electron-builder.yml) lines 54–65 still lists `arch: [universal]` for `dmg`/`zip`, which is not built by `rust-release.yml`.)
- **Deployment Target:** No `MACOSX_DEPLOYMENT_TARGET` environment variable or Cargo linker flag is configured in `rust/` or `.github/workflows/rust-*.yml`; builds inherit the GitHub-hosted `macos-latest` runner's Xcode SDK / `rustc` default.

### 2.2 Bundle Structure & `Info.plist`
In `.github/workflows/rust-release.yml` (lines 436–449):
- Copies `zenkai-ui` to `Zenkai Desktop.app/Contents/MacOS/zenkai-desktop`.
- Copies `out/renderer/` to `Zenkai Desktop.app/Contents/MacOS/renderer/`.
- Writes a minimal `Contents/Info.plist` containing only 4 keys: `CFBundleExecutable`, `CFBundleIdentifier` (`app.zenkai.desktop.native`), `CFBundleName`, and `CFBundleVersion`.
- **Missing standard bundle metadata:** `CFBundleShortVersionString`, `CFBundlePackageType` (`APPL`), `CFBundleIconFile`, `LSMinimumSystemVersion`, `NSHighResolutionCapable`, and `CFBundleURLTypes` (for `zenkai://` deep links).
- Packages the `.app` inside a `.tar.gz` archive (`zenkai-desktop-rust-<version>-macos-arm64.tar.gz`) rather than a signed/notarized `.dmg` or `.pkg`.

### 2.3 `libmpv` Dependency & Dynamic Library Resolution
- [`rust/crates/zenkai-media/src/mpv.rs`](../../rust/crates/zenkai-media/src/mpv.rs) (lines 121–123) dynamically loads `libmpv` via `libloading::Library::new` using `"libmpv.2.dylib"` and `"libmpv.dylib"`.
- In CI (`rust-ci.yml` lines 525–526 and `rust-release.yml` lines 419–420), the runner executes `brew install pkg-config ffmpeg mpv` and sets `DYLD_FALLBACK_LIBRARY_PATH=$(brew --prefix)/lib` before running `--probe`.
- The packaged `.tar.gz` **does not** copy `libmpv.2.dylib` or its transitive FFmpeg/codec `.dylib` dependencies into `Zenkai Desktop.app/Contents/Frameworks/`, nor does it rewrite Mach-O `@rpath` / `LC_LOAD_DYLIB` install names (`install_name_tool`).
- Consequently, on a clean user Mac without Homebrew `mpv` installed, `libmpv` discovery fails (`MpvError::LibraryMissing`). Even with Homebrew installed, macOS GUI apps launched via Finder/LaunchServices do not inherit shell `DYLD_FALLBACK_LIBRARY_PATH`, and Hardened Runtime strips `DYLD_*` environment variables unless explicitly disabled.
- Additionally, [`rust/crates/zenkai-core/src/updater.rs`](../../rust/crates/zenkai-core/src/updater.rs) (`validate_standard_payload_dir`, line 1414, called from `extract_and_validate_archive`, line 1543) currently passes `allow_dll_companions = false` for `target_os == "macos"` and only handles `Contents/MacOS/{zenkai-desktop, renderer/}` and `Contents/Info.plist` — it does not yet extract or roll back `Contents/Frameworks/*.dylib` or `_CodeSignature/`.

### 2.4 Code Signing, Hardened Runtime, Entitlements & Notarization
- **Code Signing:** Not configured in `rust-release.yml` or `rust-ci.yml`. (`rust-ci.yml` line 556 only prints `command -v codesign && xcrun notarytool --version` without signing any binary.)
- **Hardened Runtime & Notarization:** Not configured on the Rust build pipeline. No `codesign --options runtime`, `xcrun notarytool submit`, `xcrun stapler staple`, or `spctl --assess` steps exist in `rust-release.yml`.
- **Entitlements:** [`resources/entitlements.mac.plist`](../../resources/entitlements.mac.plist) exists solely for the legacy Electron `electron-builder.yml` (`com.apple.security.cs.allow-jit` and `com.apple.security.network.client`). No Rust/WRY-specific entitlements file is wired into `rust-release.yml`.
- **Cross-Compilation:** Rust cannot cross-compile and code-sign a production macOS `.app` bundle from Linux with Apple's toolchain; building, linking against macOS frameworks (`WebKit`, `AppKit`, `Metal`), signing (`codesign`), and notarizing (`notarytool`/`stapler`) require a macOS host with Xcode / Command Line Tools.

---

## 3. Official Apple, Rust, Tauri & Homebrew Requirements

| Requirement | Official Rule & Impact on Zenkai Desktop | Primary Source (Accessed 2026-12-18) |
|---|---|---|
| **Developer ID Application Certificate** | Software distributed outside the Mac App Store must be signed with an Apple-issued **Developer ID Application** certificate inside a macOS Keychain. Unsigned builds are blocked by Gatekeeper. | [Apple Developer — Creating distribution-signed code for the Mac](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac) |
| **Hardened Runtime** | **Mandatory** for notarization (`codesign --options runtime`). Protects against code injection, unsigned executable memory, and library hijacking, and restricts `DYLD_*` env vars. | [Apple Developer — Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime) |
| **Entitlements** | Signed exceptions under Hardened Runtime must be declared in an `.entitlements` plist. If loading unbundled/external `.dylib`s (e.g., Homebrew `libmpv`), `com.apple.security.cs.disable-library-validation` would be needed (weakening security); bundling and re-signing `libmpv` + deps under the same Team ID avoids this. | [Apple Developer — Entitlements](https://developer.apple.com/documentation/bundleresources/entitlements) |
| **App Sandbox** | Kernel-enforced isolation; mandatory for Mac App Store, optional for Developer ID direct distribution. Currently unused by Zenkai Desktop. | [Apple Developer — App Sandbox](https://developer.apple.com/documentation/security/app-sandbox) |
| **Notarization (`notarytool`)** | All Developer ID-signed macOS apps distributed directly to users must be submitted to Apple's notary service (`xcrun notarytool submit --wait`) using App Store Connect API keys or app-specific credentials. Legacy `altool` is deprecated. | [Apple Developer — Notarizing macOS software before distribution](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) & [TN3147: Migrating to the latest notarization tool](https://developer.apple.com/documentation/technotes/tn3147-migrating-to-the-latest-notarization-tool) |
| **Stapling & Gatekeeper** | Attach the notarization ticket (`xcrun stapler staple "Zenkai Desktop.app"`) so Gatekeeper verifies the app offline on user machines (`spctl --assess --type execute --verbose`). | [Apple Support — Gatekeeper and runtime protection in macOS](https://support.apple.com/guide/security/gatekeeper-and-runtime-protection-sec5599b66df/web) |
| **Universal Binaries vs ARM64** | Universal binaries combine `arm64` and `x86_64` Mach-O slices via `lipo`. Currently `rust-release.yml` builds `arm64` only. | [Apple Developer — Building a universal macOS binary](https://developer.apple.com/documentation/apple-silicon/building-a-universal-macos-binary) |
| **Rust macOS Target Tiers** | `aarch64-apple-darwin` is **Tier 1 with host tools** (min macOS 11.0 Big Sur). `x86_64-apple-darwin` is **Tier 2 with host tools** (min macOS 10.12 Sierra). | [Rust Platform Support](https://doc.rust-lang.org/nightly/rustc/platform-support.html) & [Rust `apple-darwin` targets](https://doc.rust-lang.org/nightly/rustc/platform-support/apple-darwin.html) |
| **Tauri / WRY Signing Reference** | Tauri's `wry`/`tao` desktop stack signs nested frameworks/binaries inside-out, enables Hardened Runtime, notarizes via App Store Connect API keys (`APPLE_API_KEY` / `APPLE_CERTIFICATE`), and staples the bundle. | [Tauri v2 — macOS Code Signing](https://v2.tauri.app/distribute/sign/macos/) |
| **Homebrew `mpv` Dependency** | Homebrew provides `mpv` bottles for Apple Silicon macOS, intended as a user-installed package—not a redistributable `.app` payload without relinking all transitive `.dylib`s via `otool -L` / `install_name_tool`. | [Homebrew Formulae — `mpv`](https://formulae.brew.sh/formula/mpv) |

---

## 4. Exact Blockers to Production macOS Distribution

To promote macOS from **Experimental** to **Production Supported**, every one of the following blockers must be resolved and verified on real macOS hardware:

1. **No Developer ID Signing or Secrets Configured:** Obtain an Apple Developer Program membership, provision a `Developer ID Application` certificate (`.p12`) and App Store Connect API key (`.p8`), and store them in GitHub Actions secrets.
2. **Missing Hardened Runtime & Signing Pipeline:** Sign all Mach-O binaries and nested `.dylib`s inside-out with `codesign --force --timestamp --options runtime --entitlements ...` in `rust-release.yml`.
3. **Missing Notarization & Ticket Stapling:** Submit the signed archive/DMG with `xcrun notarytool submit --wait`, staple the `.app`/`.dmg` with `xcrun stapler staple`, and gate CI on `codesign --verify --deep --strict` and `spctl --assess`.
4. **Unbundled `libmpv` Dependency:** Either bundle `libmpv.2.dylib` + its transitive `.dylib` tree inside `Contents/Frameworks/` with rewritten `@executable_path/../Frameworks` install names (and update `updater.rs` to extract/sign/preserve `Contents/Frameworks/` and `_CodeSignature/`), or explicitly retain the Homebrew prerequisite if compatible with Hardened Runtime library validation.
5. **Incomplete `Info.plist` & Explicit `MACOSX_DEPLOYMENT_TARGET`:** Populate `CFBundleShortVersionString`, `CFBundlePackageType`, `LSMinimumSystemVersion` (`11.0` for `arm64`), `NSHighResolutionCapable`, `CFBundleIconFile`, and `CFBundleURLTypes`, and pin `MACOSX_DEPLOYMENT_TARGET` explicitly.
6. **Zero Physical macOS GUI / Playback / Gatekeeper Verification:** Interactive launch from Finder on a clean non-developer Mac (without Homebrew/Xcode), Metal/MoltenVK WebGPU verification, `libmpv` audio/video playback, fullscreen/volume controls, and quarantine-attribute Gatekeeper acceptance (`xattr -w com.apple.quarantine ...`) have not been executed.
7. **Intel (`x86_64`) Support Decision:** Explicitly decide whether Intel macOS remains excluded (`arm64`-only) or requires a dual-arch universal build (`x86_64-apple-darwin` + `lipo`).

---

## 5. Reproducible macOS-Host QA Checklist (For Future Qualification)

When a physical Apple Silicon Mac (clean user account, without developer tools or Homebrew `DYLD_*` overrides) becomes available:

1. **Gatekeeper & Quarantine Check:**
   - Download the signed/notarized `.dmg` or `.tar.gz` via Safari/curl (preserving `com.apple.quarantine`).
   - Run `codesign --verify --deep --strict --verbose=2 "/Applications/Zenkai Desktop.app"`.
   - Run `spctl --assess --type execute --verbose=4 "/Applications/Zenkai Desktop.app"`.
   - Launch from Finder by double-clicking — confirm zero *"unidentified developer"* or *"damaged"* prompts.
2. **Clean Runtime & `libmpv` Resolution:**
   - Run without `DYLD_FALLBACK_LIBRARY_PATH` set: `"/Applications/Zenkai Desktop.app/Contents/MacOS/zenkai-desktop" --version`, `--self-check`, `--probe`.
   - Confirm `libmpv_available=true` and `wgpu` Metal adapter reports `init=true wgsl=true`.
3. **Interactive GUI & Playback:**
   - Navigate `/`, `/settings`, `/downloads`.
   - Play a local video fixture: verify video rendering, audio output, seek, pause/resume, volume slider, mute/unmute, fullscreen entry/exit (`F` key + button), and clean quit (zero orphaned processes).
4. **Signed Archive OTA (If Enabled on macOS):**
   - Verify `Zenkai Desktop.app` archive OTA preserves valid signature/frameworks or fails closed cleanly if bundle signing cannot be preserved across partial swaps.
