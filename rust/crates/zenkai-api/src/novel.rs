use crate::anime_stream::{resolve_api_relative_url, zenkai_api_base};
use crate::safe_http_client;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use zenkai_core::{assert_safe_url, validate_external_url};

pub const NOVEL_SOURCES: &[(&str, &str)] = &[
    ("lnori", "Lnori"),
    ("novelfire", "NovelFire"),
    ("novelfull", "NovelFull"),
    ("webnovel", "WebNovel"),
];

pub fn normalize_novel_source(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "lnori" => "lnori",
        "novelfull" => "novelfull",
        "webnovel" => "webnovel",
        _ => "novelfire",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NovelItem {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub cover: Option<String>,
    pub rating: Option<String>,
    pub stats: Option<String>,
    pub genres: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NovelHomeData {
    pub rankings: Vec<NovelItem>,
    pub popular: Vec<NovelItem>,
    pub latest: Vec<NovelItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NovelDetail {
    pub slug: String,
    pub title: String,
    pub cover: Option<String>,
    pub author: String,
    pub synopsis: String,
    pub genres: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NovelChapterRef {
    pub slug: String,
    pub title: String,
    pub number: String,
    pub cover: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineNovelChapterContent {
    pub title: String,
    pub paragraphs: Vec<String>,
}

pub fn parse_novel_item(
    v: &serde_json::Value,
    api_base: &str,
    fallback_source: &str,
) -> Option<NovelItem> {
    let slug = v["slug"]
        .as_str()
        .or_else(|| v["id"].as_str())?
        .trim()
        .to_string();
    if slug.is_empty() {
        return None;
    }
    let title = v["title"]
        .as_str()
        .map(ToString::to_string)
        .unwrap_or_else(|| slug.replace('-', " "));
    let cover = v["cover"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| resolve_api_relative_url(api_base, s))
        .filter(|u| validate_external_url(u).is_ok());
    let genres = v["genres"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|g| g.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(NovelItem {
        id: slug.clone(),
        slug,
        title,
        cover,
        rating: v["rating"].as_str().map(ToString::to_string),
        stats: v["stats"].as_str().map(ToString::to_string),
        genres,
        source: v["source"].as_str().unwrap_or(fallback_source).to_string(),
    })
}

pub fn parse_novel_home_json(v: &serde_json::Value, api_base: &str, source: &str) -> NovelHomeData {
    let map_arr = |k: &str| -> Vec<NovelItem> {
        v[k].as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|x| parse_novel_item(&x, api_base, source))
            .collect()
    };
    NovelHomeData {
        rankings: map_arr("rankings"),
        popular: map_arr("popular"),
        latest: map_arr("latest"),
    }
}

pub async fn fetch_novel_home_source(source: &str) -> Result<NovelHomeData> {
    let src = normalize_novel_source(source);
    let base = zenkai_api_base();
    let url = format!("{base}/api/novel/home");
    assert_safe_url(&url).await?;
    let client = safe_http_client(18)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_novel_home_json(&json, &base, src))
}

pub async fn search_novels_source(source: &str, query: &str) -> Result<Vec<NovelItem>> {
    let src = normalize_novel_source(source);
    let base = zenkai_api_base();
    let url = format!("{base}/api/novel/search");
    assert_safe_url(&url).await?;
    let client = safe_http_client(18)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src), ("q", query)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(json["results"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|x| parse_novel_item(&x, &base, src))
        .collect())
}

pub async fn fetch_novel_detail_source(source: &str, slug: &str) -> Result<NovelDetail> {
    let src = normalize_novel_source(source);
    let base = zenkai_api_base();
    let url = format!("{base}/api/novel/detail");
    assert_safe_url(&url).await?;
    let client = safe_http_client(18)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src), ("slug", slug)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let d = if !json["detail"].is_null() {
        &json["detail"]
    } else {
        &json
    };
    Ok(NovelDetail {
        slug: d["slug"].as_str().unwrap_or(slug).to_string(),
        title: d["title"].as_str().unwrap_or(slug).to_string(),
        cover: d["cover"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| resolve_api_relative_url(&base, s))
            .filter(|u| validate_external_url(u).is_ok()),
        author: d["author"].as_str().unwrap_or("Unknown").to_string(),
        synopsis: d["synopsis"].as_str().unwrap_or("").to_string(),
        genres: d["genres"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|g| g.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        source: src.to_string(),
    })
}

pub async fn fetch_novel_chapters_source(source: &str, slug: &str) -> Result<Vec<NovelChapterRef>> {
    let src = normalize_novel_source(source);
    let base = zenkai_api_base();
    let url = format!("{base}/api/novel/chapters");
    assert_safe_url(&url).await?;
    let client = safe_http_client(25)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src), ("slug", slug)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let chs = json["chapters"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| {
            let slug = c["slug"].as_str()?.to_string();
            Some(NovelChapterRef {
                slug,
                title: c["title"].as_str().unwrap_or("Chapter").to_string(),
                number: c["number"]
                    .as_str()
                    .map(ToString::to_string)
                    .or_else(|| c["number"].as_u64().map(|n| n.to_string()))
                    .unwrap_or_else(|| "?".into()),
                cover: c["cover"]
                    .as_str()
                    .map(|u| resolve_api_relative_url(&base, u))
                    .filter(|u| validate_external_url(u).is_ok()),
            })
        })
        .collect();
    Ok(chs)
}

pub async fn fetch_novel_chapter_content_source(
    source: &str,
    novel_slug: &str,
    chapter_slug: &str,
) -> Result<OnlineNovelChapterContent> {
    let src = normalize_novel_source(source);
    let base = zenkai_api_base();
    let url = format!("{base}/api/novel/read");
    assert_safe_url(&url).await?;
    let client = safe_http_client(25)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[
            ("source", src),
            ("novelSlug", novel_slug),
            ("chapterSlug", chapter_slug),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if let Some(err) = json["error"].as_str().filter(|s| !s.is_empty()) {
        anyhow::bail!("{err}");
    }
    let paragraphs: Vec<String> = json["paragraphs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.as_str().map(ToString::to_string))
        .collect();
    if paragraphs.is_empty() {
        anyhow::bail!("This chapter has no readable paragraphs yet.");
    }
    Ok(OnlineNovelChapterContent {
        title: json["title"].as_str().unwrap_or(chapter_slug).to_string(),
        paragraphs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_novel_home_and_chapters_across_sources() {
        assert_eq!(normalize_novel_source("lnori"), "lnori");
        assert_eq!(normalize_novel_source("NovelFull"), "novelfull");

        let home_json = serde_json::json!({
            "rankings": [{
                "slug": "lord-of-the-mysteries",
                "title": "Lord of the Mysteries",
                "cover": "/proxy?url=https%3A%2F%2Fnovelfire.net%2Flotm.jpg",
                "rating": "9.9",
                "stats": "1432 Chs",
                "genres": ["Fantasy", "Mystery"]
            }],
            "popular": [],
            "latest": []
        });
        let home = parse_novel_home_json(&home_json, "https://zenkaii.pages.dev", "novelfire");
        assert_eq!(home.rankings.len(), 1);
        assert!(home.rankings[0]
            .cover
            .as_deref()
            .unwrap()
            .starts_with("https://zenkaii.pages.dev/proxy?"));
    }
}
