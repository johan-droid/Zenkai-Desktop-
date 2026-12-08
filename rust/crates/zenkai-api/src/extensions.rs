use crate::{safe_http_client, SubtitleTrack};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use zenkai_core::{assert_safe_url, validate_external_url};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StremioCatalogDef {
    pub id: String,
    pub media_type: String,
    pub name: String,
    pub search_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StremioManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub base_url: String,
    pub manifest_url: String,
    pub types: Vec<String>,
    pub catalogs: Vec<StremioCatalogDef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StremioMetaItem {
    pub id: String,
    pub media_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub description: Option<String>,
    pub year: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StremioVideo {
    pub id: String,
    pub title: String,
    pub season: u32,
    pub episode: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StremioMetaDetail {
    pub id: String,
    pub media_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub description: Option<String>,
    pub videos: Vec<StremioVideo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StremioStream {
    pub name: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub subtitles: Vec<SubtitleTrack>,
    #[serde(default)]
    pub referer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoPluginEntry {
    pub name: String,
    pub version: String,
    pub description: String,
    pub url: String,
    pub plugin_kind: String,
    pub lang: String,
}

pub fn curated_stremio_addons() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "Cinemeta (Official TMDB/IMDB Metadata)",
            "https://v3-cinemeta.strem.io/manifest.json",
            "Movies & Series catalog and metadata",
        ),
        (
            "OpenSubtitles v3 (Official Stremio)",
            "https://opensubtitles-v3.strem.io/manifest.json",
            "Multi-language movie and series subtitles",
        ),
        (
            "PMW Stream Archive (Official Catalog)",
            "https://d0d76533837f-pmw-archive-stremio-addon.baby-beamup.club/manifest.json",
            "Public VOD archive series & direct MP4 streams",
        ),
    ]
}

fn manifest_base_url(manifest_url: &str) -> String {
    let trimmed = manifest_url.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/manifest.json")
        .unwrap_or(trimmed)
        .to_string()
}

pub fn parse_stremio_manifest(
    json: &serde_json::Value,
    manifest_url: &str,
) -> Result<StremioManifest> {
    let id = json["id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("Stremio manifest missing id")?
        .to_string();
    let name = json["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&id)
        .to_string();
    let version = json["version"].as_str().unwrap_or("1.0.0").to_string();
    let description = json["description"].as_str().unwrap_or("").to_string();
    let types = json["types"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.as_str().map(ToString::to_string))
        .collect();
    let catalogs = json["catalogs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| {
            let cid = c["id"].as_str()?.trim().to_string();
            let ctype = c["type"].as_str()?.trim().to_string();
            let cname = c["name"].as_str().unwrap_or(&cid).to_string();
            let search_supported = c["extra"]
                .as_array()
                .map(|ex| ex.iter().any(|e| e["name"].as_str() == Some("search")))
                .unwrap_or(false);
            Some(StremioCatalogDef {
                id: cid,
                media_type: ctype,
                name: cname,
                search_supported,
            })
        })
        .collect();

    Ok(StremioManifest {
        id,
        name,
        version,
        description,
        base_url: manifest_base_url(manifest_url),
        manifest_url: manifest_url.trim().to_string(),
        types,
        catalogs,
    })
}

pub fn parse_stremio_catalog(
    json: &serde_json::Value,
    fallback_type: &str,
) -> Vec<StremioMetaItem> {
    json["metas"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|m| {
            let id = m["id"].as_str()?.trim().to_string();
            let name = m["name"].as_str()?.trim().to_string();
            let media_type = m["type"].as_str().unwrap_or(fallback_type).to_string();
            let poster = m["poster"]
                .as_str()
                .map(str::trim)
                .filter(|u| validate_external_url(u).is_ok())
                .map(ToString::to_string);
            let description = m["description"].as_str().map(ToString::to_string);
            let year = m["releaseInfo"]
                .as_str()
                .map(ToString::to_string)
                .or_else(|| m["year"].as_u64().map(|y| y.to_string()));
            Some(StremioMetaItem {
                id,
                media_type,
                name,
                poster,
                description,
                year,
            })
        })
        .collect()
}

pub fn parse_stremio_streams(json: &serde_json::Value) -> Vec<StremioStream> {
    json["streams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| {
            let raw_url = s["url"].as_str()?.trim();
            validate_external_url(raw_url).ok()?;
            let name = s["name"].as_str().unwrap_or("Stream").trim().to_string();
            let title = s["title"]
                .as_str()
                .or_else(|| s["description"].as_str())
                .unwrap_or(raw_url)
                .trim()
                .to_string();
            let subtitles = s["subtitles"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|sub| {
                    let su = sub["url"].as_str()?.trim();
                    validate_external_url(su).ok()?;
                    Some(SubtitleTrack {
                        file: su.to_string(),
                        label: sub["label"]
                            .as_str()
                            .or_else(|| sub["lang"].as_str())
                            .unwrap_or("Subtitle")
                            .to_string(),
                        kind: "subtitles".to_string(),
                        default: false,
                    })
                })
                .collect();
            let referer = s["behaviorHints"]["proxyHeaders"]["request"]["Referer"]
                .as_str()
                .or_else(|| s["behaviorHints"]["proxyHeaders"]["request"]["referer"].as_str())
                .map(str::trim)
                .filter(|r| validate_external_url(r).is_ok())
                .map(ToString::to_string);
            Some(StremioStream {
                name,
                title,
                url: raw_url.to_string(),
                subtitles,
                referer,
            })
        })
        .collect()
}

pub async fn fetch_stremio_manifest(manifest_url: &str) -> Result<StremioManifest> {
    let trimmed = manifest_url.trim();
    assert_safe_url(trimmed).await?;
    let client = safe_http_client(12)?;
    let json: serde_json::Value = client
        .get(trimmed)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    parse_stremio_manifest(&json, trimmed)
}

pub(crate) fn percent_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

pub async fn browse_stremio_catalog(
    base_url: &str,
    media_type: &str,
    catalog_id: &str,
    search: Option<&str>,
) -> Result<Vec<StremioMetaItem>> {
    let base = base_url.trim_end_matches('/');
    let url = match search.map(str::trim).filter(|s| !s.is_empty()) {
        Some(q) => {
            let enc = percent_encode_component(q);
            format!("{base}/catalog/{media_type}/{catalog_id}/search={enc}.json")
        }
        None => format!("{base}/catalog/{media_type}/{catalog_id}.json"),
    };
    assert_safe_url(&url).await?;
    let client = safe_http_client(15)?;
    let json: serde_json::Value = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_stremio_catalog(&json, media_type))
}

pub async fn fetch_stremio_meta(
    base_url: &str,
    media_type: &str,
    id: &str,
) -> Result<StremioMetaDetail> {
    let base = base_url.trim_end_matches('/');
    let enc_id = percent_encode_component(id);
    let url = format!("{base}/meta/{media_type}/{enc_id}.json");
    assert_safe_url(&url).await?;
    let client = safe_http_client(15)?;
    let json: serde_json::Value = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let m = &json["meta"];
    let name = m["name"].as_str().unwrap_or(id).to_string();
    let poster = m["poster"]
        .as_str()
        .filter(|u| validate_external_url(u).is_ok())
        .map(ToString::to_string);
    let description = m["description"].as_str().map(ToString::to_string);
    let videos = m["videos"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| {
            let vid = v["id"].as_str()?.to_string();
            let title = v["title"]
                .as_str()
                .or_else(|| v["name"].as_str())
                .unwrap_or("Episode")
                .to_string();
            let season = v["season"].as_u64().unwrap_or(1) as u32;
            let episode = v["episode"].as_u64().unwrap_or(1) as u32;
            Some(StremioVideo {
                id: vid,
                title,
                season,
                episode,
            })
        })
        .collect();
    Ok(StremioMetaDetail {
        id: id.to_string(),
        media_type: media_type.to_string(),
        name,
        poster,
        description,
        videos,
    })
}

pub async fn fetch_stremio_streams(
    base_url: &str,
    media_type: &str,
    id: &str,
) -> Result<Vec<StremioStream>> {
    let base = base_url.trim_end_matches('/');
    let enc_id = percent_encode_component(id);
    let url = format!("{base}/stream/{media_type}/{enc_id}.json");
    assert_safe_url(&url).await?;
    let client = safe_http_client(15)?;
    let json: serde_json::Value = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_stremio_streams(&json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stremio_manifest_catalog_and_rejects_ssrf_streams() {
        let manifest_json = serde_json::json!({
            "id": "com.linvo.cinemeta",
            "name": "Cinemeta",
            "version": "3.0.13",
            "description": "Official movie metadata",
            "types": ["movie", "series"],
            "catalogs": [{
                "type": "movie",
                "id": "top",
                "name": "Popular",
                "extra": [{"name": "search", "isRequired": false}]
            }]
        });
        let m =
            parse_stremio_manifest(&manifest_json, "https://v3-cinemeta.strem.io/manifest.json")
                .unwrap();
        assert_eq!(m.id, "com.linvo.cinemeta");
        assert_eq!(m.base_url, "https://v3-cinemeta.strem.io");
        assert!(m.catalogs[0].search_supported);

        let cat_json = serde_json::json!({
            "metas": [
                { "id": "tt1375666", "type": "movie", "name": "Inception", "poster": "https://images.metahub.space/poster/small/tt1375666/img", "releaseInfo": "2010" },
                { "id": "bad", "type": "movie", "name": "Bad Poster", "poster": "http://127.0.0.1/p.jpg" }
            ]
        });
        let metas = parse_stremio_catalog(&cat_json, "movie");
        assert_eq!(metas.len(), 2);
        assert!(metas[0].poster.is_some());
        assert!(metas[1].poster.is_none());

        let streams_json = serde_json::json!({
            "streams": [
                {
                    "name": "1080p",
                    "title": "Direct MP4",
                    "url": "https://cdn.example.com/movie.mp4",
                    "subtitles": [
                        { "url": "https://subs.example.com/en.srt", "lang": "eng" },
                        { "url": "http://127.0.0.1/evil.srt", "lang": "evil" }
                    ],
                    "behaviorHints": {
                        "proxyHeaders": {
                            "request": { "Referer": "https://cdn.example.com/" }
                        }
                    }
                },
                { "name": "Evil", "title": "SSRF", "url": "http://169.254.169.254/latest/meta-data/" },
                { "name": "File", "title": "Local", "url": "file:///etc/passwd" }
            ]
        });
        let streams = parse_stremio_streams(&streams_json);
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].name, "1080p");
        assert_eq!(streams[0].subtitles.len(), 1);
        assert_eq!(
            streams[0].referer.as_deref(),
            Some("https://cdn.example.com/")
        );
    }
}
