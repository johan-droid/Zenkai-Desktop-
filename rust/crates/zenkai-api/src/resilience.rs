//! Centralized API resilience helpers: retry/backoff with jitter, idempotency
//! guards, `Retry-After` parsing, cancellation, rate-limit classification,
//! error normalization, and secret-safe diagnostic formatting.

use std::future::Future;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use zenkai_core::redact_secrets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiErrorKind {
    Offline,
    Timeout,
    RateLimited,
    UpstreamError,
    ClientError,
    SecurityBlocked,
    Cancelled,
    DecodeError,
}

/// Controls retry behavior at a single request layer (avoid nested retries).
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub max_attempts: usize,
    pub base_delay: Duration,
    pub max_delay: Duration,
    /// Non-idempotent requests (e.g., POST mutations) MUST set this to `false`.
    pub idempotent: bool,
}

impl RetryPolicy {
    pub const fn idempotent_get(max_attempts: usize) -> Self {
        Self {
            max_attempts,
            base_delay: Duration::from_millis(150),
            max_delay: Duration::from_secs(4),
            idempotent: true,
        }
    }

    pub const fn non_idempotent() -> Self {
        Self {
            max_attempts: 1,
            base_delay: Duration::from_millis(0),
            max_delay: Duration::from_millis(0),
            idempotent: false,
        }
    }
}

pub fn is_retryable_status(status: u16) -> bool {
    status == 408 || status == 429 || (500..=599).contains(&status)
}

pub fn classify_http_status(status: u16) -> ApiErrorKind {
    match status {
        429 => ApiErrorKind::RateLimited,
        500..=599 => ApiErrorKind::UpstreamError,
        _ => ApiErrorKind::ClientError,
    }
}

/// Parses an integer `Retry-After` header value in seconds, bounded safely.
pub fn parse_retry_after_secs(header_val: Option<&str>) -> Option<u64> {
    let raw = header_val?.trim();
    raw.parse::<u64>().ok().map(|s| s.clamp(1, 30))
}

/// Computes exponential backoff with deterministic bounded jitter (50%–100% of cap).
pub fn backoff_delay_with_jitter(
    attempt: usize,
    base_delay: Duration,
    max_delay: Duration,
) -> Duration {
    if base_delay.is_zero() || max_delay.is_zero() {
        return Duration::from_millis(0);
    }
    let mult = 1u32.checked_shl(attempt as u32).unwrap_or(32);
    let exp = base_delay.saturating_mul(mult).min(max_delay);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mixed = nanos ^ ((attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let jitter_pct = 50 + (mixed % 51); // [50, 100]
    let millis = (exp.as_millis() as u64)
        .saturating_mul(jitter_pct)
        .saturating_div(100);
    Duration::from_millis(millis.max(1)).min(max_delay)
}

pub fn normalize_api_error(raw: &str) -> (ApiErrorKind, String) {
    let redacted = redact_secrets(raw);
    let lower = redacted.to_ascii_lowercase();
    let kind = if lower.contains("cancelled") {
        ApiErrorKind::Cancelled
    } else if lower.contains("429") || lower.contains("rate limit") {
        ApiErrorKind::RateLimited
    } else if lower.contains("timed out") || lower.contains("timeout") {
        ApiErrorKind::Timeout
    } else if lower.contains("dns")
        || lower.contains("connection refused")
        || lower.contains("network is unreachable")
        || lower.contains("offline")
    {
        ApiErrorKind::Offline
    } else if lower.contains("blocked") || lower.contains("ssrf") || lower.contains("disallowed") {
        ApiErrorKind::SecurityBlocked
    } else if lower.contains("http 400")
        || lower.contains("http 401")
        || lower.contains("http 403")
        || lower.contains("http 404")
        || lower.contains("status 404")
    {
        ApiErrorKind::ClientError
    } else if lower.contains("json") || lower.contains("decode") {
        ApiErrorKind::DecodeError
    } else {
        ApiErrorKind::UpstreamError
    };
    (kind, redacted)
}

/// Executes an async API call under a strict [`RetryPolicy`] with jittered backoff
/// and optional cooperative cancellation.
pub async fn retry_with_policy_and_cancel<F, Fut, T>(
    policy: RetryPolicy,
    mut cancel_rx: Option<watch::Receiver<bool>>,
    mut op: F,
) -> anyhow::Result<T>
where
    F: FnMut(usize) -> Fut,
    Fut: Future<Output = anyhow::Result<T>>,
{
    let attempts = if policy.idempotent {
        policy.max_attempts.max(1)
    } else {
        1
    };
    let mut last_err: Option<anyhow::Error> = None;

    for attempt in 0..attempts {
        if let Some(ref rx) = cancel_rx {
            if *rx.borrow() {
                anyhow::bail!("API request cancelled");
            }
        }
        match op(attempt).await {
            Ok(val) => return Ok(val),
            Err(e) => {
                let (kind, msg) = normalize_api_error(&e.to_string());
                last_err = Some(anyhow::anyhow!("{msg}"));
                let retryable = matches!(
                    kind,
                    ApiErrorKind::RateLimited | ApiErrorKind::Timeout | ApiErrorKind::UpstreamError
                );
                if !policy.idempotent || !retryable || attempt + 1 >= attempts {
                    break;
                }
                let delay = backoff_delay_with_jitter(attempt, policy.base_delay, policy.max_delay);
                if let Some(ref mut rx) = cancel_rx {
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {}
                        _ = rx.changed() => {
                            anyhow::bail!("API request cancelled");
                        }
                    }
                } else {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("API call failed")))
}

/// Convenience wrapper for idempotent requests using default jittered backoff.
pub async fn retry_with_backoff<F, Fut, T>(
    max_attempts: usize,
    base_delay: Duration,
    op: F,
) -> anyhow::Result<T>
where
    F: FnMut(usize) -> Fut,
    Fut: Future<Output = anyhow::Result<T>>,
{
    let policy = RetryPolicy {
        max_attempts,
        base_delay,
        max_delay: base_delay.saturating_mul(16).max(Duration::from_millis(1)),
        idempotent: true,
    };
    retry_with_policy_and_cancel(policy, None, op).await
}

/// Performs an idempotent JSON GET with single-layer retry/backoff and secret redaction.
pub async fn get_json_resilient(
    client: &reqwest::Client,
    url: &str,
    max_attempts: usize,
) -> anyhow::Result<serde_json::Value> {
    let url_owned = url.to_string();
    let resp = send_get_resilient(max_attempts, || client.get(&url_owned))
        .await?
        .error_for_status()?;
    Ok(resp.json::<serde_json::Value>().await?)
}

/// Executes an idempotent GET [`reqwest::RequestBuilder`] closure under a single retry layer.
/// Preserves provider-specific headers/query params/auth, honors bounded `Retry-After`
/// headers on 429/503, never retries 4xx (except 408/429) or SSRF/security blocks,
/// and redacts secrets from returned errors.
pub async fn send_get_resilient<F>(
    max_attempts: usize,
    mut build_req: F,
) -> anyhow::Result<reqwest::Response>
where
    F: FnMut() -> reqwest::RequestBuilder,
{
    let policy = RetryPolicy::idempotent_get(max_attempts);
    let attempts = policy.max_attempts.max(1);
    let mut last_err: Option<anyhow::Error> = None;

    for attempt in 0..attempts {
        match build_req().send().await {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if !is_retryable_status(code) {
                    return Ok(resp);
                }
                let retry_after = resp
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| parse_retry_after_secs(Some(s)))
                    .map(|s| Duration::from_secs(s).min(policy.max_delay));
                last_err = Some(anyhow::anyhow!("upstream transient HTTP {code}"));
                if attempt + 1 >= attempts {
                    break;
                }
                let delay = retry_after.unwrap_or_else(|| {
                    backoff_delay_with_jitter(attempt, policy.base_delay, policy.max_delay)
                });
                tokio::time::sleep(delay).await;
            }
            Err(e) => {
                let is_timeout = e.is_timeout();
                let is_connect = e.is_connect();
                let raw = if is_timeout {
                    format!("request timed out: {e}")
                } else {
                    e.to_string()
                };
                let (kind, msg) = normalize_api_error(&raw);
                last_err = Some(anyhow::anyhow!("{msg}"));
                let retryable = is_timeout
                    || is_connect
                    || matches!(
                        kind,
                        ApiErrorKind::RateLimited
                            | ApiErrorKind::Timeout
                            | ApiErrorKind::UpstreamError
                    );
                if !retryable || attempt + 1 >= attempts {
                    break;
                }
                let delay = backoff_delay_with_jitter(attempt, policy.base_delay, policy.max_delay);
                tokio::time::sleep(delay).await;
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("API GET request failed")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn retries_transient_rate_limits_and_stops_on_security_block() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&calls);
        let ok = retry_with_backoff(3, Duration::from_millis(5), move |_| {
            let c = Arc::clone(&c);
            async move {
                let n = c.fetch_add(1, Ordering::SeqCst);
                if n < 2 {
                    anyhow::bail!("HTTP 429 rate limit exceeded token=supersecret")
                } else {
                    Ok("recovered")
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(ok, "recovered");
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        let sec_calls = Arc::new(AtomicUsize::new(0));
        let sc = Arc::clone(&sec_calls);
        let err = retry_with_backoff::<_, _, ()>(3, Duration::from_millis(5), move |_| {
            let sc = Arc::clone(&sc);
            async move {
                sc.fetch_add(1, Ordering::SeqCst);
                anyhow::bail!("blocked SSRF redirect target token=hidden_tok")
            }
        })
        .await
        .unwrap_err();
        assert_eq!(sec_calls.load(Ordering::SeqCst), 1);
        assert!(!err.to_string().contains("hidden_tok"));
    }

    #[tokio::test]
    async fn non_idempotent_policy_never_retries_and_cancel_aborts() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&calls);
        let _ = retry_with_policy_and_cancel::<_, _, ()>(
            RetryPolicy::non_idempotent(),
            None,
            move |_| {
                let c = Arc::clone(&c);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    anyhow::bail!("HTTP 503 upstream down")
                }
            },
        )
        .await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let (_tx, rx) = watch::channel(true);
        let err = retry_with_policy_and_cancel::<_, _, ()>(
            RetryPolicy::idempotent_get(3),
            Some(rx),
            |_| async { Ok(()) },
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("cancelled"));
    }

    #[tokio::test]
    async fn mock_server_retries_503_and_does_not_retry_404() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);

        let srv = tokio::spawn(async move {
            for _ in 0..4 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 512];
                let nread = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..nread]);
                let n = hits_srv.fetch_add(1, Ordering::SeqCst);
                let resp = if req.contains("/notfound") {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                } else if n < 2 {
                    "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}"
                };
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let ok_json = get_json_resilient(&client, &format!("http://{addr}/flaky"), 3)
            .await
            .unwrap();
        assert_eq!(ok_json["ok"], true);
        assert_eq!(hits.load(Ordering::SeqCst), 3);

        let err_404 = get_json_resilient(&client, &format!("http://{addr}/notfound"), 3)
            .await
            .unwrap_err();
        assert!(err_404.to_string().contains("404"));
        assert_eq!(hits.load(Ordering::SeqCst), 4, "404 must never retry");

        srv.abort();
    }

    #[tokio::test]
    async fn mock_server_covers_500_503_retry_after_timeout_reset_malformed_and_exhaustion() {
        // 1. HTTP 500 -> 503 (Retry-After: 1) -> 200
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 512];
                let nread = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..nread]);
                if req.contains("/exhaust") {
                    let resp = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if req.contains("/reset") {
                    // Drop socket immediately to trigger connection reset / unexpected EOF.
                    drop(sock);
                    continue;
                } else if req.contains("/malformed") {
                    let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{not-json!!";
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if req.contains("/slow") {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    let resp =
                        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else {
                    let n = hits_srv.fetch_add(1, Ordering::SeqCst);
                    let resp = if n == 0 {
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                    } else if n == 1 {
                        "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                    } else {
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}"
                    };
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
                let _ = sock.shutdown().await;
            }
        });

        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(150))
            .build()
            .unwrap();

        // 500 -> 503 with Retry-After: 1 -> 200 (must sleep >= ~900ms for Retry-After: 1)
        let start = std::time::Instant::now();
        let val = get_json_resilient(&client, &format!("http://{addr}/recover"), 3)
            .await
            .unwrap();
        assert_eq!(val["ok"], true);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert!(
            start.elapsed() >= Duration::from_millis(900),
            "expected Retry-After: 1 delay to be honored"
        );

        // Max retry exhaustion on persistent HTTP 500
        let exhaust_err = get_json_resilient(&client, &format!("http://{addr}/exhaust"), 2)
            .await
            .unwrap_err();
        assert!(exhaust_err.to_string().contains("500"));

        // Connection reset / abrupt socket close exhausts bounded retries cleanly
        assert!(
            get_json_resilient(&client, &format!("http://{addr}/reset"), 2)
                .await
                .is_err()
        );

        // Malformed JSON fails with decode error without infinite retry
        let bad_json = get_json_resilient(&client, &format!("http://{addr}/malformed"), 3)
            .await
            .unwrap_err();
        let (kind, _) = normalize_api_error(&bad_json.to_string());
        assert!(matches!(
            kind,
            ApiErrorKind::DecodeError | ApiErrorKind::UpstreamError
        ));

        // Client timeout triggers bounded retry and returns Timeout error
        let timeout_err = get_json_resilient(&client, &format!("http://{addr}/slow"), 2)
            .await
            .unwrap_err();
        let (tkind, _) = normalize_api_error(&timeout_err.to_string());
        assert_eq!(tkind, ApiErrorKind::Timeout);

        srv.abort();
    }

    #[test]
    fn normalizes_api_errors_jitter_and_retry_after() {
        let (kind, msg) = normalize_api_error("timeout contacting host?access_token=abc123");
        assert_eq!(kind, ApiErrorKind::Timeout);
        assert!(!msg.contains("abc123"));
        assert!(is_retryable_status(429));
        assert!(is_retryable_status(503));
        assert!(!is_retryable_status(404));
        assert_eq!(classify_http_status(429), ApiErrorKind::RateLimited);
        assert_eq!(parse_retry_after_secs(Some("5")), Some(5));
        assert_eq!(parse_retry_after_secs(Some("999")), Some(30));
        assert_eq!(parse_retry_after_secs(Some("invalid")), None);
        let d = backoff_delay_with_jitter(1, Duration::from_millis(100), Duration::from_secs(2));
        assert!(d >= Duration::from_millis(100) && d <= Duration::from_millis(200));
    }
}
