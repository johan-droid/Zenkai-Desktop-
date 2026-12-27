// library.rs — User library module for zenkai-api crate

use crate::{build_api_url, redact_error_snippet};
use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zenkai_core::assert_safe_url;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryFilters {
    pub kind: Option<String>,
    pub status: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    #[serde(alias = "mediaId")]
    pub media_id: String,
    pub kind: String,
    pub status: String,
    #[serde(alias = "addedAt")]
    pub added_at: i64,
    #[serde(alias = "updatedAt")]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryResponse {
    pub items: Vec<LibraryEntry>,
    pub total: u64,
}

pub async fn get_library(
    client: &Client,
    base: &str,
    filters: &LibraryFilters,
    token: &str,
) -> Result<LibraryResponse> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "library"])?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    if let Some(kind) = &filters.kind {
        query.insert("kind".to_string(), kind.clone());
    }
    if let Some(status) = &filters.status {
        query.insert("status".to_string(), status.clone());
    }
    if let Some(limit) = filters.limit {
        query.insert("limit".to_string(), limit.to_string());
    }
    if let Some(offset) = filters.offset {
        query.insert("offset".to_string(), offset.to_string());
    }

    let response = crate::resilience::send_get_resilient(2, || {
        client.get(&url).bearer_auth(tok).query(&query)
    })
    .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to get library ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: LibraryResponse = response.json().await?;
    Ok(body)
}

pub async fn upsert_library_entry(
    client: &Client,
    base: &str,
    kind: &str,
    media_id: &str,
    body: &serde_json::Value,
    token: &str,
) -> Result<LibraryEntry> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "library", kind, media_id])?;
    assert_safe_url(&url).await?;
    let response = client.put(&url).bearer_auth(tok).json(body).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to upsert library entry ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let entry: LibraryEntry = response.json().await?;
    Ok(entry)
}

pub async fn remove_library_entry(
    client: &Client,
    base: &str,
    kind: &str,
    media_id: &str,
    token: &str,
) -> Result<()> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "library", kind, media_id])?;
    assert_safe_url(&url).await?;
    let response = client.delete(&url).bearer_auth(tok).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to remove library entry ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    Ok(())
}

pub async fn batch_sync_library(
    client: &Client,
    base: &str,
    entries: &[serde_json::Value],
    token: &str,
) -> Result<serde_json::Value> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "user", "library", "batch"])?;
    assert_safe_url(&url).await?;
    let body = serde_json::json!({ "entries": entries });
    let response = client
        .post(&url)
        .bearer_auth(tok)
        .json(&body)
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to batch sync library ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let result: serde_json::Value = response.json().await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_and_encodes_segments() {
        assert!(build_api_url(
            "https://api.example.com",
            &["api", "v1", "user", "library", "..", "21"]
        )
        .is_err());
        assert!(build_api_url(
            "https://api.example.com",
            &["api", "v1", "user", "library", "watching", "21/evil"]
        )
        .is_err());
        assert!(build_api_url(
            "https://api.example.com",
            &["api", "v1", "user", "library", "watching", "21?x=1"]
        )
        .is_err());
        let ok = build_api_url(
            "https://api.example.com/",
            &["api", "v1", "user", "library", "watching", "id with space"],
        )
        .unwrap();
        assert_eq!(
            ok,
            "https://api.example.com/api/v1/user/library/watching/id%20with%20space"
        );
    }

    #[test]
    fn blocks_ssrf_and_empty_token() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = Client::new();
        rt.block_on(async {
            let err = get_library(
                &client,
                "http://127.0.0.1:8080",
                &LibraryFilters {
                    kind: None,
                    status: None,
                    limit: None,
                    offset: None,
                },
                "tok",
            )
            .await;
            assert!(err.is_err());

            let empty_tok =
                remove_library_entry(&client, "https://api.example.com", "watching", "21", "")
                    .await;
            assert!(empty_tok.is_err());
        });
    }
}
