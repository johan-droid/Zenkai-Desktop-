# Zenkai Desktop — Phase 9.0 Repository & Hygiene Audit

**Branch:** `feat/rust-poc` | **Baseline Commit (`main`):** `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` (`v1.1.1`)  
**Electron Diff vs Baseline (`src/`, `tests/`, `package.json`, `pnpm-lock.yaml`):** `0` lines  
**Date:** `2026-12-08`

---

## 1. Phase 0 Working-Tree Inventory (Entering Phase 9.0)

Entering Phase 9.0, `feat/rust-poc` was at `ce68f2a` with `.gitignore` modified and a full uncommitted Phase 8.5 working tree spanning `.github/workflows/rust-poc.yml`, `rust/`, and `docs/`. Inspection uncovered **~4.3 GB** of unintended generated/disposable files inside the untracked working tree:

| Path | Size (Before) | Classification | Action Taken | Reference Check |
|---|---:|---|---|---|
| `rust/fuzz/target/` | `2.3 GB` | Reproducible build output | Deleted & excluded in `.gitignore` | Cargo fuzz build cache; zero runtime dependencies |
| `rust/fuzz/corpus-grown-novel_parser/` | `102 MB` | Temporary fuzzing growth output | Deleted & excluded in `.gitignore` | Seed + crash corpus preserved in `rust/fuzz/corpus/novel_parser/` (`2.5 MB`) |
| `rust/fuzz/artifacts/` | `36 KB` | Obsolete crash artifact | Deleted & excluded in `.gitignore` | Already captured in `rust/fuzz/corpus/novel_parser/regression_fuzz_crash_001.bin` & unit test |
| `rust/validation/{dbg_*.rgba,dbg_ref*,inputs,previews,reference,report,rust_out}` | `1.9 GB` | Reproducible GPU dump output | Deleted & excluded in `.gitignore` | Scripts (`compare.py`, `extract_inputs.py`, `run_reference.mjs`, `run_rust.sh`, `reference.html`) preserved (`44 KB`) |
| `rust/crates/zenkai-core/tests/fixtures/chromium_profile/*/{LOG,LOCK}` | `~1 KB` | Chromium runtime log/lock | Deleted | Contained developer path strings; LevelDB tests pass 4/4 cleanly |
| `docs/reports/*.md` & fixtures (`0600`/`0700`) | `~224 KB` | Permission hygiene | Normalized to `0644`/`0755` | Git & CI checkout parity |

---

## 2. Final Workspace Structure & Git Hygiene

- Untracked file count reduced cleanly to **115** tracked-ready source, test, fixture, script, workflow, and documentation files (`rust/target/` and `rust/fuzz/target/` excluded).
- `rust/Cargo.toml` workspace defines 5 focused crates (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`) with zero circular dependencies and clear layer boundaries (`zenkai-ui` -> `core/api/media/gpu`).
- [README.md](../../README.md) updated with an explicit architecture note stating `rust/` is an experimental native PoC workspace while **Electron `v1.1.1` remains the production application**.
