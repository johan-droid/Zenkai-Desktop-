# Security Blocker Closure — Local Candidate Verification

**Run:** 2026-12-18, Pop!_OS physical host  
**Branch / commit:** `integration/web-upstream-202612` / `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c`  
**Overall result:** **PARTIAL — security blockers are not fully closed; host remains NOT QUALIFIED.**

The checkout was already dirty before this remediation campaign. The campaign registry and pre-change snapshots are in `artifacts/host-qa/security-closure-20261218-081640/provenance/`. No changes were committed, pushed, released, or installed over the production AppImage.

## Findings

| Finding | Status | Evidence and limits |
|---|---|---|
| SEC-03 — default/shared barrier and spoofable authorization | **Code fix verified; deployment pending** | Removed the bundled `ZENKAI_BARRIER` fallback and stopped treating barrier, client, user-agent, Origin, Referer, or embed-marker values as authorization. Missing `SHIELD_SECRET` fails closed with `503 SHIELD_CONFIG_UNAVAILABLE`. Protected API requests require a server-issued, requester-IP-bound Shield token. Local regression tests cover missing configuration and forged headers. Actual Cloudflare Pages secret presence and compatibility with the deployed client are not visible from this checkout. |
| SEC-04 — proxy authorization, CORS, SSRF and redirects | **PARTIAL** | Proxy requests now require a valid Shield token or a short-lived HMAC capability bound to requester IP, target hostname, expiry, and GET/HEAD. HLS child URLs receive scoped capabilities. URL schemes, credentials, ports, allowlisted hosts, private/reserved IP answers, and each manual redirect hop are checked. Proxy CORS reflects only configured app origins; opaque `null` receives wildcard CORS without credentials or Private Network Access. The broad `workers.dev` and `cloudflare.com` entries were replaced by the one configured upstream worker host. Electron main and Rust API clients now request Shield tokens; authenticated requests reject redirects to prevent token leakage. **DNS rebinding is not fully closed:** the worker validates DNS answers immediately before fetch but cannot pin the platform fetch connection to the validated address, leaving a resolver TOCTOU window. |
| SEC-05 — embed marker/referer bypass | **Spoofable gate removed** | `/api/stream` no longer treats `Referer`, `Origin`, `Sec-Fetch-Site`, or `X-Zenkai-Embed` as evidence that a caller is an authorized embed. Renderer, Electron client, and Rust callers no longer emit the embed marker. The route relies on the same Shield anti-abuse check as other protected APIs. This is not account-level or entitlement-based embed authorization; the project has no such identity contract in this path. |

## Validation

- `pnpm exec vitest run` over the Electron main Shield client, Shield server/client, proxy security, Shield behavior, security-hardening, SSRF maturity, and embed authorization suites: **8 files, 67 tests passed**.
- `pnpm typecheck`: **passed**.
- `cargo test --manifest-path rust/Cargo.toml -p zenkai-api shield::tests -- --test-threads=2`: **1 Shield proof test passed**.
- `pnpm build`: **passed**.
- `git diff --check`: **passed**.
- Physical candidate smoke used the built Electron app on the laptop with a fresh temporary profile, isolated HOME/XDG directories, and a separate `--user-data-dir`. The first window rendered, no page errors were captured, and an untrusted `data:` window could not invoke privileged `app:version` IPC. No production AppImage or profile was opened.

Detailed command outputs, the smoke harness, JSON runtime result, screenshot, and checksums are under `artifacts/host-qa/security-closure-20261218-081640/`. The final smoke result records the candidate main bundle SHA-256 as `245ab4cf846fc84be3289a080fc78ad181ea12ad5d6275abc582308e8ba8061f`; preload SHA-256 is `c827c3993fa39a58e1eacefff97a99750cb9993a7337a4ac00b889d7d5e56b2e`.

## Remaining qualification work

1. Owner presence-only confirmation is required for `SHIELD_SECRET` in the deployed Cloudflare Pages environment. No secret value is requested or recorded.
2. The DNS rebinding TOCTOU needs a runtime-supported pinned-egress design or an explicitly accepted residual risk before SEC-04 can be called fully closed.
3. A separate independent auditor has not re-reviewed this final remediation diff. Existing account integration remains unverified without test credentials.

**Verdict:** local code and candidate checks support the SEC-03 configuration fail-closed change and removal of the SEC-05 spoofable embed gate. SEC-04 remains partial, deployment configuration is unverified, and the overall host/security qualification remains **NOT QUALIFIED**.
