use crate::{safe_http_client, AnimeSummary};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use zenkai_core::{assert_safe_url, validate_external_url};

/// Default API base URL fallback — used when ZENKAI_API_BASE env var is not set
/// or fails URL validation. Can be overridden at compile time or runtime.
/// The compile-time default is https://zenkaii.pages.dev; override via:
///   - ZENKAI_API_BASE environment variable (runtime)
///   - ZENKAI_API_DEFAULT environment variable (runtime fallback)
///   - Rebuilding with a different default (compile-time)
///   - --cfg feature flag (compile-time)
pub const DEFAULT_ZENKAI_API_BASE: &str = "https://zenkaii.pages.dev";

/// Acceptance-test-only API base override. Compiled solely with the default-off
/// `test-local-fixtures` feature so a controlled local fixture can be exercised
/// without touching upstream Shield-protected hosts.
#[cfg(feature = "test-local-fixtures")]
pub mod test_hooks {
    use std::sync::Mutex;

    static BASE: Mutex<Option<String>> = Mutex::new(None);

    pub fn set_api_base(base: Option<String>) {
        *BASE.lock().unwrap() = base;
    }

    pub(crate) fn override_base() -> Option<String> {
        BASE.lock().unwrap().clone()
    }
}

/// Resolution order for the API base URL:
/// 1. Test fixture override (only when compiled with `test-local-fixtures`)
/// 2. `ZENKAI_API_BASE` environment variable (if set and passes URL validation)
/// 3. `ZENKAI_API_DEFAULT` environment variable (relaxed validation in debug/test builds only; strict SSRF validation in release)
/// 4. Compile-time `DEFAULT_ZENKAI_API_BASE` constant
pub fn zenkai_api_base() -> String {
    #[cfg(feature = "test-local-fixtures")]
    if let Some(ov) = test_hooks::override_base() {
        return ov.trim_end_matches('/').to_string();
    }

    // Step 1: Strict env var override (validated URL)
    if let Ok(v) = std::env::var("ZENKAI_API_BASE") {
        let trimmed = v.trim().trim_end_matches('/');
        if !trimmed.is_empty() && validate_external_url(trimmed).is_ok() {
            return trimmed.to_string();
        }
        // If env var set but invalid, fall through (don't silently use bad URL)
        eprintln!(
            "[zenkai-api] ZENKAI_API_BASE env var set but failed URL validation, falling back"
        );
    }

    // Step 2: ZENKAI_API_DEFAULT env var override (relaxed only in debug/test builds; fail-closed in release)
    if let Ok(v) = std::env::var("ZENKAI_API_DEFAULT") {
        let trimmed = v.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            #[cfg(any(debug_assertions, test, feature = "test-local-fixtures"))]
            {
                eprintln!(
                    "[zenkai-api] ZENKAI_API_DEFAULT env var used (debug/test relaxed validation): {trimmed}"
                );
                return trimmed.to_string();
            }
            #[cfg(not(any(debug_assertions, test, feature = "test-local-fixtures")))]
            {
                if validate_external_url(trimmed).is_ok() {
                    return trimmed.to_string();
                }
                eprintln!(
                    "[zenkai-api] ZENKAI_API_DEFAULT failed release URL validation, falling back to default"
                );
            }
        }
    }

    // Step 3: Compile-time default
    DEFAULT_ZENKAI_API_BASE.to_string()
}

pub fn resolve_api_relative_url(base: &str, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    // Never rewrite explicit non-HTTP(S) schemes (file://, javascript:, data:, etc.) into relative paths;
    // return verbatim so validate_external_url rejects them cleanly.
    if trimmed.contains("://")
        || trimmed
            .split(['/', '?', '#'])
            .next()
            .map(|head| head.contains(':'))
            .unwrap_or(false)
    {
        return trimmed.to_string();
    }
    let clean_base = base.trim_end_matches('/');
    if trimmed.starts_with('/') {
        format!("{clean_base}{trimmed}")
    } else {
        format!("{clean_base}/{trimmed}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerOption {
    pub id: String,
    pub label: String,
    pub sub: bool,
    pub dub: bool,
}

pub fn default_anime_servers() -> Vec<ServerOption> {
    vec![
        ServerOption {
            id: "megaplay".to_string(),
            label: "MegaPlay".to_string(),
            sub: true,
            dub: true,
        },
        ServerOption {
            id: "flixcloud".to_string(),
            label: "FlixCloud".to_string(),
            sub: true,
            dub: true,
        },
        ServerOption {
            id: "acdn".to_string(),
            label: "ACDN (Multi)".to_string(),
            sub: true,
            dub: true,
        },
        ServerOption {
            id: "vidstream".to_string(),
            label: "VidStream".to_string(),
            sub: true,
            dub: false,
        },
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub file: String,
    pub label: String,
    pub kind: String,
    pub default: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SkipRange {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedStream {
    pub server: String,
    pub audio: String,
    pub stream_url: String,
    pub raw_stream_url: Option<String>,
    pub referer: Option<String>,
    pub format: String,
    pub subtitles: Vec<SubtitleTrack>,
    pub intro: Option<SkipRange>,
    pub outro: Option<SkipRange>,
}

pub fn parse_servers_response_json(v: &serde_json::Value) -> Vec<ServerOption> {
    let node = if !v["servers"].is_null() {
        &v["servers"]
    } else {
        v
    };
    if let Some(arr) = node.as_array() {
        let parsed: Vec<ServerOption> = arr
            .iter()
            .filter_map(|item| {
                let id = item["id"]
                    .as_str()
                    .or_else(|| item["server"].as_str())
                    .or_else(|| item["name"].as_str())?
                    .trim()
                    .to_lowercase();
                if id.is_empty() {
                    return None;
                }
                let label = item["label"]
                    .as_str()
                    .or_else(|| item["name"].as_str())
                    .unwrap_or(&id)
                    .to_string();
                let sub = item["sub"].as_bool().unwrap_or(true);
                let dub = item["dub"].as_bool().unwrap_or(false);
                Some(ServerOption {
                    id,
                    label,
                    sub,
                    dub,
                })
            })
            .collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    if let Some(obj) = node.as_object() {
        let mut parsed = Vec::new();
        for (k, val) in obj {
            let sub = val["sub"].as_bool().unwrap_or(false);
            let dub = val["dub"].as_bool().unwrap_or(false);
            if sub || dub {
                parsed.push(ServerOption {
                    id: k.to_lowercase(),
                    label: k.clone(),
                    sub,
                    dub,
                });
            }
        }
        if !parsed.is_empty() {
            return parsed;
        }
    }
    default_anime_servers()
}

pub fn parse_stream_response_json(
    v: &serde_json::Value,
    api_base: &str,
    requested_server: &str,
    requested_audio: &str,
) -> Result<ResolvedStream> {
    if let Some(err) = v["error"].as_str().filter(|s| !s.is_empty()) {
        anyhow::bail!("{err}");
    }
    let raw_stream_url = v["rawStreamUrl"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let stream_rel = v["streamUrl"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(raw_stream_url.as_deref())
        .ok_or_else(|| anyhow::anyhow!("No playable streamUrl returned by {requested_server}"))?;

    let stream_url = resolve_api_relative_url(api_base, stream_rel);
    validate_external_url(&stream_url)?;

    let referer = v["referer"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && validate_external_url(s).is_ok())
        .map(ToString::to_string);

    let subtitles = parse_subtitles_array(&v["subtitles"], api_base);

    let parse_range = |node: &serde_json::Value| -> Option<SkipRange> {
        let start = node["start"].as_f64()?;
        let end = node["end"].as_f64()?;
        if end > start && start >= 0.0 {
            Some(SkipRange { start, end })
        } else {
            None
        }
    };

    Ok(ResolvedStream {
        server: v["server"].as_str().unwrap_or(requested_server).to_string(),
        audio: v["audio"].as_str().unwrap_or(requested_audio).to_string(),
        stream_url,
        raw_stream_url,
        referer,
        format: v["format"].as_str().unwrap_or("hls").to_string(),
        subtitles,
        intro: parse_range(&v["intro"]),
        outro: parse_range(&v["outro"]),
    })
}

pub fn parse_subtitles_array(arr: &serde_json::Value, api_base: &str) -> Vec<SubtitleTrack> {
    arr.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|s| {
                    let raw_file = s["file"].as_str().or_else(|| s["url"].as_str())?.trim();
                    if raw_file.is_empty() {
                        return None;
                    }
                    let file = resolve_api_relative_url(api_base, raw_file);
                    if validate_external_url(&file).is_err() {
                        return None;
                    }
                    Some(SubtitleTrack {
                        file,
                        label: s["label"]
                            .as_str()
                            .or_else(|| s["lang"].as_str())
                            .unwrap_or("Subtitles")
                            .to_string(),
                        kind: s["kind"].as_str().unwrap_or("captions").to_string(),
                        default: s["default"].as_bool().unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

const DESKTOP_CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

pub async fn proxy_fetch_asset(
    target_url: &str,
    referer: Option<&str>,
) -> Result<(Vec<u8>, String)> {
    assert_safe_url(target_url).await?;
    let client = safe_http_client(15)?;
    let url_owned = target_url.to_string();
    let ref_owned = referer
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let resp =
        crate::resilience::retry_with_backoff(2, std::time::Duration::from_millis(150), |_| {
            let client = client.clone();
            let url_owned = url_owned.clone();
            let ref_owned = ref_owned.clone();
            async move {
                let mut req = client
                    .get(&url_owned)
                    .header("User-Agent", DESKTOP_CHROME_UA);
                if let Some(ref r) = ref_owned {
                    if validate_external_url(r).is_ok() {
                        req = req.header("Referer", r);
                    }
                }
                let resp = req.send().await?;
                if crate::resilience::is_retryable_status(resp.status().as_u16()) {
                    anyhow::bail!("Proxy target returned HTTP {}", resp.status());
                }
                Ok(resp)
            }
        })
        .await
        .map_err(|e| {
            let (_, msg) = crate::resilience::normalize_api_error(&e.to_string());
            anyhow::anyhow!("{msg}")
        })?;
    if !resp.status().is_success() {
        anyhow::bail!("Proxy target returned HTTP {}", resp.status());
    }
    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    let bytes = crate::read_response_bytes_bounded(resp, 32 * 1024 * 1024).await?;
    Ok((bytes, ctype))
}

pub async fn forward_zenkai_api_json(raw_path: &str) -> Result<serde_json::Value> {
    let clean = raw_path.trim();
    if !clean.starts_with("/api/") {
        anyhow::bail!("unsupported api path");
    }
    let base = zenkai_api_base();
    let url = format!("{base}{clean}");
    assert_safe_url(&url).await?;
    let client = crate::safe_zenkai_http_client(25).await?;
    let resp =
        crate::resilience::retry_with_backoff(3, std::time::Duration::from_millis(150), |_| {
            let client = client.clone();
            let url = url.clone();
            let base = base.clone();
            async move {
                let r = client
                    .get(&url)
                    .header("Referer", format!("{base}/"))
                    .header("User-Agent", DESKTOP_CHROME_UA)
                    .send()
                    .await?;
                if crate::resilience::is_retryable_status(r.status().as_u16()) {
                    anyhow::bail!("API returned transient HTTP {}", r.status());
                }
                Ok(r)
            }
        })
        .await
        .map_err(|e| {
            let (_, msg) = crate::resilience::normalize_api_error(&e.to_string());
            anyhow::anyhow!("{msg}")
        })?;
    let status = resp.status();
    let json: serde_json::Value = resp
        .json()
        .await
        .unwrap_or_else(|_| serde_json::json!({ "error": format!("API returned HTTP {status}") }));
    if !status.is_success() {
        let msg = json["error"]
            .as_str()
            .unwrap_or("API request failed")
            .to_string();
        let (_, safe_msg) = crate::resilience::normalize_api_error(&msg);
        anyhow::bail!("{safe_msg} (HTTP {status})");
    }
    Ok(json)
}

pub async fn fetch_anime_servers(
    anilist_id: u64,
    episode: u32,
    title: &str,
) -> Result<Vec<ServerOption>> {
    let base = zenkai_api_base();
    let url = format!("{base}/api/servers");
    assert_safe_url(&url).await?;
    let client = crate::safe_zenkai_http_client(12).await?;
    let resp = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("Referer", format!("{base}/"))
            .header("User-Agent", DESKTOP_CHROME_UA)
            .query(&[
                ("id", anilist_id.to_string()),
                ("ep", episode.max(1).to_string()),
                ("title", title.to_string()),
            ])
    })
    .await?;
    if !resp.status().is_success() {
        return Ok(default_anime_servers());
    }
    let json: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
    Ok(parse_servers_response_json(&json))
}

pub async fn resolve_anime_stream(
    anilist_id: u64,
    episode: u32,
    server: &str,
    audio: &str,
    title: &str,
    format: Option<&str>,
) -> Result<ResolvedStream> {
    let base = zenkai_api_base();
    let url = format!("{base}/api/stream");
    assert_safe_url(&url).await?;
    let client = crate::safe_zenkai_http_client(25).await?;
    let mut q = vec![
        ("id", anilist_id.to_string()),
        ("ep", episode.max(1).to_string()),
        ("server", server.to_lowercase()),
        ("audio", audio.to_lowercase()),
        ("title", title.to_string()),
    ];
    if let Some(fmt) = format.filter(|s| !s.is_empty()) {
        q.push(("format", fmt.to_string()));
    }
    let resp = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("Referer", format!("{base}/"))
            .header("User-Agent", DESKTOP_CHROME_UA)
            .query(&q)
    })
    .await?;
    let status = resp.status();
    let json: serde_json::Value = resp.json().await.unwrap_or_else(
        |_| serde_json::json!({ "error": format!("Stream endpoint returned HTTP {status}") }),
    );
    if !status.is_success() && json["error"].is_null() {
        anyhow::bail!("Stream resolution failed (HTTP {status})");
    }
    parse_stream_response_json(&json, &base, server, audio)
}

pub async fn fetch_episode_subtitles(
    anilist_id: u64,
    episode: u32,
    title: &str,
    format: Option<&str>,
) -> Result<Vec<SubtitleTrack>> {
    let base = zenkai_api_base();
    let url = format!("{base}/api/subtitles");
    assert_safe_url(&url).await?;
    let client = crate::safe_zenkai_http_client(12).await?;
    let resp = crate::resilience::send_get_resilient(2, || {
        client
            .get(&url)
            .header("Referer", format!("{base}/"))
            .header("User-Agent", DESKTOP_CHROME_UA)
            .query(&[
                ("id", anilist_id.to_string()),
                ("ep", episode.max(1).to_string()),
                ("title", title.to_string()),
                ("format", format.unwrap_or("TV").to_string()),
            ])
    })
    .await?
    .error_for_status()?
    .json::<serde_json::Value>()
    .await?;
    Ok(parse_subtitles_array(&resp["subtitles"], &base))
}

pub fn animefillerlist_slug(title: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in title.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    slug.trim_matches('-').to_string()
}

pub fn parse_filler_episodes_html(html: &str) -> HashSet<u32> {
    let mut out = HashSet::new();
    let lower = html.to_ascii_lowercase();
    let mut pos = 0usize;
    for marker in ["class=\"filler", "class='filler"] {
        pos = 0;
        while let Some(rel) = lower[pos..].find(marker) {
            let abs = pos + rel;
            let row_end = lower[abs..]
                .find("</tr>")
                .map(|i| abs + i)
                .unwrap_or_else(|| (abs + 240).min(html.len()));
            let row_slice = &lower[abs..row_end];
            if let Some(td_start) = row_slice.find("<td") {
                if let Some(gt) = row_slice[td_start..].find('>') {
                    let after_gt = &row_slice[td_start + gt + 1..];
                    let digits: String = after_gt
                        .chars()
                        .skip_while(|c| !c.is_ascii_digit())
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    if let Ok(n) = digits.parse::<u32>() {
                        if (1..=3000).contains(&n) {
                            out.insert(n);
                        }
                    }
                }
            }
            pos = abs + marker.len();
        }
    }
    let _ = pos;
    out
}

pub async fn fetch_filler_episodes(title: &str) -> Result<HashSet<u32>> {
    let slug = animefillerlist_slug(title);
    if slug.is_empty() {
        return Ok(HashSet::new());
    }
    let url = format!("https://www.animefillerlist.com/shows/{slug}");
    assert_safe_url(&url).await?;
    let client = safe_http_client(10)?;
    let resp = crate::resilience::send_get_resilient(2, || client.get(&url)).await?;
    if !resp.status().is_success() {
        return Ok(HashSet::new());
    }
    let body = resp.text().await.unwrap_or_default();
    Ok(parse_filler_episodes_html(&body))
}

pub fn parse_jikan_anime_list(v: &serde_json::Value) -> Vec<AnimeSummary> {
    v["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let id = item["mal_id"].as_u64()?;
            let title = item["title_english"]
                .as_str()
                .or_else(|| item["title"].as_str())?
                .to_string();
            let cover = item["images"]["jpg"]["large_image_url"]
                .as_str()
                .or_else(|| item["images"]["jpg"]["image_url"].as_str())
                .map(ToString::to_string);
            let score = item["score"].as_f64().map(|s| (s * 10.0).round() as u32);
            let genres = item["genres"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|g| g["name"].as_str().map(ToString::to_string))
                        .take(4)
                        .collect()
                })
                .unwrap_or_default();
            Some(AnimeSummary {
                id,
                title,
                episodes: item["episodes"].as_u64().map(|e| e as u32),
                average_score: score,
                format: item["type"].as_str().map(ToString::to_string),
                media_type: Some("ANIME".to_string()),
                cover_image: cover,
                banner_image: None,
                genres,
                description: item["synopsis"].as_str().map(|s| {
                    let t: String = s.chars().take(180).collect();
                    t
                }),
            })
        })
        .collect()
}

pub async fn fetch_jikan_anime_search(query: &str, limit: usize) -> Result<Vec<AnimeSummary>> {
    let url = "https://api.jikan.moe/v4/anime";
    assert_safe_url(url).await?;
    if let Ok(client) = safe_http_client(5) {
        if let Ok(resp) = client
            .get(url)
            .query(&[("q", query), ("limit", &limit.clamp(1, 20).to_string())])
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    let parsed = parse_jikan_anime_list(&json);
                    if !parsed.is_empty() {
                        return Ok(parsed);
                    }
                }
            }
        }
    }
    fetch_kitsu_anime_search(query, limit).await
}

pub async fn fetch_kitsu_anime_search(query: &str, limit: usize) -> Result<Vec<AnimeSummary>> {
    let url = "https://kitsu.io/api/edge/anime";
    assert_safe_url(url).await?;
    let client = safe_http_client(12)?;
    let resp: serde_json::Value = crate::resilience::send_get_resilient(2, || {
        client
            .get(url)
            .header("Accept", "application/vnd.api+json")
            .query(&[
                ("filter[text]", query),
                ("page[limit]", &limit.clamp(1, 20).to_string()),
            ])
    })
    .await?
    .error_for_status()?
    .json()
    .await?;
    let items = resp["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let id = item["id"].as_str()?.parse::<u64>().ok()?;
            let attrs = &item["attributes"];
            let title = attrs["canonicalTitle"]
                .as_str()
                .or_else(|| attrs["titles"]["en"].as_str())?
                .to_string();
            let score = attrs["averageRating"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .map(|s| s.round() as u32);
            Some(AnimeSummary {
                id,
                title,
                episodes: attrs["episodeCount"].as_u64().map(|e| e as u32),
                average_score: score,
                format: attrs["subtype"].as_str().map(ToString::to_string),
                media_type: Some("ANIME".to_string()),
                cover_image: attrs["posterImage"]["large"]
                    .as_str()
                    .or_else(|| attrs["posterImage"]["medium"].as_str())
                    .map(ToString::to_string),
                banner_image: attrs["coverImage"]["large"]
                    .as_str()
                    .map(ToString::to_string),
                genres: Vec::new(),
                description: attrs["synopsis"]
                    .as_str()
                    .map(|s| s.chars().take(180).collect()),
            })
        })
        .collect();
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_proxy_and_parses_stream_payload() {
        let payload = serde_json::json!({
            "success": true,
            "server": "MegaPlay",
            "audio": "sub",
            "streamUrl": "/proxy?url=https%3A%2F%2Fcdn.example.com%2Fmaster.m3u8",
            "rawStreamUrl": "https://cdn.example.com/master.m3u8",
            "referer": "https://megaplay.buzz/",
            "subtitles": [
                { "file": "/proxy?url=https%3A%2F%2Fsubs.example.com%2Fen.vtt", "label": "English", "default": true }
            ],
            "intro": { "start": 85.0, "end": 175.0 },
            "outro": { "start": 1310.0, "end": 1395.0 }
        });
        let res =
            parse_stream_response_json(&payload, "https://zenkaii.pages.dev", "megaplay", "sub")
                .unwrap();
        assert_eq!(res.server, "MegaPlay");
        assert!(res
            .stream_url
            .starts_with("https://zenkaii.pages.dev/proxy?"));
        assert_eq!(res.referer.as_deref(), Some("https://megaplay.buzz/"));
        assert_eq!(res.subtitles.len(), 1);
        assert!(res.subtitles[0]
            .file
            .starts_with("https://zenkaii.pages.dev/proxy?"));
        assert_eq!(
            res.intro,
            Some(SkipRange {
                start: 85.0,
                end: 175.0
            })
        );
        assert_eq!(
            res.outro,
            Some(SkipRange {
                start: 1310.0,
                end: 1395.0
            })
        );
    }

    #[test]
    fn parses_servers_and_filler_html_and_jikan() {
        let srv_json = serde_json::json!({
            "servers": {
                "megaplay": { "sub": true, "dub": true },
                "acdn": { "sub": true, "dub": false }
            }
        });
        let servers = parse_servers_response_json(&srv_json);
        assert_eq!(servers.len(), 2);

        let html = r#"<table><tr class="filler odd"><td class="Number">9</td><td>Filler</td></tr><tr class="canon"><td>10</td></tr><tr class="filler even"><td class="Number">17</td></tr></table>"#;
        let fillers = parse_filler_episodes_html(html);
        assert!(fillers.contains(&9));
        assert!(fillers.contains(&17));
        assert!(!fillers.contains(&10));

        let jikan = serde_json::json!({
            "data": [{
                "mal_id": 21,
                "title": "One Piece",
                "episodes": 1100,
                "score": 8.72,
                "type": "TV",
                "genres": [{ "name": "Action" }]
            }]
        });
        let list = parse_jikan_anime_list(&jikan);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].average_score, Some(87));
    }

    #[test]
    fn rejects_ssrf_and_unsafe_urls_in_stream_and_subtitle_payloads() {
        for bad in [
            "http://127.0.0.1:8080/secret.m3u8",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.5/internal.m3u8",
            "http://[::1]/loopback.m3u8",
            "file:///etc/passwd",
        ] {
            let payload = serde_json::json!({
                "streamUrl": bad,
                "server": "Evil",
                "audio": "sub"
            });
            assert!(
                parse_stream_response_json(&payload, "https://zenkaii.pages.dev", "evil", "sub")
                    .is_err(),
                "must reject unsafe streamUrl: {bad}"
            );

            let subs = serde_json::json!([{ "file": bad, "label": "Evil" }]);
            assert!(
                parse_subtitles_array(&subs, "https://zenkaii.pages.dev").is_empty(),
                "must filter out unsafe subtitle URL: {bad}"
            );
        }
    }

    #[test]
    fn bounded_asset_read_enforces_32_mib_size_limit() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let srv = tokio::spawn(async move {
                if let Ok((mut sock, _)) = listener.accept().await {
                    let mut buf = [0u8; 512];
                    let _ = sock.read(&mut buf).await;
                    let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 33554433\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            });

            let client = crate::safe_http_client(5).unwrap();
            let resp = client.get(format!("http://{addr}/oversized.bin")).send().await.unwrap();
            let err = crate::read_response_bytes_bounded(resp, 32 * 1024 * 1024)
                .await
                .unwrap_err();
            srv.abort();
            assert!(
                err.to_string().contains("33554432") || err.to_string().to_lowercase().contains("limit"),
                "expected 32 MiB size limit error, got: {err}"
            );

            // proxy_fetch_asset must still reject localhost SSRF fail-closed
            assert!(proxy_fetch_asset(&format!("http://{addr}/oversized.bin"), None).await.is_err());
        });
    }
}
