use serde_json::{json, Value};
use zenkai_api::{
    browse_movies, browse_stremio_catalog, fetch_community_posts_paged, fetch_leaderboard,
    fetch_manga_chapters_source, fetch_manga_home_source, fetch_manga_pages_source,
    fetch_movie_details, fetch_movies_home, fetch_novel_chapter_content_source,
    fetch_novel_chapters_source, fetch_novel_detail_source, fetch_novel_home_source,
    fetch_opensubtitles, fetch_stremio_manifest, fetch_stremio_meta, fetch_stremio_streams,
    fetch_tv_season_episodes, forward_zenkai_api_json, search_manga_source, search_movies_tmdb,
    search_novels_source, MovieDetails, MovieEpisode, MovieItem,
};

pub(crate) fn tmdb_relative_img_path(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(idx) = s.find("https://image.tmdb.org/t/p/") {
        let after = &s[idx + "https://image.tmdb.org/t/p/".len()..];
        if let Some(slash) = after.find('/') {
            return Some(after[slash..].to_string());
        }
    }
    Some(s.to_string())
}

pub(crate) fn movie_item_to_tmdb_json(m: &MovieItem) -> Value {
    let date = m
        .year
        .as_deref()
        .map(|y| format!("{y}-01-01"))
        .unwrap_or_default();
    let is_tv = m.media_type == "tv";
    json!({
        "id": m.id,
        "media_type": m.media_type,
        "title": if is_tv { Value::Null } else { json!(m.title) },
        "name": if is_tv { json!(m.title) } else { Value::Null },
        "poster_path": tmdb_relative_img_path(m.poster.as_deref()),
        "backdrop_path": tmdb_relative_img_path(m.backdrop.as_deref()),
        "release_date": if is_tv { Value::Null } else { json!(date) },
        "first_air_date": if is_tv { json!(date) } else { Value::Null },
        "vote_average": m.rating.unwrap_or(0.0),
        "overview": m.overview,
        "genre_ids": m.genre_ids,
    })
}

pub(crate) fn movie_details_to_tmdb_json(d: &MovieDetails) -> Value {
    let is_tv = d.item.media_type == "tv";
    let date = d
        .item
        .year
        .as_deref()
        .map(|y| format!("{y}-01-01"))
        .unwrap_or_default();
    let genres: Vec<Value> = d
        .genres
        .iter()
        .enumerate()
        .map(|(i, name)| json!({ "id": i + 1, "name": name }))
        .collect();
    let seasons: Vec<Value> = d
        .seasons
        .iter()
        .map(|s| {
            json!({
                "season_number": s.season_number,
                "name": s.name,
                "episode_count": s.episode_count,
            })
        })
        .collect();
    let cast: Vec<Value> = d
        .cast
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "character": c.character,
                "profile_path": tmdb_relative_img_path(c.photo.as_deref()),
            })
        })
        .collect();
    let similar: Vec<Value> = d.similar.iter().map(movie_item_to_tmdb_json).collect();
    let cert_arr = d
        .certification
        .as_deref()
        .map(|c| vec![json!({ "iso_3166_1": "US", "rating": c, "release_dates": [{ "certification": c }] })])
        .unwrap_or_default();
    json!({
        "id": d.item.id,
        "media_type": d.item.media_type,
        "title": if is_tv { Value::Null } else { json!(d.item.title) },
        "name": if is_tv { json!(d.item.title) } else { Value::Null },
        "poster_path": tmdb_relative_img_path(d.item.poster.as_deref()),
        "backdrop_path": tmdb_relative_img_path(d.item.backdrop.as_deref()),
        "release_date": if is_tv { Value::Null } else { json!(date) },
        "first_air_date": if is_tv { json!(date) } else { Value::Null },
        "vote_average": d.item.rating.unwrap_or(0.0),
        "overview": d.item.overview,
        "tagline": d.tagline,
        "runtime": d.runtime,
        "status": d.status,
        "genres": genres,
        "seasons": seasons,
        "credits": { "cast": cast },
        "similar": { "results": similar },
        "external_ids": { "imdb_id": d.imdb_id },
        "imdb_id": d.imdb_id,
        "content_ratings": { "results": cert_arr },
        "release_dates": { "results": cert_arr },
    })
}

pub(crate) fn movie_episodes_to_tmdb_json(eps: &[MovieEpisode]) -> Value {
    let items: Vec<Value> = eps
        .iter()
        .map(|e| {
            json!({
                "episode_number": e.episode_number,
                "name": e.name,
                "overview": e.overview,
                "still_path": tmdb_relative_img_path(e.still.as_deref()),
                "runtime": e.runtime,
                "air_date": e.air_date,
            })
        })
        .collect();
    json!({ "episodes": items })
}

pub(crate) async fn route_api_fetch(raw_path: &str) -> anyhow::Result<Value> {
    let parsed = url::Url::parse(&format!(
        "https://zenkai.local{}",
        if raw_path.starts_with('/') {
            raw_path.to_string()
        } else {
            format!("/{raw_path}")
        }
    ))?;
    let path = parsed.path();
    let query: std::collections::HashMap<String, String> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    if matches!(
        path,
        "/api/servers-available"
            | "/api/servers"
            | "/api/stream"
            | "/api/subtitles"
            | "/api/filler"
            | "/api/tmdb"
            | "/api/app/release"
    ) || path.starts_with("/api/embed/")
        || path.starts_with("/api/manga/")
        || path.starts_with("/api/novel/")
        || path.starts_with("/api/tmdb/")
        || path.starts_with("/api/mapping/")
    {
        if let Ok(v) = forward_zenkai_api_json(raw_path).await {
            return Ok(v);
        }
    }
    if path.starts_with("/api/movies/") {
        if let Ok(v) = forward_zenkai_api_json(raw_path).await {
            return Ok(v);
        }
    }
    if path == "/api/movies/home" {
        return Ok(serde_json::to_value(fetch_movies_home().await?)?);
    }
    if path == "/api/movies/browse" {
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let genre = query.get("genre").and_then(|s| s.parse::<u32>().ok());
        let sort = query
            .get("sort")
            .map(String::as_str)
            .unwrap_or("popularity.desc");
        let page = query
            .get("page")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            browse_movies(mt, genre, sort, page).await?,
        )?);
    }
    if path == "/api/movies/search" {
        let q = query
            .get("q")
            .or_else(|| query.get("query"))
            .map(String::as_str)
            .unwrap_or("");
        let mt = query.get("type").map(String::as_str);
        return Ok(serde_json::to_value(search_movies_tmdb(q, mt).await?)?);
    }
    if path == "/api/movies/details" {
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let id = query
            .get("id")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        return Ok(serde_json::to_value(fetch_movie_details(mt, id).await?)?);
    }
    if path == "/api/movies/episodes" {
        let id = query
            .get("id")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let season = query
            .get("season")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            fetch_tv_season_episodes(id, season).await?,
        )?);
    }
    if path == "/api/movies/subtitles" {
        let imdb = query.get("imdb").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let season = query
            .get("season")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        let episode = query
            .get("episode")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            fetch_opensubtitles(imdb, mt, season, episode).await?,
        )?);
    }
    if let Some(rest) = path.strip_prefix("/api/movies/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        let page = query
            .get("page")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        match parts.as_slice() {
            ["trending", mt, _window] => {
                let items = browse_movies(mt, None, "popularity.desc", page).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 10 }));
            }
            ["search", mt] => {
                let q = query
                    .get("query")
                    .or_else(|| query.get("q"))
                    .map(String::as_str)
                    .unwrap_or("");
                let media_type = if *mt == "multi" { None } else { Some(*mt) };
                let items = search_movies_tmdb(q, media_type).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 1 }));
            }
            ["discover", mt] => {
                let genre = query.get("with_genres").and_then(|s| s.parse::<u32>().ok());
                let sort = query
                    .get("sort_by")
                    .map(String::as_str)
                    .unwrap_or("popularity.desc");
                let items = browse_movies(mt, genre, sort, page).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 10 }));
            }
            ["tv", id_str, "season", season_str] => {
                if let (Ok(id), Ok(season)) = (id_str.parse::<u64>(), season_str.parse::<u32>()) {
                    let eps = fetch_tv_season_episodes(id, season).await?;
                    return Ok(movie_episodes_to_tmdb_json(&eps));
                }
            }
            [mt, id_str, "external_ids"] if *mt == "movie" || *mt == "tv" => {
                if let Ok(id) = id_str.parse::<u64>() {
                    let details = fetch_movie_details(mt, id).await?;
                    return Ok(json!({ "id": id, "imdb_id": details.imdb_id }));
                }
            }
            [mt, shelf]
                if (*mt == "movie" || *mt == "tv")
                    && matches!(
                        *shelf,
                        "popular"
                            | "top_rated"
                            | "now_playing"
                            | "upcoming"
                            | "airing_today"
                            | "on_the_air"
                    ) =>
            {
                let sort = if *shelf == "top_rated" {
                    "vote_average.desc"
                } else {
                    "popularity.desc"
                };
                let items = browse_movies(mt, None, sort, page).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": page, "total_pages": 10 }));
            }
            [mt, id_str] if *mt == "movie" || *mt == "tv" => {
                if let Ok(id) = id_str.parse::<u64>() {
                    let details = fetch_movie_details(mt, id).await?;
                    return Ok(movie_details_to_tmdb_json(&details));
                }
            }
            _ => {}
        }
    }
    if let Some(rest) = path.strip_prefix("/api/tmdb/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        match parts.as_slice() {
            ["search", mt] => {
                let q = query
                    .get("query")
                    .or_else(|| query.get("q"))
                    .map(String::as_str)
                    .unwrap_or("");
                let media_type = if *mt == "multi" { None } else { Some(*mt) };
                let items = search_movies_tmdb(q, media_type).await?;
                let results: Vec<Value> = items.iter().map(movie_item_to_tmdb_json).collect();
                return Ok(json!({ "results": results, "page": 1, "total_pages": 1 }));
            }
            ["tv", id_str, "season", season_str] => {
                if let (Ok(id), Ok(season)) = (id_str.parse::<u64>(), season_str.parse::<u32>()) {
                    let eps = fetch_tv_season_episodes(id, season).await?;
                    return Ok(movie_episodes_to_tmdb_json(&eps));
                }
            }
            [mt, id_str] if *mt == "movie" || *mt == "tv" => {
                if let Ok(id) = id_str.parse::<u64>() {
                    let details = fetch_movie_details(mt, id).await?;
                    return Ok(movie_details_to_tmdb_json(&details));
                }
            }
            ["episodes"] => {
                let id = query
                    .get("id")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let season = query
                    .get("season")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(1);
                let eps = fetch_tv_season_episodes(id, season).await?;
                let mapped: Vec<Value> = eps
                    .iter()
                    .map(|e| {
                        json!({
                            "n": e.episode_number,
                            "name": e.name,
                            "overview": e.overview,
                            "still": tmdb_relative_img_path(e.still.as_deref()),
                            "runtime": e.runtime,
                            "air": e.air_date,
                        })
                    })
                    .collect();
                return Ok(json!({ "episodes": mapped }));
            }
            _ => {}
        }
    }
    if path == "/api/manga/home" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let home = fetch_manga_home_source(src).await?;
        return Ok(json!({
            "trending": home.trending,
            "latest": home.latest,
            "newRelease": home.new_release,
        }));
    }
    if path == "/api/manga/search" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let q = query.get("q").map(String::as_str).unwrap_or("");
        let results = search_manga_source(src, q).await?;
        return Ok(json!({ "results": results }));
    }
    if path == "/api/manga/chapters" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let id = query.get("id").map(String::as_str).unwrap_or("");
        let title = query.get("title").map(String::as_str).unwrap_or("");
        let list = fetch_manga_chapters_source(src, id, title).await?;
        let chapters: Vec<Value> = list
            .into_iter()
            .map(|c| {
                json!({
                    "chapterId": c.chapter_id,
                    "number": c.number,
                    "title": c.title,
                    "date": c.date,
                    "source": c.source,
                })
            })
            .collect();
        return Ok(json!({ "chapters": chapters }));
    }
    if path == "/api/manga/pages" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("mangadex");
        let id = query
            .get("chapterId")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        let pages = fetch_manga_pages_source(src, id).await?;
        return Ok(json!({ "pages": pages }));
    }
    if let Some(rest) = path.strip_prefix("/api/manga/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() == 2 {
            let (src, action) = (parts[0], parts[1]);
            match action {
                "home" => {
                    let home = fetch_manga_home_source(src).await?;
                    return Ok(json!({
                        "trending": home.trending,
                        "latest": home.latest,
                        "newRelease": home.new_release,
                    }));
                }
                "search" => {
                    let q = query.get("q").map(String::as_str).unwrap_or("");
                    let results = search_manga_source(src, q).await?;
                    return Ok(json!({ "results": results }));
                }
                _ => {}
            }
        }
    }
    if path == "/api/novel/home" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        return Ok(serde_json::to_value(fetch_novel_home_source(src).await?)?);
    }
    if path == "/api/novel/search" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let q = query.get("q").map(String::as_str).unwrap_or("");
        let results = search_novels_source(src, q).await?;
        return Ok(json!({ "results": results }));
    }
    if path == "/api/novel/detail" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let slug = query
            .get("slug")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        let detail = fetch_novel_detail_source(src, slug).await?;
        return Ok(json!({ "detail": detail }));
    }
    if path == "/api/novel/chapters" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let slug = query
            .get("slug")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        let chapters = fetch_novel_chapters_source(src, slug).await?;
        return Ok(json!({ "chapters": chapters }));
    }
    if path == "/api/novel/read" || path == "/api/novel/chapter" {
        let src = query
            .get("source")
            .map(String::as_str)
            .unwrap_or("novelfire");
        let novel_slug = query
            .get("novelSlug")
            .or_else(|| query.get("novel"))
            .or_else(|| query.get("slug"))
            .map(String::as_str)
            .unwrap_or("");
        let chapter_slug = query
            .get("chapterSlug")
            .or_else(|| query.get("id"))
            .map(String::as_str)
            .unwrap_or("");
        return Ok(serde_json::to_value(
            fetch_novel_chapter_content_source(src, novel_slug, chapter_slug).await?,
        )?);
    }
    if let Some(rest) = path.strip_prefix("/api/novel/") {
        let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() == 2 {
            let (src, action) = (parts[0], parts[1]);
            match action {
                "home" => return Ok(serde_json::to_value(fetch_novel_home_source(src).await?)?),
                "search" => {
                    let q = query.get("q").map(String::as_str).unwrap_or("");
                    let results = search_novels_source(src, q).await?;
                    return Ok(json!({ "results": results }));
                }
                _ => {}
            }
        }
    }
    if path == "/api/extensions/manifest" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        return Ok(serde_json::to_value(fetch_stremio_manifest(url).await?)?);
    }
    if path == "/api/extensions/catalog" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let cid = query.get("id").map(String::as_str).unwrap_or("top");
        let search = query.get("search").map(String::as_str);
        return Ok(serde_json::to_value(
            browse_stremio_catalog(url, mt, cid, search).await?,
        )?);
    }
    if path == "/api/extensions/meta" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let id = query.get("id").map(String::as_str).unwrap_or("");
        return Ok(serde_json::to_value(
            fetch_stremio_meta(url, mt, id).await?,
        )?);
    }
    if path == "/api/extensions/streams" {
        let url = query.get("url").map(String::as_str).unwrap_or("");
        let mt = query.get("type").map(String::as_str).unwrap_or("movie");
        let id = query.get("id").map(String::as_str).unwrap_or("");
        return Ok(serde_json::to_value(
            fetch_stremio_streams(url, mt, id).await?,
        )?);
    }
    if path == "/api/community/posts" {
        let cat = query
            .get("category")
            .map(String::as_str)
            .filter(|c| *c != "all");
        let page = query
            .get("page")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        return Ok(serde_json::to_value(
            fetch_community_posts_paged(cat, page, 20).await?,
        )?);
    }
    if path == "/api/ranking" {
        return Ok(serde_json::to_value(fetch_leaderboard().await?)?);
    }

    anyhow::bail!("unsupported api route: {path}")
}
