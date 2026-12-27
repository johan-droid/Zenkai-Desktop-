pub mod anime_stream;
pub mod auth;
pub mod extensions;
pub mod home;
pub mod library;
pub mod manga;
pub mod movies;
pub mod novel;
pub mod progress;
pub mod resilience;
pub mod schedule;
pub mod shield;
pub mod social;
pub use anime_stream::{
    default_anime_servers, fetch_anime_servers, fetch_episode_subtitles, fetch_filler_episodes,
    fetch_jikan_anime_search, fetch_kitsu_anime_search, forward_zenkai_api_json, proxy_fetch_asset,
    resolve_anime_stream, zenkai_api_base, ResolvedStream, ServerOption, SkipRange, SubtitleTrack,
};

pub use auth::{
    get_me, login, logout, register, LoginRequest, LoginResponse, RegisterRequest,
    RegisterResponse, UserProfile as AuthUserProfile,
};

pub use library::{
    batch_sync_library, get_library, remove_library_entry, upsert_library_entry, LibraryEntry,
    LibraryFilters, LibraryResponse,
};

pub use progress::{
    clear_progress, get_continue_watching, get_progress, remove_progress, save_progress, user_sync,
    ProgressEntry, ProgressFilters, ProgressResponse, UserSyncRequest, UserSyncResponse,
};

pub use home::{
    fetch_anime_catalog as fetch_v1_anime_catalog, fetch_genres as fetch_v1_genres,
    fetch_home as fetch_v1_home, AnimeCatalogFilters, AnimeCatalogResponse,
};

pub use extensions::{
    browse_stremio_catalog, curated_stremio_addons, fetch_stremio_manifest, fetch_stremio_meta,
    fetch_stremio_streams, RepoPluginEntry, StremioCatalogDef, StremioManifest, StremioMetaDetail,
    StremioMetaItem, StremioStream, StremioVideo,
};
pub use manga::{
    fetch_manga_chapters_source, fetch_manga_home_source, fetch_manga_pages_source,
    normalize_manga_source, search_manga_source, MangaEntry, MangaHomeData, SourceMangaChapter,
    MANGA_SOURCES,
};
pub use movies::{
    browse_movies, clear_tmdb_credentials, fetch_movie_details, fetch_movies_home,
    fetch_opensubtitles, fetch_tv_season_episodes, has_tmdb_credentials, movie_genres,
    resolve_movie_stream, search_movies_tmdb, set_tmdb_credentials, MovieCast, MovieDetails,
    MovieEpisode, MovieItem, MovieResolvedStream, MovieSeason, MovieStreamVariant, MoviesHomeData,
};
pub use novel::{
    fetch_novel_chapter_content_source, fetch_novel_chapters_source, fetch_novel_detail_source,
    fetch_novel_home_source, normalize_novel_source, search_novels_source, NovelChapterRef,
    NovelDetail, NovelHomeData, NovelItem, OnlineNovelChapterContent, NOVEL_SOURCES,
};
pub use schedule::{
    fetch_recent as fetch_v1_schedule_recent, fetch_schedule as fetch_v1_schedule,
    fetch_today as fetch_v1_schedule_today, fetch_upcoming as fetch_v1_schedule_upcoming,
    fetch_week as fetch_v1_schedule_week, sync_anime as sync_v1_schedule_anime, ScheduleFilters,
    ScheduleItem, ScheduleResponse,
};
pub use social::{
    create_post_comment, fetch_anilist_user_watchlist, fetch_direct_messages, fetch_leaderboard,
    fetch_post_comments, fetch_public_profile, like_community_post, send_direct_message,
    sync_ascension_to_cloud, unified_search_all, update_supabase_profile, AnilistRemoteEntry,
    CommunityComment, DirectMessage, RankedUser, UnifiedSearchResults, UserProfile,
};

use anyhow::Result;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use std::path::Path;
use zenkai_core::{assert_safe_url, read_response_bytes_bounded, validate_external_url};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnimeSummary {
    pub id: u64,
    pub title: String,
    pub episodes: Option<u32>,
    pub average_score: Option<u32>,
    pub format: Option<String>,
    pub media_type: Option<String>,
    #[serde(default)]
    pub cover_image: Option<String>,
    #[serde(default)]
    pub banner_image: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HomeRails {
    pub trending: Vec<AnimeSummary>,
    pub seasonal: Vec<AnimeSummary>,
    pub top_rated: Vec<AnimeSummary>,
    pub upcoming: Vec<AnimeSummary>,
}

fn strip_html_snippet(raw: Option<&str>) -> Option<String> {
    let s = raw?;
    let mut out = String::with_capacity(s.len().min(220));
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
        if out.len() >= 220 {
            break;
        }
    }
    let trimmed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        None
    } else if trimmed.chars().count() > 200 {
        let prefix: String = trimmed.chars().take(200).collect();
        Some(format!("{}…", prefix.trim_end()))
    } else {
        Some(trimmed)
    }
}

fn summary_from_anilist_json(m: &serde_json::Value, media_type: &str) -> AnimeSummary {
    AnimeSummary {
        id: m["id"].as_u64().unwrap_or(0),
        title: m["title"]["english"]
            .as_str()
            .or_else(|| m["title"]["romaji"].as_str())
            .unwrap_or("Unknown")
            .to_string(),
        episodes: m["episodes"]
            .as_u64()
            .or_else(|| m["chapters"].as_u64())
            .map(|v| v as u32),
        average_score: m["averageScore"].as_u64().map(|v| v as u32),
        format: m["format"].as_str().map(ToString::to_string),
        media_type: Some(media_type.to_string()),
        cover_image: m["coverImage"]["extraLarge"]
            .as_str()
            .or_else(|| m["coverImage"]["large"].as_str())
            .map(ToString::to_string),
        banner_image: m["bannerImage"].as_str().map(ToString::to_string),
        genres: m["genres"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g.as_str().map(ToString::to_string))
                    .take(4)
                    .collect()
            })
            .unwrap_or_default(),
        description: strip_html_snippet(m["description"].as_str()),
    }
}

/// Builds an API URL safely by validating and percent-encoding each path segment.
pub(crate) fn build_api_url(base: &str, segments: &[&str]) -> Result<String> {
    let clean_base = base.trim().trim_end_matches('/');
    let mut url = reqwest::Url::parse(clean_base)?;
    {
        let mut path_mut = url
            .path_segments_mut()
            .map_err(|_| anyhow::anyhow!("API base URL cannot be a base"))?;
        path_mut.pop_if_empty();
        for seg in segments {
            let trimmed = seg.trim();
            anyhow::ensure!(
                !trimmed.is_empty()
                    && trimmed != "."
                    && trimmed != ".."
                    && !trimmed.contains('/')
                    && !trimmed.contains('\\')
                    && !trimmed.contains('?')
                    && !trimmed.contains('#')
                    && !trimmed.chars().any(char::is_control),
                "invalid API path segment"
            );
            path_mut.push(trimmed);
        }
    }
    Ok(url.into())
}

/// Sanitizes and bounds upstream error text so logs/errors do not leak oversized payloads or control chars.
pub(crate) fn redact_error_snippet(raw: &str) -> String {
    let scrubbed = zenkai_core::redact_secrets(raw);
    scrubbed
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(200)
        .collect::<String>()
        .trim()
        .to_string()
}

fn safe_redirect_policy() -> Policy {
    Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("too many redirects (max 5)");
        }
        let target = attempt.url().as_str();
        if let Err(err) = validate_external_url(target) {
            return attempt.error(format!("blocked SSRF redirect target: {err}"));
        }
        attempt.follow()
    })
}

fn safe_zenkai_redirect_policy(expected_host: String) -> Policy {
    Policy::custom(move |attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("too many redirects (max 5)");
        }
        if attempt.url().host_str() != Some(expected_host.as_str()) {
            return attempt.error("blocked Shield token redirect to another host");
        }
        if let Err(err) = validate_external_url(attempt.url().as_str()) {
            return attempt.error(format!("blocked SSRF redirect target: {err}"));
        }
        attempt.follow()
    })
}

/// Builds a reqwest client with bounded timeout, DNS-rebinding-safe resolution
/// (pinning verified IPs at connect time), and per-hop SSRF redirect validation.
pub fn safe_http_client(timeout_secs: u64) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .dns_resolver(std::sync::Arc::new(zenkai_core::SsrfSafeDnsResolver))
        .redirect(safe_redirect_policy())
        .user_agent("ZenkaiDesktop-Rust/0.2")
        .build()?)
}

/// Builds a safe client carrying the current short-lived Shield proof token with
/// DNS-rebinding-safe resolution and same-host redirect enforcement.
pub async fn safe_zenkai_http_client(timeout_secs: u64) -> Result<reqwest::Client> {
    let token = shield::get_token().await?;
    let base = anime_stream::zenkai_api_base();
    let expected_host = reqwest::Url::parse(&base)?
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("Zenkai API base is missing a host"))?
        .to_owned();
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::HeaderName::from_static("x-zenkai-shield"),
        reqwest::header::HeaderValue::from_str(&token)?,
    );
    headers.insert(
        reqwest::header::ACCEPT_LANGUAGE,
        reqwest::header::HeaderValue::from_static("en-US,en;q=0.9"),
    );
    Ok(reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .dns_resolver(std::sync::Arc::new(zenkai_core::SsrfSafeDnsResolver))
        .redirect(safe_zenkai_redirect_policy(expected_host))
        .user_agent("ZenkaiDesktop-Rust/0.2")
        .default_headers(headers)
        .build()?)
}

/// Loads authentic bundled fallback snapshot (`public/home-data.json`) when offline.
pub fn load_bundled_home_snapshot(path: &Path) -> Result<Vec<AnimeSummary>> {
    let rails = load_bundled_home_rails(path)?;
    if !rails.trending.is_empty() {
        Ok(rails.trending)
    } else {
        Ok(rails.seasonal)
    }
}

/// Loads all four home rails from `public/home-data.json` for rich offline / instant startup.
pub fn load_bundled_home_rails(path: &Path) -> Result<HomeRails> {
    let raw = std::fs::read_to_string(path)?;
    let v: serde_json::Value = serde_json::from_str(&raw)?;
    let map_arr = |node: &serde_json::Value| -> Vec<AnimeSummary> {
        node.as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .take(18)
            .map(|m| summary_from_anilist_json(&m, "ANIME"))
            .collect()
    };
    let trending = map_arr(if !v["home"]["trending"].is_null() {
        &v["home"]["trending"]
    } else {
        &v["trending"]
    });
    let seasonal = map_arr(if !v["home"]["popular"].is_null() {
        &v["home"]["popular"]
    } else {
        &v["popular"]
    });
    let top_rated = map_arr(&v["home"]["topRated"]);
    let upcoming = map_arr(&v["home"]["upcoming"]);
    Ok(HomeRails {
        trending: trending.clone(),
        seasonal: if seasonal.is_empty() {
            trending.clone()
        } else {
            seasonal
        },
        top_rated: if top_rated.is_empty() {
            trending.clone()
        } else {
            top_rated
        },
        upcoming,
    })
}

/// Fetches Trending, Seasonal Popular, Top Rated, and Upcoming rails in a single batched AniList query.
pub async fn fetch_anilist_home_rails(media_type: &str) -> Result<HomeRails> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;

    let query = r#"
      query ($type: MediaType) {
        trending: Page(page: 1, perPage: 16) {
          media(type: $type, sort: TRENDING_DESC) {
            id title { english romaji } episodes chapters averageScore format genres description(asHtml: false)
            coverImage { extraLarge large } bannerImage
          }
        }
        seasonal: Page(page: 1, perPage: 12) {
          media(type: $type, status: RELEASING, sort: POPULARITY_DESC) {
            id title { english romaji } episodes chapters averageScore format genres description(asHtml: false)
            coverImage { extraLarge large } bannerImage
          }
        }
        topRated: Page(page: 1, perPage: 12) {
          media(type: $type, sort: SCORE_DESC) {
            id title { english romaji } episodes chapters averageScore format genres description(asHtml: false)
            coverImage { extraLarge large } bannerImage
          }
        }
        upcoming: Page(page: 1, perPage: 12) {
          media(type: $type, status: NOT_YET_RELEASED, sort: POPULARITY_DESC) {
            id title { english romaji } episodes chapters averageScore format genres description(asHtml: false)
            coverImage { extraLarge large } bannerImage
          }
        }
      }
    "#;

    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .json(&serde_json::json!({
            "query": query,
            "variables": { "type": media_type }
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let map_section = |key: &str| -> Vec<AnimeSummary> {
        resp["data"][key]["media"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|m| summary_from_anilist_json(&m, media_type))
            .collect()
    };

    Ok(HomeRails {
        trending: map_section("trending"),
        seasonal: map_section("seasonal"),
        top_rated: map_section("topRated"),
        upcoming: map_section("upcoming"),
    })
}

pub async fn fetch_anilist_catalog(
    media_type: &str,
    sort: &str,
    limit: usize,
) -> Result<Vec<AnimeSummary>> {
    fetch_anilist_catalog_paged(media_type, sort, 1, limit).await
}

pub async fn fetch_anilist_catalog_paged(
    media_type: &str,
    sort: &str,
    page: u32,
    limit: usize,
) -> Result<Vec<AnimeSummary>> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;

    let query = r#"
      query ($page: Int, $perPage: Int, $type: MediaType, $sort: [MediaSort]) {
        Page(page: $page, perPage: $perPage) {
          media(type: $type, sort: $sort) {
            id
            title { english romaji }
            episodes
            chapters
            averageScore
            format
            genres
            coverImage { extraLarge large }
            bannerImage
          }
        }
      }
    "#;

    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .json(&serde_json::json!({
            "query": query,
            "variables": {
                "page": page.max(1),
                "perPage": limit,
                "type": media_type,
                "sort": [sort]
            }
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let items = resp["data"]["Page"]["media"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|m| summary_from_anilist_json(&m, media_type))
        .collect();
    Ok(items)
}

pub async fn fetch_trending_anilist(limit: usize) -> Result<Vec<AnimeSummary>> {
    fetch_anilist_catalog("ANIME", "TRENDING_DESC", limit).await
}

pub async fn fetch_anilist_movies(limit: usize) -> Result<Vec<AnimeSummary>> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;

    let query = r#"
      query ($perPage: Int) {
        Page(page: 1, perPage: $perPage) {
          media(type: ANIME, format_in: [MOVIE], sort: POPULARITY_DESC) {
            id
            title { english romaji }
            episodes
            averageScore
            format
            genres
            coverImage { extraLarge large }
            bannerImage
          }
        }
      }
    "#;

    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .json(&serde_json::json!({
            "query": query,
            "variables": { "perPage": limit }
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let items = resp["data"]["Page"]["media"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|m| summary_from_anilist_json(&m, "MOVIE"))
        .collect();
    Ok(items)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaChapter {
    pub id: String,
    pub chapter: String,
    pub title: String,
    pub pages: u32,
}

pub async fn fetch_mangadex_chapters(title: &str, limit: usize) -> Result<Vec<MangaChapter>> {
    let search_url = "https://api.mangadex.org/manga";
    assert_safe_url(search_url).await?;
    let client = safe_http_client(12)?;
    let search_resp: serde_json::Value = crate::resilience::send_get_resilient(2, || {
        client
            .get(search_url)
            .query(&[("title", title), ("limit", "1")])
    })
    .await?
    .error_for_status()?
    .json()
    .await?;

    let Some(manga_id) = search_resp["data"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|m| m["id"].as_str())
        .map(ToString::to_string)
    else {
        return Ok(Vec::new());
    };

    let feed_url = format!("https://api.mangadex.org/manga/{manga_id}/feed");
    assert_safe_url(&feed_url).await?;
    let limit_str = limit.clamp(1, 50).to_string();
    let feed_resp: serde_json::Value = crate::resilience::send_get_resilient(2, || {
        client.get(&feed_url).query(&[
            ("translatedLanguage[]", "en"),
            ("order[chapter]", "desc"),
            ("limit", limit_str.as_str()),
        ])
    })
    .await?
    .error_for_status()?
    .json()
    .await?;

    let chapters = feed_resp["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| {
            let pages = c["attributes"]["pages"].as_u64().unwrap_or(0) as u32;
            let is_external = !c["attributes"]["externalUrl"].is_null();
            if pages == 0 || is_external {
                return None;
            }
            Some(MangaChapter {
                id: c["id"].as_str().unwrap_or("").to_string(),
                chapter: c["attributes"]["chapter"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string(),
                title: c["attributes"]["title"].as_str().unwrap_or("").to_string(),
                pages,
            })
        })
        .collect();
    Ok(chapters)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NextAiring {
    pub episode: u32,
    pub airing_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MediaRelation {
    pub id: u64,
    pub relation_type: String,
    pub media_type: String,
    pub format: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MediaCharacter {
    pub name: String,
    pub role: Option<String>,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamingEpisodeMeta {
    pub title: String,
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaDetails {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub genres: Vec<String>,
    pub status: Option<String>,
    pub season_year: Option<u32>,
    pub duration: Option<u32>,
    pub episodes: Option<u32>,
    pub average_score: Option<u32>,
    pub format: Option<String>,
    #[serde(default)]
    pub cover_image: Option<String>,
    #[serde(default)]
    pub banner_image: Option<String>,
    #[serde(default)]
    pub studios: Vec<String>,
    #[serde(default)]
    pub characters: Vec<MediaCharacter>,
    #[serde(default)]
    pub streaming_episodes: Vec<StreamingEpisodeMeta>,
    #[serde(default)]
    pub next_airing_episode: Option<NextAiring>,
    #[serde(default)]
    pub relations: Vec<MediaRelation>,
}

pub fn parse_media_details_json(m: &serde_json::Value, fallback_id: u64) -> MediaDetails {
    let next_airing_episode = m["nextAiringEpisode"].as_object().and_then(|o| {
        Some(NextAiring {
            episode: o.get("episode")?.as_u64()? as u32,
            airing_at: o.get("airingAt")?.as_i64()?,
        })
    });
    let relations = m["relations"]["edges"]
        .as_array()
        .map(|edges| {
            edges
                .iter()
                .filter_map(|e| {
                    let rel_type = e["relationType"].as_str().unwrap_or("RELATED");
                    let node = &e["node"];
                    let node_id = node["id"].as_u64()?;
                    let media_type = node["type"].as_str()?.to_string();
                    if !matches!(
                        rel_type,
                        "ADAPTATION" | "SEQUEL" | "PREQUEL" | "SIDE_STORY" | "SPIN_OFF"
                    ) {
                        return None;
                    }
                    let title = node["title"]["english"]
                        .as_str()
                        .or_else(|| node["title"]["romaji"].as_str())
                        .unwrap_or("Untitled")
                        .to_string();
                    Some(MediaRelation {
                        id: node_id,
                        relation_type: rel_type.to_string(),
                        media_type,
                        format: node["format"].as_str().map(ToString::to_string),
                        title,
                    })
                })
                .take(6)
                .collect()
        })
        .unwrap_or_default();

    MediaDetails {
        id: m["id"].as_u64().unwrap_or(fallback_id),
        title: m["title"]["english"]
            .as_str()
            .or_else(|| m["title"]["romaji"].as_str())
            .unwrap_or("Unknown")
            .to_string(),
        description: m["description"]
            .as_str()
            .unwrap_or("")
            .replace("<br><br>", "\n")
            .replace("<br/>", "\n")
            .replace("<br>", "\n")
            .replace("<i>", "")
            .replace("</i>", "")
            .replace("<b>", "")
            .replace("</b>", ""),
        genres: m["genres"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        status: m["status"].as_str().map(ToString::to_string),
        season_year: m["seasonYear"].as_u64().map(|v| v as u32),
        duration: m["duration"].as_u64().map(|v| v as u32),
        episodes: m["episodes"]
            .as_u64()
            .or_else(|| m["chapters"].as_u64())
            .map(|v| v as u32),
        average_score: m["averageScore"].as_u64().map(|v| v as u32),
        format: m["format"].as_str().map(ToString::to_string),
        cover_image: m["coverImage"]["extraLarge"]
            .as_str()
            .or_else(|| m["coverImage"]["large"].as_str())
            .map(ToString::to_string),
        banner_image: m["bannerImage"].as_str().map(ToString::to_string),
        studios: m["studios"]["nodes"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| s["name"].as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        characters: m["characters"]["edges"]
            .as_array()
            .map(|edges| {
                edges
                    .iter()
                    .filter_map(|e| {
                        let name = e["node"]["name"]["full"].as_str()?.to_string();
                        Some(MediaCharacter {
                            name,
                            role: e["role"].as_str().map(ToString::to_string),
                            image_url: e["node"]["image"]["medium"]
                                .as_str()
                                .map(ToString::to_string),
                        })
                    })
                    .take(8)
                    .collect()
            })
            .unwrap_or_default(),
        streaming_episodes: m["streamingEpisodes"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|ep| {
                        let title = ep["title"].as_str()?.to_string();
                        Some(StreamingEpisodeMeta {
                            title,
                            thumbnail: ep["thumbnail"].as_str().map(ToString::to_string),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
        next_airing_episode,
        relations,
    }
}

pub async fn fetch_media_details(id: u64) -> Result<MediaDetails> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;
    let query = r#"
      query ($id: Int) {
        Media(id: $id) {
          id
          title { english romaji }
          description(asHtml: false)
          genres
          status
          seasonYear
          duration
          episodes
          chapters
          averageScore
          format
          coverImage { extraLarge large }
          bannerImage
          studios(isMain: true) { nodes { name } }
          characters(sort: ROLE, perPage: 8) {
            edges {
              role
              node {
                name { full }
                image { medium }
              }
            }
          }
          streamingEpisodes { title thumbnail }
          nextAiringEpisode { episode airingAt }
          relations {
            edges {
              relationType
              node {
                id
                type
                format
                title { english romaji }
              }
            }
          }
        }
      }
    "#;
    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .json(&serde_json::json!({ "query": query, "variables": { "id": id } }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_media_details_json(&resp["data"]["Media"], id))
}

pub async fn fetch_mangadex_chapter_pages(chapter_id: &str) -> Result<Vec<String>> {
    anyhow::ensure!(
        !chapter_id.is_empty()
            && chapter_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "invalid chapter_id"
    );
    let url = format!("https://api.mangadex.org/at-home/server/{chapter_id}");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    let resp: serde_json::Value = crate::resilience::send_get_resilient(2, || client.get(&url))
        .await?
        .error_for_status()?
        .json()
        .await?;
    let base_url = resp["baseUrl"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("missing baseUrl"))?;
    let hash = resp["chapter"]["hash"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("missing chapter hash"))?;
    let files = resp["chapter"]["data"]
        .as_array()
        .or_else(|| resp["chapter"]["dataSaver"].as_array())
        .cloned()
        .unwrap_or_default();
    let urls = files
        .into_iter()
        .filter_map(|f| {
            f.as_str()
                .map(|name| format!("{base_url}/data/{hash}/{name}"))
        })
        .collect();
    Ok(urls)
}

pub async fn fetch_image_bytes(url: &str) -> Result<Vec<u8>> {
    assert_safe_url(url).await?;
    let client = safe_http_client(15)?;
    let resp = crate::resilience::send_get_resilient(2, || client.get(url))
        .await?
        .error_for_status()?;
    Ok(read_response_bytes_bounded(resp, 32 * 1024 * 1024).await?)
}

pub async fn save_anilist_list_entry(
    token: &str,
    media_id: u64,
    status: &str,
    progress: u32,
) -> Result<()> {
    let clean_status = match status {
        "CURRENT" | "WATCHING" | "READING" => "CURRENT",
        "COMPLETED" => "COMPLETED",
        "PAUSED" => "PAUSED",
        "DROPPED" => "DROPPED",
        _ => "PLANNING",
    };
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;
    let query = r#"
      mutation ($mediaId: Int, $status: MediaListStatus, $progress: Int) {
        SaveMediaListEntry(mediaId: $mediaId, status: $status, progress: $progress) {
          id
          status
          progress
        }
      }
    "#;
    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .bearer_auth(token.trim())
        .json(&serde_json::json!({
            "query": query,
            "variables": {
                "mediaId": media_id,
                "status": clean_status,
                "progress": progress
            }
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if resp.get("errors").is_some() {
        anyhow::bail!("AniList sync rejected: {}", resp["errors"]);
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthViewer {
    pub id: u64,
    pub name: String,
    pub site_url: Option<String>,
}

pub async fn fetch_anilist_viewer(token: &str) -> Result<AuthViewer> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;
    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .bearer_auth(token.trim())
        .json(&serde_json::json!({ "query": "query { Viewer { id name siteUrl } }" }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let v = &resp["data"]["Viewer"];
    let id = v["id"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("invalid AniList token / missing Viewer"))?;
    Ok(AuthViewer {
        id,
        name: v["name"].as_str().unwrap_or("AniList User").to_string(),
        site_url: v["siteUrl"].as_str().map(ToString::to_string),
    })
}

pub const SUPABASE_URL: &str = "https://wcvazatblggnbnrguopj.supabase.co";
pub const SUPABASE_ANON_KEY: &str = "sb_publishable_xzKcoko5kNSxTC8r3y3vUw_7vBUv0_3";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommunityPost {
    pub id: String,
    pub created_at: String,
    pub username: String,
    pub title: String,
    pub content: String,
    pub category: String,
    pub likes: u64,
}

pub async fn fetch_community_posts(
    category: Option<&str>,
    limit: usize,
) -> Result<Vec<CommunityPost>> {
    fetch_community_posts_paged(category, 1, limit).await
}

pub async fn fetch_community_posts_paged(
    category: Option<&str>,
    page: u32,
    limit: usize,
) -> Result<Vec<CommunityPost>> {
    let url = format!("{SUPABASE_URL}/rest/v1/community_posts");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    let clamped_limit = limit.clamp(1, 50);
    let offset = (page.saturating_sub(1) as usize) * clamped_limit;
    let mut query = vec![
        (
            "select",
            "id,created_at,username,title,content,category,likes".to_string(),
        ),
        ("order", "created_at.desc".to_string()),
        ("limit", clamped_limit.to_string()),
        ("offset", offset.to_string()),
    ];
    if let Some(cat) = category {
        if cat != "All" && !cat.is_empty() {
            query.push(("category", format!("eq.{cat}")));
        }
    }
    let posts: Vec<serde_json::Value> = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("apikey", SUPABASE_ANON_KEY)
            .header("Authorization", format!("Bearer {SUPABASE_ANON_KEY}"))
            .query(&query)
    })
    .await?
    .error_for_status()?
    .json()
    .await?;
    Ok(posts
        .into_iter()
        .map(|p| CommunityPost {
            id: p["id"].as_str().unwrap_or("").to_string(),
            created_at: p["created_at"].as_str().unwrap_or("").to_string(),
            username: p["username"].as_str().unwrap_or("User").to_string(),
            title: p["title"].as_str().unwrap_or("").to_string(),
            content: p["content"].as_str().unwrap_or("").to_string(),
            category: p["category"].as_str().unwrap_or("General").to_string(),
            likes: p["likes"].as_u64().unwrap_or(0),
        })
        .collect())
}

pub async fn create_community_post(
    access_token: &str,
    username: &str,
    title: &str,
    content: &str,
    category: &str,
) -> Result<()> {
    let tok = access_token.trim();
    anyhow::ensure!(!tok.is_empty(), "Sign in to Supabase before posting");
    let clean = |s: &str, max_len: usize| -> String {
        s.chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(max_len)
            .collect::<String>()
            .trim()
            .to_string()
    };
    let clean_title = clean(title, 120);
    let clean_content = clean(content, 2000);
    let clean_user = clean(username, 64);
    let clean_cat = clean(category, 32);
    anyhow::ensure!(
        clean_title.len() >= 3,
        "Title must be at least 3 characters"
    );
    anyhow::ensure!(
        clean_content.len() >= 3,
        "Content must be at least 3 characters"
    );

    let url = format!("{SUPABASE_URL}/rest/v1/community_posts");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    client
        .post(&url)
        .header("apikey", SUPABASE_ANON_KEY)
        .bearer_auth(tok)
        .json(&serde_json::json!({
            "username": if clean_user.is_empty() { "Zenkai User" } else { &clean_user },
            "title": clean_title,
            "content": clean_content,
            "category": if clean_cat.is_empty() { "General" } else { &clean_cat },
            "likes": 0
        }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

pub async fn supabase_sign_in_password(email: &str, password: &str) -> Result<(String, String)> {
    let url = format!("{SUPABASE_URL}/auth/v1/token");
    assert_safe_url(&url).await?;
    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(&url)
        .header("apikey", SUPABASE_ANON_KEY)
        .query(&[("grant_type", "password")])
        .json(&serde_json::json!({ "email": email.trim(), "password": password }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let token = resp["access_token"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("missing access_token in Supabase auth response"))?
        .to_string();
    let user_email = resp["user"]["email"]
        .as_str()
        .unwrap_or(email.trim())
        .to_string();
    Ok((token, user_email))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiringEntry {
    pub media_id: u64,
    pub title: String,
    pub episode: u32,
    pub airing_at: i64,
}

pub async fn fetch_airing_schedule(limit: usize) -> Result<Vec<AiringEntry>> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;

    let query = r#"
      query ($perPage: Int) {
        Page(page: 1, perPage: $perPage) {
          airingSchedules(notYetAired: true, sort: TIME) {
            airingAt
            episode
            media {
              id
              title { english romaji }
            }
          }
        }
      }
    "#;

    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .json(&serde_json::json!({
            "query": query,
            "variables": { "perPage": limit }
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let items = resp["data"]["Page"]["airingSchedules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|s| AiringEntry {
            media_id: s["media"]["id"].as_u64().unwrap_or(0),
            title: s["media"]["title"]["english"]
                .as_str()
                .or_else(|| s["media"]["title"]["romaji"].as_str())
                .unwrap_or("Unknown")
                .to_string(),
            episode: s["episode"].as_u64().unwrap_or(1) as u32,
            airing_at: s["airingAt"].as_i64().unwrap_or(0),
        })
        .collect();
    Ok(items)
}

pub async fn search_anilist(
    query_str: &str,
    media_type: &str,
    limit: usize,
) -> Result<Vec<AnimeSummary>> {
    let endpoint = "https://graphql.anilist.co";
    assert_safe_url(endpoint).await?;

    let query = r#"
      query ($search: String, $type: MediaType, $perPage: Int) {
        Page(page: 1, perPage: $perPage) {
          media(search: $search, type: $type, sort: POPULARITY_DESC) {
            id
            title { english romaji }
            episodes
            chapters
            averageScore
            format
            genres
            coverImage { extraLarge large }
            bannerImage
          }
        }
      }
    "#;

    let client = safe_http_client(12)?;
    let resp: serde_json::Value = client
        .post(endpoint)
        .json(&serde_json::json!({
            "query": query,
            "variables": {
                "search": query_str,
                "type": media_type,
                "perPage": limit
            }
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let items = resp["data"]["Page"]["media"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|m| summary_from_anilist_json(&m, media_type))
        .collect();
    Ok(items)
}

pub fn select_github_release_from_json(
    releases: &[serde_json::Value],
    current_version: &str,
    channel: &str,
    target_os: &str,
    target_arch: &str,
) -> zenkai_core::updater::UpdateInfo {
    let allow_prerelease = matches!(channel, "beta" | "internal");
    let mut best: Option<&serde_json::Value> = None;
    let mut best_tag = String::new();

    for rel in releases {
        if rel["draft"].as_bool() == Some(true) {
            continue;
        }
        let tag = rel["tag_name"].as_str().unwrap_or("").trim();
        if tag.is_empty() || !zenkai_core::updater::is_rust_release_tag(tag) {
            continue;
        }
        let is_pre = rel["prerelease"].as_bool() == Some(true)
            || zenkai_core::updater::is_prerelease_tag(tag);
        if !allow_prerelease && is_pre {
            continue;
        }
        let is_better = best.is_none_or(|_| {
            zenkai_core::updater::compare_semver(tag, &best_tag)
                == Some(std::cmp::Ordering::Greater)
        });
        if is_better {
            best = Some(rel);
            best_tag = tag.to_string();
        }
    }

    let Some(newest) = best else {
        return zenkai_core::updater::UpdateInfo {
            current_version: current_version.to_string(),
            available_version: None,
            update_available: false,
            release_url: None,
            notes: None,
            asset_name: None,
            asset_url: None,
            expected_sha256: None,
            expected_sha512: None,
            deferred_reason: None,
            manifest_url: None,
            signature_url: None,
        };
    };

    let available = zenkai_core::updater::is_newer_version(&best_tag, current_version);
    if !available {
        return zenkai_core::updater::UpdateInfo {
            current_version: current_version.to_string(),
            available_version: Some(best_tag),
            update_available: false,
            release_url: newest["html_url"].as_str().map(ToString::to_string),
            notes: newest["body"].as_str().map(ToString::to_string),
            asset_name: None,
            asset_url: None,
            expected_sha256: None,
            expected_sha512: None,
            deferred_reason: None,
            manifest_url: None,
            signature_url: None,
        };
    }

    let expected_manifest = format!("zenkai-rust-manifest-{target_os}-{target_arch}.json");
    let expected_sig = format!("{expected_manifest}.sig");
    let mut manifest_url = None;
    let mut signature_url = None;
    let mut asset_name = None;
    let mut asset_url = None;

    if let Some(assets) = newest["assets"].as_array() {
        for asset in assets {
            let name = asset["name"].as_str().unwrap_or("");
            let dl = asset["browser_download_url"].as_str();
            if name == expected_manifest {
                manifest_url = dl.map(ToString::to_string);
            } else if name == expected_sig {
                signature_url = dl.map(ToString::to_string);
            } else if name.starts_with("zenkai-desktop-rust") {
                let lower = name.to_ascii_lowercase();
                let os_match = match target_os {
                    "linux" => lower.contains("linux") && lower.ends_with(".tar.gz"),
                    "windows" => lower.contains("windows") && lower.ends_with(".zip"),
                    "macos" => lower.contains("macos") && lower.ends_with(".tar.gz"),
                    _ => false,
                };
                if os_match {
                    asset_name = Some(name.to_string());
                    asset_url = dl.map(ToString::to_string);
                }
            }
        }
    }

    zenkai_core::updater::UpdateInfo {
        current_version: current_version.to_string(),
        available_version: Some(best_tag),
        update_available: true,
        release_url: newest["html_url"].as_str().map(ToString::to_string),
        notes: newest["body"].as_str().map(ToString::to_string),
        asset_name,
        asset_url,
        expected_sha256: None,
        expected_sha512: None,
        deferred_reason: None,
        manifest_url,
        signature_url,
    }
}

pub async fn check_github_release_for_channel(
    current_version: &str,
    channel: &str,
    target_os: &str,
    target_arch: &str,
) -> Result<zenkai_core::updater::UpdateInfo> {
    let client = safe_http_client(10)?;
    let list_url = "https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases?per_page=30";
    assert_safe_url(list_url).await?;
    if let Ok(resp) = crate::resilience::send_get_resilient(2, || {
        client
            .get(list_url)
            .header("Accept", "application/vnd.github+json")
    })
    .await
    {
        if resp.status().is_success() {
            if let Ok(list) = resp.json::<Vec<serde_json::Value>>().await {
                if !list.is_empty() {
                    return Ok(select_github_release_from_json(
                        &list,
                        current_version,
                        channel,
                        target_os,
                        target_arch,
                    ));
                }
            }
        }
    }

    // Fallback to /releases/latest ONLY for the stable channel; never let a beta channel
    // silently resolve a stale non-prerelease tag as up-to-date.
    if matches!(channel, "beta" | "internal") {
        anyhow::bail!("Unable to query GitHub releases list for channel '{channel}'");
    }

    let latest_url = "https://api.github.com/repos/johan-droid/Zenkai-Desktop-/releases/latest";
    assert_safe_url(latest_url).await?;
    let resp: serde_json::Value = crate::resilience::send_get_resilient(2, || {
        client
            .get(latest_url)
            .header("Accept", "application/vnd.github+json")
    })
    .await?
    .error_for_status()?
    .json()
    .await?;
    Ok(select_github_release_from_json(
        &[resp],
        current_version,
        channel,
        target_os,
        target_arch,
    ))
}

pub async fn check_github_latest_release(
    current_version: &str,
) -> Result<zenkai_core::updater::UpdateInfo> {
    check_github_release_for_channel(
        current_version,
        "stable",
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn loads_authentic_bundled_home_snapshot() {
        let p =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../public/home-data.json");
        assert!(p.exists(), "snapshot missing: {}", p.display());
        let items = load_bundled_home_snapshot(&p).expect("load snapshot");
        assert!(!items.is_empty());
    }

    #[test]
    fn blocks_ssrf_redirect_hops() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let srv = tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    let resp = "HTTP/1.1 302 Found\r\nLocation: https://127.0.0.1/internal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            });

            let client = safe_http_client(5).unwrap();
            let res = client.get(format!("http://{addr}/start")).send().await;
            assert!(res.is_err());
            srv.abort();
        });
    }

    #[test]
    fn parses_media_details_relations_and_next_airing() {
        let sample = serde_json::json!({
            "id": 21,
            "title": { "english": "ONE PIECE", "romaji": "ONE PIECE" },
            "description": "Line1<br>Line2",
            "genres": ["Action", "Adventure"],
            "status": "RELEASING",
            "seasonYear": 1999,
            "duration": 24,
            "episodes": 1120,
            "averageScore": 88,
            "format": "TV",
            "nextAiringEpisode": { "episode": 1123, "airingAt": 1796500000 },
            "relations": {
                "edges": [
                    {
                        "relationType": "ADAPTATION",
                        "node": { "id": 30013, "type": "MANGA", "format": "MANGA", "title": { "english": "One Piece" } }
                    },
                    {
                        "relationType": "CHARACTER",
                        "node": { "id": 999, "type": "ANIME", "format": "SPECIAL", "title": { "romaji": "Ignored" } }
                    }
                ]
            }
        });
        let parsed = parse_media_details_json(&sample, 21);
        assert_eq!(
            parsed.next_airing_episode,
            Some(NextAiring {
                episode: 1123,
                airing_at: 1796500000
            })
        );
        assert_eq!(parsed.relations.len(), 1);
        assert_eq!(parsed.relations[0].media_type, "MANGA");
        assert_eq!(parsed.relations[0].id, 30013);
    }

    #[test]
    fn release_selector_enforces_stable_beta_isolation_and_finds_signed_manifests() {
        let releases = vec![
            serde_json::json!({
                "tag_name": "rust-v1.2.0-beta.4",
                "prerelease": true,
                "draft": false,
                "body": "Beta 4 notes",
                "html_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/rust-v1.2.0-beta.4",
                "assets": [
                    {
                        "name": "zenkai-rust-manifest-linux-x86_64.json",
                        "browser_download_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/rust-v1.2.0-beta.4/zenkai-rust-manifest-linux-x86_64.json"
                    },
                    {
                        "name": "zenkai-rust-manifest-linux-x86_64.json.sig",
                        "browser_download_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/rust-v1.2.0-beta.4/zenkai-rust-manifest-linux-x86_64.json.sig"
                    },
                    {
                        "name": "zenkai-desktop-rust-1.2.0-beta.4-linux-x86_64.tar.gz",
                        "browser_download_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/download/rust-v1.2.0-beta.4/zenkai-desktop-rust-1.2.0-beta.4-linux-x86_64.tar.gz"
                    }
                ]
            }),
            serde_json::json!({
                "tag_name": "rust-v1.2.0-beta.3",
                "prerelease": true,
                "draft": false,
                "body": "Beta 3 notes",
                "html_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/rust-v1.2.0-beta.3",
                "assets": []
            }),
            serde_json::json!({
                "tag_name": "rust-v1.1.1",
                "prerelease": false,
                "draft": false,
                "body": "Stable 1.1.1",
                "html_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/rust-v1.1.1",
                "assets": []
            }),
            // Electron release with a higher semver MUST be ignored by the Rust updater.
            serde_json::json!({
                "tag_name": "v99.0.0",
                "prerelease": false,
                "draft": false,
                "body": "Electron release ignored",
                "html_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/v99.0.0",
                "assets": []
            }),
            serde_json::json!({
                "tag_name": "rust-v9.9.9",
                "prerelease": false,
                "draft": true,
                "body": "Draft ignored",
                "html_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/rust-v9.9.9",
                "assets": []
            }),
        ];

        // Stable channel from 1.1.1 never selects prereleases, drafts, or Electron v* tags.
        let stable =
            select_github_release_from_json(&releases, "1.1.1", "stable", "linux", "x86_64");
        assert!(!stable.update_available);
        assert_eq!(stable.available_version.as_deref(), Some("rust-v1.1.1"));

        // Beta channel from 1.1.1 discovers rust-v1.2.0-beta.4 and its signed manifest + sig URLs.
        let beta = select_github_release_from_json(&releases, "1.1.1", "beta", "linux", "x86_64");
        assert!(beta.update_available);
        assert_eq!(
            beta.available_version.as_deref(),
            Some("rust-v1.2.0-beta.4")
        );
        assert!(beta
            .manifest_url
            .as_deref()
            .unwrap()
            .ends_with("linux-x86_64.json"));
        assert!(beta
            .signature_url
            .as_deref()
            .unwrap()
            .ends_with("linux-x86_64.json.sig"));

        // Beta channel upgrades from 1.2.0-beta.3 to rust-v1.2.0-beta.4 cleanly.
        let beta_inc =
            select_github_release_from_json(&releases, "1.2.0-beta.3", "beta", "linux", "x86_64");
        assert!(beta_inc.update_available);
        assert_eq!(
            beta_inc.available_version.as_deref(),
            Some("rust-v1.2.0-beta.4")
        );

        // Stable channel upgrades from 1.2.0-beta.4 when stable rust-v2.0.0 is released.
        let mut with_stable = releases.clone();
        with_stable.push(serde_json::json!({
            "tag_name": "rust-v2.0.0",
            "prerelease": false,
            "draft": false,
            "body": "Stable 2.0.0",
            "html_url": "https://github.com/johan-droid/Zenkai-Desktop-/releases/tag/rust-v2.0.0",
            "assets": []
        }));
        let promote = select_github_release_from_json(
            &with_stable,
            "1.2.0-beta.4",
            "stable",
            "linux",
            "x86_64",
        );
        assert!(promote.update_available);
        assert_eq!(promote.available_version.as_deref(), Some("rust-v2.0.0"));
    }

    #[test]
    fn strip_html_snippet_handles_multibyte_utf8_and_redact_error_scrubs_secrets() {
        let cjk = format!("<p>{}</p>", "日本語".repeat(100));
        let snippet = strip_html_snippet(Some(&cjk)).expect("snippet must succeed");
        assert!(!snippet.is_empty());
        assert!(snippet.chars().all(|c| c == '日' || c == '本' || c == '語'));

        let long_ascii = format!("<p>{}</p>", "a".repeat(250));
        let truncated = strip_html_snippet(Some(&long_ascii)).expect("truncated snippet");
        assert!(truncated.ends_with('…'));

        let scrubbed = redact_error_snippet("upstream 401: access_token=MY_SECRET_TOKEN\nline2");
        assert!(
            !scrubbed.contains("MY_SECRET_TOKEN"),
            "leaked secret in error snippet: {scrubbed}"
        );
    }
}
