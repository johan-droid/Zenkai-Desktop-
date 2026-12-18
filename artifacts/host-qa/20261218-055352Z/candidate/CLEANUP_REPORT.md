# Cleanup Report — Host QA Campaign (2026-12-18)

- **Agent**: cleanup-agent
- **Time (UTC)**: 2026-12-18 07:18:18 → 07:18:22
- **Log**: `artifacts/host-qa/20261218-055352Z/logs/cleanup-agent-20261218T071818Z.log`
- **Scope**: dead/unused build artifacts only; no source, data, evidence, production binary, or running-QA state modified.

## Disk Space

|        | Used | Avail | Use% |
| ------ | ---- | ----- | ---- |
| Before | 136G | 2.5G  | 99%  |
| After  | 120G | 19G   | 87%  |

**Reclaimed**: ~16.3 GiB (du: 15G incremental + 2.2G release + 64M windows target; df delta 16G).

## Safety Checks (pre-deletion)

- Candidate binary `rust/target/debug/zenkai-ui` (mtime 06:04 UTC / 11:34 IST, hash verified) had **no** open handles (`lsof`/`fuser` empty); not removed or touched.
- **No** `cargo`, `rustc`, `ld`, `mold`, `cc1`, `clang`, `gcc`, `make`, `cmake`, `ninja`, or `sccache` process running.
- `rust-analyzer` (IDE language server) has files open only under `rust/target/debug/deps` — left untouched; no cargo/rustc child processes. It did not hold `incremental`, `release`, or windows target.
- No open files under any deleted directory (`lsof +D` checked immediately before removal).
- Deleted targets were pre-campaign (mtime 00:54–00:56 IST 2026-12-18) and not held by any process.

## Deleted

| Path                                 | Size | Reason                                                                                                |
| ------------------------------------ | ---: | ----------------------------------------------------------------------------------------------------- |
| `rust/target/debug/incremental`      |  15G | Cargo incremental compilation cache; no build running; regenerable.                                   |
| `rust/target/release`                | 2.2G | Stale release build (mtime 12-18 00:56 IST, pre-campaign); not the QA candidate; no process holds it. |
| `rust/target/x86_64-pc-windows-msvc` |  64M | Stale cross-target artifact (mtime 12-18 00:54 IST); unused, unheld.                                  |

## Skipped / Deferred

- **`rust/target/debug/zenkai-ui`** — active QA candidate, preserved untouched.
- **`rust/target/debug/deps` (29G), `examples` (4.6G), `build` (637M), `.fingerprint`, `dist` (134M)** — Agent 9/10 may use prebuilt debug tests/examples; deferred to post-campaign cleanup.
- **`/tmp/zenkai-v131-qa` (3.5G)** — QA evidence/output tree (verify/frames/clips/screenshots, cargo-target); referenced in `docs/releases/V1.3.1_FINAL_QUALIFICATION.md`; no running process uses it, but kept due to evidence references. **Report only** — safe to remove post-campaign once campaign concludes.
- **`/tmp/zenkai-dl-*`, `/tmp/zenkai-sub-*`, `/tmp/zenkai-sec-fix-*`, `/tmp/zenkai-desktop-int-*`, `/tmp/zenkai-desktop-instance.sock`** — small (KB each) session/runtime dirs; left untouched (active/uncertain ownership, negligible space).
- **Production AppImage** `/home/ashutoshsahoo/Applications/Zenkai/Zenkai-Desktop.AppImage` — untouched.
- **No source/config/docs/data/node_modules/git changes. No rebuilds, installs, commits, or pushes.**

## Post-Cleanup Verification

- Candidate SHA-256 before and after: `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534` (unchanged).
- Production AppImage SHA-256 before and after: `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152` (unchanged; note actual filename is `Zenkai-Desktop.AppImage`).
- `rust/target/debug/zenkai-ui --version` → `zenkai-ui 1.3.0` (run non-GUI, exited cleanly).
- No orphan `zenkai-ui`/`zenkai-core` processes created.
- Remaining `rust/target`: `debug` 34G, `dist` 134M, `flycheck0` 344K, `tmp` 4K.

## Risk

- Low. Only regenerable build caches/artifacts removed. The first subsequent debug `cargo build/test` will be slower (incremental cache gone) and release/windows cross-builds will take longer if needed again. No user-facing, production, or evidence impact.
