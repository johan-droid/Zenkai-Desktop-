use std::time::{Duration, Instant};
use zenkai_api::movies::fetch_opensubtitles;
use zenkai_api::{
    browse_stremio_catalog, fetch_stremio_manifest, fetch_stremio_meta, fetch_stremio_streams,
};
use zenkai_media::libmpv_available;
use zenkai_media::mpv::MpvEngine;
use zenkai_media::MediaEngine;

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
fn real_remote_stremio_addon_playback_audio_video_subs_referer_switch_and_errors() {
    // Live-libmpv harness contract: degrade to a no-op when libmpv is not
    // installed on the host. Regression: this test was ungated and panicked
    // with `libmpv shared library not found` on hosts without libmpv
    // (observed on the Windows CI runner).
    if !libmpv_available() {
        return;
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    let addon_manifest_url =
        "https://d0d76533837f-pmw-archive-stremio-addon.baby-beamup.club/manifest.json";

    let (stream1_url, stream2_url, remote_sub_url) = rt.block_on(async {
        let manifest = fetch_stremio_manifest(addon_manifest_url)
            .await
            .expect("fetch remote PMW Stremio manifest");
        assert_eq!(manifest.id, "community.PMW");
        assert!(!manifest.catalogs.is_empty(), "manifest must list catalogs");

        let cat = &manifest.catalogs[0];
        let items = browse_stremio_catalog(addon_manifest_url, &cat.media_type, &cat.id, None)
            .await
            .expect("browse remote PMW catalog");
        assert!(!items.is_empty(), "remote catalog must return items");

        let meta = fetch_stremio_meta(addon_manifest_url, &items[0].media_type, &items[0].id)
            .await
            .expect("fetch remote PMW meta");
        assert!(
            meta.videos.len() >= 2,
            "expected >= 2 episodes in remote meta.videos, got {}",
            meta.videos.len()
        );

        let streams1 =
            fetch_stremio_streams(addon_manifest_url, &meta.media_type, &meta.videos[0].id)
                .await
                .expect("fetch remote stream 1");
        let streams2 =
            fetch_stremio_streams(addon_manifest_url, &meta.media_type, &meta.videos[1].id)
                .await
                .expect("fetch remote stream 2");
        assert!(!streams1.is_empty(), "stream 1 must not be empty");
        assert!(!streams2.is_empty(), "stream 2 must not be empty");

        let subs = fetch_opensubtitles("tt0063350", "movie", 1, 1)
            .await
            .expect("fetch remote OpenSubtitles v3 subtitles");
        assert!(!subs.is_empty(), "OpenSubtitles v3 must return >= 1 track");

        (
            streams1[0].url.clone(),
            streams2[0].url.clone(),
            subs[0].file.clone(),
        )
    });

    assert!(stream1_url.starts_with("https://"));
    assert!(stream2_url.starts_with("https://"));
    assert!(remote_sub_url.starts_with("https://"));

    let mut mpv = MpvEngine::open(false).expect("MpvEngine::open(false)");

    // Security rejection of unsafe URLs & referer
    assert!(mpv.load("http://127.0.0.1:8080/bad.mp4").is_err());
    assert!(mpv.set_stream_referer(Some("http://127.0.0.1/")).is_err());

    // Set authorized addon Referer header before loading remote stream
    let addon_referer = "https://d0d76533837f-pmw-archive-stremio-addon.baby-beamup.club/";
    mpv.set_stream_referer(Some(addon_referer))
        .expect("set_stream_referer");
    assert_eq!(mpv.get_prop("referrer").as_deref(), Some(addon_referer));

    // Load remote stream 1 (video + audio)
    mpv.load(&stream1_url).expect("load remote stream 1");
    assert!(
        wait_until_loaded(&mut mpv, 25),
        "remote Stremio stream 1 must load: {stream1_url}"
    );
    mpv.poll_events(0.2);

    assert!(
        !mpv.video_tracks().is_empty(),
        "remote stream must expose >= 1 video track"
    );
    assert!(
        !mpv.audio_tracks().is_empty(),
        "remote stream must expose >= 1 audio track"
    );

    // Attach real remote OpenSubtitles v3 subtitle track. `sub-add` requires an
    // active playback core; if a network hiccup drops the file back to idle the
    // engine now fails closed with a descriptive error, so re-arm by reloading
    // the stream and waiting for `file-loaded` before retrying (bounded).
    {
        let mut attached = false;
        for _ in 0..3 {
            mpv.poll_events(0.05);
            if !mpv.is_file_loaded() {
                mpv.load(&stream1_url)
                    .expect("reload remote stream 1 for subtitles");
                assert!(
                    wait_until_loaded(&mut mpv, 25),
                    "remote stream 1 must reload before attaching subtitles"
                );
            }
            match mpv.add_external_subtitle(&remote_sub_url) {
                Ok(()) => {
                    attached = true;
                    break;
                }
                Err(e) => {
                    let msg = e.to_string();
                    assert!(
                        msg.contains("no media file is loaded"),
                        "unexpected subtitle attach failure: {msg}"
                    );
                }
            }
        }
        assert!(
            attached,
            "remote OpenSubtitles .srt must attach within 3 attempts"
        );
    }
    mpv.poll_events(0.5);
    assert!(
        !mpv.subtitle_tracks().is_empty(),
        "remote OpenSubtitles track must appear in subtitle_tracks()"
    );

    // Seek and render a real decoded RGBA video frame using a bounded wall-clock deadline
    // so early libmpv event wakeups cannot exhaust a fixed iteration count prematurely.
    mpv.play().expect("play remote stream 1");
    mpv.seek_seconds(2.0).expect("seek remote stream 1 to 2.0s");
    let frame_deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let frame_start = std::time::Instant::now();
    let mut got_non_black = false;
    let mut render_attempts = 0usize;
    while std::time::Instant::now() < frame_deadline {
        mpv.poll_events(0.2);
        render_attempts += 1;
        let rgba = mpv
            .render_rgba_frame(320, 180)
            .expect("render_rgba_frame(320, 180)");
        assert_eq!(rgba.len(), 320 * 180 * 4);
        if rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 0 || px[1] > 0 || px[2] > 0)
        {
            got_non_black = true;
            break;
        }
    }
    assert!(
        got_non_black,
        "rendered remote stream frame must contain non-black video pixels (elapsed={:.2}s, attempts={}, pos={:?}, state={:?})",
        frame_start.elapsed().as_secs_f64(),
        render_attempts,
        mpv.time_pos(),
        mpv.state()
    );

    // Switch to remote stream 2 and preserve playback position + Referer
    mpv.load(&stream2_url).expect("load remote stream 2");
    assert!(
        wait_until_loaded(&mut mpv, 25),
        "remote Stremio stream 2 must load: {stream2_url}"
    );
    mpv.seek_seconds(1.5).expect("seek remote stream 2 to 1.5s");
    mpv.poll_events(0.3);
    let pos = mpv.time_pos().expect("time_pos after remote stream switch");
    assert!(
        pos >= 1.0,
        "playback position must be preserved >= 1.0s after remote switch, got {pos}"
    );
    assert_eq!(
        mpv.get_prop("referrer").as_deref(),
        Some(addon_referer),
        "referrer must persist across remote stream switch"
    );

    // Error handling: failing remote HTTPS URL must not crash or report file_loaded
    mpv.load("https://d0d76533837f-pmw-archive-stremio-addon.baby-beamup.club/nonexistent.mp4")
        .expect("command accepted for 404 check");
    assert!(
        !wait_until_loaded(&mut mpv, 5),
        "404 remote stream must fail to load cleanly"
    );
}

#[test]
fn live_credential_free_cinemeta_movies_and_tv_workflow() {
    use zenkai_api::{
        browse_movies, clear_tmdb_credentials, fetch_movie_details, fetch_movies_home,
        fetch_tv_season_episodes, has_tmdb_credentials, search_movies_tmdb,
    };

    clear_tmdb_credentials();
    if has_tmdb_credentials() {
        // Env credentials present; skip credential-free fallback check.
        return;
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    rt.block_on(async {
        let home = fetch_movies_home()
            .await
            .expect("credential-free Cinemeta movies home");
        assert!(!home.trending_movies.is_empty());
        assert!(!home.trending_tv.is_empty());

        let action_movies = browse_movies("movie", Some(28), "popularity.desc", 1)
            .await
            .expect("credential-free Cinemeta genre browse");
        assert!(!action_movies.is_empty());

        let hits = search_movies_tmdb("Inception", Some("movie"))
            .await
            .expect("credential-free Cinemeta movie search");
        assert!(!hits.is_empty());

        let series_hits = search_movies_tmdb("Breaking Bad", Some("tv"))
            .await
            .expect("credential-free Cinemeta series search");
        assert!(!series_hits.is_empty());

        let details = fetch_movie_details("tv", series_hits[0].id)
            .await
            .expect("credential-free Cinemeta TV details");
        assert!(!details.seasons.is_empty());
        let eps = fetch_tv_season_episodes(series_hits[0].id, details.seasons[0].season_number)
            .await
            .expect("credential-free Cinemeta season episodes");
        assert!(!eps.is_empty());
    });
}
