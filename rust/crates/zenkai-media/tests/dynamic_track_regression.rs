//! Phase 8.3 regression coverage for dynamic libmpv media-track discovery.
//!
//! Every fixture is generated with ffmpeg into a fresh `std::env::temp_dir()`
//! copy; no shipped mock data and no access to the real user config directory.
//! Tests follow the existing live-libmpv harness pattern: they degrade to a
//! no-op when libmpv is not installed on the host.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use zenkai_media::mpv::MpvEngine;
use zenkai_media::{libmpv_available, MediaEngine, TrackInfo};

fn fixture_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zenkai_dyn_track_regr_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error"])
        .args(args)
        .status()
        .expect("ffmpeg must be installed for dynamic track regression tests");
    assert!(status.success(), "ffmpeg failed with args {args:?}");
}

fn write_srt(path: &Path, text: &str) {
    std::fs::write(
        path,
        format!("1\n00:00:00,000 --> 00:00:02,000\n{text}\n\n"),
    )
    .unwrap();
}

fn wait_until_file_loaded(mpv: &mut MpvEngine) -> bool {
    for _ in 0..60 {
        mpv.poll_events(0.05);
        if mpv.is_file_loaded() {
            return true;
        }
    }
    false
}

/// Video-only MP4 (no audio, no subtitle streams).
fn build_silent_mp4(dir: &Path) -> PathBuf {
    let out = dir.join("silent.mp4");
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=320x180:rate=24:duration=2",
        "-an",
        "-sn",
        "-c:v",
        "libx264",
        out.to_str().unwrap(),
    ]);
    out
}

/// MKV with 2 audio tracks (eng, jpn) + 2 embedded subtitle tracks (eng, spa).
fn build_multitrack_mkv(dir: &Path) -> PathBuf {
    let srt1 = dir.join("eng.srt");
    let srt2 = dir.join("spa.srt");
    write_srt(&srt1, "Hello EN");
    write_srt(&srt2, "Hola ES");
    let out = dir.join("multi.mkv");
    run_ffmpeg(&[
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
        out.to_str().unwrap(),
    ]);
    out
}

/// MKV whose audio and subtitle tracks carry NO language/title metadata at all.
fn build_no_language_mkv(dir: &Path) -> PathBuf {
    let srt = dir.join("plain.srt");
    write_srt(&srt, "Plain Text");
    let out = dir.join("nolang.mkv");
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=320x180:rate=24:duration=2",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=2",
        "-i",
        srt.to_str().unwrap(),
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map",
        "2:s",
        "-c:v",
        "libx264",
        "-c:a",
        "aac",
        "-c:s",
        "srt",
        out.to_str().unwrap(),
    ]);
    out
}

/// Second MKV with a completely different track layout (deu audio, fra subs).
fn build_second_file_mkv(dir: &Path) -> PathBuf {
    let srt = dir.join("fra.srt");
    write_srt(&srt, "Bonjour FR");
    let out = dir.join("second.mkv");
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=320x180:rate=24:duration=2",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:duration=2",
        "-i",
        srt.to_str().unwrap(),
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map",
        "2:s",
        "-metadata:s:a:0",
        "language=deu",
        "-metadata:s:a:0",
        "title=German Audio",
        "-metadata:s:s:0",
        "language=fra",
        "-metadata:s:s:0",
        "title=French Subs",
        "-c:v",
        "libx264",
        "-c:a",
        "aac",
        "-c:s",
        "srt",
        out.to_str().unwrap(),
    ]);
    out
}

fn write_ass(path: &Path) {
    std::fs::write(
        path,
        "[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:02.00,Default,,0,0,0,,External ASS Line\n",
    )
    .unwrap();
}

/// Case 1 — multi-audio + multi-subtitle file: the discovered track list must reflect
/// the ACTUAL runtime track-list (ids, lang, title, codec, external flag,
/// selected flags), and runtime selection must update that list.
#[test]
fn live_libmpv_multitrack_file_reports_runtime_ids_langs_codecs_and_selection() {
    if !libmpv_available() {
        return;
    }
    let dir = fixture_dir("multitrack_metadata");
    let mkv = build_multitrack_mkv(&dir);

    let mut mpv = MpvEngine::open(false).expect("libmpv must initialize");
    mpv.load(mkv.to_str().unwrap()).unwrap();
    assert!(wait_until_file_loaded(&mut mpv), "multi.mkv must load");
    mpv.pause().unwrap();

    let vids = mpv.video_tracks();
    let auds = mpv.audio_tracks();
    let subs = mpv.subtitle_tracks();

    assert_eq!(vids.len(), 1);
    assert_eq!(vids[0].id, 1);
    assert_eq!(vids[0].kind, "video");
    assert!(vids[0].codec.as_deref().unwrap_or("").contains("h264"));
    assert!(!vids[0].external);

    assert_eq!(auds.len(), 2, "expected >=2 audio tracks at runtime");
    assert_eq!(auds[0].id, 1);
    assert_eq!(auds[0].kind, "audio");
    assert_eq!(auds[0].lang.as_deref(), Some("eng"));
    assert_eq!(auds[0].title.as_deref(), Some("English Audio"));
    assert!(auds[0].codec.as_deref().unwrap_or("").contains("aac"));
    assert!(
        auds[0].selected,
        "default audio track must be auto-selected"
    );
    assert!(
        !auds[0].external,
        "embedded tracks must not be flagged external"
    );
    assert_eq!(auds[1].id, 2);
    assert_eq!(auds[1].lang.as_deref(), Some("jpn"));
    assert_eq!(auds[1].title.as_deref(), Some("Japanese Audio"));
    assert!(!auds[1].selected);

    assert_eq!(subs.len(), 2, "expected >=2 subtitle tracks at runtime");
    assert_eq!(subs[0].id, 1);
    assert_eq!(subs[0].kind, "sub");
    assert_eq!(subs[0].lang.as_deref(), Some("eng"));
    assert_eq!(subs[1].id, 2);
    assert_eq!(subs[1].lang.as_deref(), Some("spa"));
    assert!(subs[1].codec.as_deref().unwrap_or("").contains("subrip"));

    // Selecting a different audio track must be reflected in the runtime list.
    mpv.set_audio_track(2).unwrap();
    mpv.poll_events(0.05);
    let auds = mpv.audio_tracks();
    assert!(auds.iter().any(|t| t.id == 2 && t.selected));
    assert!(auds.iter().filter(|t| t.id == 1).all(|t| !t.selected));
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("2"));

    // Same for subtitles: select Spanish, verify runtime selection state.
    mpv.set_subtitle_track(Some(2)).unwrap();
    mpv.poll_events(0.05);
    let subs = mpv.subtitle_tracks();
    assert!(subs.iter().any(|t| t.id == 2 && t.selected));
    assert!(subs.iter().filter(|t| t.id == 1).all(|t| !t.selected));
    assert_eq!(mpv.get_prop("sid").as_deref(), Some("2"));

    drop(mpv);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Case 2 — external subtitles: an .srt AND an .ass file loaded via the existing
/// external-sub API while playing must appear in track-list with
/// external=true, be selectable, and be disabled ("Off").
#[test]
fn live_libmpv_external_srt_and_ass_tracks_load_select_and_disable() {
    if !libmpv_available() {
        return;
    }
    let dir = fixture_dir("external_subs");
    let silent = build_silent_mp4(&dir);
    let srt = dir.join("external_en.srt");
    let ass = dir.join("external_styled.ass");
    write_srt(&srt, "External SRT Line");
    write_ass(&ass);

    let mut mpv = MpvEngine::open(false).expect("libmpv must initialize");
    mpv.load(silent.to_str().unwrap()).unwrap();
    assert!(wait_until_file_loaded(&mut mpv), "silent.mp4 must load");
    mpv.pause().unwrap();
    assert!(
        mpv.subtitle_tracks().is_empty(),
        "video-only file starts with no subtitle tracks"
    );

    // Load external .srt while playing; it must appear, flagged external+selected.
    mpv.add_external_subtitle(srt.to_str().unwrap()).unwrap();
    mpv.poll_events(0.1);
    let subs = mpv.subtitle_tracks();
    assert_eq!(
        subs.len(),
        1,
        "external .srt must appear as a subtitle track"
    );
    let srt_track = subs
        .iter()
        .find(|t| t.external)
        .expect("external .srt track must set external=true");
    let srt_id = srt_track.id;
    assert!(
        srt_track.selected,
        "sub-add with 'select' must auto-select the .srt track"
    );
    assert_eq!(
        mpv.get_prop("sid").as_deref(),
        Some(srt_id.to_string().as_str())
    );

    // Load external .ass as well; both external tracks must be present.
    mpv.add_external_subtitle(ass.to_str().unwrap()).unwrap();
    mpv.poll_events(0.1);
    let subs = mpv.subtitle_tracks();
    assert_eq!(
        subs.len(),
        2,
        "external .ass must appear as second sub track"
    );
    let ass_track = subs
        .iter()
        .find(|t| t.external && t.id != srt_id)
        .expect("external .ass track must set external=true");
    let ass_id = ass_track.id;

    // Explicitly select the .ass track; runtime state must follow.
    mpv.set_subtitle_track(Some(ass_id)).unwrap();
    mpv.poll_events(0.05);
    assert_eq!(
        mpv.get_prop("sid").as_deref(),
        Some(ass_id.to_string().as_str())
    );
    assert!(mpv
        .subtitle_tracks()
        .iter()
        .any(|t| t.id == ass_id && t.selected && t.external));

    // Disable subtitles ("Off"); no track stays selected.
    mpv.set_subtitle_track(None).unwrap();
    mpv.poll_events(0.05);
    assert_eq!(mpv.get_prop("sid").as_deref(), Some("no"));
    assert!(mpv.subtitle_tracks().iter().all(|t| !t.selected));

    // The external .srt can be re-selected after being disabled.
    mpv.set_subtitle_track(Some(srt_id)).unwrap();
    mpv.poll_events(0.05);
    assert_eq!(
        mpv.get_prop("sid").as_deref(),
        Some(srt_id.to_string().as_str())
    );
    assert!(mpv
        .subtitle_tracks()
        .iter()
        .any(|t| t.id == srt_id && t.selected && t.external));

    drop(mpv);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Case 3 — missing language metadata: a track with no language tag must be labeled
/// without panicking (id + codec fallback) and the selector must still
/// reflect the actual runtime track.
#[test]
fn live_libmpv_track_without_language_metadata_labels_and_selects_without_panicking() {
    if !libmpv_available() {
        return;
    }
    let dir = fixture_dir("no_language_metadata");
    let mkv = build_no_language_mkv(&dir);

    let mut mpv = MpvEngine::open(false).expect("libmpv must initialize");
    mpv.load(mkv.to_str().unwrap()).unwrap();
    assert!(wait_until_file_loaded(&mut mpv), "nolang.mkv must load");
    mpv.pause().unwrap();

    let auds = mpv.audio_tracks();
    assert_eq!(auds.len(), 1);
    let audio = &auds[0];
    assert_eq!(audio.id, 1);
    assert!(
        audio.lang.is_none(),
        "mkv audio without language metadata must expose no lang tag, got {:?}",
        audio.lang
    );
    // Labeling must not panic and must fall back to id + codec (no "und" padding).
    let label = audio.display_label();
    assert!(
        label.starts_with("#1"),
        "label must start with track id: {label}"
    );
    assert!(
        label.contains("aac"),
        "label must include codec fallback: {label}"
    );
    assert_eq!(TrackInfo::parse_id_from_label(&label), Some(1));

    // Preference for a language that does not exist degrades gracefully to the
    // active track without panicking or switching.
    let picked = mpv.select_compatible_track_preference("audio", "jpn");
    assert_eq!(picked, label);
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("1"));

    // Selector reflects the actual (language-less) track when addressed by id.
    let by_id = mpv.select_compatible_track_preference("audio", "#1");
    assert_eq!(by_id, label);
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("1"));

    // Same story for the language-less embedded subtitle track.
    let subs = mpv.subtitle_tracks();
    assert_eq!(subs.len(), 1);
    assert!(subs[0].lang.is_none());
    let sub_label = subs[0].display_label();
    assert!(sub_label.starts_with("#1"));
    assert_eq!(
        mpv.select_compatible_track_preference("sub", "#1"),
        sub_label
    );
    assert_eq!(mpv.get_prop("sid").as_deref(), Some("1"));

    drop(mpv);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Case 4 — silent video: video-only file must report an honest empty state for the
/// audio/subtitle selectors while video playback itself keeps working.
#[test]
fn live_libmpv_silent_video_reports_empty_audio_and_subtitle_selectors() {
    if !libmpv_available() {
        return;
    }
    let dir = fixture_dir("silent_video");
    let silent = build_silent_mp4(&dir);

    let mut mpv = MpvEngine::open(false).expect("libmpv must initialize");
    mpv.load(silent.to_str().unwrap()).unwrap();
    assert!(wait_until_file_loaded(&mut mpv), "silent.mp4 must load");

    // Give playback a moment so a real frame is available for rendering.
    std::thread::sleep(Duration::from_millis(150));
    let frame = mpv.render_rgba_frame(64, 36).expect("sw render must work");
    assert!(
        frame.iter().any(|&b| b != 0),
        "video-only file must still render actual video frames"
    );

    assert_eq!(mpv.video_tracks().len(), 1);
    assert!(
        mpv.audio_tracks().is_empty(),
        "video-only file must report no audio tracks"
    );
    assert!(
        mpv.subtitle_tracks().is_empty(),
        "video-only file must report no subtitle tracks"
    );

    // Honest empty-state strings from the preference selector.
    assert_eq!(
        mpv.select_compatible_track_preference("audio", "eng"),
        "None"
    );
    assert_eq!(
        mpv.select_compatible_track_preference("audio", "#1"),
        "None"
    );
    assert_eq!(
        mpv.select_compatible_track_preference("audio", "Off"),
        "None"
    );
    assert_eq!(mpv.select_compatible_track_preference("sub", "eng"), "Off");
    assert_eq!(mpv.select_compatible_track_preference("sub", "Off"), "Off");

    drop(mpv);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Case 5 — track-list changes: after mpv loadfile of a second file with a different
/// track layout, track-list must be re-queried so selectors reflect the NEW
/// file's tracks (not the previous file's), and stale preferences degrade.
#[test]
fn live_libmpv_track_list_refreshed_after_loadfile_of_second_file() {
    if !libmpv_available() {
        return;
    }
    let dir = fixture_dir("track_list_refresh");
    let first = build_multitrack_mkv(&dir);
    let second = build_second_file_mkv(&dir);

    let mut mpv = MpvEngine::open(false).expect("libmpv must initialize");
    mpv.load(first.to_str().unwrap()).unwrap();
    assert!(wait_until_file_loaded(&mut mpv), "multi.mkv must load");
    mpv.pause().unwrap();

    let auds = mpv.audio_tracks();
    assert_eq!(auds.len(), 2);
    assert!(auds.iter().any(|t| t.lang.as_deref() == Some("jpn")));
    assert!(mpv
        .subtitle_tracks()
        .iter()
        .any(|t| t.lang.as_deref() == Some("spa")));

    // loadfile (replace) of a second file with a different track layout.
    mpv.load(second.to_str().unwrap()).unwrap();
    assert!(wait_until_file_loaded(&mut mpv), "second.mkv must load");
    mpv.pause().unwrap();
    mpv.poll_events(0.1);

    let auds2 = mpv.audio_tracks();
    assert_eq!(
        auds2.len(),
        1,
        "track-list must reflect the NEW file only after loadfile"
    );
    assert_eq!(auds2[0].id, 1);
    assert_eq!(auds2[0].lang.as_deref(), Some("deu"));
    assert_eq!(auds2[0].title.as_deref(), Some("German Audio"));
    assert!(auds2[0].selected);
    let subs2 = mpv.subtitle_tracks();
    assert_eq!(subs2.len(), 1);
    assert_eq!(subs2[0].lang.as_deref(), Some("fra"));

    // A stale preference from the previous file must degrade gracefully to the
    // new file's active track instead of restoring a nonexistent jpn track.
    let stale = mpv.select_compatible_track_preference("audio", "jpn");
    assert!(
        !stale.contains("jpn"),
        "stale pref must not be restored: {stale}"
    );
    assert!(stale.contains("deu") && stale.contains("#1"));
    assert_ne!(mpv.get_prop("aid").as_deref(), Some("2"));

    drop(mpv);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Case 6 — preference restoration: select_compatible_track_preference() must restore
/// a saved preference ONLY when a compatible track exists (matched by exact
/// label, language, title, or id) and degrade gracefully when it does not.
#[test]
fn live_libmpv_preference_restoration_only_when_compatible_track_exists() {
    if !libmpv_available() {
        return;
    }
    let dir = fixture_dir("pref_restoration");
    let mkv = build_multitrack_mkv(&dir);

    let mut mpv = MpvEngine::open(false).expect("libmpv must initialize");
    mpv.load(mkv.to_str().unwrap()).unwrap();
    assert!(wait_until_file_loaded(&mut mpv), "multi.mkv must load");
    mpv.pause().unwrap();

    // Exact UI-label preference restores track #2.
    let label2 = mpv.audio_tracks()[1].display_label();
    assert!(label2.contains("jpn") && label2.contains("#2"));
    let picked = mpv.select_compatible_track_preference("audio", &label2);
    assert_eq!(picked, label2);
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("2"));

    // Language preference and title preference map onto the same track.
    assert_eq!(
        mpv.select_compatible_track_preference("audio", "jpn"),
        label2
    );
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("2"));
    assert_eq!(
        mpv.select_compatible_track_preference("audio", "Japanese Audio"),
        label2
    );
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("2"));

    // Bare-id preference selects track #1.
    let by_id = mpv.select_compatible_track_preference("audio", "#1");
    assert!(
        by_id.starts_with("#1"),
        "id pref must select track #1: {by_id}"
    );
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("1"));

    // Incompatible preference (no fra track): falls back to the currently
    // selected track's label without switching.
    let active = mpv
        .audio_tracks()
        .iter()
        .find(|t| t.selected)
        .expect("an audio track must stay selected")
        .display_label();
    let degraded = mpv.select_compatible_track_preference("audio", "fra");
    assert_eq!(degraded, active);
    assert_eq!(mpv.get_prop("aid").as_deref(), Some("1"));

    // Subtitle "Off" preference disables subs honestly.
    assert_eq!(mpv.select_compatible_track_preference("sub", "Off"), "Off");
    mpv.poll_events(0.05);
    assert_eq!(mpv.get_prop("sid").as_deref(), Some("no"));
    assert!(mpv.subtitle_tracks().iter().all(|t| !t.selected));

    // A compatible subtitle preference restores selection again.
    let sub_picked = mpv.select_compatible_track_preference("sub", "spa");
    assert!(sub_picked.contains("spa") && sub_picked.contains("#2"));
    assert_eq!(mpv.get_prop("sid").as_deref(), Some("2"));
    assert!(mpv
        .subtitle_tracks()
        .iter()
        .any(|t| t.id == 2 && t.selected));

    drop(mpv);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_libmpv_stremio_stream_referer_subtitles_and_variant_switch() {
    if !libmpv_available() {
        // Harness contract (see module header): degrade to a no-op when
        // libmpv is not installed on the host. Regression: this test was
        // the only one in the file missing this gate, so it panicked with
        // `libmpv shared library not found` on hosts without libmpv
        // (observed on the Windows CI runner).
        return;
    }
    let dir = fixture_dir("stremio_e2e");
    let mp4_path = dir.join("v1.mp4");
    let v2_path = dir.join("v2.mp4");
    let srt_path = dir.join("sub.srt");

    run_ffmpeg(&[
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=320x180:rate=24",
        "-t",
        "3",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        mp4_path.to_str().unwrap(),
    ]);
    std::fs::copy(&mp4_path, &v2_path).expect("copy v1.mp4 to v2.mp4");
    write_srt(&srt_path, "Stremio Test Subtitle");

    let mut mpv = MpvEngine::open(false).expect("MpvEngine::open(false)");

    // Unsafe URLs (plain HTTP / loopback) must be rejected by MpvEngine security checks.
    assert!(
        mpv.load("http://127.0.0.1:8080/v1.mp4").is_err(),
        "plain http:// stream URL must be rejected"
    );
    assert!(
        mpv.set_stream_referer(Some("http://127.0.0.1/")).is_err(),
        "plain http:// referer must be rejected"
    );

    mpv.set_stream_referer(Some("https://addon.example.com/"))
        .expect("set_stream_referer");
    assert_eq!(
        mpv.get_prop("referrer").as_deref(),
        Some("https://addon.example.com/")
    );

    mpv.load(mp4_path.to_str().unwrap()).expect("load v1.mp4");
    assert!(wait_until_file_loaded(&mut mpv), "v1.mp4 must load");

    mpv.add_external_subtitle(srt_path.to_str().unwrap())
        .expect("add_external_subtitle sub.srt");
    mpv.poll_events(0.15);

    let subs = mpv.subtitle_tracks();
    assert!(
        !subs.is_empty(),
        "external .srt subtitle must be registered in subtitle_tracks()"
    );

    mpv.seek_seconds(1.5).expect("seek v1.mp4 to 1.5s");
    mpv.poll_events(0.15);

    let rgba = mpv
        .render_rgba_frame(320, 180)
        .expect("render_rgba_frame(320, 180)");
    assert_eq!(rgba.len(), 320 * 180 * 4);
    assert!(
        rgba.as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 0 || px[1] > 0 || px[2] > 0),
        "rendered RGBA frame must contain non-black video pixels"
    );

    // Switch stream variant to v2.mp4 and restore playback position.
    mpv.load(v2_path.to_str().unwrap()).expect("load v2.mp4");
    assert!(wait_until_file_loaded(&mut mpv), "v2.mp4 must load");
    mpv.seek_seconds(1.5).expect("seek v2.mp4 to 1.5s");
    mpv.poll_events(0.15);

    let pos = mpv.time_pos().expect("time_pos after variant switch");
    assert!(
        pos >= 1.0,
        "playback position must be preserved >= 1.0s after variant switch, got {pos}"
    );
    assert_eq!(
        mpv.get_prop("referrer").as_deref(),
        Some("https://addon.example.com/"),
        "stream referrer must persist across variant switch"
    );

    drop(mpv);
    let _ = std::fs::remove_dir_all(&dir);
}
