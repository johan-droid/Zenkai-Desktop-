// auth.rs — Authentication module for zenkai-api crate

use crate::{build_api_url, redact_error_snippet};
use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use zenkai_core::assert_safe_url;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResponse {
    pub user: serde_json::Value,
    pub token: String,
    #[serde(alias = "expiresAt")]
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub password: String,
    #[serde(alias = "displayName")]
    pub display_name: Option<String>,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterResponse {
    pub user: serde_json::Value,
    pub token: String,
    #[serde(alias = "expiresAt")]
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: u64,
    pub username: String,
    #[serde(alias = "displayName")]
    pub display_name: Option<String>,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
    pub bio: Option<String>,
    #[serde(alias = "createdAt")]
    pub created_at: i64,
}

pub async fn login(client: &Client, base: &str, request: &LoginRequest) -> Result<LoginResponse> {
    let url = build_api_url(base, &["api", "v1", "auth", "login"])?;
    assert_safe_url(&url).await?;
    let response = client.post(&url).json(request).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Login failed ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body = response.json::<LoginResponse>().await?;
    Ok(body)
}

pub async fn register(
    client: &Client,
    base: &str,
    request: &RegisterRequest,
) -> Result<RegisterResponse> {
    let url = build_api_url(base, &["api", "v1", "auth", "register"])?;
    assert_safe_url(&url).await?;
    let response = client.post(&url).json(request).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Register failed ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let body = response.json::<RegisterResponse>().await?;
    Ok(body)
}

pub async fn get_me(client: &Client, base: &str, token: &str) -> Result<UserProfile> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "auth", "me"])?;
    assert_safe_url(&url).await?;
    let response =
        crate::resilience::send_get_resilient(2, || client.get(&url).bearer_auth(tok)).await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to get me ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    let profile: UserProfile = response.json().await?;
    Ok(profile)
}

pub async fn logout(client: &Client, base: &str, token: &str) -> Result<()> {
    let tok = token.trim();
    anyhow::ensure!(!tok.is_empty(), "Missing authentication token");
    let url = build_api_url(base, &["api", "v1", "auth", "logout"])?;
    assert_safe_url(&url).await?;
    let response = client.post(&url).bearer_auth(tok).send().await?;
    let status = response.status();
    if !status.is_success() {
        let err_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Logout failed ({}): {}",
            status,
            redact_error_snippet(&err_text)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_camel_and_snake_case_auth_payloads() {
        let camel = serde_json::json!({
            "user": { "id": 7, "username": "akira" },
            "token": "tok",
            "expiresAt": 1790000000
        });
        let parsed: LoginResponse = serde_json::from_value(camel).unwrap();
        assert_eq!(parsed.expires_at, 1790000000);

        let prof_json = serde_json::json!({
            "id": 7,
            "username": "akira",
            "displayName": "Akira",
            "avatarUrl": "https://cdn.example/a.png",
            "createdAt": 1780000000
        });
        let prof: UserProfile = serde_json::from_value(prof_json).unwrap();
        assert_eq!(prof.display_name.as_deref(), Some("Akira"));
        assert_eq!(prof.created_at, 1780000000);
    }

    #[test]
    fn blocks_ssrf_and_empty_tokens() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = Client::new();
        rt.block_on(async {
            let err = get_me(&client, "https://example.com", "   ")
                .await
                .unwrap_err();
            assert!(err.to_string().contains("Missing authentication token"));

            let ssrf = logout(&client, "http://127.0.0.1:8080", "secret_tok")
                .await
                .unwrap_err();
            assert!(!ssrf.to_string().contains("secret_tok"));

            let meta = login(
                &client,
                "http://169.254.169.254",
                &LoginRequest {
                    username: "u".into(),
                    password: "p".into(),
                },
            )
            .await;
            assert!(meta.is_err());
        });
    }
}
