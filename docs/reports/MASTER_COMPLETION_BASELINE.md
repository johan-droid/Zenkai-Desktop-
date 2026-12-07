# Zenkai Master Completion Program — Baseline Report (Phase 9.2)

- **Branch**: `main` (`68c2c807f76669c511a48e886011d71e177e4d9b` at Phase 9.2 entry)
- **Protected Electron Baseline**: `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` (`v1.1.1`)
- **Electron Protected Diff Check**: `git diff ce68f2ace6d0d96e4a729b9bffd66bc459225dc1 -- src tests package.json pnpm-lock.yaml | wc -l` = `0`
- **Development Host**: Pop!_OS 24.04, AMD Ryzen 5 5500U, AMD Lucienne integrated graphics (RADV RENOIR Vulkan), OpenSSL 3.5.9, no passwordless sudo (`sudo -n true` unavailable).

## Workspace Architecture Inventory

### Native Rust Workspace (`rust/Cargo.toml`)
- `zenkai-core`: SQLite v1–v5 storage, Electron Chromium LevelDB/IndexedDB/localStorage migration, OS keyring integration, Ed25519 signed manifest & streaming updater, install lock & rollback, SSRF validation.
- `zenkai-api`: AniList, MangaDex, and bundled home-snapshot fallback (`public/home-data.json`), SSRF redirect protection.
- `zenkai-media`: `libmpv` dynamic loading, MP4/HLS playback, dynamic audio/subtitle track discovery, SRT/ASS parsing & sanitization, partial HLS resume, SSRF media validation.
- `zenkai-gpu`: `wgpu` adapter enumeration, Anime4K presets and CNN x2m compute shader execution & benchmarking.
- `zenkai-ui`: Iced 0.13 native desktop application, novel parser/sanitizer, WCAG AA theme surface, updater UI state machine, `--self-check` health check & target installation with rollback.

## Baseline Verification Snapshot (Phase 9.2 Post-Fix)

| Gate | Command | Result |
|---|---|---|
| Rust formatting | `cargo fmt --manifest-path rust/Cargo.toml --all --check` | PASS (exit 0) |
| Clippy lint | `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` | PASS (0 warnings) |
| Rust workspace tests | `cargo test --manifest-path rust/Cargo.toml --workspace` | PASS (72 passed, 0 failed across 10 test binaries) |
| Workflow YAML syntax | `python3 -c "import yaml; yaml.safe_load(open('.github/workflows/rust-poc.yml'))"` | PASS (`YAML_OK`) |
| Dependency security audit | `cargo audit --file rust/Cargo.lock` | 0 CVEs; 12 allowed warnings (10 unmaintained transitive crates, 2 `lru` 0.12.5 soundness advisories) |
| Production zero-mock gate | `pnpm release:check` | PASS (509 production files inspected) |
| Protected Electron diff | `git diff ce68f2ace6d0d96e4a729b9bffd66bc459225dc1 -- src tests package.json pnpm-lock.yaml \| wc -l` | `0` |

## Known Environmental / External Constraints Entering Phase 10
1. **Production Ed25519 Key Ceremony**: Requires human maintainer key generation and GitHub secret/release wiring (`ZENKAI_UPDATE_PUBLIC_KEY` / release signing key).
2. **Root `.deb` Install Smoke**: Passwordless `sudo` is unavailable in this environment; human operator execution of `sudo dpkg -i` is required on a target Debian/Ubuntu host.
3. **Cross-Platform CI Matrix**: `.github/workflows/rust-poc.yml` is now wired to `main`, but Windows (`windows-x64`) and macOS (`macos-arm64`, `macos-intel`) runners require an authorized push/CI trigger.
4. **Electron `upstream-parity-sync.test.ts:719`**: Fails solely on calendar rollover (`period_key: "2026-W49"` hardcoded in test vs `2026-W50` system date); intentionally untouched to preserve `0` diff on protected Electron baseline.
