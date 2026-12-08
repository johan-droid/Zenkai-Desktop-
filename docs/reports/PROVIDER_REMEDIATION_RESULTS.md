# Provider Remediation Results

**Date:** 2026-12-08  
**Scope:** Native Rust workspace (`rust/crates/zenkai-api`) provider integration, Shield authorization boundary investigation, and provider-by-provider acceptance tests.

---

## 1. Upstream Shield & Backend Investigation (Phase 1)

| Item | Finding |
|---|---|
| Middleware source | `server/shield.js` (`shield()`, lines 158–222) |
| Client handler | `src/renderer/src/lib/shield.ts` |
| Enforcement logic | Requires either `X-Zenkai-Barrier` (`isApkAuthorized`) or an HMAC-signed `X-Zenkai-Shield` token obtained from `/api/shield/challenge` + `/api/shield/verify`. |
| Upstream deployment | `https://zenkaii.pages.dev` is administered upstream (`nyyrox2/Zenkai`) with private deployment secrets (`ZENKAI_BARRIER` / `SHIELD_SECRET`). |
| Compliance boundary | Anti-bot / Shield verification was **not** bypassed, forged, or weakened. Default live requests from `zenkai-api` without upstream authorization receive `HTTP 401 SHIELD_VERIFICATION_REQUIRED` on Shield-gated routes. |

---

## 2. Provider Acceptance Matrix

| Provider / Endpoint | Classification | Evidence |
|---|---|---|
| **AniList** (GraphQL catalog, details, relations, schedule, viewer) | **PASS** | Live `HTTP 200`; `zenkai-api` unit tests (`parses_media_details_relations_and_next_airing`). |
| **MangaDex** (direct API) | **PASS** | Live `HTTP 200`; `all_six_manga_providers_normalize_and_parse_chapters` (`provider_acceptance.rs`). |
| **Kitsu** | **PASS** | Live `HTTP 200` in upstream probes. |
| **AnimeFillerList** | **PASS** | Live `HTTP 200`; HTML parsing verified in `parses_servers_and_filler_html_and_jikan`. |
| **OpenSubtitles (Stremio)** | **PASS** | Live `HTTP 200`; verified in `movies_providers_tmdb_moviebox_and_opensubtitles_parse_and_filter`. |
| **Supabase** (`community_posts`, `profiles`, leaderboard, DMs) | **PASS** | Live `HTTP 200`; verified in `social::tests::parses_leaderboard_and_profile_rows`. |
| **Jikan** | **BLOCKED** | Live probe timed out intermittently on host network; parser verified in unit tests. |
| **Anime Streams (`megaplay`, `flixcloud`, `acdn`, `vidstream`)** via `https://zenkaii.pages.dev/api/servers`, `/api/stream` | **BLOCKED** (Live default host) / **PASS** (Parser & SSRF contracts) | Live `zenkaii.pages.dev` returns `HTTP 401 SHIELD_VERIFICATION_REQUIRED`. Parser, relative `/proxy` resolution, skip ranges, and SSRF rejection verified in `anime_providers_megaplay_flixcloud_acdn_vidstream_parse_and_error_handling` (`provider_acceptance.rs`). |
| **TMDB & MovieBox** via `https://zenkaii.pages.dev/api/movies/*` | **BLOCKED** (Live default host) / **PASS** (Parser & contracts) | Live `zenkaii.pages.dev` returns `HTTP 401 SHIELD_VERIFICATION_REQUIRED`. Payload normalization verified in `movies_providers_tmdb_moviebox_and_opensubtitles_parse_and_filter` (`provider_acceptance.rs`). |
| **6 Manga Sources** (`atsu`, `mangabuddy`, `comix`, `weebcentral`, `mangafire`, `mangadex`) | **BLOCKED** (Proxy-hosted routes on default host) / **PASS** (Normalization & chapter parsing) | Live `zenkaii.pages.dev/api/manga/*` returns `HTTP 401 SHIELD_VERIFICATION_REQUIRED` (MangaDex direct API returns `HTTP 200`). All 6 source normalizers verified in `all_six_manga_providers_normalize_and_parse_chapters` (`provider_acceptance.rs`). |
| **4 Novel Sources** (`lnori`, `novelfire`, `readnovelfull`, `lightnovelpub`) | **BLOCKED** (Live default host) / **PASS** (Normalization & shelf parsing) | Live `zenkaii.pages.dev/api/novel/*` returns `HTTP 401 SHIELD_VERIFICATION_REQUIRED`. All 4 source normalizers verified in `all_four_novel_providers_normalize_and_parse_shelves` (`provider_acceptance.rs`). |

---

## 3. Reproducible Verification

```bash
cargo test --manifest-path rust/Cargo.toml -p zenkai-api
```
- **Observed Result:** 17/17 passed (10 unit tests + 4 `provider_acceptance` tests + 3 `security_regression` tests), 0 failed.
