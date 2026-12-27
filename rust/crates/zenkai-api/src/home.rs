// home.rs — Home/catalogue module for zenkai-api crate

use crate::{build_api_url, redact_error_snippet};
use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zenkai_core::assert_safe_url;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnimeCatalogFilters {
    pub page: Option<u32>,
    pub per_page: Option<u32>,
    pub season: Option<String>,
    pub season_year: Option<i32>,
    pub status: Option<String>,
    pub genre: Option<String>,
    pub format: Option<String>,
    pub sort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimeSummary {
    pub id: u64,
    pub title: String,
    pub episodes: Option<u32>,
    #[serde(alias = "averageScore")]
    pub average_score: Option<u32>,
    pub format: Option<String>,
    #[serde(alias = "mediaType")]
    pub media_type: Option<String>,
    #[serde(default, alias = "coverImage")]
    pub cover_image: Option<String>,
    #[serde(default, alias = "bannerImage")]
    pub banner_image: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimeCatalogResponse {
    pub items: Vec<AnimeSummary>,
    pub total: u64,
}

pub async fn fetch_home(
    client: &Client,
    base: &str,
    per_page: u32,
    token: &str,
) -> Result<AnimeCatalogResponse> {
    let url = build_api_url(base, &["api", "v1", "home"])?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    query.insert("perPage".to_string(), per_page.to_string());

    let response = crate::resilience::send_get_resilient(2, || {
        let mut req = client.get(&url).query(&query);
        if !token.trim().is_empty() {
            req = req.bearer_auth(token.trim());
        }
        req
    })
    .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to fetch home ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: AnimeCatalogResponse = response.json().await?;
    Ok(body)
}

pub async fn fetch_anime_catalog(
    client: &Client,
    base: &str,
    filters: &AnimeCatalogFilters,
    token: &str,
) -> Result<AnimeCatalogResponse> {
    let url = build_api_url(base, &["api", "v1", "anime"])?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    if let Some(page) = filters.page {
        query.insert("page".to_string(), page.to_string());
    }
    if let Some(per_page) = filters.per_page {
        query.insert("perPage".to_string(), per_page.to_string());
    }
    if let Some(season) = &filters.season {
        query.insert("season".to_string(), season.clone());
    }
    if let Some(season_year) = filters.season_year {
        query.insert("seasonYear".to_string(), season_year.to_string());
    }
    if let Some(status) = &filters.status {
        query.insert("status".to_string(), status.clone());
    }
    if let Some(genre) = &filters.genre {
        query.insert("genre".to_string(), genre.clone());
    }
    if let Some(format) = &filters.format {
        query.insert("format".to_string(), format.clone());
    }
    if let Some(sort) = &filters.sort {
        query.insert("sort".to_string(), sort.clone());
    }

    let response = crate::resilience::send_get_resilient(2, || {
        let mut req = client.get(&url).query(&query);
        if !token.trim().is_empty() {
            req = req.bearer_auth(token.trim());
        }
        req
    })
    .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to fetch anime catalog ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: AnimeCatalogResponse = response.json().await?;
    Ok(body)
}

pub async fn fetch_genres(client: &Client, base: &str, token: &str) -> Result<Vec<String>> {
    let url = build_api_url(base, &["api", "v1", "genres"])?;
    assert_safe_url(&url).await?;
    let response = crate::resilience::send_get_resilient(2, || {
        let mut req = client.get(&url);
        if !token.trim().is_empty() {
            req = req.bearer_auth(token.trim());
        }
        req
    })
    .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to fetch genres ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let genres: Vec<String> = response.json().await?;
    Ok(genres)
}
