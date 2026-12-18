// Live playback endurance harness: local MP4 via MpvEngine (vo=libmpv + sw render),
// active frame consumption, periodic RSS/decoder stats.
use std::time::Instant;
use zenkai_media::mpv::MpvEngine;
use zenkai_media::MediaEngine;

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find(|l| l.starts_with("VmRSS")).map(|l| {
                l.split_whitespace()
                    .nth(1)
                    .unwrap_or("0")
                    .parse()
                    .unwrap_or(0)
            })
        })
        .unwrap_or(0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect(
        "usage: endurance <file> [secs] [--width W] [--height H] [--hwdec on|off] [--loop]",
    );
    let mut secs: u64 = 180;
    let mut width: u32 = 320;
    let mut height: u32 = 180;
    let mut hwdec: bool = true;
    let mut loop_file: bool = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--width" if i + 1 < args.len() => {
                width = args[i + 1].parse().unwrap_or(320);
                i += 2;
            }
            "--height" if i + 1 < args.len() => {
                height = args[i + 1].parse().unwrap_or(180);
                i += 2;
            }
            "--hwdec" if i + 1 < args.len() => {
                hwdec = args[i + 1] != "off" && args[i + 1] != "false";
                i += 2;
            }
            "--loop" => {
                loop_file = true;
                i += 1;
            }
            val => {
                if let Ok(parsed) = val.parse::<u64>() {
                    secs = parsed;
                }
                i += 1;
            }
        }
    }
    let mut mpv = MpvEngine::open(hwdec).expect("libmpv init");
    mpv.set_prop("ao", "null").ok();
    if loop_file {
        mpv.set_prop("loop-file", "inf").ok();
    }
    mpv.load(path).expect("load");
    let mut loaded = false;
    for _ in 0..600 {
        mpv.poll_events(0.05);
        if mpv.is_file_loaded() {
            loaded = true;
            break;
        }
    }
    assert!(loaded, "fixture failed to load");
    mpv.play().unwrap();
    let t0 = Instant::now();
    let mut rendered = 0u64;
    let mut last_report = t0;
    let mut dropped: f64 = -1.0;
    while t0.elapsed().as_secs() < secs {
        mpv.poll_events(0.01);
        if mpv.render_rgba_frame(width, height).is_ok() {
            rendered += 1;
        }
        if last_report.elapsed().as_secs() >= 30 {
            last_report = Instant::now();
            if let Some(d) = mpv
                .get_prop("vo-drop-frame-count")
                .and_then(|s| s.parse::<f64>().ok())
            {
                dropped = d;
            }
            println!(
                "t={}s pos={:.1}s hwdec={:?} rss_kb={} rendered={} vo_dropped={}",
                t0.elapsed().as_secs(),
                mpv.time_pos().unwrap_or(0.0),
                mpv.hwdec_current(),
                rss_kb(),
                rendered,
                dropped
            );
        }
    }
    if let Some(d) = mpv
        .get_prop("vo-drop-frame-count")
        .and_then(|s| s.parse::<f64>().ok())
    {
        dropped = d;
    }
    println!(
        "SUMMARY secs={} rendered={} vo_dropped={} final_rss_kb={} hwdec={:?}",
        secs,
        rendered,
        dropped,
        rss_kb(),
        mpv.hwdec_current()
    );
}
