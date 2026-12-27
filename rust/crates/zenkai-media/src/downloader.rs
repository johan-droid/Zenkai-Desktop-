use anyhow::{Context, Result};
use reqwest::header::{ETAG, IF_RANGE, LAST_MODIFIED, RANGE};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
use url::Url;
use zenkai_core::{
    build_ssrf_safe_client, read_response_bytes_bounded, send_ssrf_safe_get_with_headers,
    MAX_MEDIA_BYTES,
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
    if_range_header: Option<&str>,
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
            send_ssrf_safe_get_with_headers(client, url, range_header, if_range_header)
                .await
                .map_err(anyhow::Error::from)
        } else {
            let mut req = client.get(url);
            if let Some(r) = range_header {
                req = req.header(RANGE, r);
            }
            if let Some(ir) = if_range_header {
                req = req.header(IF_RANGE, ir);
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
                // Never retry SSRF/security policy denials.
                if e.downcast_ref::<zenkai_core::SecurityError>().is_some() {
                    return Err(e);
                }
                last_err = Some(e);
                if attempt + 1 < attempts {
                    sleep_or_cancel(BASE_RETRY_BACKOFF_MS << attempt, cancel_rx.clone()).await?;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Download request failed after retries")))
}

fn reject_symlink_path(path: &Path, label: &str) -> Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            anyhow::bail!("Refusing symlink {label} path: {}", path.display());
        }
    }
    Ok(())
}

/// Returns a collision-free partial download path by appending `.part` to the full
/// destination filename (e.g., `ep1.mp4` -> `ep1.mp4.part`, `ep1.mkv` -> `ep1.mkv.part`).
pub fn partial_download_path(dest: &Path) -> PathBuf {
    let mut os = dest.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

/// Returns the metadata sidecar path (`<dest>.part.meta`) storing remote resource identity
/// (`url`, `etag`, `last-modified`) for safe HTTP byte-range resume.
pub fn partial_meta_path(dest: &Path) -> PathBuf {
    let mut os = dest.as_os_str().to_os_string();
    os.push(".part.meta");
    PathBuf::from(os)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PartialMeta {
    url: String,
    etag: Option<String>,
    last_modified: Option<String>,
}

impl PartialMeta {
    fn sanitize_field(v: &str) -> String {
        v.replace(['\r', '\n'], "").trim().to_string()
    }

    fn validator(&self) -> Option<&str> {
        self.etag
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.last_modified.as_deref().filter(|s| !s.is_empty()))
    }

    fn load(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut meta = Self::default();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("url=") {
                meta.url = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("etag=") {
                let s = v.trim();
                if !s.is_empty() {
                    meta.etag = Some(s.to_string());
                }
            } else if let Some(v) = line.strip_prefix("last-modified=") {
                let s = v.trim();
                if !s.is_empty() {
                    meta.last_modified = Some(s.to_string());
                }
            }
        }
        (!meta.url.is_empty()).then_some(meta)
    }

    fn save(&self, path: &Path) -> Result<()> {
        let mut out = format!("url={}\n", Self::sanitize_field(&self.url));
        if let Some(ref e) = self.etag {
            out.push_str(&format!("etag={}\n", Self::sanitize_field(e)));
        }
        if let Some(ref lm) = self.last_modified {
            out.push_str(&format!("last-modified={}\n", Self::sanitize_field(lm)));
        }
        std::fs::write(path, out)
            .with_context(|| format!("writing partial download metadata to {}", path.display()))
    }
}

/// Parses the starting byte offset from an HTTP `Content-Range` header (`bytes START-END/TOTAL`).
pub fn parse_content_range_start(header: &str) -> Option<u64> {
    let trimmed = header.trim();
    let rest = trimmed
        .strip_prefix("bytes ")
        .or_else(|| trimmed.strip_prefix("BYTES "))?;
    let (range_part, _total) = rest.split_once('/')?;
    let (start_str, _end) = range_part.split_once('-')?;
    start_str.trim().parse::<u64>().ok()
}

pub fn parse_hls_segments(playlist_url: &str, body: &str) -> Result<Vec<String>> {
    let base = Url::parse(playlist_url)?;
    let mut segments = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("#EXT-X-STREAM-INF") {
            anyhow::bail!(
                "HLS master playlists are not supported directly; pass a media playlist URL"
            );
        }
        if trimmed.starts_with("#EXT-X-KEY") && !trimmed.contains("METHOD=NONE") {
            anyhow::bail!("Encrypted HLS playlists (#EXT-X-KEY) are not supported");
        }
        if trimmed.starts_with("#EXT-X-MAP") {
            anyhow::bail!("Fragmented MP4 HLS playlists (#EXT-X-MAP) are not supported");
        }
        if trimmed.starts_with('#') {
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
    let part = partial_download_path(dest);
    let meta_path = partial_meta_path(dest);
    reject_symlink_path(dest, "destination")?;
    reject_symlink_path(&part, "partial")?;
    reject_symlink_path(&meta_path, "metadata")?;
    let stored_meta = PartialMeta::load(&meta_path);
    let existing_raw = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    // Only attempt byte-range resume when we have verified resource identity (same URL +
    // ETag or Last-Modified validator) so a changed remote file can never be silently appended.
    let (existing, if_range_hdr, expected_etag, expected_last_mod) = match stored_meta {
        Some(ref meta) if existing_raw > 0 && meta.url == url => {
            if let Some(validator) = meta.validator() {
                (
                    existing_raw,
                    Some(validator.to_string()),
                    meta.etag.clone(),
                    meta.last_modified.clone(),
                )
            } else {
                (0, None, None, None)
            }
        }
        _ => (0, None, None, None),
    };
    let range_hdr = (existing > 0).then(|| format!("bytes={existing}-"));

    let mut resp = if enforce_ssrf {
        let client = build_ssrf_safe_client(60)?;
        send_get_with_retry(
            &client,
            url,
            range_hdr.as_deref(),
            if_range_hdr.as_deref(),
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
            if_range_hdr.as_deref(),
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

    let resp_etag = resp
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(PartialMeta::sanitize_field)
        .filter(|s| !s.is_empty());
    let resp_last_mod = resp
        .headers()
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(PartialMeta::sanitize_field)
        .filter(|s| !s.is_empty());

    let append = if existing > 0 && status.as_u16() == 206 {
        if let Some(ref exp) = expected_etag {
            match resp_etag.as_deref() {
                Some(got) if got == exp => {}
                Some(got) => {
                    anyhow::bail!("Remote ETag changed on 206 resume (expected {exp}, got {got})");
                }
                None => {
                    anyhow::bail!(
                        "Remote response omitted ETag on 206 resume; refusing unverified append"
                    );
                }
            }
        } else if let Some(ref exp) = expected_last_mod {
            match resp_last_mod.as_deref() {
                Some(got) if got == exp => {}
                Some(got) => {
                    anyhow::bail!(
                        "Remote Last-Modified changed on 206 resume (expected {exp}, got {got})"
                    );
                }
                None => {
                    anyhow::bail!(
                        "Remote response omitted Last-Modified on 206 resume; refusing unverified append"
                    );
                }
            }
        }
        let cr = resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| anyhow::anyhow!("Server returned 206 without Content-Range header"))?;
        let start = parse_content_range_start(cr)
            .ok_or_else(|| anyhow::anyhow!("Malformed Content-Range header: {cr}"))?;
        if start != existing {
            anyhow::bail!(
                "Content-Range offset mismatch: requested byte {existing}, server returned {start}"
            );
        }
        true
    } else {
        false
    };
    if !append {
        let new_meta = PartialMeta {
            url: url.to_string(),
            etag: resp_etag.clone(),
            last_modified: resp_last_mod.clone(),
        };
        new_meta.save(&meta_path)?;
    }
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
            let _ = std::fs::remove_file(&meta_path);
            anyhow::bail!("Download exceeds maximum size ({MAX_MEDIA_BYTES} bytes)");
        }
        file.write_all(&chunk).await?;
        on_progress(written, total_expected);
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);

    let final_size = std::fs::metadata(&part)?.len();
    std::fs::rename(&part, dest).context("atomic rename of completed download")?;
    let _ = std::fs::remove_file(&meta_path);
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
    let part = partial_download_path(dest);
    reject_symlink_path(dest, "destination")?;
    reject_symlink_path(&part, "partial")?;
    let part = partial_download_path(dest);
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
    file.sync_all().await?;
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
        let err = send_get_with_retry(&client, "http://127.0.0.1:9/x", None, None, false, &rx, 3)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cancelled"));
    }

    #[test]
    fn content_range_and_hls_playlist_guards_work() {
        assert_eq!(parse_content_range_start("bytes 100-199/500"), Some(100));
        assert_eq!(parse_content_range_start("bytes 0-9/*"), Some(0));
        assert_eq!(parse_content_range_start("bytes */500"), None);
        assert_eq!(parse_content_range_start("invalid"), None);

        // Master, encrypted, and fMP4 playlists rejected explicitly
        assert!(parse_hls_segments(
            "https://cdn.example/master.m3u8",
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1280000\n720p.m3u8\n",
        )
        .is_err());
        assert!(parse_hls_segments(
            "https://cdn.example/enc.m3u8",
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.bin\"\nseg0.ts\n",
        )
        .is_err());
        assert!(parse_hls_segments(
            "https://cdn.example/fmp4.m3u8",
            "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\nseg0.m4s\n",
        )
        .is_err());
        // Unencrypted media playlist still succeeds
        let segs = parse_hls_segments(
            "https://cdn.example/vod/index.m3u8",
            "#EXTM3U\n#EXT-X-KEY:METHOD=NONE\n#EXTINF:6.0,\nseg0.ts\n",
        )
        .unwrap();
        assert_eq!(segs, vec!["https://cdn.example/vod/seg0.ts"]);
    }

    #[tokio::test]
    async fn download_rejects_mismatched_206_content_range() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/v.mp4");
        let srv = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let resp = "HTTP/1.1 206 Partial Content\r\nETag: \"v1\"\r\nContent-Range: bytes 0-9/20\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789";
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        let dest =
            std::env::temp_dir().join(format!("zenkai_bad_range_{}.mp4", std::process::id()));
        let part = partial_download_path(&dest);
        let meta = partial_meta_path(&dest);
        let _ = std::fs::remove_file(&dest);
        std::fs::write(&part, b"12345").unwrap();
        PartialMeta {
            url: url.clone(),
            etag: Some("\"v1\"".into()),
            last_modified: None,
        }
        .save(&meta)
        .unwrap();
        let err = download_file_resumable_for_test(&url, &dest)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("offset mismatch"));
        assert_eq!(std::fs::read(&part).unwrap(), b"12345");
        srv.abort();
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_file(&meta);
    }

    #[test]
    fn partial_download_paths_do_not_collide_across_extensions() {
        let mp4 = partial_download_path(Path::new("/tmp/ep1.mp4"));
        let mkv = partial_download_path(Path::new("/tmp/ep1.mkv"));
        let bare = partial_download_path(Path::new("/tmp/ep1"));
        assert_ne!(mp4, mkv);
        assert_ne!(mp4, bare);
        assert_eq!(mp4, Path::new("/tmp/ep1.mp4.part"));
        assert_eq!(mkv, Path::new("/tmp/ep1.mkv.part"));
        assert_eq!(bare, Path::new("/tmp/ep1.part"));
        assert_eq!(
            partial_meta_path(Path::new("/tmp/ep1.mp4")),
            Path::new("/tmp/ep1.mp4.part.meta")
        );
    }

    #[tokio::test]
    async fn download_resume_validates_etag_and_if_range_and_unverified_parts() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url_etag_206 = format!("http://{addr}/etag206.mp4");
        let url_etag_200 = format!("http://{addr}/etag200.mp4");
        let url_no_meta = format!("http://{addr}/nometa.mp4");
        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("GET /etag206.mp4 ") {
                    "HTTP/1.1 206 Partial Content\r\nETag: \"v2\"\r\nContent-Range: bytes 5-9/10\r\nContent-Length: 5\r\nConnection: close\r\n\r\n56789"
                } else if req.starts_with("GET /etag200.mp4 ") {
                    assert!(req.contains("If-Range: \"v1\"") || req.contains("if-range: \"v1\""));
                    "HTTP/1.1 200 OK\r\nETag: \"v2\"\r\nContent-Length: 10\r\nConnection: close\r\n\r\nABCDEFGHIJ"
                } else if req.starts_with("GET /nometa.mp4 ") {
                    assert!(
                        !req.to_ascii_lowercase().contains("range: bytes="),
                        "unverified .part without metadata must not send blind Range resume"
                    );
                    "HTTP/1.1 200 OK\r\nETag: \"fresh\"\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789"
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let dir = std::env::temp_dir().join(format!("zenkai_etag_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Changed ETag on 206 fails closed and does NOT append to existing .part.
        let d1 = dir.join("etag206.mp4");
        std::fs::write(partial_download_path(&d1), b"01234").unwrap();
        PartialMeta {
            url: url_etag_206.clone(),
            etag: Some("\"v1\"".into()),
            last_modified: None,
        }
        .save(&partial_meta_path(&d1))
        .unwrap();
        let err = download_file_resumable_for_test(&url_etag_206, &d1)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("ETag changed"));
        assert_eq!(std::fs::read(partial_download_path(&d1)).unwrap(), b"01234");
        assert!(!d1.exists());

        // 2. Changed ETag triggering RFC 9110 200 OK replaces .part cleanly and clears .part.meta.
        let d2 = dir.join("etag200.mp4");
        std::fs::write(partial_download_path(&d2), b"01234").unwrap();
        PartialMeta {
            url: url_etag_200.clone(),
            etag: Some("\"v1\"".into()),
            last_modified: None,
        }
        .save(&partial_meta_path(&d2))
        .unwrap();
        let size = download_file_resumable_for_test(&url_etag_200, &d2)
            .await
            .unwrap();
        assert_eq!(size, 10);
        assert_eq!(std::fs::read(&d2).unwrap(), b"ABCDEFGHIJ");
        assert!(!partial_meta_path(&d2).exists());

        // 3. Existing .part without .part.meta restarts cleanly from byte 0.
        let d3 = dir.join("nometa.mp4");
        std::fs::write(partial_download_path(&d3), b"stale").unwrap();
        let size3 = download_file_resumable_for_test(&url_no_meta, &d3)
            .await
            .unwrap();
        assert_eq!(size3, 10);
        assert_eq!(std::fs::read(&d3).unwrap(), b"0123456789");

        srv.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_resume_fails_closed_on_missing_validators_and_meta_write_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url_missing_etag = format!("http://{addr}/noetag.mp4");
        let url_missing_lm = format!("http://{addr}/nolm.mp4");
        let url_meta_fail = format!("http://{addr}/metafail.mp4");
        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let resp = if req.starts_with("GET /noetag.mp4 ")
                    || req.starts_with("GET /nolm.mp4 ")
                {
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 5-9/10\r\nContent-Length: 5\r\nConnection: close\r\n\r\n56789"
                } else if req.starts_with("GET /metafail.mp4 ") {
                    "HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nContent-Length: 5\r\nConnection: close\r\n\r\n01234"
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let dir = std::env::temp_dir().join(format!("zenkai_failclosed_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Stored ETag + 206 omitting ETag must fail closed without appending.
        let d1 = dir.join("noetag.mp4");
        std::fs::write(partial_download_path(&d1), b"01234").unwrap();
        PartialMeta {
            url: url_missing_etag.clone(),
            etag: Some("\"v1\"".into()),
            last_modified: None,
        }
        .save(&partial_meta_path(&d1))
        .unwrap();
        let err1 = download_file_resumable_for_test(&url_missing_etag, &d1)
            .await
            .unwrap_err();
        assert!(err1.to_string().contains("omitted ETag"));
        assert_eq!(std::fs::read(partial_download_path(&d1)).unwrap(), b"01234");
        assert!(!d1.exists());

        // 2. Stored Last-Modified + 206 omitting Last-Modified must fail closed without appending.
        let d2 = dir.join("nolm.mp4");
        std::fs::write(partial_download_path(&d2), b"01234").unwrap();
        PartialMeta {
            url: url_missing_lm.clone(),
            etag: None,
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".into()),
        }
        .save(&partial_meta_path(&d2))
        .unwrap();
        let err2 = download_file_resumable_for_test(&url_missing_lm, &d2)
            .await
            .unwrap_err();
        assert!(err2.to_string().contains("omitted Last-Modified"));
        assert_eq!(std::fs::read(partial_download_path(&d2)).unwrap(), b"01234");
        assert!(!d2.exists());

        // 3. Metadata save failure (directory occupying .part.meta) must propagate as an error.
        let d3 = dir.join("metafail.mp4");
        std::fs::create_dir_all(partial_meta_path(&d3)).unwrap();
        let err3 = download_file_resumable_for_test(&url_meta_fail, &d3)
            .await
            .unwrap_err();
        assert!(err3.to_string().contains("metadata"));
        assert!(!d3.exists());

        srv.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
