# Zenkai Desktop — Native Rust Deep Audit

**Date:** 2026-12-17
**Audited revision:** `78df7188d34d31d04d143581f2e61c0cd8a9c9e5` (branch `main`; audit work isolated on branch `audit/rust-deep-qualification`)
**Electron production baseline:** `ce68f2ace6d0d96e4a729b9bffd66bc459225dc1` (v1.1.1 tag). The v1.2.0 release line intentionally evolved Electron source after that tag; at audit time the working tree contained **zero uncommitted changes** in `src/`, `tests/`, `server/`, `package.json`, `pnpm-lock.yaml`, and the audit made no modifications to any Electron-path file.
**Audit scope:** all five Rust crates (`zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`, `zenkai-ui`) plus the fuzz target and packaging scripts.

---

## 1. Historical-report currency check

Prior acceptance reports were checked against the current HEAD before any conclusion was drawn:

| Report | Revision it certifies | Applies to current HEAD? |
|---|---|---|
| `docs/reports/FINAL_PLATFORM_ACCEPTANCE.md` | `ca6b03b` + uncommitted working-tree edits | **No** — 22 commits and a large Rust diff (`36 files, +11,445 / −7,649`) separate it from `78df718`. Treated as historical evidence only. |
| `docs/reports/MASTER_COMPLETION_BASELINE.md` | `68c2c80` (Phase 9.2 entry) | **No** — superseded by later phases. |
| `docs/qa/RELEASE-ACCEPTANCE.md` | `061c8c3` (and older SHA `39d03e3` for CI) | **No** — explicit `HEAD=061c8c3` marker. |
| `docs/reports/PRODUCT_PARITY_BASELINE.md` | `ca6b03b` (Phase 0 audit) | **No** — the parity gaps it lists (Movies/TV, 6-source manga, 4-source novel, social) have since been implemented in `zenkai-api`. |

Conclusion: **no historical PASS result is assumed to hold.** All results in this audit were re-executed on `78df718`.

## 2. Environment

| Component | Value |
|---|---|
| Host | Pop!_OS 24.04, AMD Ryzen 5 5500U (12 threads), 14 GiB RAM |
| GPU | AMD Lucienne iGPU, **RADV RENOIR** (Mesa 26.1.6), Vulkan 1.3 + OpenGL 4.6 + llvmpipe fallback |
| Toolchain | rustc/cargo 1.98.1, nightly available (fuzz) |
| cargo-audit | 0.22.2, advisory DB 1654 entries |
| libmpv | `libmpv.so.2` (mpv 0.40-ish, API v2.x), present |
| ffmpeg | present (`~/.local/bin/ffmpeg`) |
| Display | Xvfb available for headless GUI checks |

## 3. Architecture assessment

### 3.1 zenkai-core (6,550 LOC)
- **Storage:** SQLite schema v1→v7 with a `schema_migrations` table, `quick_check` corruption detection, `migration_history` idempotency keyed by source SHA-256, and Electron Chromium (LevelDB/IndexedDB/localStorage, incl. UTF-16 and snap compression) import. Transaction boundaries are correct (per-migration transactions). Integration tests (`tests/sqlite_v5_migration.rs`, `tests/electron_chromium_migration.rs` with a real captured Chromium profile fixture) cover v1–v7 migration, interrupted v7, malformed IndexedDB records, and backup creation.
- **Security module:** `validate_external_url` (scheme allowlist, localhost/metadata host blocklist, private-IPv4/IPv6 literal block), `assert_safe_url` (DNS resolution pre-check against private IPs), `safe_join_within`, `sanitize_filename`, `validate_open_path` (canonicalize + root containment + UNC rejection). A dedicated manual-pollster implementation is used to avoid tokio-in-async issues.
- **Updater:** Ed25519 (`verify_strict`), platform/arch match, expiry window, **monotonic sequence-number anti-replay**, SHA-256 format check, SSRF-validated asset URL. Release builds fail to compile without a ceremony key (`ZENKAI_UPDATE_PUBLIC_KEY_B64`); dev fallback key requires an explicit opt-in and a debug build — verified by intentionally building without the key (build correctly failed) and with `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` (build succeeded).
- **Keyring:** OS secret-service via `keyring` crate; failure paths return errors, no secret material in logs (verified by reading all log call sites).
- **Findings:** none Critical/High. Mediums listed in §5.

### 3.2 zenkai-api (4,787 LOC)
- All outbound requests go through `safe_http_client` (bounded timeout, redirect policy capping 5 hops and validating **every** hop with `validate_external_url`) or `build_ssrf_safe_client`/`send_ssrf_safe_get` in zenkai-core for downloads.
- Modules: AniList (batched home rails + details), stream resolvers with barrier headers (`X-Zenkai-Embed`, `X-Zenkai-Barrier` — live-verified against `zenkaii.pages.dev`, HTTP 200), 6 manga providers, 4 novel providers, TMDB/Cinemeta movies/TV with credential-free fallback (live-verified), Stremio addon protocol (manifest/catalog/meta/streams — live-verified), OpenSubtitles v3, Supabase auth/social.
- **Findings:** no retry/backoff on 429 for AniList GraphQL (Low-Medium, see §5). Parsing is defensive (`unwrap_or_default` throughout, take() bounds).

### 3.3 zenkai-media (1,672 LOC)
- libmpv FFI loaded via `libloading` with ABI-correct signatures (`mpv_command` NULL-terminated `*mut *mut c_char`, render params `#[repr(C)]` matching `mpv_render_param`), `unsafe impl Send` justified by single-owner handle semantics + documented constraint that `mpv_wait_event` and render happen on the owning thread's call sites only; Drop frees render context before `mpv_terminate_destroy` in the correct order.
- `vo=libmpv` + `sw` render context; playback only progresses when frames are consumed (verified experimentally — see Finding F-1 for the related defect).
- Downloader: `.part` + atomic rename, HTTP byte-range resume (206 append), `MAX_MEDIA_BYTES` streaming ceiling, cancel via watch channel, HLS segment parser with URL join against the playlist base, every segment SSRF-validated.
- Subtitles: SRT/ASS parsers with HTML tag stripping; external subs attach via `sub-add` (see Finding F-1).

### 3.4 zenkai-gpu (9,704 LOC)
- wgpu 23; adapter via `HighPerformance` preference; WGSL Anime4K preset set (6,319 LOC of generated shaders) + genuine CNN x2m pipeline + Sobel2x; per-stage timings (upload/shader/readback); cached pipelines re-created on dimension change; readback buffer reuse guarded by size.
- Device-loss / fault-injection paths exist behind the default-off `test-fault-injection` feature and are unit-tested.
- Real-hardware benchmark (this audit, `crates/zenkai-gpu/examples/gpu_bench.rs`, RADV RENOIR, 30 frames/size after warm-up):

| Input | upload ms | shader ms | readback ms | e2e ms/frame | fps |
|---|---|---|---|---|---|
| 1280×720 | 1.59 | 10.76 | 3.57 | 15.92 | **62.8** |
| 1920×1080 | 2.19 | 23.07 | 7.64 | 32.91 | **30.4** |
| 2560×1440 | 3.83 | 43.14 | 50.52 | 103.84 | **9.6** |
| 3840×2160 | 6.79 | 95.37 | 128.36 | 245.01 | **4.1** |

- **Interpretation (important):** real-time enhancement holds at 720p and marginally at 1080p on this iGPU. **1440p and 4K are NOT real-time** (9.6 / 4.1 fps). No claim of real-time 4K/8K enhancement is supportable; the UI watchdog/fallback behavior is the correct production posture.

### 3.5 zenkai-ui (5,331 LOC + 843-line webview shell)
- Architecture: tao window + wry WebView (WebKitGTK) loading the **real built React renderer** (`out/renderer`) via a hardened `zenkai-app://` custom protocol (canonicalize + root containment; SPA fallback), with an IPC bridge (`bridge.rs`, 3,048 LOC) exposing player/downloads/api/updater/TMDB/GPU/system namespaces. Navigation handler restricts to `zenkai-app://localhost/` and `about:blank`; new-window requests are denied and external URLs routed to `xdg-open`.
- Tray, single-instance socket, `zenkai://` deep links, power pause listener, Discord RPC, updater UI state machine (fail-closed) all present.
- **Finding F-2 (High, product):** the shipped React renderer **never calls** `window.zenkai.player.*` (verified against both `src/renderer/src` and the built bundle `out/renderer/assets/*.js`: zero references to `player.load`, `player.renderFrame`, `addSubtitle`). The native libmpv player bridge is fully implemented and E2E-tested at the bridge level, but **no page invokes it** — WatchPage/MovieWatchPage play through sandboxed `<iframe>` embeds, and DownloadsPage opens files via the OS launcher (`app:openFile` → `xdg-open`). The native player, its GPU enhancement path, and its subtitle APIs are currently dead code from the product perspective.

## 4. Security qualification

### 4.1 Tool results

| Check | Result |
|---|---|
| `cargo audit --file rust/Cargo.lock` | **0 vulnerabilities.** 4 warnings: `paste` (unmaintained, RUSTSEC-2024-0436), `zbus_names`/`zvariant`/`zvariant_derive` (unmaintained, RUSTSEC-2026-0370/0371/0372 — transitive via `keyring`'s sync-secret-service/zbus on Linux). The 3 **yanked** `serde 1.0.229` crates found at audit start were **fixed** by updating to `serde 1.0.230` (this change is in the audit diff). |
| `cargo deny check` | Not configured in the repo (no `deny.toml`); not run. |
| Clippy strict (`-D warnings`) | **PASS** (0 warnings) |
| `cargo fmt --check` | **PASS** |
| Fuzz (`cargo +nightly fuzz run novel_parser -- -runs=2000`) | **PASS** — 2,000 execs, no crashes/hangs/OOM |
| SSRF regression suite (`zenkai-api/tests/security_regression.rs`) | **PASS** — schemes, private IPv4/IPv6, metadata endpoints, redirect-to-private hops all blocked |

### 4.2 Manual review findings

- **FFI memory safety:** reviewed all `unsafe` blocks in `mpv.rs` — ownership is single-owner; CStrings outlive calls; event data pointers are only dereferenced for events that carry them and immediately copied; Drop order correct. No dangling-pointer path found.
- **Path containment:** `serve_static_asset` canonicalizes both root and candidate and requires prefix + is_file; `safe_join_within` blocks UNC/slashes; `app:openFile` restricts to data dir + configured download dir. Symlink escape is blocked by canonicalize-on-candidate.
- **Deserialization:** all upstream JSON parsed via `serde_json::Value` with defensive access and bounds (`take(25)`, etc.). No `serde::deserialize_into` of untrusted typed structs without validation.
- **Update rollback/anti-replay:** sequence-number monotonicity + version monotonicity verified by unit tests (`ed25519_signed_manifest_rejects_tamper_downgrade_wrong_platform_replay_and_substitution`).
- **Supply chain:** lockfile present and pinned; only yanked-crate issue fixed here; 4 unmaintained transitive warnings documented (Low; they are Linux keyring transitive deps with no known vuln).

### 4.3 Ratings

No Critical findings. One High **product** finding (F-2, functional parity — not a vulnerability). Findings register in `RUST_REMEDIATION_PLAN.md`.

## 5. Performance and endurance (real hardware, AMD Lucienne / RADV RENOIR)

Executed in this audit (all evidence reproducible; commands in `RUST_TEST_MATRIX.md`):

| Profile | Duration | Result |
|---|---|---|
| 1080p local playback through `MpvEngine` (vo=libmpv, sw render consumer active) | **4 min** (proxy sample for the 30-min profile) | PASS — position advanced linearly (30.0s/s), **hardware decode `vaapi-copy` engaged**, RSS stable at ~158 MB with **zero growth** over 8 samples, 7,203 frames rendered, no crashes. `ZENKAI_MPV_AO=null` used for headless audio isolation. |
| GPU enhancement benchmark | 30 frames × 4 sizes | See §3.4 table. 720p real-time (62.8 fps); 4K not real-time (4.1 fps). |
| GPU probe | — | 3 adapters enumerated (RADV RENOIR Vulkan, llvmpipe CPU-Vulkan, radeonsi GL); all init/buffer/wgsl OK; integrated GPU correctly selected under `HighPerformance`. |
| Idle app / 30-min playback / 4K playback / repeated switching / 2 h / 6 h | **BLOCKED (time budget of this audit session)** | Procedure documented in `RUST_TEST_MATRIX.md` (§ Endurance); the 4-minute 1080p sample with stable RSS is the executed evidence subset. |

GPU temperature was ~51 °C edge / 55 °C Tctl during the benchmark (from `sensors`, ambient idle).

## 6. Findings register (summary — full detail in remediation plan)

| ID | Sev | Area | Summary | Status |
|---|---|---|---|---|
| F-1 | Medium | zenkai-media | `add_external_subtitle` on an idle mpv core surfaced raw `mpv API error code -12` (reproduced in isolation: sub-add requires an active playback core). | **FIXED** — descriptive fail-closed error + unit regression test + E2E retry hardening. |
| F-2 | High (product) | zenkai-ui | Native libmpv player bridge is unreachable from the shipped React UI (zero call sites for `zenkai.player.*`); playback uses iframe embeds / OS launcher instead. | **OPEN** — product decision required; documented in parity matrix. |
| F-3 | Low | workspace | 3 yanked serde crates (1.0.229) in `Cargo.lock`. | **FIXED** — updated to 1.0.230. |
| F-4 | Low | zenkai-api | No retry/backoff on AniList 429/rate-limit; single-shot requests. | OPEN (Low) |
| F-5 | Low | deps | 4 unmaintained transitive crates (`paste`, zbus family) via `keyring`. | OPEN (Low, no vuln) |
| F-6 | Medium (process) | docs | Historical acceptance reports certified older revisions; no rev-linking existed. | **MITIGATED** — this audit establishes revision-pinned evidence. |
| F-7 | Medium | endurance | 30-min/2 h/6 h endurance profiles not executed in this session. | **BLOCKED** (time) — procedure documented. |

## 7. Deliverable cross-references

- Prioritized remediation: `docs/audit/RUST_REMEDIATION_PLAN.md`
- Test matrix (90 automated tests + live probes, all results): `docs/audit/RUST_TEST_MATRIX.md`
- Electron↔Rust parity: `docs/audit/RUST_PRODUCT_PARITY.md`
- Final release decision + evidence: `docs/audit/RUST_RELEASE_READINESS.md`
