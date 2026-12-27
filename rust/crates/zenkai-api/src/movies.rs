use crate::anime_stream::{resolve_api_relative_url, zenkai_api_base, SubtitleTrack};
use crate::safe_http_client;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use zenkai_core::{assert_safe_url, validate_external_url};

type CredPair = (Option<String>, Option<String>);
type EpisodesCache = HashMap<(u64, u32), Vec<MovieEpisode>>;

static TMDB_RUNTIME_CREDS: OnceLock<RwLock<CredPair>> = OnceLock::new();
static CINEMETA_ID_MAP: OnceLock<RwLock<HashMap<u64, String>>> = OnceLock::new();
static CINEMETA_EPISODES_MAP: OnceLock<RwLock<EpisodesCache>> = OnceLock::new();

fn runtime_creds_lock() -> &'static RwLock<CredPair> {
    TMDB_RUNTIME_CREDS.get_or_init(|| RwLock::new((None, None)))
}

fn cinemeta_id_map() -> &'static RwLock<HashMap<u64, String>> {
    CINEMETA_ID_MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

fn cinemeta_episodes_map() -> &'static RwLock<EpisodesCache> {
    CINEMETA_EPISODES_MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn set_tmdb_credentials(api_key: Option<&str>, bearer_token: Option<&str>) {
    let k = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let b = bearer_token
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    if let Ok(mut guard) = runtime_creds_lock().write() {
        *guard = (k, b);
    }
}

pub fn clear_tmdb_credentials() {
    if let Ok(mut guard) = runtime_creds_lock().write() {
        *guard = (None, None);
    }
}

fn effective_tmdb_creds() -> (Option<String>, Option<String>) {
    let (rt_key, rt_bearer) = runtime_creds_lock()
        .read()
        .map(|g| g.clone())
        .unwrap_or((None, None));
    let bearer = rt_bearer.or_else(|| {
        std::env::var("TMDB_BEARER_TOKEN")
            .or_else(|_| std::env::var("TMDB_API_READ_ACCESS_TOKEN"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    });
    let api_key = rt_key.or_else(|| {
        std::env::var("TMDB_API_KEY")
            .or_else(|_| std::env::var("TMDB_KEY"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    });
    (api_key, bearer)
}

pub fn has_tmdb_credentials() -> bool {
    let (k, b) = effective_tmdb_creds();
    k.is_some() || b.is_some()
}

pub fn tmdb_img_url(path: Option<&str>, size: &str) -> Option<String> {
    let p = path.map(str::trim).filter(|s| !s.is_empty())?;
    if p.starts_with("http://") || p.starts_with("https://") {
        Some(p.to_string())
    } else {
        Some(format!("https://image.tmdb.org/t/p/{size}{p}"))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovieItem {
    pub id: u64,
    pub media_type: String,
    pub title: String,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub year: Option<String>,
    pub rating: Option<f64>,
    pub overview: String,
    pub genre_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovieSeason {
    pub season_number: u32,
    pub name: String,
    pub episode_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovieCast {
    pub id: u64,
    pub name: String,
    pub character: String,
    pub photo: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovieDetails {
    pub item: MovieItem,
    pub tagline: Option<String>,
    pub runtime: Option<u32>,
    pub status: Option<String>,
    pub certification: Option<String>,
    pub genres: Vec<String>,
    pub seasons: Vec<MovieSeason>,
    pub cast: Vec<MovieCast>,
    pub similar: Vec<MovieItem>,
    pub imdb_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovieEpisode {
    pub episode_number: u32,
    pub name: String,
    pub overview: String,
    pub still: Option<String>,
    pub runtime: Option<u32>,
    pub air_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovieStreamVariant {
    pub quality: String,
    pub format: String,
    pub stream_url: String,
    pub raw_stream_url: Option<String>,
    pub download_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovieResolvedStream {
    pub server: String,
    pub streams: Vec<MovieStreamVariant>,
    pub subtitles: Vec<SubtitleTrack>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MoviesHomeData {
    pub trending_movies: Vec<MovieItem>,
    pub trending_tv: Vec<MovieItem>,
    pub popular_movies: Vec<MovieItem>,
    pub top_rated_movies: Vec<MovieItem>,
}

pub fn movie_genres() -> &'static [(u32, &'static str)] {
    &[
        (28, "Action"),
        (12, "Adventure"),
        (16, "Animation"),
        (35, "Comedy"),
        (80, "Crime"),
        (18, "Drama"),
        (14, "Fantasy"),
        (27, "Horror"),
        (9648, "Mystery"),
        (10749, "Romance"),
        (878, "Sci-Fi"),
        (53, "Thriller"),
    ]
}

pub fn parse_tmdb_item(r: &serde_json::Value, fallback_type: &str) -> Option<MovieItem> {
    let id = r["id"].as_u64()?;
    let mt = match r["media_type"].as_str() {
        Some("tv") => "tv",
        Some("movie") => "movie",
        Some(_) => return None,
        None => fallback_type,
    };
    let title = r["title"]
        .as_str()
        .or_else(|| r["name"].as_str())?
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }
    let date = r["release_date"]
        .as_str()
        .or_else(|| r["first_air_date"].as_str())
        .unwrap_or("");
    let year = if date.len() >= 4 {
        Some(date[..4].to_string())
    } else {
        None
    };
    let rating = r["vote_average"]
        .as_f64()
        .filter(|&v| v > 0.0)
        .map(|v| (v * 10.0).round() / 10.0);
    Some(MovieItem {
        id,
        media_type: mt.to_string(),
        title,
        poster: tmdb_img_url(r["poster_path"].as_str(), "w500"),
        backdrop: tmdb_img_url(r["backdrop_path"].as_str(), "w1280"),
        year,
        rating,
        overview: r["overview"].as_str().unwrap_or("").to_string(),
        genre_ids: r["genre_ids"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64().map(|n| n as u32))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

pub fn parse_tmdb_page(v: &serde_json::Value, fallback_type: &str) -> Vec<MovieItem> {
    v["results"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| parse_tmdb_item(&r, fallback_type))
        .collect()
}

pub fn parse_movie_details(d: &serde_json::Value, media_type: &str) -> Result<MovieDetails> {
    let item = parse_tmdb_item(d, media_type)
        .ok_or_else(|| anyhow::anyhow!("Movie/TV title not found"))?;
    let genres = d["genres"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|g| g["name"].as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let seasons = d["seasons"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let sn = s["season_number"].as_u64()? as u32;
                    let ep_cnt = s["episode_count"].as_u64().unwrap_or(0) as u32;
                    if sn == 0 || ep_cnt == 0 {
                        return None;
                    }
                    Some(MovieSeason {
                        season_number: sn,
                        name: s["name"]
                            .as_str()
                            .unwrap_or(&format!("Season {sn}"))
                            .to_string(),
                        episode_count: ep_cnt,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let cast = d["credits"]["cast"]
        .as_array()
        .map(|a| {
            a.iter()
                .take(12)
                .filter_map(|c| {
                    Some(MovieCast {
                        id: c["id"].as_u64()?,
                        name: c["name"].as_str()?.to_string(),
                        character: c["character"].as_str().unwrap_or("").to_string(),
                        photo: tmdb_img_url(c["profile_path"].as_str(), "w185"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let similar = parse_tmdb_page(&d["similar"], media_type)
        .into_iter()
        .take(10)
        .collect();
    let runtime = d["runtime"]
        .as_u64()
        .or_else(|| {
            d["episode_run_time"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_u64())
        })
        .map(|r| r as u32);
    let cert = d["content_ratings"]["results"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|r| r["iso_3166_1"] == "US")
                .and_then(|r| r["rating"].as_str())
        })
        .or_else(|| {
            d["release_dates"]["results"].as_array().and_then(|arr| {
                arr.iter()
                    .find(|r| r["iso_3166_1"] == "US")
                    .and_then(|r| r["release_dates"].as_array())
                    .and_then(|rds| rds.iter().find_map(|x| x["certification"].as_str()))
                    .filter(|s| !s.is_empty())
            })
        })
        .map(ToString::to_string);
    let imdb_id = d["external_ids"]["imdb_id"]
        .as_str()
        .or_else(|| d["imdb_id"].as_str())
        .map(ToString::to_string);

    Ok(MovieDetails {
        item,
        tagline: d["tagline"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(ToString::to_string),
        runtime,
        status: d["status"].as_str().map(ToString::to_string),
        certification: cert,
        genres,
        seasons,
        cast,
        similar,
        imdb_id,
    })
}

async fn tmdb_get_json(subpath: &str, params: &[(&str, String)]) -> Result<serde_json::Value> {
    let (api_key, bearer) = effective_tmdb_creds();

    if bearer.is_some() || api_key.is_some() {
        let clean = subpath.trim_start_matches('/');
        let url = format!("https://api.themoviedb.org/3/{clean}");
        assert_safe_url(&url).await?;
        let client = safe_http_client(15)?;
        let resp = crate::resilience::retry_with_policy_and_cancel(
            crate::resilience::RetryPolicy::idempotent_get(2),
            None,
            |_| {
                let client = client.clone();
                let url = url.clone();
                let bearer = bearer.clone();
                let api_key = api_key.clone();
                async move {
                    let mut req = client.get(&url).query(params);
                    if let Some(tok) = bearer {
                        req = req.bearer_auth(tok);
                    }
                    if let Some(key) = api_key {
                        req = req.query(&[("api_key", key)]);
                    }
                    let r = req.send().await?;
                    let st = r.status();
                    if crate::resilience::is_retryable_status(st.as_u16()) {
                        if st == reqwest::StatusCode::TOO_MANY_REQUESTS {
                            anyhow::bail!("TMDB rate limit exceeded (HTTP 429) — retry shortly.");
                        }
                        anyhow::bail!("TMDB transient error (HTTP {st})");
                    }
                    Ok(r)
                }
            },
        )
        .await?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            anyhow::bail!("TMDB authentication failed (HTTP {status}) — verify your TMDB API key / Bearer token in Settings.");
        }
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            anyhow::bail!("TMDB rate limit exceeded (HTTP 429) — retry shortly.");
        }
        if !status.is_success() {
            anyhow::bail!("TMDB request failed (HTTP {status}) for /{clean}");
        }
        return Ok(resp.json::<serde_json::Value>().await?);
    }

    anyhow::bail!("TMDB credentials are not configured.")
}

fn imdb_id_to_u64(imdb: &str) -> u64 {
    let trimmed = imdb.trim();
    if let Some(digits) = trimmed.strip_prefix("tt") {
        if let Ok(n) = digits.parse::<u64>() {
            if let Ok(mut m) = cinemeta_id_map().write() {
                m.insert(n, trimmed.to_string());
            }
            return n;
        }
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in trimmed.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let id = hash | (1u64 << 63);
    if let Ok(mut m) = cinemeta_id_map().write() {
        m.insert(id, trimmed.to_string());
    }
    id
}

fn lookup_imdb_id(id: u64) -> String {
    cinemeta_id_map()
        .read()
        .ok()
        .and_then(|m| m.get(&id).cloned())
        .unwrap_or_else(|| format!("tt{id:07}"))
}

fn cinemeta_genre_name(genre_id: u32) -> Option<&'static str> {
    match genre_id {
        28 => Some("Action"),
        12 => Some("Adventure"),
        16 => Some("Animation"),
        35 => Some("Comedy"),
        80 => Some("Crime"),
        99 => Some("Documentary"),
        18 => Some("Drama"),
        10751 => Some("Family"),
        14 => Some("Fantasy"),
        36 => Some("History"),
        27 => Some("Horror"),
        10402 => Some("Music"),
        9648 => Some("Mystery"),
        10749 => Some("Romance"),
        878 => Some("Sci-Fi"),
        53 => Some("Thriller"),
        10752 => Some("War"),
        37 => Some("Western"),
        _ => None,
    }
}

async fn cinemeta_get_json(path: &str) -> Result<serde_json::Value> {
    let clean = path.trim_start_matches('/');
    let url = format!("https://v3-cinemeta.strem.io/{clean}");
    assert_safe_url(&url).await?;
    let client = safe_http_client(15)?;
    let resp = crate::resilience::send_get_resilient(2, || client.get(&url))
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    Ok(resp)
}

fn parse_cinemeta_item(v: &serde_json::Value, fallback_type: &str) -> Option<MovieItem> {
    let raw_id = v["imdb_id"]
        .as_str()
        .or_else(|| v["id"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let id = imdb_id_to_u64(raw_id);
    let title = v["name"]
        .as_str()
        .or_else(|| v["title"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let raw_type = v["type"].as_str().unwrap_or(fallback_type);
    let media_type = if raw_type == "series" || raw_type == "tv" {
        "tv".to_string()
    } else {
        "movie".to_string()
    };
    let year = v["releaseInfo"]
        .as_str()
        .or_else(|| v["year"].as_str())
        .and_then(|s| s.get(..4))
        .map(ToString::to_string);
    let rating = v["imdbRating"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| v["imdbRating"].as_f64());
    Some(MovieItem {
        id,
        media_type,
        title,
        poster: v["poster"].as_str().map(ToString::to_string),
        backdrop: v["background"].as_str().map(ToString::to_string),
        year,
        rating,
        overview: v["description"].as_str().unwrap_or("").to_string(),
        genre_ids: Vec::new(),
    })
}

fn parse_cinemeta_catalog(json: &serde_json::Value, fallback_type: &str) -> Vec<MovieItem> {
    json["metas"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| parse_cinemeta_item(&v, fallback_type))
        .collect()
}

pub async fn fetch_movies_home() -> Result<MoviesHomeData> {
    if !has_tmdb_credentials() {
        let (tm, tt, trm) = tokio::try_join!(
            cinemeta_get_json("catalog/movie/top.json"),
            cinemeta_get_json("catalog/series/top.json"),
            cinemeta_get_json("catalog/movie/imdbRating.json"),
        )?;
        let movies = parse_cinemeta_catalog(&tm, "movie");
        let series = parse_cinemeta_catalog(&tt, "tv");
        let top_rated = parse_cinemeta_catalog(&trm, "movie");
        return Ok(MoviesHomeData {
            popular_movies: movies.clone(),
            trending_movies: movies,
            trending_tv: series,
            top_rated_movies: top_rated,
        });
    }

    let p1 = [("page", "1".to_string())];
    let (tm, tt, pm, trm) = tokio::try_join!(
        tmdb_get_json("trending/movie/week", &p1),
        tmdb_get_json("trending/tv/week", &p1),
        tmdb_get_json("movie/popular", &p1),
        tmdb_get_json("movie/top_rated", &p1),
    )?;
    Ok(MoviesHomeData {
        trending_movies: parse_tmdb_page(&tm, "movie"),
        trending_tv: parse_tmdb_page(&tt, "tv"),
        popular_movies: parse_tmdb_page(&pm, "movie"),
        top_rated_movies: parse_tmdb_page(&trm, "movie"),
    })
}

pub async fn browse_movies(
    media_type: &str,
    genre_id: Option<u32>,
    sort: &str,
    page: u32,
) -> Result<Vec<MovieItem>> {
    let mt = if media_type == "tv" { "tv" } else { "movie" };
    if !has_tmdb_credentials() {
        let cm_type = if mt == "tv" { "series" } else { "movie" };
        let catalog_id = if sort.starts_with("vote_average") {
            "imdbRating"
        } else {
            "top"
        };
        let mut extras = Vec::new();
        if let Some(g) = genre_id.and_then(cinemeta_genre_name) {
            extras.push(format!(
                "genre={}",
                crate::extensions::percent_encode_component(g)
            ));
        }
        if page > 1 {
            extras.push(format!("skip={}", (page - 1) * 20));
        }
        let path = if extras.is_empty() {
            format!("catalog/{cm_type}/{catalog_id}.json")
        } else {
            format!("catalog/{cm_type}/{catalog_id}/{}.json", extras.join("&"))
        };
        let json = cinemeta_get_json(&path).await?;
        return Ok(parse_cinemeta_catalog(&json, mt));
    }

    let mut sort_param = sort.to_string();
    if mt == "tv" && sort_param == "primary_release_date.desc" {
        sort_param = "first_air_date.desc".to_string();
    }
    let mut q = vec![
        ("sort_by", sort_param.clone()),
        ("page", page.max(1).to_string()),
    ];
    if let Some(g) = genre_id {
        q.push(("with_genres", g.to_string()));
    }
    if sort_param.starts_with("vote_average") {
        q.push(("vote_count.gte", "300".to_string()));
    }
    let json = tmdb_get_json(&format!("discover/{mt}"), &q).await?;
    Ok(parse_tmdb_page(&json, mt))
}

pub async fn search_movies_tmdb(query: &str, media_type: Option<&str>) -> Result<Vec<MovieItem>> {
    if !has_tmdb_credentials() {
        let q_enc = crate::extensions::percent_encode_component(query.trim());
        let mut out = Vec::new();
        if media_type != Some("tv") {
            if let Ok(m) =
                cinemeta_get_json(&format!("catalog/movie/top/search={q_enc}.json")).await
            {
                out.extend(parse_cinemeta_catalog(&m, "movie"));
            }
        }
        if media_type != Some("movie") {
            if let Ok(s) =
                cinemeta_get_json(&format!("catalog/series/top/search={q_enc}.json")).await
            {
                out.extend(parse_cinemeta_catalog(&s, "tv"));
            }
        }
        return Ok(out);
    }

    let sub = match media_type {
        Some("movie") => "search/movie",
        Some("tv") => "search/tv",
        _ => "search/multi",
    };
    let json = tmdb_get_json(sub, &[("query", query.to_string())]).await?;
    Ok(parse_tmdb_page(&json, media_type.unwrap_or("movie")))
}

pub async fn fetch_movie_details(media_type: &str, id: u64) -> Result<MovieDetails> {
    let mt = if media_type == "tv" { "tv" } else { "movie" };
    if !has_tmdb_credentials() {
        let imdb = lookup_imdb_id(id);
        let cm_type = if mt == "tv" { "series" } else { "movie" };
        let json = cinemeta_get_json(&format!("meta/{cm_type}/{imdb}.json")).await?;
        let meta = &json["meta"];
        let item = parse_cinemeta_item(meta, mt)
            .ok_or_else(|| anyhow::anyhow!("Cinemeta metadata missing for {imdb}"))?;
        let genres: Vec<String> = meta["genres"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|g| g.as_str().map(ToString::to_string))
            .collect();
        let cast: Vec<MovieCast> = meta["cast"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .take(12)
            .enumerate()
            .filter_map(|(idx, c)| {
                c.as_str().map(|name| MovieCast {
                    id: idx as u64 + 1,
                    name: name.to_string(),
                    character: String::new(),
                    photo: None,
                })
            })
            .collect();
        let runtime = meta["runtime"].as_str().and_then(|r| {
            r.split_whitespace()
                .next()
                .and_then(|n| n.parse::<u32>().ok())
        });

        let mut season_counts: std::collections::BTreeMap<u32, Vec<MovieEpisode>> =
            std::collections::BTreeMap::new();
        if let Some(videos) = meta["videos"].as_array() {
            for v in videos {
                let s = v["season"].as_u64().unwrap_or(1) as u32;
                let ep_num = v["episode"].as_u64().unwrap_or(0) as u32;
                if s == 0 || ep_num == 0 {
                    continue;
                }
                season_counts.entry(s).or_default().push(MovieEpisode {
                    episode_number: ep_num,
                    name: v["title"]
                        .as_str()
                        .or_else(|| v["name"].as_str())
                        .filter(|x| !x.is_empty())
                        .unwrap_or(&format!("Episode {ep_num}"))
                        .to_string(),
                    overview: v["overview"].as_str().unwrap_or("").to_string(),
                    still: v["thumbnail"].as_str().map(ToString::to_string),
                    runtime: None,
                    air_date: v["released"]
                        .as_str()
                        .and_then(|d| d.get(..10))
                        .map(ToString::to_string),
                });
            }
        }
        let mut seasons = Vec::new();
        if let Ok(mut cache) = cinemeta_episodes_map().write() {
            for (s_num, eps) in &season_counts {
                seasons.push(MovieSeason {
                    season_number: *s_num,
                    name: format!("Season {s_num}"),
                    episode_count: eps.len() as u32,
                });
                cache.insert((id, *s_num), eps.clone());
            }
        }

        return Ok(MovieDetails {
            item,
            tagline: None,
            runtime,
            status: None,
            certification: None,
            genres,
            seasons,
            cast,
            similar: Vec::new(),
            imdb_id: Some(imdb),
        });
    }

    let append = format!(
        "credits,videos,similar,images,external_ids,{}",
        if mt == "movie" {
            "release_dates"
        } else {
            "content_ratings"
        }
    );
    let json = tmdb_get_json(
        &format!("{mt}/{id}"),
        &[
            ("append_to_response", append),
            ("include_image_language", "en,null".to_string()),
        ],
    )
    .await?;
    parse_movie_details(&json, mt)
}

pub async fn fetch_tv_season_episodes(id: u64, season: u32) -> Result<Vec<MovieEpisode>> {
    if !has_tmdb_credentials() {
        if let Ok(cache) = cinemeta_episodes_map().read() {
            if let Some(eps) = cache.get(&(id, season)) {
                return Ok(eps.clone());
            }
        }
        let details = fetch_movie_details("tv", id).await?;
        let _ = details;
        if let Ok(cache) = cinemeta_episodes_map().read() {
            if let Some(eps) = cache.get(&(id, season)) {
                return Ok(eps.clone());
            }
        }
        return Ok(Vec::new());
    }

    let json = tmdb_get_json(&format!("tv/{id}/season/{season}"), &[]).await?;
    let eps = json["episodes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let n = e["episode_number"].as_u64()? as u32;
            Some(MovieEpisode {
                episode_number: n,
                name: e["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&format!("Episode {n}"))
                    .to_string(),
                overview: e["overview"].as_str().unwrap_or("").to_string(),
                still: tmdb_img_url(e["still_path"].as_str(), "w500"),
                runtime: e["runtime"].as_u64().map(|r| r as u32),
                air_date: e["air_date"].as_str().map(ToString::to_string),
            })
        })
        .collect();
    Ok(eps)
}

pub async fn fetch_opensubtitles(
    imdb_id: &str,
    media_type: &str,
    season: u32,
    episode: u32,
) -> Result<Vec<SubtitleTrack>> {
    let clean = imdb_id.trim();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    let url = if media_type == "tv" {
        format!(
            "https://opensubtitles-v3.strem.io/subtitles/series/{clean}:{season}:{episode}.json"
        )
    } else {
        format!("https://opensubtitles-v3.strem.io/subtitles/movie/{clean}.json")
    };
    assert_safe_url(&url).await?;
    let client = safe_http_client(8)?;
    let resp: serde_json::Value = crate::resilience::send_get_resilient(2, || client.get(&url))
        .await?
        .error_for_status()?
        .json()
        .await?;
    let tracks = resp["subtitles"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .take(25)
        .filter_map(|s| {
            let u = s["url"].as_str()?.trim().to_string();
            if validate_external_url(&u).is_err() {
                return None;
            }
            let lang = s["lang"].as_str().unwrap_or("eng");
            Some(SubtitleTrack {
                file: u,
                label: format!("OpenSubtitles ({lang})"),
                kind: "subtitles".to_string(),
                default: lang == "eng",
            })
        })
        .collect();
    Ok(tracks)
}

pub fn parse_movie_stream_response(
    v: &serde_json::Value,
    api_base: &str,
    server: &str,
) -> Result<MovieResolvedStream> {
    if let Some(err) = v["error"].as_str().filter(|s| !s.is_empty()) {
        if v["success"].as_bool() != Some(true) {
            anyhow::bail!("{err}");
        }
    }
    let mut variants = Vec::new();
    if let Some(arr) = v["streams"].as_array() {
        for s in arr {
            let raw_u = s["streamUrl"]
                .as_str()
                .or_else(|| s["url"].as_str())
                .map(str::trim)
                .filter(|x| !x.is_empty());
            if let Some(u) = raw_u {
                let resolved = resolve_api_relative_url(api_base, u);
                if validate_external_url(&resolved).is_ok() {
                    variants.push(MovieStreamVariant {
                        quality: s["quality"].as_str().unwrap_or("HD").to_string(),
                        format: s["format"].as_str().unwrap_or("MP4").to_string(),
                        stream_url: resolved,
                        raw_stream_url: s["rawStreamUrl"]
                            .as_str()
                            .or_else(|| s["url"].as_str())
                            .map(ToString::to_string),
                        download_url: s["downloadUrl"]
                            .as_str()
                            .map(|d| resolve_api_relative_url(api_base, d)),
                    });
                }
            }
        }
    }
    if variants.is_empty() {
        if let Some(u) = v["streamUrl"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let resolved = resolve_api_relative_url(api_base, u);
            validate_external_url(&resolved)?;
            variants.push(MovieStreamVariant {
                quality: v["quality"].as_str().unwrap_or("1080p").to_string(),
                format: v["format"].as_str().unwrap_or("HLS").to_string(),
                stream_url: resolved,
                raw_stream_url: v["rawStreamUrl"].as_str().map(ToString::to_string),
                download_url: v["downloadUrl"]
                    .as_str()
                    .map(|d| resolve_api_relative_url(api_base, d)),
            });
        }
    }
    if variants.is_empty() {
        anyhow::bail!("No playable stream found on {server}");
    }
    let subs = v["subtitles"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    let u = s["url"].as_str().or_else(|| s["file"].as_str())?.trim();
                    let resolved = resolve_api_relative_url(api_base, u);
                    if validate_external_url(&resolved).is_err() {
                        return None;
                    }
                    Some(SubtitleTrack {
                        file: resolved,
                        label: s["label"]
                            .as_str()
                            .or_else(|| s["language"].as_str())
                            .unwrap_or("English")
                            .to_string(),
                        kind: "subtitles".to_string(),
                        default: false,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(MovieResolvedStream {
        server: v["server"].as_str().unwrap_or(server).to_string(),
        streams: variants,
        subtitles: subs,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn resolve_movie_stream(
    id: u64,
    media_type: &str,
    season: u32,
    episode: u32,
    title: &str,
    year: Option<&str>,
    imdb_id: Option<&str>,
    server: &str,
) -> Result<MovieResolvedStream> {
    let base = zenkai_api_base();
    let url = format!("{base}/api/movies/stream");
    assert_safe_url(&url).await?;
    let client = crate::safe_zenkai_http_client(25).await?;
    let mut q = vec![
        ("id", id.to_string()),
        ("type", media_type.to_string()),
        ("s", season.max(1).to_string()),
        ("e", episode.max(1).to_string()),
        ("server", server.to_string()),
        ("title", title.to_string()),
    ];
    if let Some(y) = year.filter(|s| !s.is_empty()) {
        q.push(("year", y.to_string()));
    }
    if let Some(imdb) = imdb_id.filter(|s| !s.is_empty()) {
        q.push(("imdb", imdb.to_string()));
    }
    let resp = crate::resilience::send_get_resilient(2, || client.get(&url).query(&q)).await?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        anyhow::bail!(
            "MovieBox source unavailable: {base} requires Shield verification (HTTP 401). Use Stremio addons or configure an authorized ZENKAI_API_BASE."
        );
    }
    let json: serde_json::Value = resp.json().await?;
    let mut resolved = parse_movie_stream_response(&json, &base, server)?;
    if resolved.subtitles.is_empty() {
        if let Some(imdb) = imdb_id {
            if let Ok(os_subs) = fetch_opensubtitles(imdb, media_type, season, episode).await {
                resolved.subtitles = os_subs;
            }
        }
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tmdb_item_details_and_moviebox_stream() {
        let raw_det = serde_json::json!({
            "id": 27205,
            "title": "Inception",
            "poster_path": "/edv5CZvWj09upOsy2Y6IwDhK8bt.jpg",
            "backdrop_path": "/s3TBrRGB1iav7gFOCNx3H31MoES.jpg",
            "release_date": "2010-07-16",
            "vote_average": 8.37,
            "overview": "A thief who steals corporate secrets...",
            "tagline": "Your mind is the scene of the crime.",
            "runtime": 148,
            "status": "Released",
            "genres": [{ "id": 28, "name": "Action" }],
            "external_ids": { "imdb_id": "tt1375666" },
            "credits": {
                "cast": [{ "id": 6193, "name": "Leonardo DiCaprio", "character": "Dom Cobb", "profile_path": "/wo2hJpn04vbtmh0B9utCFdsQhxM.jpg" }]
            },
            "similar": { "results": [] }
        });
        let det = parse_movie_details(&raw_det, "movie").unwrap();
        assert_eq!(det.item.title, "Inception");
        assert_eq!(det.item.year.as_deref(), Some("2010"));
        assert_eq!(det.item.rating, Some(8.4));
        assert_eq!(det.imdb_id.as_deref(), Some("tt1375666"));
        assert_eq!(det.cast.len(), 1);

        let raw_stream = serde_json::json!({
            "success": true,
            "server": "moviebox",
            "streams": [
                { "quality": "1080p", "format": "MP4", "streamUrl": "/proxy?url=https%3A%2F%2Fcdn.example.com%2Finc.mp4" }
            ],
            "subtitles": [{ "label": "English", "url": "https://subs.example.com/en.srt" }]
        });
        let parsed =
            parse_movie_stream_response(&raw_stream, "https://zenkaii.pages.dev", "moviebox")
                .unwrap();
        assert_eq!(parsed.streams[0].quality, "1080p");
        assert!(parsed.streams[0]
            .stream_url
            .starts_with("https://zenkaii.pages.dev/proxy?"));
        assert_eq!(parsed.subtitles.len(), 1);
    }
}
