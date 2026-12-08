use crate::anime_stream::zenkai_api_base;
use crate::{
    fetch_mangadex_chapter_pages, fetch_mangadex_chapters, safe_http_client, MangaChapter,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use zenkai_core::{assert_safe_url, validate_external_url};

pub const MANGA_SOURCES: &[(&str, &str)] = &[
    ("weebcentral", "WeebCentral"),
    ("demonicscans", "Demonic Scans"),
    ("comick", "ComicK"),
    ("manhua", "Manhua"),
    ("asura", "Asura Scans"),
    ("mangadex", "MangaDex"),
];

pub fn normalize_manga_source(raw: &str) -> &'static str {
    let low = raw.trim().to_ascii_lowercase();
    match low.as_str() {
        "wc" | "weeb" | "weebcentral" => "weebcentral",
        "ds" | "demonic" | "demonicscans" => "demonicscans",
        "comick" => "comick",
        "mh" | "manhua" => "manhua",
        "asura" => "asura",
        "mangadex" | "md" => "mangadex",
        _ => "weebcentral",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaEntry {
    pub id: String,
    pub title: String,
    pub poster: Option<String>,
    pub kind: Option<String>,
    pub latest: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MangaHomeData {
    pub trending: Vec<MangaEntry>,
    pub latest: Vec<MangaEntry>,
    pub new_release: Vec<MangaEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMangaChapter {
    pub chapter_id: String,
    pub number: String,
    pub title: String,
    pub date: Option<String>,
    pub source: String,
}

pub fn parse_manga_entry(v: &serde_json::Value, fallback_source: &str) -> Option<MangaEntry> {
    let id = v["id"]
        .as_str()
        .map(ToString::to_string)
        .or_else(|| v["id"].as_u64().map(|n| n.to_string()))?;
    let title = v["title"].as_str()?.trim().to_string();
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let poster = v["poster"]
        .as_str()
        .or_else(|| v["cover"].as_str())
        .map(str::trim)
        .filter(|u| !u.is_empty() && validate_external_url(u).is_ok())
        .map(ToString::to_string);
    Some(MangaEntry {
        id,
        title,
        poster,
        kind: v["type"]
            .as_str()
            .or_else(|| v["kind"].as_str())
            .map(ToString::to_string),
        latest: v["latest"]
            .as_str()
            .or_else(|| v["chapter"].as_str())
            .map(ToString::to_string),
        source: v["source"].as_str().unwrap_or(fallback_source).to_string(),
    })
}

pub fn parse_manga_home_json(v: &serde_json::Value, source: &str) -> MangaHomeData {
    let map_arr = |key: &str| -> Vec<MangaEntry> {
        v[key]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|x| parse_manga_entry(&x, source))
            .collect()
    };
    MangaHomeData {
        trending: map_arr("trending"),
        latest: map_arr("latest"),
        new_release: map_arr("newRelease"),
    }
}

pub fn parse_manga_chapters_json(v: &serde_json::Value, source: &str) -> Vec<SourceMangaChapter> {
    let arr = v["chapters"]
        .as_array()
        .or_else(|| v.as_array())
        .cloned()
        .unwrap_or_default();
    arr.into_iter()
        .filter_map(|c| {
            let chapter_id = c["chapterId"]
                .as_str()
                .or_else(|| c["id"].as_str())?
                .to_string();
            let number = c["number"]
                .as_str()
                .or_else(|| c["chapter"].as_str())
                .map(ToString::to_string)
                .or_else(|| c["number"].as_f64().map(|n| n.to_string()))
                .unwrap_or_else(|| "?".to_string());
            let title = c["title"].as_str().unwrap_or("").to_string();
            Some(SourceMangaChapter {
                chapter_id,
                number,
                title,
                date: c["date"].as_str().map(ToString::to_string),
                source: source.to_string(),
            })
        })
        .collect()
}

fn parse_mangadex_manga_list(json: &serde_json::Value) -> Vec<MangaEntry> {
    json["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let id = item["id"].as_str()?.trim().to_string();
            let title_obj = &item["attributes"]["title"];
            let title = title_obj["en"]
                .as_str()
                .or_else(|| title_obj["ja-ro"].as_str())
                .or_else(|| {
                    title_obj
                        .as_object()
                        .and_then(|m| m.values().find_map(|v| v.as_str()))
                })?
                .trim()
                .to_string();
            let cover_file = item["relationships"].as_array().and_then(|rels| {
                rels.iter()
                    .find(|r| r["type"].as_str() == Some("cover_art"))
                    .and_then(|r| r["attributes"]["fileName"].as_str())
            });
            let poster = cover_file
                .map(|f| format!("https://uploads.mangadex.org/covers/{id}/{f}.256.jpg"))
                .filter(|u| validate_external_url(u).is_ok());
            Some(MangaEntry {
                id,
                title,
                poster,
                kind: item["attributes"]["publicationDemographic"]
                    .as_str()
                    .or_else(|| item["attributes"]["status"].as_str())
                    .map(ToString::to_string),
                latest: item["attributes"]["lastChapter"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|c| format!("Ch. {c}")),
                source: "mangadex".into(),
            })
        })
        .collect()
}

pub async fn fetch_manga_home_source(source: &str) -> Result<MangaHomeData> {
    let src = normalize_manga_source(source);
    if src == "mangadex" {
        let url = "https://api.mangadex.org/manga";
        assert_safe_url(url).await?;
        let client = safe_http_client(15)?;
        let json: serde_json::Value = client
            .get(url)
            .query(&[
                ("limit", "18"),
                ("order[followedCount]", "desc"),
                ("includes[]", "cover_art"),
                ("contentRating[]", "safe"),
                ("contentRating[]", "suggestive"),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let all = parse_mangadex_manga_list(&json);
        let split = all.len().min(6);
        let trending = all[..split].to_vec();
        let latest = all[split..].to_vec();
        return Ok(MangaHomeData {
            trending,
            latest,
            new_release: Vec::new(),
        });
    }
    let base = zenkai_api_base();
    let url = format!("{base}/api/manga/home");
    assert_safe_url(&url).await?;
    let client = safe_http_client(15)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_manga_home_json(&json, src))
}

pub async fn search_manga_source(source: &str, query: &str) -> Result<Vec<MangaEntry>> {
    let src = normalize_manga_source(source);
    if src == "mangadex" {
        let url = "https://api.mangadex.org/manga";
        assert_safe_url(url).await?;
        let client = safe_http_client(15)?;
        let json: serde_json::Value = client
            .get(url)
            .query(&[
                ("title", query),
                ("limit", "20"),
                ("includes[]", "cover_art"),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        return Ok(parse_mangadex_manga_list(&json));
    }
    let base = zenkai_api_base();
    let url = format!("{base}/api/manga/search");
    assert_safe_url(&url).await?;
    let client = safe_http_client(15)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src), ("q", query)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let arr = json["results"]
        .as_array()
        .or_else(|| json.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(arr
        .into_iter()
        .filter_map(|x| parse_manga_entry(&x, src))
        .collect())
}

pub async fn fetch_manga_chapters_source(
    source: &str,
    manga_id: &str,
    title_fallback: &str,
) -> Result<Vec<SourceMangaChapter>> {
    let src = normalize_manga_source(source);
    let base = zenkai_api_base();
    let url = format!("{base}/api/manga/chapters");
    assert_safe_url(&url).await?;
    let client = safe_http_client(18)?;
    if let Ok(resp) = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src), ("id", manga_id)])
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                let list = parse_manga_chapters_json(&json, src);
                if !list.is_empty() {
                    return Ok(list);
                }
            }
        }
    }
    if src == "mangadex" && !title_fallback.is_empty() {
        let md: Vec<MangaChapter> = fetch_mangadex_chapters(title_fallback, 30).await?;
        return Ok(md
            .into_iter()
            .map(|c| SourceMangaChapter {
                chapter_id: c.id,
                number: c.chapter,
                title: c.title,
                date: None,
                source: "mangadex".into(),
            })
            .collect());
    }
    Ok(Vec::new())
}

pub async fn fetch_manga_pages_source(source: &str, chapter_id: &str) -> Result<Vec<String>> {
    let src = normalize_manga_source(source);
    if src == "mangadex" {
        if let Ok(pages) = fetch_mangadex_chapter_pages(chapter_id).await {
            if !pages.is_empty() {
                return Ok(pages);
            }
        }
    }
    let base = zenkai_api_base();
    let url = format!("{base}/api/manga/pages");
    assert_safe_url(&url).await?;
    let client = safe_http_client(18)?;
    let json: serde_json::Value = client
        .get(&url)
        .header("X-Zenkai-Barrier", "zenkai-barrier-apk-2026-v1")
        .query(&[("source", src), ("chapterId", chapter_id)])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let pages = json["pages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            let s = p
                .as_str()
                .or_else(|| p["url"].as_str())
                .or_else(|| p["img"].as_str())?
                .trim();
            if validate_external_url(s).is_ok() {
                Some(s.to_string())
            } else {
                None
            }
        })
        .collect();
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_sources_and_parses_manga_payloads() {
        assert_eq!(normalize_manga_source("wc"), "weebcentral");
        assert_eq!(normalize_manga_source("ds"), "demonicscans");
        assert_eq!(normalize_manga_source("mh"), "manhua");
        assert_eq!(normalize_manga_source("asura"), "asura");

        let home_json = serde_json::json!({
            "trending": [{ "id": "csm", "title": "Chainsaw Man", "poster": "https://cdn.example.com/csm.jpg", "latest": "185" }],
            "latest": [],
            "newRelease": []
        });
        let parsed = parse_manga_home_json(&home_json, "weebcentral");
        assert_eq!(parsed.trending.len(), 1);
        assert_eq!(parsed.trending[0].source, "weebcentral");

        let ch_json = serde_json::json!({
            "chapters": [{ "chapterId": "ch-1", "number": "1", "title": "Dog & Chainsaw" }]
        });
        let chs = parse_manga_chapters_json(&ch_json, "comick");
        assert_eq!(chs[0].chapter_id, "ch-1");
        assert_eq!(chs[0].source, "comick");
    }
}
