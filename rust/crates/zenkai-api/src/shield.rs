use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

static TOKEN: LazyLock<Mutex<Option<(String, Instant)>>> = LazyLock::new(|| Mutex::new(None));

fn hash_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn solve_pow(cid: &str, salt: &str, difficulty: u32) -> Result<u64> {
    if difficulty > 6 {
        bail!("Shield challenge difficulty is unsupported");
    }
    let prefix = "0".repeat(difficulty as usize);
    for nonce in 0..10_000_000u64 {
        let proof = format!("{cid}:{salt}:{nonce}");
        if hash_hex(proof.as_bytes()).starts_with(&prefix) {
            return Ok(nonce);
        }
    }
    bail!("Shield proof challenge exceeded the local search limit")
}

/// Retrieves a server-issued Shield token after solving the public proof-of-work challenge.
/// The token is IP-bound by the service and cached in memory until shortly before expiration.
pub async fn get_token() -> Result<String> {
    let mut cached = TOKEN.lock().await;
    if let Some((token, valid_until)) = cached.as_ref() {
        if Instant::now() < *valid_until {
            return Ok(token.clone());
        }
    }

    let base = crate::anime_stream::zenkai_api_base()
        .trim_end_matches('/')
        .to_owned();
    let client = crate::safe_http_client(20)?;
    let challenge_response = client
        .get(format!("{base}/api/shield/challenge"))
        .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
        .send()
        .await
        .context("request Shield challenge")?;
    if !challenge_response.status().is_success() {
        bail!(
            "Shield challenge unavailable ({})",
            challenge_response.status()
        );
    }
    let mut challenge: Value = challenge_response
        .json()
        .await
        .context("decode Shield challenge")?;
    let cid = challenge["cid"]
        .as_str()
        .ok_or_else(|| anyhow!("Shield challenge is missing its id"))?;
    let salt = challenge["salt"]
        .as_str()
        .ok_or_else(|| anyhow!("Shield challenge is missing its salt"))?;
    let difficulty = challenge["difficulty"]
        .as_u64()
        .ok_or_else(|| anyhow!("Shield challenge has invalid difficulty"))?
        as u32;
    if challenge["cap"] == json!(1) || challenge["cap"] == json!(true) {
        bail!(
            "Shield requires an interactive challenge that this native API client cannot complete"
        );
    }
    let nonce = solve_pow(cid, salt, difficulty)?;
    let body = challenge
        .as_object_mut()
        .ok_or_else(|| anyhow!("Shield challenge is not an object"))?;
    body.insert("nonce".into(), json!(nonce));
    body.insert("answer".into(), Value::Null);

    let verify_response = client
        .post(format!("{base}/api/shield/verify"))
        .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9")
        .json(&challenge)
        .send()
        .await
        .context("verify Shield proof")?;
    if !verify_response.status().is_success() {
        bail!("Shield proof was rejected ({})", verify_response.status());
    }
    let result: Value = verify_response
        .json()
        .await
        .context("decode Shield token response")?;
    let token = result["token"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("Shield response did not contain a token"))?
        .to_owned();
    let ttl = result["expiresIn"].as_u64().unwrap_or(0);
    if ttl < 60 {
        bail!("Shield returned an invalid token lifetime");
    }
    let valid_until = Instant::now() + Duration::from_secs(ttl.saturating_sub(60));
    *cached = Some((token.clone(), valid_until));
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::{hash_hex, solve_pow};

    #[test]
    fn solves_the_same_sha256_challenge_as_the_web_client() {
        let nonce = solve_pow("test-cid", "test-salt", 2).unwrap();
        let proof = format!("test-cid:test-salt:{nonce}");
        assert!(hash_hex(proof.as_bytes()).starts_with("00"));
    }
}
