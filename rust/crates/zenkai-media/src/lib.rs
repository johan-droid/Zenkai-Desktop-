pub mod downloader;
pub mod mpv;
pub mod subtitles;

/// Acceptance-test-only local fixture bypass. Compiled solely with the
/// default-off `test-local-fixtures` feature; release builds always enforce SSRF.
#[cfg(feature = "test-local-fixtures")]
pub mod test_hooks {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ALLOW_LOCAL: AtomicBool = AtomicBool::new(false);

    pub fn allow_local(allowed: bool) {
        ALLOW_LOCAL.store(allowed, Ordering::SeqCst);
    }

    pub(crate) fn local_allowed() -> bool {
        ALLOW_LOCAL.load(Ordering::SeqCst)
    }
}

use anyhow::Result;
use serde::{Deserialize, Serialize};
use zenkai_core::validate_external_url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackState {
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub id: i64,
    pub kind: String,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    pub external: bool,
}

impl TrackInfo {
    /// Human-readable UI label encoding the runtime track ID plus available metadata.
    pub fn display_label(&self) -> String {
        let mut parts = vec![format!("#{}", self.id)];
        if let Some(title) = self.title.as_deref().filter(|s| !s.is_empty()) {
            parts.push(title.to_string());
        }
        if let Some(lang) = self.lang.as_deref().filter(|s| !s.is_empty()) {
            parts.push(lang.to_string());
        }
        if let Some(codec) = self.codec.as_deref().filter(|s| !s.is_empty()) {
            parts.push(codec.to_string());
        }
        if self.external {
            parts.push("ext".to_string());
        }
        if parts.len() == 1 {
            parts.push("und".to_string());
        }
        parts.join(" · ")
    }

    pub fn parse_id_from_label(label: &str) -> Option<i64> {
        let trimmed = label.trim().strip_prefix('#')?;
        trimmed
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|s| s.parse::<i64>().ok())
    }
}

pub trait MediaEngine: Send {
    fn load(&mut self, url: &str) -> Result<()>;
    fn play(&mut self) -> Result<()>;
    fn pause(&mut self) -> Result<()>;
    fn seek_seconds(&mut self, pos: f64) -> Result<()>;
    fn set_volume(&mut self, vol: u8) -> Result<()>;
    fn set_audio_track(&mut self, id: i64) -> Result<()>;
    fn set_subtitle_track(&mut self, id: Option<i64>) -> Result<()>;
    fn state(&self) -> &PlaybackState;
}

/// Returns `true` for Windows extended-length *local disk* paths of the exact form
/// `\\?\<Drive>:\...` (e.g. `\\?\C:\Users\me\video.mp4`).
/// Strictly rejects `\\?\UNC\...`, `\\.\...`, `\\?\PIPE\...`, `\\?\Volume{...}`,
/// and ordinary `\\server\share\...` UNC network paths.
pub(crate) fn is_windows_extended_local_disk_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 7
        && bytes[0] == b'\\'
        && bytes[1] == b'\\'
        && bytes[2] == b'?'
        && bytes[3] == b'\\'
        && bytes[4].is_ascii_alphabetic()
        && bytes[5] == b':'
        && bytes[6] == b'\\'
}

/// Returns `true` for standard Windows drive-letter absolute paths (`C:\...` or `C:/...`).
pub(crate) fn is_windows_drive_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Returns `true` for UNC, extended-UNC (`\\?\UNC\...`), device namespace (`\\.\...`),
/// or any non-disk `\\...` / `//...` network share path.
pub(crate) fn is_unc_or_network_path(raw: &str) -> bool {
    if raw.starts_with("//") {
        return true;
    }
    if raw.starts_with("\\\\") {
        return !is_windows_extended_local_disk_path(raw);
    }
    false
}

fn has_parent_traversal_segment(raw: &str) -> bool {
    raw.split(['/', '\\']).any(|seg| seg == "..")
}

fn validate_local_media_path(raw: &str) -> Result<()> {
    if raw.is_empty() || raw.chars().any(char::is_control) {
        anyhow::bail!("invalid local media path");
    }
    // Reject UNC, extended UNC (\\?\UNC\...), device paths (\\.\...), and network shares
    // while allowing Windows extended-length *local disk* paths (\\?\C:\...).
    if is_unc_or_network_path(raw) {
        anyhow::bail!("UNC/network media paths are not allowed");
    }
    let path_str = if raw.starts_with("file://") {
        let lower_raw = raw.to_ascii_lowercase();
        if raw.contains("/../")
            || raw.ends_with("/..")
            || raw.contains("\\..\\")
            || lower_raw.contains("%2e%2e")
        {
            anyhow::bail!("parent traversal ('..') is not allowed in file:// media URLs");
        }
        let parsed = url::Url::parse(raw)
            .map_err(|e| anyhow::anyhow!("malformed file:// media URL: {e}"))?;
        if let Some(host) = parsed.host_str() {
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                anyhow::bail!("remote file:// host is not allowed: {host}");
            }
        }
        let path = parsed
            .to_file_path()
            .map_err(|_| anyhow::anyhow!("invalid file:// media path"))?;
        let s = path.to_string_lossy().into_owned();
        if is_unc_or_network_path(&s) || s.chars().any(char::is_control) {
            anyhow::bail!("UNC/network or control-char file:// path is not allowed");
        }
        s
    } else {
        raw.to_string()
    };
    if is_windows_extended_local_disk_path(&path_str) && !cfg!(windows) {
        anyhow::bail!("Windows extended-length local disk paths are not valid on this platform");
    }
    let p = std::path::Path::new(&path_str);
    if !p.is_absolute() {
        anyhow::bail!("local media path must be absolute");
    }
    // Check raw segments explicitly because Windows does not normalize `..` in verbatim `\\?\` paths.
    if has_parent_traversal_segment(&path_str)
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        anyhow::bail!("parent traversal ('..') is not allowed in local media paths");
    }
    Ok(())
}

/// Validates HTTP/HTTPS Referer header values strictly.
/// Local filesystem paths, `file://` URLs, UNC paths, and private hosts are always rejected.
pub fn validate_http_referer(raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        anyhow::bail!("invalid HTTP Referer");
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || trimmed.starts_with("file:") {
        anyhow::bail!("local filesystem paths are not valid HTTP Referer values");
    }
    let parsed = validate_external_url(trimmed)?;
    if parsed.scheme() != "https" {
        anyhow::bail!("HTTP Referer must use https:// scheme");
    }
    Ok(())
}

/// Validates stream URLs or explicit local media paths before passing to libmpv/FFmpeg C-FFI.
/// Remote streams must satisfy `validate_external_url`; local files must be absolute,
/// non-UNC, control-char-free paths without `..` traversal components. On Windows,
/// extended-length local disk paths (`\\?\C:\...`) produced by `canonicalize()` are accepted,
/// while `\\?\UNC\...` and `\\server\share\...` remain rejected.
pub fn validate_media_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        anyhow::bail!("invalid media URL or path");
    }
    // Reject UNC, extended UNC (\\?\UNC\...), device paths (\\.\...), and network shares.
    if is_unc_or_network_path(trimmed) {
        anyhow::bail!("UNC/network media paths are not allowed");
    }
    if trimmed.starts_with('/') || trimmed.starts_with("file://") {
        return validate_local_media_path(trimmed);
    }
    if is_windows_extended_local_disk_path(trimmed) || is_windows_drive_path(trimmed) {
        if cfg!(windows) {
            return validate_local_media_path(trimmed);
        }
        anyhow::bail!("Windows drive-letter media paths are not valid on this platform");
    }
    validate_external_url(trimmed)?;
    Ok(())
}

/// Probe-backed status for host libmpv availability (shared library or dev headers).
pub fn libmpv_available() -> bool {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &["mpv-2.dll", "libmpv-2.dll"]
    } else if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else {
        &["libmpv.so.2", "libmpv.so"]
    };
    candidates
        .iter()
        .any(|name| unsafe { libloading::Library::new(name).is_ok() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use downloader::{
        download_file_resumable, download_file_resumable_for_test, download_hls_vod,
        download_hls_vod_for_test,
    };
    use mpv::MpvEngine;
    use subtitles::{parse_ass_dialogues, parse_srt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn rejects_ssrf_media_urls() {
        assert!(validate_media_url("https://127.0.0.1/stream.m3u8").is_err());
        assert!(validate_media_url("javascript:alert(1)").is_err());
        assert!(validate_media_url("https://example.com/stream.m3u8").is_ok());

        // Cross-platform Windows extended-length disk vs UNC classification checks.
        assert!(is_windows_extended_local_disk_path(
            r"\\?\C:\Users\me\video.mp4"
        ));
        assert!(is_windows_extended_local_disk_path(r"\\?\d:\media\ep1.mkv"));
        assert!(!is_windows_extended_local_disk_path(
            r"\\?\UNC\server\share\video.mp4"
        ));
        assert!(!is_windows_extended_local_disk_path(
            r"\\?\unc\server\share\video.mp4"
        ));
        assert!(!is_windows_extended_local_disk_path(
            r"\\server\share\video.mp4"
        ));
        assert!(!is_windows_extended_local_disk_path(r"\\.\PhysicalDrive0"));
        assert!(!is_windows_extended_local_disk_path(r"\\?\PIPE\zenkai"));
        assert!(is_unc_or_network_path(r"\\server\share\video.mp4"));
        assert!(is_unc_or_network_path("//server/share/video.mp4"));
        assert!(is_unc_or_network_path(r"\\?\UNC\server\share\video.mp4"));
        assert!(is_unc_or_network_path(r"\\?\unc\server\share\video.mp4"));
        assert!(is_unc_or_network_path(r"\\.\PhysicalDrive0"));
        assert!(!is_unc_or_network_path(r"\\?\C:\Users\me\video.mp4"));

        // Shared rejection cases on every OS.
        assert!(validate_media_url(r"\\server\share\video.mp4").is_err());
        assert!(validate_media_url("//server/share/video.mp4").is_err());
        assert!(validate_media_url(r"\\?\UNC\server\share\video.mp4").is_err());
        assert!(validate_media_url(r"\\?\unc\server\share\video.mp4").is_err());
        assert!(validate_media_url(r"\\.\PhysicalDrive0").is_err());
        assert!(validate_media_url("file://evil.example/share/a.mp4").is_err());
        assert!(validate_media_url("file:///tmp/../etc/passwd").is_err());
        assert!(validate_media_url("file://[malformed").is_err());
        assert!(validate_media_url("relative/video.mp4").is_err());

        // Platform-specific local disk path validation.
        #[cfg(unix)]
        {
            assert!(validate_media_url("/tmp/sample.mp4").is_ok());
            assert!(validate_media_url("file:///tmp/sample.mp4").is_ok());
            assert!(validate_media_url("file://localhost/tmp/sample.mp4").is_ok());
            assert!(validate_media_url("/tmp/../etc/passwd").is_err());
            assert!(validate_media_url("/tmp/bad\0name.mp4").is_err());
            assert!(validate_media_url(r"C:\Videos\sample.mp4").is_err());
            assert!(validate_media_url(r"\\?\C:\Videos\sample.mp4").is_err());
        }
        #[cfg(windows)]
        {
            assert!(validate_media_url(r"C:\Videos\sample.mp4").is_ok());
            assert!(validate_media_url(r"\\?\C:\Videos\sample.mp4").is_ok());
            assert!(validate_media_url("file:///C:/Videos/sample.mp4").is_ok());
            assert!(validate_media_url("file://localhost/C:/Videos/sample.mp4").is_ok());
            assert!(validate_media_url(r"\\?\C:\Videos\..\secret.mp4").is_err());
            assert!(validate_media_url(r"C:\Videos\bad" "\0" r"name.mp4").is_err());
            assert!(validate_media_url("/tmp/sample.mp4").is_err());
        }

        // HTTP Referer policy: never accepts local paths, file://, UNC, http://, or private hosts.
        assert!(validate_http_referer("https://addon.example.com/").is_ok());
        assert!(validate_http_referer("/tmp/sample.mp4").is_err());
        assert!(validate_http_referer("file:///tmp/sample.mp4").is_err());
        assert!(validate_http_referer(r"\\server\share").is_err());
        assert!(validate_http_referer(r"\\?\C:\Videos\sample.mp4").is_err());
        assert!(validate_http_referer("http://addon.example.com/").is_err());
        assert!(validate_http_referer("https://127.0.0.1/").is_err());
        assert!(validate_http_referer("https://example.com/\r\nX-Injected: 1").is_err());
    }

    #[test]
    fn parses_and_sanitizes_srt_and_ass_subtitles() {
        let srt =
            "1\n00:00:01,500 --> 00:00:03,000\n<b>Hello</b> <script>alert(1)</script>World\n\n";
        let cues = parse_srt(srt);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].start_ms, 1500);
        assert_eq!(cues[0].end_ms, 3000);
        assert!(!cues[0].text.contains('<'));

        let ass = "Dialogue: 0,0:00:02.50,0:00:05.00,Default,,0,0,0,,{\\pos(10,20)}Line 1\\NLine 2";
        let acues = parse_ass_dialogues(ass);
        assert_eq!(acues.len(), 1);
        assert_eq!(acues[0].start_ms, 2500);
        assert_eq!(acues[0].end_ms, 5000);
        assert_eq!(acues[0].text, "Line 1\nLine 2");
    }

    #[test]
    fn mpv_reports_missing_library_honestly() {
        if !libmpv_available() {
            assert!(MpvEngine::open(true).is_err());
        }
    }

    /// Regression (RUST-AUDIT-2026-12-17 #1): `sub-add` on an idle mpv core
    /// fails with `MPV_ERROR_COMMAND` (-12), which previously surfaced as a
    /// raw `mpv API error code -12`. The engine must now reject the call with
    /// a self-describing error before the command ever reaches libmpv, and
    /// must still succeed once a file is loaded.
    #[test]
    fn add_external_subtitle_rejects_idle_core_with_descriptive_error() {
        if !libmpv_available() {
            return;
        }
        let mut mpv = MpvEngine::open(false).expect("libmpv must initialize");
        assert!(!mpv.is_file_loaded(), "fresh engine must be idle");
        let sub_path = std::env::temp_dir().join("zenkai-audit-regression-sub.srt");
        let sub_str = sub_path
            .to_str()
            .expect("temp dir path must be valid UTF-8");
        let err = mpv
            .add_external_subtitle(sub_str)
            .expect_err("idle-core sub-add must be rejected before reaching libmpv");
        let msg = err.to_string();
        assert!(
            msg.contains("no media file is loaded"),
            "error must be self-describing, got: {msg}"
        );
        // The error must NOT be the opaque libmpv API error.
        assert!(
            !msg.contains("-12") && !msg.contains("mpv API error"),
            "raw mpv error code must not leak, got: {msg}"
        );
    }

    #[test]
    fn live_libmpv_plays_mp4_hls_subtitles_controls_and_recovers() {
        if !libmpv_available() {
            return;
        }
        let repo_fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/e2e/fixtures/test-720p.mp4");
        let generated_fixture = if repo_fixture.exists() {
            None
        } else {
            let tmp = std::env::temp_dir()
                .join(format!("zenkai_media_test_720p_{}.mp4", std::process::id()));
            let status = std::process::Command::new("ffmpeg")
                .args([
                    "-y",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=1280x720:rate=30:duration=2",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=48000:duration=2",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:v",
                    "libx264",
                    "-c:a",
                    "aac",
                ])
                .arg(&tmp)
                .status()
                .expect("test-720p.mp4 missing and ffmpeg unavailable");
            assert!(
                status.success(),
                "ffmpeg failed generating 720p media fixture"
            );
            Some(tmp)
        };
        let abs_mp4_buf = std::fs::canonicalize(
            generated_fixture
                .as_deref()
                .unwrap_or(repo_fixture.as_path()),
        )
        .unwrap();
        let abs_mp4_str = abs_mp4_buf
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();

        let mut engine = MpvEngine::open(true).expect("libmpv must initialize");
        assert!(engine.api_version() > 0);
        assert!(engine.has_render_context());

        // 1. Play local MP4 + verify controls
        engine.load(&abs_mp4_str).unwrap();
        for _ in 0..120 {
            engine.poll_events(0.05);
            if engine.is_file_loaded() {
                break;
            }
        }
        assert!(
            engine.is_file_loaded(),
            "MP4 should finish loading in libmpv"
        );
        let hwdec = engine.get_prop("hwdec-current").unwrap_or_default();
        let duration = engine.get_prop("duration").unwrap_or_default();
        println!(
            "LIVE_MPV: api=0x{:x} hwdec-current={:?} duration={}",
            engine.api_version(),
            hwdec,
            duration
        );

        // Render an actual video frame into RGBA memory
        std::thread::sleep(std::time::Duration::from_millis(120));
        let frame = engine
            .render_rgba_frame(320, 180)
            .expect("render rgba frame");
        assert_eq!(frame.len(), 320 * 180 * 4);
        assert!(
            frame.iter().any(|&b| b != 0),
            "rendered video frame must contain non-zero pixels"
        );

        // Pause / Resume / Volume / Mute / Speed / Seek
        engine.pause().unwrap();
        assert_eq!(engine.get_prop("pause").as_deref(), Some("yes"));
        engine.play().unwrap();
        assert_eq!(engine.get_prop("pause").as_deref(), Some("no"));
        engine.set_volume(45).unwrap();
        engine.set_mute(true).unwrap();
        assert_eq!(engine.get_prop("mute").as_deref(), Some("yes"));
        engine.set_mute(false).unwrap();
        engine.set_speed(1.5).unwrap();
        engine.seek_seconds(1.5).unwrap();
        let mut pos = 0.0;
        for _ in 0..20 {
            engine.poll_events(0.05);
            pos = engine
                .get_prop("time-pos")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            if pos >= 1.0 {
                break;
            }
        }
        assert!(pos >= 1.0, "expected seek >= 1.0s, got {pos}");

        // 2. External SRT & ASS subtitle loading & track switching
        let tmp = std::env::temp_dir().join("zenkai_mpv_live_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let srt_path = tmp.join("test.srt");
        std::fs::write(
            &srt_path,
            "1\n00:00:00,000 --> 00:00:10,000\nSRT Subtitle Line\n\n",
        )
        .unwrap();
        let ass_path = tmp.join("test.ass");
        std::fs::write(
            &ass_path,
            "[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:10.00,Default,,0,0,0,,ASS Subtitle Line\n",
        ).unwrap();

        engine
            .add_external_subtitle(srt_path.to_str().unwrap())
            .unwrap();
        engine
            .add_external_subtitle(ass_path.to_str().unwrap())
            .unwrap();
        engine.poll_events(0.05);
        let tracks = engine.tracks();
        assert!(
            tracks.len() >= 2,
            "expected multiple tracks with subtitles, got {}",
            tracks.len()
        );
        engine.set_subtitle_track(Some(1)).unwrap();
        engine.set_subtitle_delay(0.5).unwrap();
        let delay: f64 = engine
            .get_prop("sub-delay")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        assert!(
            (delay - 0.5).abs() < 0.01,
            "expected sub-delay ~0.5, got {delay}"
        );
        engine.set_subtitle_delay(0.0).unwrap();
        engine.set_subtitle_track(None).unwrap();
        assert_eq!(engine.get_prop("sid").as_deref(), Some("no"));

        // 2b. Multi-track audio selection via ffmpeg-muxed 2-audio-track MP4
        let multi_audio_mp4 = tmp.join("multi_audio.mp4");
        let audio_mux = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-i",
                &abs_mp4_str,
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=880:duration=2",
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-map",
                "2:a:0",
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-t",
                "2",
                multi_audio_mp4.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(audio_mux.success(), "ffmpeg multi-audio mux must succeed");
        engine.load(multi_audio_mp4.to_str().unwrap()).unwrap();
        for _ in 0..40 {
            engine.poll_events(0.05);
            if engine.is_file_loaded() {
                break;
            }
        }
        assert!(engine.is_file_loaded());
        engine.set_audio_track(2).unwrap();
        assert_eq!(engine.get_prop("aid").as_deref(), Some("2"));
        assert!(engine.duration().unwrap_or(0.0) >= 1.5);
        assert!(engine.time_pos().is_some());
        let _buffering = engine.is_buffering();

        // 2c. Software decode fallback verification (hwdec=no)
        let mut sw_engine = MpvEngine::open(false).expect("libmpv hwdec=no fallback must open");
        sw_engine.load(&abs_mp4_str).unwrap();
        for _ in 0..120 {
            sw_engine.poll_events(0.05);
            if sw_engine.is_file_loaded() {
                break;
            }
        }
        assert!(sw_engine.is_file_loaded());
        let sw_hwdec = sw_engine.hwdec_current();
        assert!(
            matches!(sw_hwdec.as_deref(), None | Some("") | Some("no")),
            "software fallback must not activate hardware decoder, got {sw_hwdec:?}"
        );
        let sw_frame = sw_engine.render_rgba_frame(320, 180).unwrap();
        assert!(sw_frame.iter().any(|&b| b != 0));
        drop(sw_engine);

        // 3. Generate real local HLS playlist + segments via ffmpeg and play in libmpv
        let hls_path = tmp.join("live.m3u8");
        let ff_status = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-i",
                &abs_mp4_str,
                "-t",
                "2",
                "-c",
                "copy",
                "-f",
                "hls",
                "-hls_time",
                "1",
                "-hls_list_size",
                "0",
                hls_path.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(ff_status.success(), "ffmpeg HLS mux must succeed");
        engine.load(hls_path.to_str().unwrap()).unwrap();
        for _ in 0..40 {
            engine.poll_events(0.05);
            if engine.is_file_loaded() {
                break;
            }
        }
        assert!(
            engine.is_file_loaded(),
            "HLS .m3u8 should finish loading in libmpv"
        );
        let hls_frame = engine.render_rgba_frame(320, 180).unwrap();
        assert_eq!(hls_frame.len(), 320 * 180 * 4);

        // 4. Error handling on nonexistent file + recovery back to valid MP4 + clean Drop
        let missing = tmp.join("does-not-exist.mp4");
        engine.load(missing.to_str().unwrap()).unwrap();
        for _ in 0..20 {
            engine.poll_events(0.05);
            if matches!(engine.state(), PlaybackState::Error(_)) {
                break;
            }
        }
        assert!(matches!(engine.state(), PlaybackState::Error(_)));

        engine.load(&abs_mp4_str).unwrap();
        for _ in 0..120 {
            engine.poll_events(0.05);
            if engine.is_file_loaded() {
                break;
            }
        }
        assert!(
            engine.is_file_loaded(),
            "engine must recover after playback error"
        );

        drop(engine);
        let _ = std::fs::remove_dir_all(&tmp);
        if let Some(f) = generated_fixture {
            let _ = std::fs::remove_file(f);
        }
    }

    #[test]
    fn downloads_hls_and_resumes_partial_over_real_local_http() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();

            let srv = tokio::spawn(async move {
                loop {
                    let Ok((mut sock, _)) = listener.accept().await else { break };
                    tokio::spawn(async move {
                        let mut buf = [0u8; 2048];
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let path = req
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("/");
                        if path == "/index.m3u8" {
                            let body = "#EXTM3U\n#EXTINF:2.0,\nseg0.ts\n#EXTINF:2.0,\nseg1.ts\n#EXT-X-ENDLIST\n";
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = sock.write_all(resp.as_bytes()).await;
                        } else if path == "/seg0.ts" {
                            let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nSEG0";
                            let _ = sock.write_all(resp).await;
                        } else if path == "/seg1.ts" {
                            let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nSEG1";
                            let _ = sock.write_all(resp).await;
                        } else if path == "/full.bin" {
                            let full = b"0123456789";
                            if req.contains("Range: bytes=4-") {
                                let resp = format!(
                                    "HTTP/1.1 206 Partial Content\r\nETag: \"v1\"\r\nContent-Range: bytes 4-9/10\r\nContent-Length: 6\r\nConnection: close\r\n\r\n{}",
                                    String::from_utf8_lossy(&full[4..])
                                );
                                let _ = sock.write_all(resp.as_bytes()).await;
                            } else {
                                let resp = b"HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789";
                                let _ = sock.write_all(resp).await;
                            }
                        }
                    });
                }
            });

            let tmp = std::env::temp_dir().join("zenkai_dl_test");
            let _ = std::fs::remove_dir_all(&tmp);
            std::fs::create_dir_all(&tmp).unwrap();

            let hls_dest = tmp.join("ep1.ts");
            let (segs, bytes) =
                download_hls_vod_for_test(&format!("http://{addr}/index.m3u8"), &hls_dest)
                    .await
                    .unwrap();
            assert_eq!(segs, 2);
            assert_eq!(bytes, 8);
            assert_eq!(std::fs::read(&hls_dest).unwrap(), b"SEG0SEG1");

            let resume_dest = tmp.join("full.bin");
            let resume_url = format!("http://{addr}/full.bin");
            std::fs::write(downloader::partial_download_path(&resume_dest), b"0123").unwrap();
            std::fs::write(
                downloader::partial_meta_path(&resume_dest),
                format!("url={resume_url}\netag=\"v1\"\n"),
            )
            .unwrap();
            let resumed = download_file_resumable_for_test(&resume_url, &resume_dest)
                .await
                .unwrap();
            assert_eq!(resumed, 10);
            assert_eq!(std::fs::read(&resume_dest).unwrap(), b"0123456789");

            // Missing / HTTP 404 download must fail cleanly without creating destination file
            let missing_dest = tmp.join("missing.ts");
            assert!(
                download_hls_vod_for_test(&format!("http://{addr}/missing.m3u8"), &missing_dest)
                    .await
                    .is_err()
            );
            assert!(!missing_dest.exists());

            // Production download entrypoints strictly reject non-HTTPS and SSRF private hosts
            assert!(
                download_file_resumable(&format!("http://{addr}/full.bin"), &tmp.join("ssrf1.bin"))
                    .await
                    .is_err()
            );
            assert!(
                download_file_resumable(
                    "https://169.254.169.254/latest/meta-data",
                    &tmp.join("ssrf2.bin")
                )
                .await
                .is_err()
            );
            assert!(
                download_hls_vod("https://localhost/internal.m3u8", &tmp.join("ssrf3.ts"))
                    .await
                    .is_err()
            );

            srv.abort();
            let _ = std::fs::remove_dir_all(&tmp);
        });
    }

    #[test]
    fn live_libmpv_discovers_dynamic_multitrack_audio_subtitles_and_no_audio() {
        if !libmpv_available() {
            return;
        }
        let tmp = std::env::temp_dir().join("zenkai_multitrack_test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let srt1 = tmp.join("eng.srt");
        let srt2 = tmp.join("spa.srt");
        let ext_srt = tmp.join("ext.srt");
        std::fs::write(&srt1, "1\n00:00:00,000 --> 00:00:02,000\nHello EN\n").unwrap();
        std::fs::write(&srt2, "1\n00:00:00,000 --> 00:00:02,000\nHola ES\n").unwrap();
        std::fs::write(&ext_srt, "1\n00:00:00,000 --> 00:00:02,000\nExternal FR\n").unwrap();

        let multi_mkv = tmp.join("multi.mkv");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x180:rate=24:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=660:duration=2",
                "-i",
                srt1.to_str().unwrap(),
                "-i",
                srt2.to_str().unwrap(),
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-map",
                "3:s",
                "-map",
                "4:s",
                "-metadata:s:a:0",
                "language=eng",
                "-metadata:s:a:0",
                "title=English Audio",
                "-metadata:s:a:1",
                "language=jpn",
                "-metadata:s:a:1",
                "title=Japanese Audio",
                "-metadata:s:s:0",
                "language=eng",
                "-metadata:s:s:0",
                "title=English Subs",
                "-metadata:s:s:1",
                "language=spa",
                "-metadata:s:s:1",
                "title=Spanish Subs",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-c:s",
                "srt",
                multi_mkv.to_str().unwrap(),
            ])
            .status()
            .expect("ffmpeg required for multi-track test");
        assert!(status.success(), "ffmpeg multi.mkv failed");

        let silent_mp4 = tmp.join("silent.mp4");
        let status2 = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x180:rate=24:duration=1",
                "-an",
                "-sn",
                "-c:v",
                "libx264",
                silent_mp4.to_str().unwrap(),
            ])
            .status()
            .expect("ffmpeg silent.mp4 failed");
        assert!(status2.success());

        let mut mpv = mpv::MpvEngine::open(false).expect("libmpv required");
        mpv.load(multi_mkv.to_str().unwrap()).unwrap();
        for _ in 0..40 {
            mpv.poll_events(0.05);
            if mpv.is_file_loaded() {
                break;
            }
        }
        assert!(mpv.is_file_loaded());

        let vids = mpv.video_tracks();
        let auds = mpv.audio_tracks();
        let subs = mpv.subtitle_tracks();
        assert_eq!(vids.len(), 1);
        assert!(vids[0].codec.is_some());
        assert_eq!(auds.len(), 2);
        assert_eq!(auds[0].lang.as_deref(), Some("eng"));
        assert_eq!(auds[1].lang.as_deref(), Some("jpn"));
        assert_eq!(auds[1].title.as_deref(), Some("Japanese Audio"));
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].lang.as_deref(), Some("eng"));
        assert_eq!(subs[1].lang.as_deref(), Some("spa"));

        // Restore compatible preference ("jpn") & verify non-matching ("fra") falls back to active
        let picked = mpv.select_compatible_track_preference("audio", "jpn");
        assert!(picked.contains("jpn") && picked.contains("#2"));
        for _ in 0..20 {
            mpv.poll_events(0.05);
            if mpv.audio_tracks().iter().any(|t| t.id == 2 && t.selected) {
                break;
            }
        }
        assert!(mpv.audio_tracks().iter().any(|t| t.id == 2 && t.selected));

        let fallback = mpv.select_compatible_track_preference("audio", "fra");
        assert!(fallback.contains("#2"));

        // Disable subtitles
        assert_eq!(mpv.select_compatible_track_preference("sub", "Off"), "Off");
        mpv.poll_events(0.05);
        assert!(mpv.subtitle_tracks().iter().all(|t| !t.selected));

        // Add external subtitle dynamically
        mpv.add_external_subtitle(ext_srt.to_str().unwrap())
            .unwrap();
        mpv.poll_events(0.1);
        let subs_after = mpv.subtitle_tracks();
        assert_eq!(subs_after.len(), 3);
        assert!(subs_after.iter().any(|t| t.external && t.selected));

        // Silent / no-subtitle video file handles 0 audio/sub tracks cleanly
        mpv.load(silent_mp4.to_str().unwrap()).unwrap();
        for _ in 0..40 {
            mpv.poll_events(0.05);
            if mpv.is_file_loaded() && mpv.audio_tracks().is_empty() {
                break;
            }
        }
        assert!(mpv.audio_tracks().is_empty());
        assert!(mpv.subtitle_tracks().is_empty());
        assert_eq!(
            mpv.select_compatible_track_preference("audio", "jpn"),
            "None"
        );
        assert_eq!(mpv.select_compatible_track_preference("sub", "eng"), "Off");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
