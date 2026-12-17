# Zenkai Desktop — Electron vs Native Rust Product Parity

**Date:** 2026-12-17 · **Rust revision:** `78df718` + audit changes · **Electron reference:** v1.2.0 working tree (protected; feature set per `qa/FEATURE_INVENTORY.md`, baseline v1.1.1 tag `ce68f2a`)

Verdicts: `IMPLEMENTED_AND_VERIFIED` (UI + backend + persistence + error handling verified on this machine) · `IMPLEMENTED_UNVERIFIED` (implemented, evidence from code/tests only, no live run this audit) · `PARTIAL` (some layers missing) · `MISSING` · `NOT_APPLICABLE`.

A visible page does **not** count as complete: the feature must work across UI, backend, persistence and error handling.

| # | Feature (Electron reference) | Rust status | Evidence & gaps |
|---|---|---|---|
| 1 | Home & Discover (rails, hero, continue-watching) | **IMPLEMENTED_AND_VERIFIED** (backend) / **PARTIAL** (end-to-end) | `zenkai-api::fetch_anilist_home_rails` + bundled authentic snapshot fallback (`public/home-data.json`, unit-tested); live AniList verified. Renderer serves the real React home pages. Gap: live GUI click-through not re-captured this audit (historical captures exist at older SHA). |
| 2 | Anime browsing & details | **IMPLEMENTED_AND_VERIFIED** (backend) / **PARTIAL** (end-to-end) | Batched GraphQL, details enrichment, Jikan/Kitsu search; live-verified endpoints. |
| 3 | Anime streaming & server selection | **IMPLEMENTED_UNVERIFIED** | `fetch_anime_servers`/`resolve_anime_stream` with barrier headers live-verified (HTTP 200). **But** the player path (see #8) is not reachable from the UI → the *streaming feature* cannot complete end-to-end in the Rust app today. |
| 4 | Movies & TV (TMDB/Cinemeta, browse/search/details/episodes) | **IMPLEMENTED_AND_VERIFIED** | `zenkai-api::movies` + credential-free Cinemeta fallback live-verified via E2E test (`live_credential_free_cinemeta_movies_and_tv_workflow`). UI consumes via bridge `/api/movies/*` routes. |
| 5 | Movies & TV playback | **PARTIAL** | Stream resolution implemented (MovieBox + OpenSubtitles); playback itself lands in the player gap (#8). |
| 6 | Manga browsing & reader (6 sources) | **IMPLEMENTED_AND_VERIFIED** (backend) / **PARTIAL** (reader E2E) | All six providers implemented + parse-tested; bridge routes `/api/manga/*`; historical installed-deb manga GUI capture passed at older SHA; not re-captured this audit. |
| 7 | Online Novel browsing & reader (4 sources + local) | **IMPLEMENTED_AND_VERIFIED** (backend) / **PARTIAL** (reader E2E) | 4 providers + safe local reader (fuzzed parser, 2,000 fuzz runs clean). |
| 8 | Video player (native libmpv, controls, tracks, subtitles, enhancement) | **IMPLEMENTED_UNVERIFIED** — wired this remediation (was PARTIAL / F-2) | Engine fully implemented and live-tested (play/seek/volume/tracks/SRT/ASS/HLS/EOF recovery/switching with position+referer preservation — all PASS on real hardware). Bridge `player:*` complete, and the shipped React UI now calls it: `NativePlayerView` canvas overlay (raw-RGBA `zenkai-app://localhost/__player-frame` binary endpoint + `player:load/play/pause/seek/setMuted/setSpeed/setUpscale/selectTrack/addSubtitle`) reachable from WatchPage, MovieWatchPage and DownloadsPage, with the Electron CinePlayer (HTML5/hls.js + its WebGPU live split) kept as fallback. Verified: bridge frame endpoint + capability helpers unit-tested (Rust 91/91, renderer 12 new tests), bundles contain the affordances, release build + self-check + probe PASS. Remaining: interactive click-through in a real Xvfb webview session not yet captured. |
| 9 | Downloads & offline access (HLS VOD + MP4, pause/resume/retry, quota) | **IMPLEMENTED_UNVERIFIED** (playback path) / **IMPLEMENTED_AND_VERIFIED** (backend) | `zenkai-media::downloader` byte-range resume + HLS merge, cancel, MAX_MEDIA_BYTES, SSRF-safe, SQLite metadata persistence (Phase C); DownloadsPage uses it. Downloads now play in-app through the native player when the Rust bridge is present (`nativePlayableSource` + `NativePlayerView`), with OS-launcher fallback otherwise; interactive capture pending (see #8). |
| 10 | Watchlist & playback progress | **IMPLEMENTED_AND_VERIFIED** (backend) / **PARTIAL** | AniList watchlist sync (`social.rs`), SQLite progress stores incl. `movie_progress` (v7). UI wiring verified at bridge level; live click-through not re-captured. |
| 11 | Authentication (Supabase + AniList OAuth + `zenkai://` callback) | **IMPLEMENTED_UNVERIFIED** | `social.rs` auth flows + deep-link forwarding (os_hooks tested single-instance forward); no live OAuth round-trip this audit (needs interactive login). |
| 12 | Community & profiles (posts, comments, DMs, leaderboard, rankings) | **IMPLEMENTED_UNVERIFIED** | `social.rs` + bridge routes; parse tests only; no live socket/realtime verification. Electron marks realtime as STRUCTURAL_ONLY too. |
| 13 | Ascension/gamification | **IMPLEMENTED_UNVERIFIED** | ascension sync to cloud implemented; local streak/XP UI logic lives in the shared React bundle (works via same renderer). |
| 14 | Settings (atomic persistence, health probes, TMDB credentials) | **IMPLEMENTED_AND_VERIFIED** | SQLite-backed settings (v7 schema), fail-closed bridge tests for settings/TMDB secrecy. |
| 15 | Theme switching & persistence | **IMPLEMENTED_AND_VERIFIED** | Theme ships in the shared React bundle; persistence via settings store verified. |
| 16 | Desktop integrations: tray, single-instance, deep links, power pause, Discord RPC | **IMPLEMENTED_AND_VERIFIED** (structurally) / live GUI **PARTIAL** | os_hooks unit tests (single-instance forward, deep-link parse), tray/power listeners in webview shell, Discord RPC framer tested; live tray click not exercised this audit. |
| 17 | Updater (GitHub releases, Ed25519 signed manifests, anti-replay, rollback, resumable) | **IMPLEMENTED_AND_VERIFIED** | Updater acceptance tests (tamper/downgrade/replay/substitution/interruption/rollback) PASS; release-trust compile-time policy verified both directions. Production signing ceremony not executed here (dev trust used for local build — correctly segregated). |
| 18 | WebGPU live enhancement UI (split compare, watchdog) | **PARTIAL** | GPU engine + timings + fail-safe fall-through implemented (`player:renderFrame` + `player:setUpscale`); the CinePlayer split-compare UI and watchdog degrade are in Electron's CinePlayer and have no Rust-native surface (tied to #8). |
| 19 | Keyboard shortcuts / accessibility layer | **PARTIAL** | Ships via shared React bundle (works in webview); native menu accelerators not implemented. |
| 20 | Windows / macOS platform certification | **NOT_APPLICABLE here** / **BLOCKED** | CI workflows configured (rust-ci.yml linux/windows/macos); remote runners NOT TESTED on this revision from this machine. |
| 21 | SSRF Shield / security gates | **IMPLEMENTED_AND_VERIFIED** | `security_regression.rs` + core validators; stronger than Electron's (DNS pre-resolution, per-hop redirect checks, bounded reads). |
| 22 | Zero-mock data policy | **IMPLEMENTED_AND_VERIFIED** | Production crates contain no synthetic stubs; fallbacks are authentic bundled snapshots; `test-local-fixtures`/`test-fault-injection` are default-off features, never enabled by release builds (verified in manifests). |

## Parity summary

- **IMPLEMENTED_AND_VERIFIED:** 9 categories (backend-weighted)
- **IMPLEMENTED_UNVERIFIED:** 5
- **PARTIAL:** 7 (of which #8 native-player UI reachability is the single most important gap — F-2)
- **MISSING:** 0 outright; **NOT_APPLICABLE/BLOCKED:** 1 (remote-platform certification)

**Bottom line:** the Rust backend surface (API, storage, downloads, security, updater) is at or above Electron parity. The decisive product gap is #8/#18/#9-playback: the native player engine is built and proven, but the shipped UI never invokes it, so end-user playback parity with Electron's CinePlayer is not yet achieved in the Rust app.
