// schedule.rs — Schedule module for zenkai-api crate

use crate::{build_api_url, redact_error_snippet};
use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zenkai_core::assert_safe_url;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScheduleFilters {
    pub from: Option<String>,
    pub to: Option<String>,
    #[serde(alias = "withinDays")]
    pub within_days: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleItem {
    #[serde(alias = "anilistId")]
    pub anilist_id: u64,
    pub title: String,
    pub episode: i32,
    #[serde(alias = "airingAt")]
    pub airing_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleResponse {
    pub items: Vec<ScheduleItem>,
}

pub async fn fetch_schedule(
    client: &Client,
    base: &str,
    filters: &ScheduleFilters,
    token: &str,
) -> Result<ScheduleResponse> {
    let url = build_api_url(base, &["api", "v1", "schedule"])?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    if let Some(from) = &filters.from {
        query.insert("from".to_string(), from.clone());
    }
    if let Some(to) = &filters.to {
        query.insert("to".to_string(), to.clone());
    }
    if let Some(within_days) = filters.within_days {
        query.insert("withinDays".to_string(), within_days.to_string());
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
            "Failed to fetch schedule ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: ScheduleResponse = response.json().await?;
    Ok(body)
}

pub async fn fetch_today(client: &Client, base: &str, token: &str) -> Result<ScheduleResponse> {
    let url = build_api_url(base, &["api", "v1", "schedule", "today"])?;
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
            "Failed to fetch today schedule ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: ScheduleResponse = response.json().await?;
    Ok(body)
}

pub async fn fetch_week(client: &Client, base: &str, token: &str) -> Result<ScheduleResponse> {
    let url = build_api_url(base, &["api", "v1", "schedule", "week"])?;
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
            "Failed to fetch week schedule ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: ScheduleResponse = response.json().await?;
    Ok(body)
}

pub async fn fetch_upcoming(
    client: &Client,
    base: &str,
    token: &str,
    limit: u32,
) -> Result<ScheduleResponse> {
    let url = build_api_url(base, &["api", "v1", "schedule", "upcoming"])?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    query.insert("limit".to_string(), limit.to_string());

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
            "Failed to fetch upcoming schedule ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: ScheduleResponse = response.json().await?;
    Ok(body)
}

pub async fn fetch_recent(
    client: &Client,
    base: &str,
    token: &str,
    within_days: u32,
) -> Result<ScheduleResponse> {
    let url = build_api_url(base, &["api", "v1", "schedule", "recent"])?;
    assert_safe_url(&url).await?;
    let mut query: HashMap<String, String> = HashMap::new();
    query.insert("withinDays".to_string(), within_days.to_string());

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
            "Failed to fetch recent schedule ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body: ScheduleResponse = response.json().await?;
    Ok(body)
}

pub async fn sync_anime(
    client: &Client,
    base: &str,
    anilist_id: &str,
    token: &str,
) -> Result<serde_json::Value> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "schedule", "sync", anilist_id])?;
    assert_safe_url(&url).await?;
    let response = client.post(&url).bearer_auth(tok).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to sync anime ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let result: serde_json::Value = response.json().await?;
    Ok(result)
}
