# Zenkai Desktop — Wave A Security & Isolation Evidence

- Pass scope: read-only static/source review, targeted unit tests, and (follow-up) isolated runtime probes of the built candidate. No source or config files were modified by this pass; no packages were installed; no commits/pushes were made.
- Source candidate: `artifacts/host-qa/20261218-055352Z/candidate/candidate-source.txt`
  - captured_utc: `2026-12-18T06:03:55Z`
  - hostname: `pop-os`
  - branch: `integration/web-upstream-202612`
  - head: `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`
  - worktree_dirty_entries: `72`
  - worktree_diff_sha256: `0ac4ff6bdac11fdcfe11a9d51fbeda4d72d7aac8cc9ff29eee1a8a07ec44c0e8`
  - production_appimage_sha256: `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152` (read-only reference, untouched)
- Built candidate probed (follow-up):
  - `rust/target/debug/zenkai-ui` (v1.3.0): `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`
  - `out/main/index.js`: `fb27ae2ac3100aca3857556a0af812625e0df9ba4bf58291cc00feba1d6a3ad3`
  - `out/preload/index.js`: `c827c3993fa39a58e1eacefff97a99750cb9993a7337a4ac00b889d7d5e56b2e`
- Isolated probes `2026-12-18T06:39Z–06:56Z`: server `37/37` passed, Electron `42/42` passed, Rust single-instance socket probe completed. All temp dirs under `/tmp/hostqa-agent7-*`; production profile/AppImage/socket/processes untouched; untrusted external opens redirected to PATH shims; no intentional external HTTP requests.
- Sensitive literal values (deep-link sentinel, embedded tokens/keys/secrets) are redacted in this evidence; placeholder token values are reported by length only.

## Evidence files

| File                            | Purpose                                                                                        |
| ------------------------------- | ---------------------------------------------------------------------------------------------- |
| `static-evidence.md`            | Sanitized source excerpts and exact line references (static review)                            |
| `findings.json`                 | Structured findings with severity, locations, runtime status/evidence                          |
| `unit-security-tests.txt`       | Captured targeted Vitest command/output                                                        |
| `runtime-evidence.md`           | Runtime probe commands, methods, results, reclassification, limitations                        |
| `runtime-server-probe.txt`      | Redacted server shield/barrier/proxy/SSRF/CORS/local-media probe output (37/37)                |
| `runtime-electron-probe.txt`    | Redacted Electron sandbox/bridge/navigation/popup/IPC/storage/log/updater probe output (42/42) |
| `runtime-rust-socket-probe.txt` | Redacted isolated Rust single-instance socket path/mode/forwarding output                      |
| `checksums.sha256`              | SHA-256 integrity manifest for evidence files                                                  |
