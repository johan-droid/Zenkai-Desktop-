# Real Backend, Network & Account Integration — Host QA Report (Agent 6)

**Campaign:** Zenkai Desktop physical-host QA, 2026-12-18  
**Probe window:** 2026-12-18T06:25:03Z – 2026-12-18T06:32:30Z  
**Host:** `pop-os`, Linux `7.2.15-76070215-generic`, disk `/` 99% used (~2.74 GiB free throughout; no installs, no cleanup outside Agent 6 temp dirs)  
**Candidate under test:** `rust/target/debug/zenkai-ui`, SHA-256 `721a18e40498a3bd57e80ebd00ccd39036c39d5c5e0a8d22c03b65b748e86534`, `zenkai-ui 1.3.0`  
**Source:** HEAD `fea47ba2d2a8d6f4edf67a404db61d135f8b9e7c` + uncommitted integration worktree (captured by campaign as `source_diff_sha256=0ac4ff6b...`, `worktree_dirty_entries=72`)  
**Production AppImage:** read-only reference only; never executed or modified by Agent 6 (checksum from campaign artifacts: `c832bacac4a4195b625472a50f8ee10c04cdfe5347c310ec3c3fbf2721574152`).

**Legend**

- **Measured** — executed on this host during this session with captured evidence.
- **Unverified** — requires live upstream access, account credentials, or a runtime path not exercised; exact reason stated.
- **Not tested** — intentionally out of Agent 6 scope.

No source files, build outputs, binaries, system network settings, or production profile paths were modified. Writes were limited to `/tmp/hostqa-agent6-*` and campaign evidence paths (`artifacts/host-qa/20261218-055352Z/network/agent6*`, `artifacts/host-qa/20261218-055352Z/logs/agent6-*`, this report).

---

## 1. Backend / API Endpoint Inventory (Measured from source)

### 1.1 Desktop shell and renderer integration

| Purpose                                   | Exact URL / endpoint                                                                                                                                                             | Source                                                                                              |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Shell window URL                          | `https://zenkai-web.pages.dev/` (`ZENKAI_WEB_URL` override)                                                                                                                      | `src/shared/config.ts:1-2`; `src/main/window.ts:28-54`                                              |
| Primary upstream API base                 | `https://zenkaii.pages.dev` (`ZENKAI_API_BASE` override)                                                                                                                         | `src/shared/config.ts:9-10`; `src/renderer/src/services/apiBase.ts:4-9`                             |
| Fallback API base                         | `https://zenkai-web.pages.dev` (`ZENKAI_API_FALLBACK_BASE` override)                                                                                                             | `src/shared/config.ts:12-13`; `src/main/api/client.ts:78-81`                                        |
| Candidate API routes                      | `/api/stream?...`, `/api/mapping/{anilistId}`, `/api/subtitles?...`, `/api/app/release`                                                                                          | `src/main/api/routes.ts:23,27,47,59`                                                                |
| Request headers injected by Electron main | `X-Zenkai-Barrier` (default public constant, redacted here), `X-Zenkai-Embed: 1`, `Referer: <API_BASE>/`, Chrome UA                                                              | `src/shared/config.ts:15-16`; `src/main/api/client.ts:93-108`; `src/main/api/proxy.ts:119-128`      |
| Guarded media proxy                       | `<API_BASE or API_FALLBACK_BASE>/proxy?url=<encoded>&referer=<encoded>`; target must be HTTPS and hostname in stream allowlist                                                   | `src/main/api/proxy.ts:53-60,76-99,101-175`                                                         |
| Relative stream URL resolution base       | `https://zenkai-web.pages.dev` (hardcoded)                                                                                                                                       | `src/main/api/stream.ts:53-55`; `src/main/api/proxy.ts:29,60`                                       |
| Remote renderer update manifests          | `https://zenkai.pages.dev/renderer/manifest.json`, `https://zenkaii.pages.dev/renderer/manifest.json`                                                                            | `src/main/renderer-updater.ts:30-33,65-77`                                                          |
| Desktop release check                     | `https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases`                                                                                                              | `src/main/updater.ts:647`; mirrored in `rust/crates/zenkai-api/src/lib.rs:1261,1290`                |
| Renderer shield challenge/verify          | `<VITE_API_BASE or https://zenkaii.pages.dev>/api/shield/challenge`, `/api/shield/verify`                                                                                        | `src/renderer/src/lib/shield.ts:10,109,121`                                                         |
| AniList OAuth (renderer)                  | `https://anilist.co/api/v2/oauth/authorize?client_id=<CLIENT_ID>&response_type=token`                                                                                            | `src/renderer/src/lib/anilist.ts:50`                                                                |
| Supabase client                           | `https://wcvazatblggnbnrguopj.supabase.co` (GoTrue `/auth/v1/*`, PostgREST `/rest/v1/*` via `@supabase/supabase-js`; sign-in/sign-up/OTP/OAuth, `profiles`, `user_sync` upserts) | `src/renderer/src/lib/supabase.ts:3-13`; `src/renderer/src/context/AuthContext.tsx:183-236,280-356` |
| Supabase community posts read             | `GET {SUPABASE_URL}/rest/v1/community_posts` with `apikey` + bearer publishable key (redacted)                                                                                   | `rust/crates/zenkai-api/src/lib.rs:882-938`                                                         |
| Supabase community posts write            | `POST {SUPABASE_URL}/rest/v1/community_posts` with user access token (requires auth)                                                                                             | `rust/crates/zenkai-api/src/lib.rs:940-1000`                                                        |

### 1.2 Rust `zenkai-api` crate

| Purpose                                                       | Exact URL / endpoint                                                                                                                         | Source                                                                                                                   |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Compile-time default API base                                 | `https://zenkaii.pages.dev`; runtime overrides `ZENKAI_API_BASE` (strict URL validation) / `ZENKAI_API_DEFAULT` (relaxed only in debug/test) | `rust/crates/zenkai-api/src/anime_stream.rs:9-81`                                                                        |
| Forwarded API JSON                                            | `GET {base}/api/...` with `X-Zenkai-Embed`, `X-Zenkai-Barrier: <public default>`, `Referer`, Chrome UA                                       | `rust/crates/zenkai-api/src/anime_stream.rs:346-369`                                                                     |
| Auth endpoints (crate functions; no desktop call sites found) | `POST /api/v1/auth/login`, `POST /api/v1/auth/register`, `GET /api/v1/auth/me`, `POST /api/v1/auth/logout`                                   | `rust/crates/zenkai-api/src/auth.rs:54-56,76,95,114`; exported at `src/lib.rs:20`; code search found no bridge/UI caller |
| AniList GraphQL                                               | `POST https://graphql.anilist.co`                                                                                                            | `rust/crates/zenkai-api/src/lib.rs:274,351,405,702,817,859,1035,1090`; `social.rs:408`                                   |
| MangaDex API                                                  | `https://api.mangadex.org/manga`, `/manga/{id}/feed`, `/at-home/server/{chapter_id}`, `https://uploads.mangadex.org/covers/...`              | `rust/crates/zenkai-api/src/lib.rs:457,478,766`; `manga.rs:160,183,229`                                                  |
| Supabase community posts                                      | `https://wcvazatblggnbnrguopj.supabase.co/rest/v1/community_posts`                                                                           | `rust/crates/zenkai-api/src/lib.rs:882-883,900,990`                                                                      |
| TMDB API / images                                             | `https://api.themoviedb.org/3/...`, `https://image.tmdb.org/t/p/{size}{path}`                                                                | `rust/crates/zenkai-api/src/movies.rs:80,342`; `server/tmdb.js:8-10`                                                     |
| Cinemeta / OpenSubtitles Stremio addons                       | `https://v3-cinemeta.strem.io/...`, `https://opensubtitles-v3.strem.io/subtitles/...`                                                        | `rust/crates/zenkai-api/src/movies.rs:425,767,770`; `extensions.rs:79,84`                                                |
| AnimeFillerList                                               | `https://www.animefillerlist.com/shows/{slug}`                                                                                               | `rust/crates/zenkai-api/src/anime_stream.rs:533`; `server/handler.js:517`                                                |
| Jikan                                                         | `https://api.jikan.moe/v4/anime`                                                                                                             | `rust/crates/zenkai-api/src/anime_stream.rs:590`                                                                         |
| Kitsu                                                         | `https://kitsu.io/api/edge/anime`                                                                                                            | `rust/crates/zenkai-api/src/anime_stream.rs:613`                                                                         |
| Release lookup (GitHub)                                       | `https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases?per_page=30` and `/releases/latest`                                       | `rust/crates/zenkai-api/src/lib.rs:1261,1290`                                                                            |
| Third-party Stremio addon preset                              | `https://d0d76533837f-pmw-archive-stremio-addon.baby-beamup.club/manifest.json` (test fixture; not probed)                                   | `rust/crates/zenkai-api/src/extensions.rs:89`                                                                            |

### 1.3 `server/` (Cloudflare Pages Functions / Vite handler)

- Web-standard `handle(request, env)` dispatch: `server/handler.js:618-1338`; routes: `/api`, `/api/docs`, `/api/stream`, `/api/servers`, `/api/servers-available`, `/api/subtitles`, `/api/mapping/:id`, `/api/tmdb`, `/api/movies/*`, `/api/manga/*`, `/api/novel/*`, `/api/embed/*`, `/api/filler`, `/api/app/release`, `/api/local-media`, `/api/offline-video`, `/api/offline-stream`, `/proxy`, `/api/proxy`, `/api/shield/challenge`, `/api/shield/verify`.
- Upstream hosts referenced: `https://anibridge.eliasbenb.dev/api/mappings?source.descriptor=anilist:`, `https://arm.haglund.dev/api/v2/ids?source=anilist&id=`, `https://opensubtitles-v3.strem.io/subtitles` (`server/handler.js:39-41`), `https://api.themoviedb.org/3` + `https://image.tmdb.org/t/p` + `https://webpage-launchpad.lovable.app/api/public/proxy` (`server/tmdb.js:8-10`), plus provider hosts `megaplay.buzz`, `flixcloud.cc`, `moviebox.ph`, `animesalt.cx`, `123moviesfree.club`, `novelfire.net`, `anikototv.to`, `api.mangadex.org`, `api.github.com`, `wcvazatblggnbnrguopj.supabase.co`.
- Shield/barrier/rate-limit logic: `server/shield.js:10-222` (per-IP catalog limits, PoW challenge difficulty 3, HMAC token, default barrier token and default shield secret in source; values redacted in this report).
- Local media containment and Range handling: `server/handler.js:640-779`.

---

## 2. Live Network Probes (Measured)

Scripts: `artifacts/host-qa/20261218-055352Z/network/agent6_dns_probe.sh`, `agent6_http_probe.sh`. Raw output: `logs/agent6-dns-probe.log`, `logs/agent6-http-probe.log`, `logs/agent6-http-probe-extra.log`, `logs/agent6-tls-probe.log`.

No system DNS/network settings were changed (`/etc/resolv.conf` md5 `698a41f5f188c0d3a9e4298fde4631f4`). No account credentials, cookies, passwords, Supabase anon key, or TMDB keys were sent. Where noted as "candidate headers", the live probe sent the candidate's **public compile-time default** `X-Zenkai-Barrier` value plus `X-Zenkai-Embed: 1`/Referer, matching `src/main/api/client.ts`; the value is never printed in evidence.

### 2.1 DNS (18 hosts, 2026-12-18T06:26:25Z)

All 18 hosts resolved (no NXDOMAIN). Median resolution ~26 ms; outlier `zenkai.pages.dev` 1614 ms. Resolved IPs included Cloudflare anycast ranges for `*.pages.dev`, `*.supabase.co`, `graphql.anilist.co`, `stremio` addons, `anibridge`, `arm.haglund.dev`, `megaplay.buzz`, plus `20.207.73.85` for `api.github.com`, `45.129.229.1/2` for `api.mangadex.org`, `135.181.39.91` for `api.jikan.moe`, `49.44.79.236` for `api.themoviedb.org`, `84.17.38.232` for `image.tmdb.org`, `185.41.148.1` for `webpage-launchpad.lovable.app`. Full rows: `logs/agent6-dns-probe.log`.

### 2.2 TLS (2026-12-18T06:30:55Z)

| Host                               | Protocol / cipher               | Certificate             | Verification |
| ---------------------------------- | ------------------------------- | ----------------------- | ------------ |
| `zenkaii.pages.dev`                | TLSv1.3, TLS_AES_256_GCM_SHA384 | CN=zenkaii.pages.dev    | OK           |
| `zenkai-web.pages.dev`             | TLSv1.3, TLS_AES_256_GCM_SHA384 | CN=zenkai-web.pages.dev | OK           |
| `wcvazatblggnbnrguopj.supabase.co` | TLSv1.3, TLS_AES_256_GCM_SHA384 | CN=supabase.co          | OK           |
| `graphql.anilist.co`               | TLSv1.3, TLS_AES_256_GCM_SHA384 | CN=anilist.co           | OK           |
| `api.github.com`                   | TLSv1.3, TLS_AES_128_GCM_SHA256 | CN=*.github.com         | OK           |

Every successful `curl` HTTP probe also reported `ssl_verify=0` (curl success code 0). No TLS anomalies found.

### 2.3 HTTP results (short timeouts; HEAD/GET/one public GraphQL query)

| #   | Target                                                                                     | Method / auth mode                                                        | Status | Elapsed | Verdict / note                                                                                                   |
| --- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- | ------ | ------- | ---------------------------------------------------------------------------------------------------------------- |
| 1   | `https://zenkaii.pages.dev/api`                                                            | GET, candidate headers                                                    | 200    | 198 ms  | JSON `Zenkai Streaming API`, **version `1.0.4`** (repo `server/handler.js` reports `1.0.5`)                      |
| 2   | `https://zenkaii.pages.dev/api/app/release`                                                | GET, candidate headers                                                    | 200    | 793 ms  | JSON `success:true`, 59,990 bytes; `repo.full_name` is upstream `Nyyrox/Zenkai`                                  |
| 3   | `https://zenkaii.pages.dev/api/app/release`                                                | GET, no headers                                                           | 401    | 153 ms  | `{"error":"Verification required","code":"SHIELD_VERIFICATION_REQUIRED"}` — shield enforced as expected          |
| 4   | `https://zenkaii.pages.dev/api/stream?id=21&ep=1&server=megaplay&audio=sub`                | GET, candidate headers                                                    | 200    | 1.29 s  | JSON `success:true`, returns `streamUrl` via Lovable proxy + `rawStreamUrl` (not fetched/played)                 |
| 5   | `https://zenkaii.pages.dev/api/servers?id=21&ep=1&title=One+Piece`                         | GET, candidate headers                                                    | 200    | 304 ms  | `megaplay`, `vidstream`, `flixcloud`, `acdn` (179 bytes)                                                         |
| 6   | `https://zenkaii.pages.dev/api/mapping/21`                                                 | GET, candidate headers                                                    | 200    | 1.55 s  | `source:"arm"` mapping (MAL 21, TMDB 37854, IMDb tt0388629, AniDB 69)                                            |
| 7   | `https://zenkaii.pages.dev/api/subtitles?id=21&ep=1`                                       | GET, candidate headers                                                    | 200    | 400 ms  | 7,672 bytes OpenSubtitles entries                                                                                |
| 8   | `https://zenkaii.pages.dev/proxy?url=https%3A%2F%2Fmegaplay.buzz%2F`                       | GET, candidate headers                                                    | 200    | 2.33 s  | Live proxy works for allowlisted host (15,797-byte HTML)                                                         |
| 9   | `https://zenkaii.pages.dev/proxy?url=http%3A%2F%2F127.0.0.1%3A9%2Fx`                       | GET, candidate headers                                                    | 403    | 198 ms  | `Target host restricted (SSRF prevention)`                                                                       |
| 10  | `https://zenkaii.pages.dev/proxy?url=http%3A%2F%2F169.254.169.254%2Flatest%2Fmeta-data%2F` | GET, candidate headers                                                    | 403    | 230 ms  | `Target host restricted (SSRF prevention)`                                                                       |
| 11  | `https://zenkai-web.pages.dev/api`                                                         | GET, plain                                                                | 200    | 648 ms  | `text/html` SPA shell, **not JSON** (fallback base does not expose API docs)                                     |
| 12  | `https://zenkai-web.pages.dev/`                                                            | GET, plain                                                                | 200    | 610 ms  | HTML SPA (expected for shell URL)                                                                                |
| 13  | `https://zenkai-web.pages.dev/api/stream?id=21&ep=1&server=megaplay&audio=sub`             | GET, no headers                                                           | 401    | 313 ms  | New shield message: `Zenkai Shield: Access verification required`, includes `challengeUrl:/api/shield/challenge` |
| 14  | `https://zenkai-web.pages.dev/api/stream?...`                                              | GET, candidate headers                                                    | 401    | 332 ms  | **Still 401** with candidate barrier token; fallback cannot serve desktop stream API                             |
| 15  | `https://zenkai-web.pages.dev/api/servers?id=21&ep=1`                                      | GET, candidate headers                                                    | 200    | 597 ms  | Returns HTML SPA (14,508 bytes), not JSON                                                                        |
| 16  | `https://zenkaii.pages.dev/renderer/manifest.json`                                         | GET, plain                                                                | 200    | 170 ms  | `text/html` (HTML app shell, 6,355 bytes), **not JSON manifest**                                                 |
| 17  | `https://zenkai.pages.dev/renderer/manifest.json`                                          | GET, plain                                                                | 200    | 869 ms  | `text/html` HTML shell (1,468 bytes), **not JSON manifest**                                                      |
| 18  | `https://graphql.anilist.co/`                                                              | GET, plain                                                                | 404    | 659 ms  | JSON error: "Not Found. Use POST request" — expected                                                             |
| 19  | `https://graphql.anilist.co/`                                                              | POST public read-only query `{Media(id:21,type:ANIME){id title{romaji}}}` | 200    | 636 ms  | `{"data":{"Media":{"id":21,"title":{"romaji":"ONE PIECE"}}}}`                                                    |
| 20  | `https://anilist.co/`                                                                      | HEAD                                                                      | 200    | 989 ms  | OAuth host reachable                                                                                             |
| 21  | `https://api.mangadex.org/manga?limit=1&title=one%20piece`                                 | GET, browser UA                                                           | 302    | 567 ms  | `Redirecting to bot challenge page...` (87-byte text/plain)                                                      |
| 22  | `https://api.mangadex.org/manga?limit=1&title=one%20piece`                                 | GET, UA `ZenkaiDesktop-Rust/0.2`                                          | 200    | 831 ms  | JSON `result:ok` contains One Piece — candidate UA path works                                                    |
| 23  | `https://wcvazatblggnbnrguopj.supabase.co/auth/v1/health`                                  | GET, no key                                                               | 401    | 451 ms  | `No API key found in request` (expected; no credential sent)                                                     |
| 24  | `https://wcvazatblggnbnrguopj.supabase.co/rest/v1/community_posts?select=id&limit=1`       | GET, no key                                                               | 401    | 178 ms  | `No API key found in request` (expected)                                                                         |
| 25  | `https://wcvazatblggnbnrguopj.supabase.co/auth/v1/token?grant_type=password`               | GET, no key                                                               | 401    | 885 ms  | `No API key found in request` (no login attempted)                                                               |
| 26  | `https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases?per_page=1`             | GET                                                                       | 200    | 630 ms  | 46,017 bytes JSON, release id 486777766                                                                          |
| 27  | `https://api.jikan.moe/v4/anime?limit=1`                                                   | GET                                                                       | —      | timeout | `curl_exit=28`; IPv4 retry also TCP connect timed out after 12,003 ms (host egress)                              |
| 28  | `https://api.themoviedb.org/3/configuration`                                               | GET, no key                                                               | —      | timeout | `curl_exit=28`; IPv4 retry TCP connect timed out after 12,003 ms (host egress)                                   |
| 29  | `https://image.tmdb.org/t/p/w92/`                                                          | HEAD                                                                      | 404    | 268 ms  | TLS reachable; 404 on empty path (`curl_exit=18` due to HEAD 404 body mismatch)                                  |
| 30  | `https://kitsu.io/api/edge/anime?page%5Blimit%5D=1`                                        | GET                                                                       | 200    | 514 ms  | JSON API reachable                                                                                               |
| 31  | `https://www.animefillerlist.com/shows/one-piece`                                          | HEAD                                                                      | 200    | 676 ms  | Reachable                                                                                                        |
| 32  | `https://v3-cinemeta.strem.io/manifest.json`                                               | GET                                                                       | 200    | 239 ms  | JSON manifest reachable                                                                                          |
| 33  | `https://opensubtitles-v3.strem.io/manifest.json`                                          | GET                                                                       | 200    | 225 ms  | JSON manifest reachable                                                                                          |
| 34  | `https://anibridge.eliasbenb.dev/api/mappings?source.descriptor=anilist:21`                | GET (default and candidate UA + Accept JSON)                              | 404    | 628 ms  | HTML 404 page (45,124 bytes); handler falls back to ARM                                                          |
| 35  | `https://arm.haglund.dev/api/v2/ids?source=anilist&id=21`                                  | GET                                                                       | 200    | 554 ms  | JSON mapping reachable                                                                                           |
| 36  | `https://webpage-launchpad.lovable.app/api/public/proxy`                                   | GET                                                                       | 400    | 492 ms  | `{"error":"Missing required ?url= parameter"}`                                                                   |
| 37  | `https://megaplay.buzz/`                                                                   | GET                                                                       | 200    | 594 ms  | HTML reachable                                                                                                   |

Note: the first `anilist_graphql_query` attempt in `agent6-http-probe.log` failed locally due to shell brace expansion (`curl_exit=3`); it was re-run correctly via a JSON body file (row 19).

---

## 3. Local Backend Route / Auth / Persistence Tests (Measured)

Harness: `network/agent6-local-routes.test.mjs` and `agent6-local-routes-2.test.mjs`, executed with the repo's existing `vitest@5.1.0` (`--root /tmp/hostqa-agent6-server`, no packages installed). It imports the shipped `server/handler.js` directly and calls `handle(new Request(...), env)` in-process; results in `network/agent6-local-routes-results.log` (41 probes) and `agent6-local-routes-results-2.log` (4 probes). Timeout-free local calls unless noted.

### 3.1 Route contracts and input validation (`IS_DEV: true`)

| Case                                 | Status             | Result                                                                                         |
| ------------------------------------ | ------------------ | ---------------------------------------------------------------------------------------------- |
| `GET /api`                           | 200                | JSON, `version: "1.0.5"`, routes listed; `Cache-Control: no-store`, CORS `*`                   |
| `GET /api` with `Accept: text/html`  | 302                | `Location: /api`                                                                               |
| `OPTIONS /api/stream`                | 204                | CORS preflight headers                                                                         |
| `GET /api/stream` (missing id/title) | 400                | `{"error":"Missing id or title"}`                                                              |
| `GET /api/stream?id=abc&ep=xyz`      | 400                | Same validation error (no upstream call)                                                       |
| `GET /api/tmdb` (missing params)     | 400                | `{"error":"Missing id or title"}`                                                              |
| `GET /api/manga/sources`             | 200                | `sources: [weebcentral, demonicscans, comick, manhua, asura, mangadex]`, default `weebcentral` |
| `GET /api/manga/does-not-exist`      | 404                | `{"error":"Unknown manga route"}`                                                              |
| `GET /api/novel/does-not-exist`      | 404                | `{"error":"Unknown novel route"}`                                                              |
| `GET /api/mapping/abc`               | unhandled (`null`) | Non-matching route falls through to SPA (adapter would 404); no error body                     |
| `GET /api/agent6-unknown-route`      | unhandled (`null`) | Same fallthrough behavior                                                                      |

### 3.2 Local media persistence isolation (`ZENKAI_DOWNLOAD_DIR=/tmp/hostqa-agent6-server/downloads`)

| Case                                                          | Status | Result                                                                                        |
| ------------------------------------------------------------- | ------ | --------------------------------------------------------------------------------------------- |
| `GET /api/local-media` (no path)                              | 404    | `File not found`                                                                              |
| `GET /api/local-media?path=tiny.mp4` with `Range: bytes=0-15` | 206    | `Content-Range: bytes 0-15/2048`, 16 bytes, `Content-Type: video/mp4`, `Accept-Ranges: bytes` |
| `Range: bytes=9999-10000`                                     | 416    | `Content-Range: bytes */2048`                                                                 |
| Traversal `../outside/leak.mp4`                               | 403    | `Access denied: path outside download root`                                                   |
| Absolute `/etc/passwd`                                        | 403    | `Access denied: path outside download root`                                                   |
| Disallowed extension `secret.txt`                             | 403    | `Access denied: unsupported media extension`                                                  |
| Symlink escape `escape.mp4 → /tmp/.../outside/leak.mp4`       | 403    | `Access denied: path escapes download root`                                                   |
| NUL byte `tiny.mp4%00.txt`                                    | 403    | `Invalid file path`                                                                           |

Containment and Range logic behaved correctly; no file outside the isolated temp root was served.

### 3.3 Proxy validation, SSRF, and degraded network (local handler)

| Target URL (via `/proxy?url=`)               | Status | Elapsed  | Result                                                                                  |
| -------------------------------------------- | ------ | -------- | --------------------------------------------------------------------------------------- |
| missing `url`                                | 403    | 0 ms     | `Missing URL parameter`                                                                 |
| `file:///etc/passwd`                         | 403    | 1 ms     | `Only HTTP and HTTPS protocols permitted`                                               |
| `ftp://example.com/x`                        | 403    | 0 ms     | Same protocol error                                                                     |
| `http://127.0.0.1:9/x`                       | 403    | <1 ms    | `Target host restricted (SSRF prevention)`                                              |
| `http://169.254.169.254/latest/meta-data/`   | 403    | <1 ms    | `Target host restricted (SSRF prevention)`                                              |
| `http://10.0.0.1/x`                          | 403    | 1 ms     | `Private IP addresses prohibited`                                                       |
| `http://192.0.2.1/x`                         | 403    | 0 ms     | `Target host not in permitted media streaming list`                                     |
| `https://user:pass@example.com/`             | 403    | 1 ms     | `Credentials in URL are not permitted`                                                  |
| `https://example.com/`                       | 403    | 3 ms     | Not in allowlist                                                                        |
| `https://megaplay.buzz/` (allowlisted)       | 200    | 517 ms   | Proxied HTML (15,795 bytes)                                                             |
| `http://megaplay.buzz/` (allowlisted)        | 200    | 604 ms   | Plain HTTP accepted by server proxy (differs from Electron main proxy HTTPS-only check) |
| `https://no-such-host-agent6.megaplay.buzz/` | 403    | 1,043 ms | `DNS resolution failed: no-such-host-agent6.megaplay.buzz` — graceful, no hang          |
| `https://no-such-host-agent6.invalid/`       | 403    | 0 ms     | Not in allowlist                                                                        |

### 3.4 Shield/auth behavior (`SHIELD_ON`, no `IS_DEV`)

| Case                                                                        | Status | Result                                                                                                                                                                       |
| --------------------------------------------------------------------------- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /api` no headers / allowed Origin / bogus `X-Zenkai-Shield: 0.0.bogus` | 200    | Public docs route; shield token check is skipped because guard is `path.startsWith("/api/")` (`server/shield.js:183`) and `/api` lacks trailing slash. No user data returned |
| `GET /api` with `Origin: https://evil.example`                              | 403    | `Access denied by Zenkai barrier` (`SHIELD_BARRIER_BLOCKED`)                                                                                                                 |
| `GET /api` with `Referer: https://evil.example/page`                        | 403    | Same barrier block                                                                                                                                                           |
| `GET /api/app/release` no token                                             | 401    | `Verification required` (`SHIELD_VERIFICATION_REQUIRED`)                                                                                                                     |
| `GET /api/stream?id=21&ep=1` no token                                       | 401    | `Verification required`                                                                                                                                                      |
| `GET /api/stream?...` + `X-Zenkai-Embed: 1` + `Referer: .../embed`          | 200    | Embed bypass allowed by design; live lookup took 840 ms (external call)                                                                                                      |
| `GET /api/shield/challenge`                                                 | 200    | JSON `{cid, salt, difficulty:3, t, cap:1, sig, ... svg}`                                                                                                                     |
| `POST /api/shield/verify` malformed JSON                                    | 403    | `{"error":"Verification failed","code":"SHIELD_BAD_PROOF"}`                                                                                                                  |
| `GET /api/shield/verify`                                                    | 404    | `Not available`                                                                                                                                                              |
| `/proxy?url=http://127.0.0.1:9/x` (no shield token)                         | 403    | SSRF still enforced                                                                                                                                                          |
| `/api/local-media?path=tiny.mp4` (no shield token)                          | 401    | `Verification required`                                                                                                                                                      |

**Secret/error leakage check:** The `server/handler.js` responses across all 45 probes were inspected for request-header echo or credential patterns. None of the responses contained `X-Zenkai-Barrier`, bearer tokens, publishable keys, or `eyJ...` JWT-looking strings (harness assertion recorded no `LEAK_DETECTED` lines; independent scan of all Agent 6 evidence files returned `AGENT6_EVIDENCE_SECRET_SCAN=CLEAN`).

---

## 4. Candidate CLI Check (Measured)

Raw output: `logs/agent6-candidate-cli.log`. Only isolated `--data-dir` paths under `/tmp/hostqa-agent6-data/` were used; the default production data directory was never passed to the binary.

| Command                                                                                         | Exit | Output (verbatim, local temp paths only)                                                                                                                             |
| ----------------------------------------------------------------------------------------------- | ---- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `./rust/target/debug/zenkai-ui --version`                                                       | 0    | `zenkai-ui 1.3.0`                                                                                                                                                    |
| `./rust/target/debug/zenkai-ui --help`                                                          | 0    | Help text listing CLI flags (`--probe`, `--self-check [--data-dir D]`, `--playback-smoke`, `--apply-update`, `--route`, benchmarks); no network/auth CLI flags exist |
| `--self-check --data-dir /tmp/hostqa-agent6-data/fresh`                                         | 0    | `self-check ok version=1.3.0 db=/tmp/hostqa-agent6-data/fresh/zenkai.db recovered=false`                                                                             |
| Repeat fresh self-check (idempotence)                                                           | 0    | Same `ok`, `recovered=false`; single 131,072-byte `zenkai.db` in isolated dir                                                                                        |
| `--self-check --data-dir /tmp/hostqa-agent6-data/corrupt` (53-byte non-SQLite file pre-planted) | 0    | `self-check ok version=1.3.0 db=.../corrupt/zenkai.db recovered=true`; produced `zenkai.db.corrupt.bak` (53 bytes) + new 131,072-byte `zenkai.db`                    |

No tokens or secrets appeared in CLI output. `--self-check` has no network dependency and succeeded on the offline/corrupt-DB paths. `--probe` (GPU/libmpv capability probe, no network surface) was **Not tested** by Agent 6 (assigned to hardware agent; no bearing on network/account scope).

---

## 5. Existing Prebuilt Rust Test Binaries (Fixture/Unit Evidence — Measured, Not Rebuilt)

Existing binaries in `rust/target/debug/deps/` built 2026-12-18T05:58:20–23Z (before Agent 6 session) were executed directly; Agent 6 did not rebuild anything. Raw log: `logs/agent6-prebuilt-rust-tests.log`.

| Binary (sha256)                                        | Tests | Result                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------ | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `zenkai_api-5a3603c541f1844d` (`2ca6008c...`)          | 19    | **19 passed, 0 failed** (0.02 s) — includes `auth::tests::blocks_ssrf_and_empty_tokens`, `auth::tests::deserializes_camel_and_snake_case_auth_payloads`, `library::*`, `progress::*`, `anime_stream::*`, `tests::blocks_ssrf_redirect_hops`, `tests::loads_authentic_bundled_home_snapshot`, release-selector test |
| `provider_acceptance-88d1b40e4741bd2b` (`1935cd99...`) | 4     | **4 passed, 0 failed** (0.00 s) — provider normalization/parsing fixtures for novel/manga/movies/anime                                                                                                                                                                                                             |
| `security_regression-57f6ffb3931e219e` (`5036bc99...`) | 3     | **3 passed, 0 failed** (0.01 s) — unsafe schemes/private IP/metadata blocking, traversal/filename sanitization, SSRF redirect/timeout checks                                                                                                                                                                       |

These use local JSON fixtures and local `TcpListener` loops only; they are **unit/fixture evidence**, not live backend, live account, or live upstream verification.

---

## 6. Account Workflows — Live Status

No test account, email, password, OAuth token, or API credential was provided or used; no signup/login write was attempted. All account-scoped workflows are **UNVERIFIED** against live upstream.

| Workflow                                                                                 | Status                                  | Exact reason                                                                                                                                                 |
| ---------------------------------------------------------------------------------------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Email/password sign-in (`AuthContext.tsx:183-212`, Supabase GoTrue)                      | **UNVERIFIED**                          | No test account credentials; token endpoint only probed unauthenticated (401, no key sent)                                                                   |
| Sign-up + `profiles`/`user_sync` upsert (`AuthContext.tsx:213-270`)                      | **UNVERIFIED**                          | Account creation explicitly out of scope; would mutate upstream data                                                                                         |
| Google OAuth / email OTP / deep-link session restore (`AuthContext.tsx:146-180,313-356`) | **UNVERIFIED**                          | Requires interactive provider/account; not exercised                                                                                                         |
| AniList OAuth connect and list sync (`src/renderer/src/lib/anilist.ts:41-60`)            | **UNVERIFIED**                          | Requires AniList account/CLIENT_ID; only `https://anilist.co/` HEAD reachability measured (200)                                                              |
| AniList user-scoped GraphQL sync/schedule                                                | **UNVERIFIED**                          | Requires user token; public anonymous GraphQL query measured 200                                                                                             |
| Library sync (`library.rs`, `/api/v1/user/library/...`)                                  | **UNVERIFIED**                          | Requires auth token; only URL-builder SSRF/traversal unit checks passed                                                                                      |
| Progress sync (remote) / watchlist sync                                                  | **UNVERIFIED**                          | Local SQLite tables `playback_progress`/`watchlist` exist and self-check opened DB successfully, but no account was signed in; remote sync not exercised     |
| Rust `/api/v1/auth/{login,register,me,logout}` live behavior                             | **UNVERIFIED**                          | No credentials; code search found no desktop bridge/UI call sites for these crate functions (`auth.rs` only re-exported at `lib.rs:20` and unit-tested)      |
| Community posts read/write (`lib.rs:882-1000`)                                           | **UNVERIFIED**                          | Reading needs `apikey`/publishable key (not submitted); writing needs user access token. Unauthenticated `/rest/v1/community_posts` returned 401 as expected |
| Supabase realtime / profile updates                                                      | **UNVERIFIED**                          | Requires authenticated session; not tested                                                                                                                   |
| Live playback stream fetch via `/api/stream`                                             | Partially measured (API resolution 200) | Stream URL returned by live API was intentionally not fetched/played; no media playback or account gating verified                                           |

No synthetic/mock backend responses were created for any of these workflows.

---

## 7. Offline / Degraded-Network Handling

- **Upstream metadata timeouts observed:** `api.jikan.moe` and `api.themoviedb.org` failed TCP connect from this host (6 s initial, 12 s IPv4 retry, `curl_exit=28`). Candidate paths depending on Jikan/TMDB direct could not be live-verified; local `server/handler.js` wraps TMDB/search errors in safe empty/fallback JSON (`server/handler.js:952-992`) rather than crashing, as verified by code inspection and local `/api/tmdb` missing-param probe (`400`).
- **Proxy NXDOMAIN:** local handler returned `403 {"error":"DNS resolution failed: ..."}` in ~1.04 s, no hang and no stack trace.
- **Proxy private/loopback/metadata targets:** blocked locally and on live primary upstream (`403` in ~0.2 s).
- **Remote renderer manifest failure:** both manifest URLs returned HTML instead of JSON; `fetchManifest()` parses JSON inside `try/catch` and returns `null` (`src/main/renderer-updater.ts:65-77`), and `checkForRendererUpdate` reports `No update manifest reached` — fail-safe (no crash), but remote renderer update is non-functional.
- **Offline CLI:** `--self-check` requires no network and completed normally (exit 0) on fresh and corrupt isolated DBs.
- **Offline account/sync behavior:** **UNVERIFIED** — no signed-in session or live auth path was exercised; mocks forbidden.

---

## 8. Security Hygiene & Observations

1. **Redaction:** No secret values are present in Agent 6 logs, scripts, harnesses, or this report. The public compile-time barrier token was read from `src/shared/config.ts` at probe time and never logged. A regex scan of all 10 Agent 6 evidence files for Supabase publishable keys, JWT-like strings, barrier token literals, bearer values, and TMDB key patterns returned clean (`AGENT6_EVIDENCE_SECRET_SCAN=CLEAN`). No cookies or user auth headers were ever submitted.
2. **Static secret exposure in repo (pre-existing upstream pattern, values redacted):** `src/renderer/src/lib/supabase.ts:4` hardcodes a default publishable Supabase key; `server/tmdb.js:12-15` hardcodes default TMDB bearer/API key values (these are server-bundle fallbacks); `src/shared/config.ts:15` and `server/shield.js:10` contain a default barrier token; `server/shield.js:160` contains a default shield HMAC secret when unset. Our live probes confirmed the published barrier token unlocks the primary `zenkaii.pages.dev/api/*` endpoints (read-only requests, no user data). This should be reviewed as credential/secret management debt, not treated as a new regression from this candidate.
3. **Shield bypass scope (observation):** `/api` (no trailing slash) is exempt from the shield token check (`server/shield.js:183`), returning public API docs. Auth-protected routes (`/api/app/release`, `/api/stream`, `/api/local-media`) correctly returned 401 locally without token; cross-origin `Origin`/`Referer` by non-allowlisted hosts returned 403.
4. **Transport policy mismatch:** `server/handler.js` `/proxy` allows `http://` for allowlisted hosts (measured 200 for `http://megaplay.buzz/`), while Electron main `src/main/api/proxy.ts:81-83` rejects non-HTTPS. Not an account/data exposure, but inconsistent.
5. **Electron invariants:** no changes were made to `src/`, `rust/`, `server/`, or `package.json`.

---

## 9. Defects / Findings (Evidence-Backed)

| ID     | Severity         | Finding                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Evidence                                                                                                                                          |
| ------ | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **D1** | Medium           | **Fallback API base is non-functional for desktop JSON/proxy calls.** `API_FALLBACK_BASE=https://zenkai-web.pages.dev` returns HTML for `/api` and `/api/servers`, and returns `401 SHIELD_VERIFICATION_REQUIRED` for `/api/stream` even with the candidate's barrier/embed headers. `client.ts` only falls back on 5xx/network exception and throws on 401; `proxy.ts` similarly throws on non-5xx. A primary API outage cannot be rescued by fallback. | `src/shared/config.ts:12-13`; `src/main/api/client.ts:78-81,124-152`; `logs/agent6-http-probe.log` rows 11–15; `logs/agent6-http-probe-extra.log` |
| **D2** | Low              | **Renderer update manifest URLs return HTML 200 instead of JSON** on both configured hosts; remote renderer update silently no-ops (`No update manifest reached`, fail-safe).                                                                                                                                                                                                                                                                            | `src/main/renderer-updater.ts:30-33,65-77`; `logs/agent6-http-probe.log` rows 16–17                                                               |
| **D3** | Low              | **AniBridge mapping endpoint returns 404 HTML** (with default and candidate UA); live mapping for AniList 21 only succeeds via ARM fallback (`source:"arm"`).                                                                                                                                                                                                                                                                                            | `server/handler.js:39-40,109-117`; `logs/agent6-http-probe-extra.log`; `logs/agent6-http-probe.log` rows 34–35                                    |
| **D4** | Info             | **Version skew:** live `https://zenkaii.pages.dev/api` reports API version `1.0.4`; repo `server/handler.js` responds `1.0.5`. Live `/api/app/release` advertises upstream repo `Nyyrox/Zenkai`, not the desktop fork.                                                                                                                                                                                                                                   | `logs/agent6-http-probe.log` rows 1–2; `network/agent6-local-routes-results.log` line 1                                                           |
| **D5** | Info/Environment | **Egress timeouts to Jikan and TMDB APIs from this host** (TCP connect timeout 12 s). Any feature relying on live Jikan or direct TMDB from this host cannot be verified here.                                                                                                                                                                                                                                                                           | `logs/agent6-http-probe.log` rows 27–28; re-probe in session output                                                                               |
| **D6** | Low              | **Proxy transport policy mismatch:** server-side `/proxy` accepts plain `http://` for allowlisted media hosts; Electron main proxy enforces HTTPS-only.                                                                                                                                                                                                                                                                                                  | `server/handler.js:259-279`; `src/main/api/proxy.ts:81-83`; `network/agent6-local-routes-results-2.log`                                           |
| **D7** | Info             | **`/api` docs route bypasses shield token requirement** due to `startsWith("/api/")` path check; with an allowlisted Origin and a bogus shield token it still returns 200. Only public docs data is exposed.                                                                                                                                                                                                                                             | `server/shield.js:183`; `network/agent6-local-routes-results.log` (SHIELD_ON `/api` rows)                                                         |
| **D8** | Security debt    | **Default keys/secrets shipped in source** (Supabase publishable key, TMDB bearer/API key, barrier token, shield HMAC fallback). Values redacted; see §8.2.                                                                                                                                                                                                                                                                                              | `src/renderer/src/lib/supabase.ts:4`; `server/tmdb.js:12-15`; `src/shared/config.ts:15`; `server/shield.js:10,160`                                |

No crash, hang, stack-trace leak, or secret echo was observed in the exercised backend/CLI paths.

---

## 10. Explicit UNVERIFIED Items (Summary)

1. Supabase sign-in, sign-up, Google OAuth, email OTP, session refresh, profile upsert — **no test account/credentials; account creation out of scope**.
2. Supabase authenticated reads/writes (`profiles`, `user_sync`, `community_posts` write, realtime) — **requires authenticated session; publishable key intentionally not submitted**.
3. AniList OAuth connect/token flow and user-scoped AniList list/schedule sync — **requires AniList account/token**.
4. Remote library sync, progress sync, watchlist sync — **requires authenticated account; only local SQLite presence and self-check measured**.
5. Rust `/api/v1/auth/*` live login/register/me/logout — **no credentials; functions appear unused by desktop bridge**.
6. Live Jikan / direct TMDB API functionality — **connection timeouts from this host**.
7. Live media stream fetching/playback and CDN segment retrieval — **intentionally not exercised** (API resolution only; no copyrighted media fetched).
8. Rust IPC bridge `route_api_fetch` end-to-end inside Electron — **not exercised by Agent 6** (UI/runtime session owned by Agent 8; no live account).
9. `--probe` CLI path — **Not tested** (GPU/libmpv scope, no network relevance).

---

## 11. Evidence Index

| Path                                                                           | Contents                                                                        |
| ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| `artifacts/host-qa/20261218-055352Z/network/agent6_dns_probe.sh`               | DNS probe script (read-only)                                                    |
| `artifacts/host-qa/20261218-055352Z/network/agent6_http_probe.sh`              | HTTP/TLS probe script (redacts header values)                                   |
| `artifacts/host-qa/20261218-055352Z/network/agent6-local-routes.test.mjs`      | Local handler route/auth/SSRF/media test harness (41 probes)                    |
| `artifacts/host-qa/20261218-055352Z/network/agent6-local-routes-2.test.mjs`    | Proxy allowlist/NXDOMAIN harness (4 probes)                                     |
| `artifacts/host-qa/20261218-055352Z/network/agent6-local-routes-results.log`   | Local handler results, 2026-12-18T06:28:55Z                                     |
| `artifacts/host-qa/20261218-055352Z/network/agent6-local-routes-results-2.log` | Proxy/NXDOMAIN results, 2026-12-18T06:29:14Z                                    |
| `artifacts/host-qa/20261218-055352Z/logs/agent6-dns-probe.log`                 | DNS results for 18 hosts, 2026-12-18T06:26:25Z                                  |
| `artifacts/host-qa/20261218-055352Z/logs/agent6-http-probe.log`                | Primary HTTP/TLS probes, 2026-12-18T06:26:43–06:27:06Z                          |
| `artifacts/host-qa/20261218-055352Z/logs/agent6-http-probe-extra.log`          | Candidate-UA/fallback/live-endpoint extra probes, 2026-12-18T06:30:34–06:31:12Z |
| `artifacts/host-qa/20261218-055352Z/logs/agent6-tls-probe.log`                 | OpenSSL TLS handshake summaries, 2026-12-18T06:30:55Z                           |
| `artifacts/host-qa/20261218-055352Z/logs/agent6-candidate-cli.log`             | Candidate CLI version/help/self-check/recovery results, 2026-12-18T06:29:52Z    |
| `artifacts/host-qa/20261218-055352Z/logs/agent6-prebuilt-rust-tests.log`       | 26 prebuilt fixture/unit test passes, 2026-12-18T06:29:45Z                      |

**Total Agent 6 evidence size:** ~65 KB of logs/scripts/harnesses (~130 KB including this report). Disk `/` remained at ~2.70–2.74 GiB free (99% used); no safety threshold (<1.5 GiB) reached.
