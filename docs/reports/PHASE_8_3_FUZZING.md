# Phase 8.3 — Novel Reader Fuzzing Acceptance

**Branch:** `feat/rust-poc` · **Date:** 2026-12-07 · **Target:** `rust/crates/zenkai-ui/src/novel.rs` HTML→text chapter parser.

---

## 1. Fuzz target

`rust/fuzz` — real **coverage-guided libFuzzer + AddressSanitizer** target (`novel_parser`), run with `cargo +nightly fuzz`. This is not a deterministic case list; coverage feedback mutates inputs continuously.

**Mandated input classes** (all reachable through the harness or covered by dedicated unit tests):

| Class | Coverage |
|---|---|
| Malformed HTML | ✅ fuzzed (mutator generates freely) + unit tests |
| Deep nesting | ✅ fuzzed + unit test |
| Invalid entities (`&html;`-style garbage, `&#x…;` overflows) | ✅ fuzzed + unit test |
| Unicode control characters / bidi | ✅ fuzzed + unit test |
| Invalid UTF-8 | ✅ fuzzed (libFuzzer feeds raw bytes; harness converts lossily-safe) |
| Large input | ✅ bounded harness input + unit test |
| Unterminated tags | ✅ fuzzed + unit test |
| Path traversal / symlink escape | ✅ sandbox-guarded harness section + unit tests (`validate_open_path` policy) |
| Unexpected parser state transitions | ✅ coverage-guided mutation across the state machine |

## 2. Crash found and fixed

During the fuzz campaign libFuzzer produced a **real crash** (ASan-clean code, but a parser invariant violation): raw `<` appeared in the produced chapter body.

- **Crash input:** saved permanently as `rust/fuzz/corpus/novel_parser/regression_fuzz_crash_001.bin`; re-running the target executes it cleanly post-fix.
- **Root cause:** the single-pass entity decoder translated `&lt;` into a literal `<` **after** the tag-stripping pass had already run, reintroducing raw markup into chapter text. *Severity: Medium (content-corruption / injection-shaped invariant break in the text pipeline).*
- **Fix:** `strip_html_to_text` now strips residual `<` / `>` characters after entity decoding — in the HTML path only; the plain-text path is untouched. `cargo test --workspace` passes after the fix.

## 3. Campaign statistics (actual measurements)

| Run | Duration | Execs | Speed | New units | Crashes | Coverage |
|---|---|---|---|---|---|---|
| Crash discovery run (fixed above) | short exploratory | — | — | — | **1** → fixed | — |
| Post-fix campaign | **180 s** | **17,207** | **95 exec/s** | 467 | **0** | — |
| Coverage snapshot | 45 s | — | — | — | 0 | **cov: 977 edges, ft: 4,539, corpus: 533 units** |

**Reproduction:** `cd rust/fuzz && cargo +nightly fuzz run novel_parser -- -max_total_time=180`
**Regression corpus:** `rust/fuzz/corpus/novel_parser/` (contains the crash regression input and the grown seed corpus) — committed on the branch so CI/reviewers can replay it.

## 4. Scope statement (honest limits)

A 180-second, ~17k-execution campaign on one machine is **not exhaustive parser security**. It found one real bug, which validates the method, but no claims are made about crash-freedom beyond the executed input space. Recommended follow-ups (not in this phase's scope): longer CI-integrated campaigns (≥1 h), `-runs`-based corpus minimization, and a second target covering the bookmarks/export path.
