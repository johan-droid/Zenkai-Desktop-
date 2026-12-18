# Post-patch Candidate Reverification

**Run:** 2026-12-18 08:00 UTC, physical HP 15s, isolated temporary profile; follow-up source checks completed after 08:00 UTC.  
**Result:** Targeted IPC and AMD WebGPU runtime probes passed. Local shield tests confirm missing server secrets now fail closed. **Overall security remains FAIL / NOT QUALIFIED** because the spoofable embed bypass SEC-05 remains and parts of SEC-04 are still open.

## Candidate identity

The HIL campaign's Rust candidate is unchanged: `rust/target/debug/zenkai-ui` SHA-256 `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`.

The Electron main bundle was rebuilt after the campaign's initial runtime tests:

- `out/main/index.js`: SHA-256 `c1ae4a3a3324f596ebf5b855b9c29cae536f5d866262f53ecafad504494a7e35`
- `out/preload/index.js`: SHA-256 `c827c3993fa39a58e1eacefff97a99750cb9993a7337a4ac00b889d7d5e56b2e`
- `out/renderer/index.html`: SHA-256 `6c5f399cbfcee2ff3099322ee91955706da8b504d8bdfde857566cccd583dff0`

The rebuilt Electron tree is the same branch/commit with local uncommitted source changes. This recheck does not retroactively change the identity of the Rust build used for playback/endurance tests.

Source hashes for the scoped IPC, security, GPU, proxy, shield, and regression-test changes are recorded in `artifacts/host-qa/20261218-055352Z/checksums/PATCHED_SOURCE.sha256`; patched bundle hashes are in `checksums/PATCHED_ELECTRON_CANDIDATE.sha256`.

## Changes and validation

The implementation pass changed Electron IPC registration to install invoke/event sender checks before dynamically loading handler modules, fail closed for missing or untrusted sender URLs, and restrict trusted `file:` origins to the active renderer path. Linux GPU switches now include Vulkan. Electron GPU diagnostics return `UNKNOWN` when Chromium feature status cannot prove a non-fallback renderer adapter. Server proxy URL validation no longer accepts arbitrary hosts because their hostname or path contains media-related words; it uses the declared provider/CDN allowlist. Server shield code no longer contains default barrier/HMAC secrets or header/User-Agent APK bypasses; protected routes return `503 SHIELD_CONFIG_UNAVAILABLE` without `SHIELD_SECRET`, and APK authorization requires an exact configured `ZENKAI_BARRIER` match.

Validation was reproduced after the runtime probe and the server fail-closed change:

```text
pnpm exec vitest run tests/unit/shield-server.test.ts tests/unit/security-hardening-fixes.test.ts tests/unit/gpu.test.ts tests/unit/ssrf-maturity.test.ts
Test Files  4 passed (4); Tests 49 passed (49)

pnpm typecheck
exit 0 (`tsc --noEmit`)

pnpm build
exit 0 (`electron-vite build`)
```

Logs are retained in `artifacts/host-qa/20261218-055352Z/security/final-targeted-vitest.txt`, `final-typecheck.txt`, and `final-build.txt`. The build reproduced the same Electron main/preload/renderer and Rust candidate hashes recorded above. These local tests do not establish that deployment has the required secret values or that every supported client has been migrated to exact barrier matching.

## Physical runtime probe

Harness: `artifacts/host-qa/20261218-055352Z/security/reverify-patched-electron.mjs`; output: `artifacts/host-qa/20261218-055352Z/security/patched-electron-runtime.json`. The rebuilt Electron app ran on the host XWayland display with isolated `HOME`, XDG paths, and `--user-data-dir`; the system GPU driver was not changed.

Measured result:

- Renderer `navigator.gpu` acquired an adapter identifying vendor `amd`, architecture `rdna-2`, device `0x164c`, description `AMD Radeon Graphics (RADV RENOIR)`, and `fallback=false`.
- A WebGPU compute pipeline was created and submitted successfully on that adapter.
- App diagnostics returned `webGpuStatus: UNKNOWN`, avoiding the prior false `AVAILABLE` claim. Diagnostics do not yet report the actual renderer adapter, so they remain incomplete.
- An untrusted `data:` window carrying the app preload could see the nonprivileged `isDesktop` marker, but its `app:version` IPC call was rejected with `Unauthorized IPC sender for app:version`.
- No page errors were captured; the app was closed after the probe. No production profile or AppImage was used.

## Remaining blockers and scope

- **SEC-03:** hardcoded defaults and the header/User-Agent APK bypass were removed. Protected requests now fail closed without configured `SHIELD_SECRET`, and APK bypass requires configured `ZENKAI_BARRIER`. The actual deployment secret configuration and existing client compatibility were not inspected; owner-side deployment validation remains outstanding.
- **SEC-05:** spoofable embed/header bypass remains part of the current embed access design; a supported origin/credential contract is needed before replacing it safely.
- **SEC-04:** heuristic domain acceptance was removed, with regression coverage for arbitrary hosts. The proxy endpoint remains unauthenticated and other CORS/DNS-rebinding properties were not re-probed after the patch.
- **Rust WebKitGTK diagnostics:** the Rust shell still has no `navigator.gpu` on this host and its separate diagnostic status was not patched or re-probed. The patched Electron probe does not qualify the Rust shell's upscaler.
- **Anime4K playback path:** the post-patch Electron runtime verified generic WebGPU compute, not the Anime4K model path or video playback while upscaling. Earlier playback evidence belongs to the unchanged Rust candidate.

The patch improves the Electron IPC boundary and confirms AMD WebGPU compute in the rebuilt Electron candidate, but it is not a complete security or playback requalification. Final campaign status remains **NOT QUALIFIED**.
