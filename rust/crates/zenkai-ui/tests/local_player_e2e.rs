//! Deterministic headless libmpv playback test against the bundled local fixture
//! `tests/e2e/fixtures/tiny.mp4`. No network, no desktop window, no audio hardware.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use zenkai_media::libmpv_available;
use zenkai_media::mpv::MpvEngine;
use zenkai_media::MediaEngine;

fn fixture_path() -> PathBuf {
    let raw =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/e2e/fixtures/tiny.mp4");
    raw.canonicalize().unwrap_or(raw)
}

fn wait_until_loaded(mpv: &mut MpvEngine, timeout_secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while Instant::now() < deadline {
        mpv.poll_events(0.05);
        if mpv.is_file_loaded() {
            return true;
        }
    }
    false
}

#[test]
fn local_fixture_playback_load_seek_frame_and_cleanup() {
    if !libmpv_available() {
        return;
    }
    let path = fixture_path();
    assert!(path.exists(), "missing local fixture: {}", path.display());

    let mut mpv = MpvEngine::open(false).expect("MpvEngine::open(false)");
    // Security: loopback HTTP URLs and unsafe referers remain rejected.
    assert!(mpv.load("http://127.0.0.1:8080/bad.mp4").is_err());
    assert!(mpv.set_stream_referer(Some("http://127.0.0.1/")).is_err());

    let path_str = path.to_str().expect("utf-8 fixture path");
    mpv.load(path_str).expect("load local tiny.mp4 fixture");

    assert!(
        wait_until_loaded(&mut mpv, 10),
        "tiny.mpv fixture failed to reach file_loaded state within 10s"
    );

    // Exercise pause, volume, speed, seek, track query, and software RGBA rendering.
    mpv.pause().expect("pause");
    mpv.set_volume(50).expect("set_volume");
    mpv.set_speed(1.5).expect("set_speed");
    mpv.seek_seconds(0.0).expect("seek_seconds");

    let mut got_frame = false;
    for _ in 0..20 {
        mpv.poll_events(0.05);
        if let Ok(rgba) = mpv.render_rgba_frame(160, 90) {
            if rgba.len() == 160 * 90 * 4 {
                got_frame = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(got_frame, "expected valid RGBA buffer from local fixture");

    if let Some(dur) = mpv.duration() {
        assert!(dur >= 0.0);
    }
    let _tracks = mpv.tracks();

    // Clean drop releases libmpv resources without hanging or panicking.
    drop(mpv);
}
