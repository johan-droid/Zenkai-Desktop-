// progress.rs — User progress & bi-directional sync module for zenkai-api crate

use crate::{build_api_url, redact_error_snippet};
use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zenkai_core::assert_safe_url;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProgressFilters {
    pub kind: Option<String>,
    #[serde(alias = "mediaId")]
    pub media_id: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEntry {
    #[serde(alias = "mediaId")]
    pub media_id: String,
    pub kind: String,
    pub unit: i32,
    pub progress: f64,
    #[serde(alias = "updatedAt")]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressResponse {
    pub items: Vec<ProgressEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserSyncRequest {
    #[serde(default)]
    pub library: Vec<serde_json::Value>,
    #[serde(default)]
    pub progress: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncCounts {
    #[serde(default)]
    pub library: u64,
    #[serde(default)]
    pub progress: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserSyncResponse {
    #[serde(alias = "syncedAt")]
    pub synced_at: i64,
    #[serde(default)]
    pub updated: SyncCounts,
    #[serde(default)]
    pub skipped: SyncCounts,
}

pub async fn get_progress(
    client: &Client,
    base: &str,
    filters: &ProgressFilters,
    token: &str,
) -> Result<ProgressResponse> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "progress"])?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    if let Some(kind) = &filters.kind {
        query.insert("kind".to_string(), kind.clone());
    }
    if let Some(media_id) = &filters.media_id {
        query.insert("mediaId".to_string(), media_id.clone());
    }
    if let Some(limit) = filters.limit {
        query.insert("limit".to_string(), limit.to_string());
    }

    let response = crate::resilience::send_get_resilient(2, || {
        client.get(&url).bearer_auth(tok).query(&query)
    })
    .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to get progress ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: ProgressResponse = response.json().await?;
    Ok(body)
}

pub async fn get_continue_watching(
    client: &Client,
    base: &str,
    kind: Option<&str>,
    limit: Option<u32>,
    token: &str,
) -> Result<ProgressResponse> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(
        base,
        &["api", "v1", "user", "progress", "continue-watching"],
    )?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    if let Some(k) = kind {
        query.insert("kind".to_string(), k.to_string());
    }
    if let Some(lim) = limit {
        query.insert("limit".to_string(), lim.to_string());
    }
    let response = crate::resilience::send_get_resilient(2, || {
        client.get(&url).bearer_auth(tok).query(&query)
    })
    .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to get continue watching ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: ProgressResponse = response.json().await?;
    Ok(body)
}

pub async fn save_progress(
    client: &Client,
    base: &str,
    kind: &str,
    media_id: &str,
    unit: i32,
    body: &serde_json::Value,
    token: &str,
) -> Result<ProgressEntry> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let unit_str = unit.to_string();
    let url = build_api_url(
        base,
        &["api", "v1", "user", "progress", kind, media_id, &unit_str],
    )?;
    assert_safe_url(&url).await?;
    let response = client.put(&url).bearer_auth(tok).json(body).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to save progress ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let entry: ProgressEntry = response.json().await?;
    Ok(entry)
}

pub async fn remove_progress(
    client: &Client,
    base: &str,
    kind: &str,
    media_id: &str,
    token: &str,
) -> Result<()> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "progress", kind, media_id])?;
    assert_safe_url(&url).await?;
    let response = client.delete(&url).bearer_auth(tok).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to remove progress ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    Ok(())
}

pub async fn clear_progress(client: &Client, base: &str, token: &str) -> Result<serde_json::Value> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "progress"])?;
    assert_safe_url(&url).await?;
    let response = client.delete(&url).bearer_auth(tok).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to clear progress ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let result: serde_json::Value = response.json().await?;
    Ok(result)
}

pub async fn user_sync(
    client: &Client,
    base: &str,
    request: &UserSyncRequest,
    token: &str,
) -> Result<UserSyncResponse> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "sync"])?;
    assert_safe_url(&url).await?;
    let response = client
        .post(&url)
        .bearer_auth(tok)
        .json(request)
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to sync user data ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let result: UserSyncResponse = response.json().await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_progress_filters_and_user_sync_response() {
        let filters = ProgressFilters {
            kind: Some("anime".into()),
            media_id: Some("21".into()),
            limit: Some(25),
        };
        assert_eq!(filters.limit, Some(25));

        let sync_json = serde_json::json!({
            "syncedAt": 1790000123,
            "updated": { "library": 2, "progress": 3 },
            "skipped": { "library": 1, "progress": 0 }
        });
        let resp: UserSyncResponse = serde_json::from_value(sync_json).unwrap();
        assert_eq!(resp.synced_at, 1790000123);
        assert_eq!(resp.updated.library, 2);
        assert_eq!(resp.updated.progress, 3);
        assert_eq!(resp.skipped.library, 1);
    }

    #[test]
    fn rejects_ssrf_and_unsafe_media_ids() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = Client::new();
        rt.block_on(async {
            assert!(get_progress(
                &client,
                "http://127.0.0.1:8080",
                &ProgressFilters::default(),
                "tok"
            )
            .await
            .is_err());
            assert!(save_progress(
                &client,
                "https://api.example.com",
                "anime",
                "../bad",
                1,
                &serde_json::json!({}),
                "tok"
            )
            .await
            .is_err());
            assert!(user_sync(
                &client,
                "https://api.example.com",
                &UserSyncRequest::default(),
                ""
            )
            .await
            .is_err());
        });
    }
}
