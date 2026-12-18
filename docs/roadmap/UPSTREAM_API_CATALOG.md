# Upstream API Catalog — Zenkai Web v1.0+ (HEAD: ddd7726)

## Authentication Endpoints

| Method | Path | Contract |
|---|---|---|
|  |  | Body: . Returns . Sets  cookie. |
|  |  | Body: . Returns . Sets  cookie. |
|  |  | Requires session token (cookie or ). Clears  cookie. Returns . |
|  |  | Requires authentication. Returns . |
|  |  | Query: . Returns availability result. |
|  |  | Requires authentication. Body: profile update fields. Returns . |
|  |  | Public profile by username. Returns . |

## Anime Catalogue Endpoints

| Method | Path | Contract |
|---|---|---|
|  |  | Query: ,  (1-50),  (WINTER/SPRING/SUMMER/FALL),  (1900-2200),  (FINISHED/RELEASING/NOT_YET_RELEASED/CANCELLED/HIATUS), ,  (TV/TV_SHORT/MOVIE/OVA/ONA/SPECIAL/MUSIC),  (TRENDING/POPULARITY_DESC/SCORE_DESC/START_DATE_DESC/FAVOURITES_DESC/TITLE_ROMAJI). Returns . |
|  |  | Query: , . Returns trending anime from provider rankings. |
|  |  | Query: , . Returns popular anime. |
|  |  | Query: , , , . Returns seasonal anime for given season/year. |
|  |  /  |  | Query: , . Returns top-rated anime (AniList averageScore 0-100). |
|  |  | Query: , . Recently added to catalogue (database-backed, works even when AniList unreachable). |
|  |  | Query: , . Ordered by provider's , not sync timestamp. |
|  |  | Path:  ∈ {trending, popular, seasonal, topRated}. Query: , , , , , , . Returns ranked results with bucket-specific ordering. |
|  |  | Returns  — all genres in the catalogue (case-collapsed). |

## Home / Aggregated Payload

| Method | Path | Contract |
|---|---|---|
|  |  | Query:  (1-50). Aggregated server-side payload for the home page. Each section carries its own status so one failing provider does not blank the whole page. |

## Manga Catalogue Endpoints

| Method | Path | Contract |
|---|---|---|
|  |  | Query:  (1-100, default 20),  (default 0), ,  (ONGOING/COMPLETED/HIATUS/CANCELLED), ,  (boolean). Returns . |
|  |  | Alias for  with same query contract. |
|  |  | Query:  (min 1, max 120),  (1-100, default 20). Returns . Database-first with MangaDex fallback. |
|  |  | Path: uid=1000(ashutoshsahoo) gid=1000(ashutoshsahoo) groups=1000(ashutoshsahoo),4(adm),27(sudo),107(lpadmin),121(docker) = MangaDex id. Returns full detail including relations. |
|  |  | Path: uid=1000(ashutoshsahoo) gid=1000(ashutoshsahoo) groups=1000(ashutoshsahoo),4(adm),27(sudo),107(lpadmin),121(docker) = MangaDex id. Returns . |
|  |  | Path: uid=1000(ashutoshsahoo) gid=1000(ashutoshsahoo) groups=1000(ashutoshsahoo),4(adm),27(sudo),107(lpadmin),121(docker) = MangaDex id. Query:  (default en). Returns . |
|  |  | Path: uid=1000(ashutoshsahoo) gid=1000(ashutoshsahoo) groups=1000(ashutoshsahoo),4(adm),27(sudo),107(lpadmin),121(docker) = MangaDex id. Query:  (default en). Returns  or  if no chapters yet. |
|  |  | Path:  (local uuid). Returns chapter details or 404. |
|  |  | Path:  (local uuid). Returns page images with . Signed, short-lived URLs. |
|  |  | Path: . Bridges AniList id space to MangaDex catalogue. Returns full detail or fetches from AniList and upserts. |

## Schedule Endpoints

| Method | Path | Contract |
|---|---|---|
|  |  | Query: ,  (ISO date). Returns items airing within the window. |
|  |  | Returns today's releases in . |
|  |  | Returns current calendar week (Mon-Sun) in configured zone. |
|  |  | Query:  (1-100, default 20). Future episodes, soonest first. |
|  |  | Query:  (1-90, default 14). Recently aired episodes. |
|  |  | Path: uid=1000(ashutoshsahoo) gid=1000(ashutoshsahoo) groups=1000(ashutoshsahoo),4(adm),27(sudo),107(lpadmin),121(docker) (AniList id). Returns schedule for one title. |
|  |  | Path: uid=1000(ashutoshsahoo) gid=1000(ashutoshsahoo) groups=1000(ashutoshsahoo),4(adm),27(sudo),107(lpadmin),121(docker) (AniList id). Triggers provider sync for one title. Returns . |

## User Library & Progress Endpoints

| Method | Path | Contract |
|---|---|---|
|  |  | Requires auth. Query: , , , . Returns library items and status breakdown counts. |
|  |  | Requires auth. Kind ∈ {watching, planned, completed, dropped}. Body: update data. Returns . |
|  |  | Requires auth. Removes media from library. Returns . |
|  |  | Requires auth. Body: . Batch merge offline library entries. |
|  |  | Requires auth. Query: , , . Returns progress rows. |
|  |  | Requires auth. Query:  (default anime),  (default 12). Returns continue watching/reading rail. |
|  |  | Requires auth. Kind ∈ {anime, manga, novel}. Saves progress. Unit = episode/chapter number. Returns . |
|  |  | Requires auth. Clears progress for title. Returns result. |
|  |  | Requires auth. Clears all progress history. Returns result. |
|  |  | Requires auth. Body: . Last-Write-Wins bi-directional sync. Returns . |

## Playback / Streaming Endpoints

| Method | Path | Contract |
|---|---|---|
|  |  | Path:  (local id). Query:  (default sub). Returns . Empty  with  ∈ {, }. 503 when , 200 when . |
|  |  | Returns . Health snapshot with P6 gateway counters. |
|  |  | Forces re-probe of every provider. Returns . |
|  |  | Query:  (validated SSRF-safe), . Range header supported. Returns HLS manifest or binary media resource with Range/Content-Range headers. . SSRF-guarded. |
|  |  | Query: . Relays subtitle sidecar with same SSRF guards as manifest relay. . |
|  |  | Internal: proxies external resource URLs through SSRF guard. Not a public endpoint. |

## Error Contract (shared across all endpoints)

| Error Type | HTTP Status | Shape |
|---|---|---|
|  | 400 |  |
|  | 401 |  |
|  | 404 |  |
|  | 503 |  |
|  | 502 |  |
|  | 429 |  |

All error responses redact sensitive data (signed URLs, tokens) per the  serializer.

---
*Catalog generated from upstream web backend source at commit ddd7726. Contracts verified against source code and Zod schemas.*
