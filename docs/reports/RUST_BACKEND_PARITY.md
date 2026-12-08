# Zenkai Desktop — Rust Backend Parity Report

**Date:** 2026-12-08  
**Crates Covered:** `zenkai-core`, `zenkai-api`, `zenkai-media`, `zenkai-gpu`

---

## 1. `zenkai-api` Backend Modules Added & Verified

| Module | Authentic Endpoints & Capabilities | Verification |
|---|---|---|
| `lib.rs` (AniList + Snapshots + Supabase) | `fetch_anilist_home_rails` (batched 1-request Trending/Seasonal/Top/Upcoming), enriched `MediaDetails` (cover, banner, studios, characters, `streamingEpisodes`), `load_bundled_home_rails` (`public/home-data.json`), Supabase auth & community posts | `parses_media_details_relations_and_next_airing`, `loads_authentic_bundled_home_snapshot` |
| `anime_stream.rs` | `fetch_anime_servers`, `resolve_anime_stream` (`/api/stream` with `X-Zenkai-Embed: 1` & `X-Zenkai-Barrier`, relative `/proxy` resolution, `intro`/`outro` skip windows, `subtitles`), `fetch_episode_subtitles`, `fetch_filler_episodes` (`animefillerlist.com`), `fetch_jikan_anime_search`, `fetch_kitsu_anime_search` | `anime_stream::tests::*` (2 unit tests) |
| `movies.rs` | `fetch_movies_home`, `browse_movies`, `search_movies_tmdb`, `fetch_movie_details`, `fetch_tv_season_episodes`, `resolve_movie_stream` (MovieBox + OpenSubtitles `opensubtitles-v3.strem.io` fallback) | `movies::tests::parses_tmdb_item_details_and_moviebox_stream` |
| `manga.rs` | 6-source adapter (`weebcentral`, `demonicscans`, `comick`, `manhua`, `asura`, `mangadex`): `fetch_manga_home_source`, `search_manga_source`, `fetch_manga_chapters_source`, `fetch_manga_pages_source` (with direct MangaDex fallback) | `manga::tests::normalizes_sources_and_parses_manga_payloads` |
| `novel.rs` | 4-source adapter (`lnori`, `novelfire`, `novelfull`, `webnovel`): `fetch_novel_home_source`, `search_novels_source`, `fetch_novel_detail_source`, `fetch_novel_chapters_source`, `fetch_novel_chapter_content_source` | `novel::tests::parses_novel_home_and_chapters_across_sources` |
| `social.rs` | `unified_search_all`, `fetch_leaderboard`, `fetch_public_profile`, `update_supabase_profile`, `sync_ascension_to_cloud`, `like_community_post`, `fetch_post_comments`, `create_post_comment`, `fetch_direct_messages`, `send_direct_message`, `fetch_anilist_user_watchlist` | `social::tests::parses_leaderboard_and_profile_rows` |

---

## 2. `zenkai-core`, `zenkai-media` & `zenkai-gpu` Enhancements

- **`zenkai-core/src/storage.rs` (Schema v7):**
  - Added `sidebar_collapsed` to `AppSettings` and defaulted new `AppSettings::default().accent_preset` to `"crimson"` while preserving legacy v1-v4 JSON `"cyan"` deserialization compatibility.
  - Added SQLite v7 migration creating `movie_progress` and `media_metadata_cache` tables (`save_movie_progress`, `list_recent_movie_progress`, `clear_movie_progress`, `upsert_media_metadata`, `load_media_metadata_all`).
- **`zenkai-core/src/discord_rpc.rs`:**
  - Pure-Rust local Discord IPC packet framer & non-blocking `emit_presence` (`discord-ipc-0..4`) gated by `rpc_enabled` & `ZENKAI_DISCORD_APP_ID`.
- **`zenkai-media/src/mpv.rs`:**
  - Added `set_stream_referer` (`validate_media_url` SSRF-guarded) alongside `add_external_subtitle` and `set_subtitle_delay`.
- **Security & SSRF Invariants:**
  - All new network calls in `zenkai-api` pass `assert_safe_url` / `validate_external_url` and use `safe_http_client` with redirect hop validation.
  - Zero mock data or stub endpoints shipped in production code (`pnpm release:check` passed 509/509 files).
