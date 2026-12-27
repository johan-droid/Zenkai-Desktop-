use anyhow::{Context, Result};
use reqwest::header::RANGE;
use std::path::Path;
use tokio::io::AsyncWriteExt;
use url::Url;
use zenkai_core::{
    build_ssrf_safe_client, read_response_bytes_bounded, send_ssrf_safe_get, MAX_MEDIA_BYTES,
};

const MAX_PLAYLIST_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_RETRY_ATTEMPTS: usize = 3;
const BASE_RETRY_BACKOFF_MS: u64 = 150;

fn is_retryable_http_status(code: u16) -> bool {
    code == 408 || code == 429 || (500..=599).contains(&code)
}

async fn sleep_or_cancel(
    delay_ms: u64,
    mut cancel_rx: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    if *cancel_rx.borrow() {
        anyhow::bail!("Download cancelled");
    }
    tokio::select! {
        _ = tokio::time::sleep(std::time::Duration::from_millis(delay_ms)) => Ok(()),
        _ = cancel_rx.changed() => anyhow::bail!("Download cancelled"),
    }
}

async fn send_get_with_retry(
    client: &reqwest::Client,
    url: &str,
    range_header: Option<&str>,
    enforce_ssrf: bool,
    cancel_rx: &tokio::sync::watch::Receiver<bool>,
    max_attempts: usize,
) -> Result<reqwest::Response> {
    let attempts = max_attempts.max(1);
    let mut last_err: Option<anyhow::Error> = None;
    for attempt in 0..attempts {
        if *cancel_rx.borrow() {
            anyhow::bail!("Download cancelled");
        }
        let resp_res = if enforce_ssrf {
            send_ssrf_safe_get(client, url, range_header)
                .await
                .map_err(anyhow::Error::from)
        } else {
            let mut req = client.get(url);
            if let Some(r) = range_header {
                req = req.header(RANGE, r);
            }
            req.send().await.map_err(anyhow::Error::from)
        };
        match resp_res {
            Ok(resp) => {
                let code = resp.status().as_u16();
                if is_retryable_http_status(code) && attempt + 1 < attempts {
                    last_err = Some(anyhow::anyhow!("HTTP download transient failure: {code}"));
                    sleep_or_cancel(BASE_RETRY_BACKOFF_MS << attempt, cancel_rx.clone()).await?;
                    continue;
                }
                return Ok(resp);
            }
            Err(e) => {
                last_err = Some(e);
                if attempt + 1 < attempts {
                    sleep_or_cancel(BASE_RETRY_BACKOFF_MS << attempt, cancel_rx.clone()).await?;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Download request failed after retries")))
}

pub fn parse_hls_segments(playlist_url: &str, body: &str) -> Result<Vec<String>> {
    let base = Url::parse(playlist_url)?;
    let mut segments = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let resolved = base.join(trimmed)?.to_string();
        segments.push(resolved);
    }
    Ok(segments)
}

/// Downloads a file to `<dest>.part` using HTTP byte-range resume if a partial file exists,
/// enforcing HTTPS + SSRF redirect protection + `MAX_MEDIA_BYTES` streaming ceiling,
/// then atomically renames `<dest>.part` -> `<dest>`.
pub async fn download_file_resumable(url: &str, dest: &Path) -> Result<u64> {
    let (_tx, rx) = tokio::sync::watch::channel(false);
    download_file_resumable_impl(url, dest, true, rx, |_, _| {}).await
}

pub async fn download_file_resumable_with_progress<F>(
    url: &str,
    dest: &Path,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
    on_progress: F,
) -> Result<u64>
where
    F: FnMut(u64, u64),
{
    #[cfg(feature = "test-local-fixtures")]
    let enforce_ssrf = !crate::test_hooks::local_allowed();
    #[cfg(not(feature = "test-local-fixtures"))]
    let enforce_ssrf = true;
    download_file_resumable_impl(url, dest, enforce_ssrf, cancel_rx, on_progress).await
}

#[cfg(test)]
pub(crate) async fn download_file_resumable_for_test(url: &str, dest: &Path) -> Result<u64> {
    let (_tx, rx) = tokio::sync::watch::channel(false);
    download_file_resumable_impl(url, dest, false, rx, |_, _| {}).await
}

async fn download_file_resumable_impl<F>(
    url: &str,
    dest: &Path,
    enforce_ssrf: bool,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
    mut on_progress: F,
) -> Result<u64>
where
    F: FnMut(u64, u64),
{
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = dest.with_extension("part");
    let existing = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let range_hdr = (existing > 0).then(|| format!("bytes={existing}-"));

    let mut resp = if enforce_ssrf {
        let client = build_ssrf_safe_client(60)?;
        send_get_with_retry(
            &client,
            url,
            range_hdr.as_deref(),
            true,
            &cancel_rx,
            DEFAULT_RETRY_ATTEMPTS,
        )
        .await?
    } else {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        send_get_with_retry(
            &client,
            url,
            range_hdr.as_deref(),
            false,
            &cancel_rx,
            DEFAULT_RETRY_ATTEMPTS,
        )
        .await?
    };

    let status = resp.status();
    if !status.is_success() && status.as_u16() != 206 {
        anyhow::bail!("HTTP download failed: {status}");
    }

    let append = existing > 0 && status.as_u16() == 206;
    let mut written = if append { existing } else { 0 };
    if let Some(cl) = resp.content_length() {
        if written.saturating_add(cl) > MAX_MEDIA_BYTES {
            anyhow::bail!("Download exceeds maximum size ({MAX_MEDIA_BYTES} bytes)");
        }
    }

    let mut file = if append {
        tokio::fs::OpenOptions::new()
            .append(true)
            .open(&part)
            .await?
    } else {
        tokio::fs::File::create(&part).await?
    };

    let total_expected = resp
        .content_length()
        .map(|cl| {
            if append {
                existing.saturating_add(cl)
            } else {
                cl
            }
        })
        .unwrap_or(0);

    while let Some(chunk) = resp.chunk().await? {
        if *cancel_rx.borrow() {
            file.flush().await?;
            anyhow::bail!("Download cancelled");
        }
        written = written.saturating_add(chunk.len() as u64);
        if written > MAX_MEDIA_BYTES {
            let _ = std::fs::remove_file(&part);
            anyhow::bail!("Download exceeds maximum size ({MAX_MEDIA_BYTES} bytes)");
        }
        file.write_all(&chunk).await?;
        on_progress(written, total_expected);
    }
    file.flush().await?;
    drop(file);

    let final_size = std::fs::metadata(&part)?.len();
    std::fs::rename(&part, dest).context("atomic rename of completed download")?;
    Ok(final_size)
}

/// Downloads an HLS VOD playlist sequentially by segment into `<dest>.part` and renames atomically,
/// enforcing SSRF checks (including DNS resolution and redirect targets) on the playlist and every segment.
pub async fn download_hls_vod(playlist_url: &str, dest: &Path) -> Result<(usize, u64)> {
    let (_tx, rx) = tokio::sync::watch::channel(false);
    download_hls_vod_impl(playlist_url, dest, true, rx, |_, _, _| {}).await
}

pub async fn download_hls_vod_with_progress<F>(
    playlist_url: &str,
    dest: &Path,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
    on_progress: F,
) -> Result<(usize, u64)>
where
    F: FnMut(u64, u32, u32),
{
    #[cfg(feature = "test-local-fixtures")]
    let enforce_ssrf = !crate::test_hooks::local_allowed();
    #[cfg(not(feature = "test-local-fixtures"))]
    let enforce_ssrf = true;
    download_hls_vod_impl(playlist_url, dest, enforce_ssrf, cancel_rx, on_progress).await
}

#[cfg(test)]
pub(crate) async fn download_hls_vod_for_test(
    playlist_url: &str,
    dest: &Path,
) -> Result<(usize, u64)> {
    let (_tx, rx) = tokio::sync::watch::channel(false);
    download_hls_vod_impl(playlist_url, dest, false, rx, |_, _, _| {}).await
}

async fn download_hls_vod_impl<F>(
    playlist_url: &str,
    dest: &Path,
    enforce_ssrf: bool,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
    mut on_progress: F,
) -> Result<(usize, u64)>
where
    F: FnMut(u64, u32, u32),
{
    let client = if enforce_ssrf {
        build_ssrf_safe_client(60)?
    } else {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()?
    };

    let playlist_resp = send_get_with_retry(
        &client,
        playlist_url,
        None,
        enforce_ssrf,
        &cancel_rx,
        DEFAULT_RETRY_ATTEMPTS,
    )
    .await?
    .error_for_status()?;
    let playlist_bytes = read_response_bytes_bounded(playlist_resp, MAX_PLAYLIST_BYTES).await?;
    let playlist_body = String::from_utf8(playlist_bytes).context("HLS playlist is not UTF-8")?;

    let segments = parse_hls_segments(playlist_url, &playlist_body)?;
    if segments.is_empty() {
        anyhow::bail!("No media segments found in HLS playlist");
    }

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = dest.with_extension("part");
    let mut file = tokio::fs::File::create(&part).await?;
    let mut total_bytes = 0u64;

    let seg_total = segments.len() as u32;
    for (idx, seg_url) in segments.iter().enumerate() {
        if *cancel_rx.borrow() {
            file.flush().await?;
            anyhow::bail!("Download cancelled");
        }
        let mut seg_resp = send_get_with_retry(
            &client,
            seg_url,
            None,
            enforce_ssrf,
            &cancel_rx,
            DEFAULT_RETRY_ATTEMPTS,
        )
        .await?
        .error_for_status()?;
        while let Some(chunk) = seg_resp.chunk().await? {
            if *cancel_rx.borrow() {
                file.flush().await?;
                anyhow::bail!("Download cancelled");
            }
            total_bytes = total_bytes.saturating_add(chunk.len() as u64);
            if total_bytes > MAX_MEDIA_BYTES {
                let _ = std::fs::remove_file(&part);
                anyhow::bail!("HLS download exceeds maximum size ({MAX_MEDIA_BYTES} bytes)");
            }
            file.write_all(&chunk).await?;
        }
        on_progress(total_bytes, (idx + 1) as u32, seg_total);
    }
    file.flush().await?;
    drop(file);
    std::fs::rename(&part, dest)?;
    Ok((segments.len(), total_bytes))
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn resumable_download_retries_transient_503_and_succeeds() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);

        let srv = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                let n = hits_srv.fetch_add(1, Ordering::SeqCst);
                let resp = if n < 2 {
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nzenkai-media"
                        .to_string()
                };
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });

        let dest = std::env::temp_dir().join(format!("zenkai_retry_dl_{}.mp4", std::process::id()));
        let _ = std::fs::remove_file(&dest);
        let url = format!("http://{addr}/ep1.mp4");
        let bytes = download_file_resumable_for_test(&url, &dest).await.unwrap();
        assert_eq!(bytes, 12);
        assert_eq!(std::fs::read(&dest).unwrap(), b"zenkai-media");
        assert_eq!(hits.load(Ordering::SeqCst), 3);

        srv.abort();
        let _ = std::fs::remove_file(&dest);
    }

    #[tokio::test]
    async fn cancelled_download_aborts_immediately() {
        let (tx, rx) = tokio::sync::watch::channel(true);
        drop(tx);
        let client = reqwest::Client::new();
        let err = send_get_with_retry(&client, "http://127.0.0.1:9/x", None, false, &rx, 3)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cancelled"));
    }
}
