# Zenkai Desktop — Provider Acceptance Matrix

**Date:** 2026-12-08  
**Probe Method:** Direct non-destructive HTTP/JSON probes + Rust unit parser & SSRF tests.

| Provider / Service | Request URL & Method | Auth / Headers | Timeout / Retry / Rate-Limit | Live Probe Observed | Acceptance Status |
|---|---|---|---|---|---|
| **AniList GraphQL** (`lib.rs`, `social.rs`) | `POST https://graphql.anilist.co` | `Content-Type: application/json`, optional `Bearer` token for Viewer/Watchlist | 12–15s timeout, no auto-retry | **`HTTP 200`** (`Overgeared` returned) | **PASS (Verified Live)** |
| **MangaDex** (`lib.rs`, `manga.rs`) | `GET https://api.mangadex.org/manga` & `/feed` & `/at-home/server/{id}` | `User-Agent` | 12s timeout, no retry | **`HTTP 200`** (`Chainsaw Man` returned) | **PASS (Verified Live)** |
| **Kitsu Fallback** (`anime_stream.rs`) | `GET https://kitsu.io/api/edge/anime?filter[text]=...` | `Accept: application/vnd.api+json` | 12s timeout | **`HTTP 200`** (payload returned) | **PASS (Verified Live)** |
| **AnimeFillerList** (`anime_stream.rs`) | `GET https://www.animefillerlist.com/shows/{slug}` | Standard GET | 10s timeout | **`HTTP 200`** (HTML returned) | **PASS (Verified Live)** |
| **OpenSubtitles Stremio** (`movies.rs`) | `GET https://opensubtitles-v3.strem.io/subtitles/{movie\|series}/...json` | Standard GET | 8s timeout | **`HTTP 200`** (`tt1375666` subs returned) | **PASS (Verified Live)** |
| **Supabase Public Read** (`lib.rs`, `social.rs`) | `GET https://wcvazatblggnbnrguopj.supabase.co/rest/v1/{community_posts,profiles}` | `apikey` + `Authorization: Bearer <anon>` | 12s timeout | **`HTTP 200`** (posts & ranked profiles returned) | **PASS (Verified Live)** |
| **Supabase Authenticated Write / DM** (`social.rs`) | `POST/PATCH .../rest/v1/{community_posts,community_comments,profiles,direct_messages}` | `apikey` + user `Bearer` token from OS Keyring | 12s timeout; fails closed without token | **Not probed mutatively** (no test write) | **IMPLEMENTED (Auth-gated)** |
| **Jikan v4 Fallback** (`anime_stream.rs`) | `GET https://api.jikan.moe/v4/anime?q=...` | Standard GET | 12s timeout | **`ERR: timed out`** (10s probe timeout) | **BLOCKED / DEGRADED (Upstream Timeout)** |
| **Zenkai API: Anime Servers & Stream** (`megaplay`, `flixcloud`, `acdn`, `vidstream`) | `GET https://zenkaii.pages.dev/api/{servers,stream}` | `X-Zenkai-Embed: 1`, `X-Zenkai-Barrier: zenkai-barrier-apk-2026-v1` | 12–25s timeout | **`HTTP 401`** `{"error":"Verification required","code":"SHIELD_VERIFICATION_REQUIRED"}` | **BLOCKED (Shield 401 on live host)** |
| **Zenkai API: TMDB & MovieBox** (`movies.rs`) | `GET https://zenkaii.pages.dev/api/movies/*` & `/api/movies/stream` | `X-Zenkai-Barrier`, `X-Zenkai-Embed` | 15–25s timeout | **`HTTP 401`** `SHIELD_VERIFICATION_REQUIRED` | **BLOCKED (Shield 401 on live host)** |
| **Zenkai API: Manga (5 Providers)** (`weebcentral`, `demonicscans`, `comick`, `manhua`, `asura`) | `GET https://zenkaii.pages.dev/api/manga/{home,search,chapters,pages}` | `X-Zenkai-Barrier` | 15–18s timeout | **`HTTP 401`** `SHIELD_VERIFICATION_REQUIRED` | **BLOCKED (Shield 401 on live host)** |
| **Zenkai API: Novels (4 Providers)** (`lnori`, `novelfire`, `novelfull`, `webnovel`) | `GET https://zenkaii.pages.dev/api/novel/{home,search,detail,chapters,read}` | `X-Zenkai-Barrier` | 18–25s timeout | **`HTTP 401`** `SHIELD_VERIFICATION_REQUIRED` | **BLOCKED (Shield 401 on live host)** |
