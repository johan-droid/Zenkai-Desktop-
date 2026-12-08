use anyhow::{Context, Result};
use reqwest::header::RANGE;
use std::path::Path;
use tokio::io::AsyncWriteExt;
use url::Url;
use zenkai_core::{
    build_ssrf_safe_client, read_response_bytes_bounded, send_ssrf_safe_get, MAX_MEDIA_BYTES,
};

const MAX_PLAYLIST_BYTES: usize = 8 * 1024 * 1024;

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
        send_ssrf_safe_get(&client, url, range_hdr.as_deref()).await?
    } else {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        let mut req = client.get(url);
        if let Some(ref r) = range_hdr {
            req = req.header(RANGE, r);
        }
        req.send().await?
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

    let playlist_resp = if enforce_ssrf {
        send_ssrf_safe_get(&client, playlist_url, None)
            .await?
            .error_for_status()?
    } else {
        client.get(playlist_url).send().await?.error_for_status()?
    };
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
        let mut seg_resp = if enforce_ssrf {
            send_ssrf_safe_get(&client, seg_url, None)
                .await?
                .error_for_status()?
        } else {
            client.get(seg_url).send().await?.error_for_status()?
        };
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
