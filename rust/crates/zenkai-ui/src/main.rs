mod bridge;
mod webview;

use anyhow::Context;
use std::path::{Path, PathBuf};
use zenkai_core::os_hooks::{register_linux_protocol_handler, try_forward_to_running_instance};
use zenkai_core::platform::probe_platform_capabilities;
use zenkai_core::{init_tracing, Storage};
use zenkai_gpu::{
    benchmark_anime4k_cnn_x2m, benchmark_sobel_2x_frames, probe_gpu,
    upscale_single_frame_cnn_x2m_profiled, upscale_single_frame_preset, Anime4kPreset,
    LiveGpuUpscaler, UpscaleKind,
};
use zenkai_media::libmpv_available;
use zenkai_media::mpv::MpvEngine;
use zenkai_media::MediaEngine;

pub(crate) const APP_VERSION: &str = match option_env!("ZENKAI_BUILD_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

/// Primary update-trust anchor for THIS binary (Phase 8.4 strict policy).
///
/// A release build (debug assertions off) without the ceremony key
/// (`ZENKAI_UPDATE_PUBLIC_KEY_B64`) FAILS TO COMPILE. The development
/// fallback key can only anchor a build that is a debug build or explicitly
/// opted in via `ZENKAI_UPDATE_ALLOW_DEV_KEY=1` at compile time, so a
/// dev/test key can never silently become a production trust anchor.
pub const UPDATE_TRUST_PRIMARY_KEY: &str = match option_env!("ZENKAI_UPDATE_PUBLIC_KEY_B64") {
    Some(k) if !k.is_empty() => k,
    _ => {
        if cfg!(debug_assertions) {
            // Debug builds are development artifacts by definition.
            zenkai_core::updater::DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64
        } else {
            // The dev-key opt-in must be an explicit `1` or `true`. Anything
            // else — including `0`, `false`, `no`, or an arbitrary non-empty
            // string — fails the build, so a loosely-set CI switch can never
            // silently enable the development fallback trust key.
            match option_env!("ZENKAI_UPDATE_ALLOW_DEV_KEY") {
                Some(v) if !v.is_empty() => match v.as_bytes() {
                    b"1" | b"true" => zenkai_core::updater::DEV_FALLBACK_UPDATE_PUBLIC_KEY_B64,
                    _ => panic!(
                        "zenkai updater: no release signing key embedded. Set \
                         ZENKAI_UPDATE_PUBLIC_KEY_B64=<ceremony public key> for release builds, or \
                         ZENKAI_UPDATE_ALLOW_DEV_KEY=1 to accept the development fallback key."
                    ),
                },
                _ => panic!(
                    "zenkai updater: no release signing key embedded. Set \
                     ZENKAI_UPDATE_PUBLIC_KEY_B64=<ceremony public key> for release builds, or \
                     ZENKAI_UPDATE_ALLOW_DEV_KEY=1 to accept the development fallback key."
                ),
            }
        }
    }
};

/// Optional previous-generation key for rotation windows (compile-time).
const UPDATE_TRUST_PREVIOUS_KEY: Option<&str> =
    option_env!("ZENKAI_UPDATE_PREVIOUS_PUBLIC_KEY_B64");

/// The trust keyring this binary verifies update manifests against.
pub(crate) fn update_trust_keyring() -> Vec<&'static str> {
    let mut keys = vec![UPDATE_TRUST_PRIMARY_KEY];
    if let Some(prev) = UPDATE_TRUST_PREVIOUS_KEY {
        if !prev.trim().is_empty() {
            keys.push(prev);
        }
    }
    keys
}

// ---------------------------------------------------------------------------
// Signed update flow (CLI path exercised end-to-end by updater_e2e.sh).
// ---------------------------------------------------------------------------

/// Anti-replay state file, shared by the CLI `--apply-update` flow and the GUI
/// updater so both flows consume from the same monotonic sequence space.
fn update_state_path(db_dir: &Path) -> PathBuf {
    db_dir.join("update-state.json")
}

/// Reads the last consumed anti-replay manifest sequence. Fail-closed: a
/// corrupt or unreadable state file is an ERROR (the caller aborts the update)
/// rather than silently resetting the sequence to 0, which would widen the
/// replay window after a crash mid-write.
pub(crate) fn read_update_state_seq(db_dir: &Path) -> anyhow::Result<u64> {
    let path = update_state_path(db_dir);
    match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str::<serde_json::Value>(&s)
            .ok()
            .and_then(|v| v.get("last_seq").and_then(|x| x.as_u64()))
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "corrupt update state file {}; delete it only if no update was ever installed",
                    path.display()
                )
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(anyhow::Error::from(e).context(format!("reading {}", path.display()))),
    }
}

/// Persists the anti-replay sequence atomically (temp file + rename) so a
/// crash mid-write can never leave a truncated state file behind.
fn persist_update_state_seq(db_dir: &Path, seq: u64, version: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(db_dir)?;
    let path = update_state_path(db_dir);
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write as _;
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        serde_json::to_writer(
            &mut f,
            &serde_json::json!({ "last_seq": seq, "version": version }),
        )?;
        f.flush()?;
        f.get_ref().sync_all().ok();
    }
    std::fs::rename(&tmp, &path)
        .with_context(|| format!("atomically persisting {}", path.display()))
}

/// Default application data directory (parent of the SQLite database path).
fn app_data_dir() -> PathBuf {
    Storage::default_db_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SignedUpdateInstallOutcome {
    Installed { version: String },
    RolledBack { version: String },
}

pub(crate) fn install_verified_update_to_target(
    manifest: &zenkai_core::updater::SignedReleaseManifest,
    staged_file: &Path,
    db_dir: &Path,
    target: &Path,
) -> anyhow::Result<SignedUpdateInstallOutcome> {
    use zenkai_core::updater::{
        resolve_manifest_package_format, run_staged_archive_update_with_health_check,
        run_staged_update_with_health_check, verify_staged_binary_sha256, UpdatePackageFormat,
    };

    let format = resolve_manifest_package_format(manifest)?;
    verify_staged_binary_sha256(staged_file, &manifest.sha256)?;

    let health_db = db_dir.to_path_buf();
    let health_check = move |active: &Path| -> bool {
        if matches!(
            format,
            UpdatePackageFormat::TarGz | UpdatePackageFormat::Zip
        ) {
            let Some(dir) = active.parent() else {
                return false;
            };
            if !dir.join("renderer").join("index.html").is_file() {
                return false;
            }
        }
        std::process::Command::new(active)
            .arg("--self-check")
            .arg("--data-dir")
            .arg(&health_db)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    let healthy = match format {
        UpdatePackageFormat::TarGz | UpdatePackageFormat::Zip => {
            run_staged_archive_update_with_health_check(
                staged_file,
                manifest,
                target,
                health_check,
            )?
        }
        UpdatePackageFormat::RawBinary => run_staged_update_with_health_check(
            staged_file,
            target,
            &manifest.version,
            health_check,
        )?,
    };
    if !healthy {
        return Ok(SignedUpdateInstallOutcome::RolledBack {
            version: manifest.version.clone(),
        });
    }
    persist_update_state_seq(db_dir, manifest.manifest_seq, &manifest.version)?;
    Ok(SignedUpdateInstallOutcome::Installed {
        version: manifest.version.clone(),
    })
}

fn install_verified_update(
    manifest: &zenkai_core::updater::SignedReleaseManifest,
    staged_file: &Path,
    db_dir: &Path,
) -> anyhow::Result<SignedUpdateInstallOutcome> {
    let target = std::env::current_exe()?;
    install_verified_update_to_target(manifest, staged_file, db_dir, &target)
}

/// GUI install flow, part 1: download the artifact from the signed manifest's
fn cli_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|p| args.get(p + 1))
        .cloned()
}

/// Full signed-update application flow: verify manifest signature with the
/// embedded public key (platform/arch, expiry, anti-downgrade, anti-replay),
/// verify artifact SHA-256, stage + activate with automatic rollback on a
/// failed health check, then persist the anti-replay sequence only on success.
fn apply_signed_update_cli(args: &[String]) -> anyhow::Result<()> {
    use zenkai_core::updater::verify_signed_manifest_with_keys;
    let manifest_path = std::path::PathBuf::from(
        cli_flag_value(args, "--manifest")
            .ok_or_else(|| anyhow::anyhow!("--apply-update requires --manifest <file>"))?,
    );
    let signature_path = std::path::PathBuf::from(
        cli_flag_value(args, "--signature")
            .ok_or_else(|| anyhow::anyhow!("--apply-update requires --signature <file>"))?,
    );
    let asset_path = std::path::PathBuf::from(
        cli_flag_value(args, "--asset")
            .ok_or_else(|| anyhow::anyhow!("--apply-update requires --asset <file>"))?,
    );

    let manifest_json = std::fs::read(&manifest_path)
        .with_context(|| format!("reading manifest {}", manifest_path.display()))?;
    let signature_b64 = std::fs::read_to_string(&signature_path)
        .with_context(|| format!("reading signature {}", signature_path.display()))?;
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;

    // Anti-replay sequence state lives in the app data directory, shared with
    // the GUI updater; a corrupt state file is fail-closed.
    let db_dir = match cli_flag_value(args, "--data-dir") {
        Some(d) => std::path::PathBuf::from(d),
        None => app_data_dir(),
    };
    std::fs::create_dir_all(&db_dir)?;
    let last_seq = read_update_state_seq(&db_dir)?;

    let manifest = verify_signed_manifest_with_keys(
        &manifest_json,
        signature_b64.trim(),
        &update_trust_keyring(),
        APP_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        now_unix,
        last_seq,
    )?;
    println!(
        "manifest verified: version={} seq={} asset={}",
        manifest.version, manifest.manifest_seq, manifest.asset_name
    );

    // Signature verification happened BEFORE any installation step; the shared
    // installer re-verifies the artifact digest, activates, health-checks and
    // rolls back — the exact code path the GUI updater uses.
    let target = std::env::current_exe()?;
    match install_verified_update(&manifest, &asset_path, &db_dir)? {
        SignedUpdateInstallOutcome::Installed { version } => {
            println!("artifact SHA-256 verified");
            println!(
                "update applied: version={version} active={}",
                target.display()
            );
            Ok(())
        }
        SignedUpdateInstallOutcome::RolledBack { .. } => {
            anyhow::bail!("update health check failed; previous version restored from backup")
        }
    }
}

fn main() -> anyhow::Result<()> {
    init_tracing();
    let rt = tokio::runtime::Runtime::new()?;

    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "zenkai-ui {APP_VERSION}\n\
             Usage: zenkai-ui [OPTIONS]\n\n\
             Options:\n\
               --help, -h                  Print this help message and exit\n\
               --version                   Print version and exit\n\
               --probe                     Probe GPU adapters, libmpv, and platform capabilities\n\
               --self-check [--data-dir D] Verify SQLite storage integrity and exit\n\
               --playback-smoke <path|url> Decode and verify a non-black video frame via libmpv\n\
               --apply-update --manifest M --signature S --asset A [--data-dir D]\n\
               --route <path>              Start GUI on an initial app route\n\
               --data-dir <dir>            Use an isolated application data directory\n\
               --gpu-bench | --realtime-bench [secs] | --playback-matrix [secs] | --soak-720p [secs]"
        );
        return Ok(());
    }

    if args.iter().any(|a| a == "--probe") {
        let gpus = rt.block_on(probe_gpu())?;
        for g in &gpus {
            println!(
                "GPU: {} vendor=0x{:04x} device=0x{:04x} backend={} type={} init={} buf={} wgsl={}",
                g.name,
                g.vendor,
                g.device,
                g.backend,
                g.device_type,
                g.device_initialized,
                g.buffer_allocated,
                g.wgsl_compiled
            );
        }
        println!("libmpv_available={}", libmpv_available());
        println!("platform={:?}", probe_platform_capabilities());
        return Ok(());
    }

    // ---- Update CLI: signed-manifest application flow ----
    // Ceremony and threat model: docs/reports/PHASE_8_3_UPDATER_SECURITY.md
    if args.iter().any(|a| a == "--version") {
        println!("zenkai-ui {APP_VERSION}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-check") {
        let db = match cli_flag_value(&args, "--data-dir") {
            Some(d) => std::path::PathBuf::from(d).join("zenkai.db"),
            None => Storage::default_db_path(),
        };
        let (storage, recovered) = Storage::open_file_with_recovery(&db)?;
        if !storage.quick_check()? {
            anyhow::bail!(
                "self-check failed: SQLite quick_check reported corruption at {}",
                db.display()
            );
        }
        println!(
            "self-check ok version={APP_VERSION} db={} recovered={recovered}",
            db.display()
        );
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--playback-smoke") {
        let raw_media_path = args
            .get(pos + 1)
            .ok_or_else(|| anyhow::anyhow!("--playback-smoke requires a media file path"))?;
        let media_path = if raw_media_path.starts_with("http://")
            || raw_media_path.starts_with("https://")
            || raw_media_path.starts_with("file://")
        {
            raw_media_path.clone()
        } else {
            let p = Path::new(raw_media_path);
            if p.exists() {
                std::fs::canonicalize(p)?.to_string_lossy().into_owned()
            } else {
                raw_media_path.clone()
            }
        };
        let mut mpv = MpvEngine::open(false)?;
        mpv.set_prop("ao", "null")?;
        mpv.load(&media_path)?;
        let load_deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !mpv.is_file_loaded() && std::time::Instant::now() < load_deadline {
            mpv.poll_events(0.05);
            if let zenkai_media::PlaybackState::Error(msg) = mpv.state() {
                anyhow::bail!("native playback smoke error: {msg}");
            }
        }
        anyhow::ensure!(
            mpv.is_file_loaded(),
            "native playback smoke timed out waiting for file load"
        );
        let mut rendered = Vec::new();
        let mut non_black = false;
        let render_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < render_deadline {
            mpv.poll_events(0.025);
            if let Ok(rgba) = mpv.render_rgba_frame(320, 180) {
                if rgba.len() == 320 * 180 * 4
                    && rgba
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|px| px[0] > 0 || px[1] > 0 || px[2] > 0)
                {
                    rendered = rgba;
                    non_black = true;
                    break;
                }
            }
        }
        anyhow::ensure!(
            non_black,
            "native playback smoke did not produce a non-black decoded frame"
        );
        println!(
            "playback-smoke ok width=320 height=180 bytes={} hwdec={:?}",
            rendered.len(),
            mpv.hwdec_current()
        );
        return Ok(());
    }
    if args.iter().any(|a| a == "--apply-update") {
        return apply_signed_update_cli(&args);
    }

    if args.get(1).map(String::as_str) == Some("--validate-cnn") && args.len() >= 6 {
        let w: u32 = args[2].parse()?;
        let h: u32 = args[3].parse()?;
        let in_rgba = std::fs::read(&args[4])?;
        let (out_rgba, profile) =
            rt.block_on(upscale_single_frame_cnn_x2m_profiled(&in_rgba, w, h))?;
        std::fs::write(&args[5], &out_rgba)?;
        println!("{}", serde_json::to_string_pretty(&profile)?);
        return Ok(());
    }

    // Usage: --validate-preset <preset> <w> <h> <in.rgba> <out.rgba>
    // Presets: fast | denoise | modeA | modeB | modeC | modeAA
    if args.get(1).map(String::as_str) == Some("--validate-preset") && args.len() >= 7 {
        let preset = Anime4kPreset::from_mode_str(&args[2])
            .with_context(|| format!("unknown preset '{}'", args[2]))?;
        let w: u32 = args[3].parse()?;
        let h: u32 = args[4].parse()?;
        let in_rgba = std::fs::read(&args[5])?;
        let (out_rgba, ow, oh, ms, vram, passes) =
            rt.block_on(upscale_single_frame_preset(preset, &in_rgba, w, h))?;
        std::fs::write(&args[6], &out_rgba)?;
        println!(
            "{}",
            serde_json::json!({
                "preset": preset.as_str(),
                "input": format!("{w}x{h}"),
                "output": format!("{ow}x{oh}"),
                "gpu_ms": ms,
                "est_vram_bytes": vram,
                "passes": passes,
            })
        );
        return Ok(());
    }

    if std::env::args().any(|a| a == "--gpu-bench") {
        let mut sobel_results = Vec::new();
        let mut cnn_results = Vec::new();
        let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
        if f720.exists() {
            sobel_results.push(rt.block_on(benchmark_sobel_2x_frames(
                "720p->1440p Sobel2x WGSL",
                f720,
                1280,
                720,
                true,
                30,
            ))?);
            cnn_results.push(rt.block_on(benchmark_anime4k_cnn_x2m(
                "720p->1440p Anime4K CNNx2M",
                f720,
                1280,
                720,
                15,
            ))?);
        }
        let f1080 = Path::new("tests/e2e/fixtures/test-1080p.mp4");
        if f1080.exists() {
            sobel_results.push(rt.block_on(benchmark_sobel_2x_frames(
                "1080p->4K Sobel2x WGSL",
                f1080,
                1920,
                1080,
                true,
                15,
            ))?);
            cnn_results.push(rt.block_on(benchmark_anime4k_cnn_x2m(
                "1080p->4K Anime4K CNNx2M",
                f1080,
                1920,
                1080,
                10,
            ))?);
        }
        let f4k = Path::new("tests/e2e/fixtures/test-4k.mp4");
        if f4k.exists() {
            sobel_results.push(rt.block_on(benchmark_sobel_2x_frames(
                "4K Native 1x Sobel WGSL",
                f4k,
                3840,
                2160,
                false,
                10,
            ))?);
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "sobel2x": sobel_results,
                "anime4k_cnn_x2_m": cnn_results,
            }))?
        );
        return Ok(());
    }

    if let Some(pos) = args.iter().position(|a| a == "--realtime-bench") {
        let soak_secs: u64 = args.get(pos + 1).and_then(|s| s.parse().ok()).unwrap_or(15);
        run_realtime_bench(soak_secs)?;
        return Ok(());
    }

    if let Some(pos) = args.iter().position(|a| a == "--playback-matrix") {
        let soak_secs: u64 = args.get(pos + 1).and_then(|s| s.parse().ok()).unwrap_or(10);
        run_playback_matrix(soak_secs)?;
        return Ok(());
    }

    if let Some(pos) = args.iter().position(|a| a == "--soak-720p") {
        let soak_secs: u64 = args
            .get(pos + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1800);
        let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
        let mut upscaler = LiveGpuUpscaler::init_sync()?;
        let res = bench_realtime_clip_cfg(
            "720p->1440p CNNx2M Long Endurance Soak",
            f720,
            1280,
            720,
            true,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            soak_secs,
        )?;
        println!("{}", serde_json::to_string_pretty(&res)?);
        return Ok(());
    }

    let data_dir_override = cli_flag_value(&args, "--data-dir").map(PathBuf::from);
    if std::env::var("ZENKAI_SCREENSHOT_PATH").is_err()
        && data_dir_override.is_none()
        && try_forward_to_running_instance(&args)
    {
        return Ok(());
    }
    if std::env::var("ZENKAI_SCREENSHOT_PATH").is_err() && data_dir_override.is_none() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = register_linux_protocol_handler(&exe.to_string_lossy());
        }
    }

    let initial_route = cli_flag_value(&args, "--route");
    let disable_startup_update_check =
        std::env::var("ZENKAI_DISABLE_STARTUP_UPDATE_CHECK").as_deref() == Ok("1");
    webview::run_webview_app(
        initial_route,
        disable_startup_update_check,
        data_dir_override,
    )?;
    Ok(())
}

fn read_rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(0)
}

fn read_cpu_ticks() -> u64 {
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|s| {
            let after_comm = s.rsplit_once(')')?.1;
            let fields: Vec<&str> = after_comm.split_whitespace().collect();
            let utime: u64 = fields.get(11)?.parse().ok()?;
            let stime: u64 = fields.get(12)?.parse().ok()?;
            Some(utime + stime)
        })
        .unwrap_or(0)
}

fn read_amd_gpu_busy() -> Option<u64> {
    for entry in std::fs::read_dir("/sys/class/drm").ok()? {
        let p = entry.ok()?.path().join("device/gpu_busy_percent");
        if let Ok(val) = std::fs::read_to_string(p) {
            if let Ok(num) = val.trim().parse::<u64>() {
                return Some(num);
            }
        }
    }
    None
}

fn read_hwmon_temps_c() -> serde_json::Value {
    let mut map = serde_json::Map::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/hwmon") {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = std::fs::read_to_string(p.join("name"))
                .unwrap_or_default()
                .trim()
                .to_string();
            let temp_mc = std::fs::read_to_string(p.join("temp1_input"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok());
            if !name.is_empty() {
                if let Some(mc) = temp_mc {
                    map.insert(name, serde_json::json!(mc / 1000.0));
                }
            }
        }
    }
    serde_json::Value::Object(map)
}

fn bench_realtime_clip(
    label: &str,
    path: &Path,
    src_w: u32,
    src_h: u32,
    upscaler: &mut LiveGpuUpscaler,
    duration_secs: u64,
) -> anyhow::Result<serde_json::Value> {
    bench_realtime_clip_cfg(
        label,
        path,
        src_w,
        src_h,
        true,
        true,
        "anime4k_cnn_x2_m",
        upscaler,
        duration_secs,
    )
}

#[allow(clippy::too_many_arguments)]
fn bench_realtime_clip_cfg(
    label: &str,
    path: &Path,
    src_w: u32,
    src_h: u32,
    hw_decode: bool,
    do_upscale: bool,
    preset: &str,
    upscaler: &mut LiveGpuUpscaler,
    duration_secs: u64,
) -> anyhow::Result<serde_json::Value> {
    let abs = std::fs::canonicalize(path)?;
    let mut mpv = MpvEngine::open(hw_decode)?;
    mpv.set_prop("loop-file", "inf")?;
    mpv.load(&abs.to_string_lossy())?;
    for _ in 0..40 {
        mpv.poll_events(0.05);
        if mpv.is_file_loaded() {
            break;
        }
    }
    anyhow::ensure!(mpv.is_file_loaded(), "clip failed to load");
    let hwdec = mpv.hwdec_current().unwrap_or_default();

    // Warm-up exclusion (Phase 8.4): the first WARMUP_FRAMES decoded frames
    // are discarded from every timing array so shader-pipeline compilation,
    // VAO/texture allocation and VAAPI warm-up are consistently excluded
    // across all matrix rows.
    const WARMUP_FRAMES: usize = 30;

    let mut warmup_seen = 0usize;
    let mut dec_times = Vec::new();
    let mut upload_times = Vec::new();
    let mut shader_times = Vec::new();
    let mut gpu_times = Vec::new();
    let mut rb_times = Vec::new();
    let mut total_times = Vec::new();
    let mut dropped_24fps = 0usize;
    let mut dropped_60fps = 0usize;
    let mut busy_samples = Vec::new();
    let mut checkpoints = Vec::new();
    let rss_start = read_rss_kb();
    let mut rss_peak = rss_start;
    let temps_start = read_hwmon_temps_c();
    let ticks_start = read_cpu_ticks();
    let t_start = std::time::Instant::now();
    let mut next_ckpt_s = 60u64;
    let target = std::time::Duration::from_secs(duration_secs);
    let upscale_kind = if preset.to_ascii_lowercase().contains("cnn") {
        UpscaleKind::Anime4kCnnX2m
    } else if let Some(p) = Anime4kPreset::from_mode_str(preset) {
        UpscaleKind::Anime4k(p)
    } else {
        UpscaleKind::Anime4k(Anime4kPreset::Fast)
    };
    while t_start.elapsed() < target {
        let tf = std::time::Instant::now();
        mpv.poll_events(0.0);
        let td = std::time::Instant::now();
        let rgba = mpv.render_rgba_frame(src_w, src_h)?;
        let dec_ms = td.elapsed().as_secs_f64() * 1000.0;
        if warmup_seen < WARMUP_FRAMES {
            // Warm-up frame: run the full pipeline (so allocations happen) but
            // exclude every measurement from the reported statistics.
            warmup_seen += 1;
            if do_upscale {
                let _ = upscaler.process_rgba(upscale_kind, &rgba, src_w, src_h)?;
            }
            continue;
        }
        if do_upscale {
            let (_out, _dw, _dh, tm) = upscaler.process_rgba(upscale_kind, &rgba, src_w, src_h)?;
            upload_times.push(tm.upload_ms);
            shader_times.push(tm.shader_ms);
            gpu_times.push(tm.upload_and_shader_ms);
            rb_times.push(tm.readback_ms);
        } else {
            upload_times.push(0.0);
            shader_times.push(0.0);
            gpu_times.push(0.0);
            rb_times.push(0.0);
        }
        let tot_ms = tf.elapsed().as_secs_f64() * 1000.0;
        if tot_ms > 41.67 {
            dropped_24fps += 1;
        }
        if tot_ms > 16.67 {
            dropped_60fps += 1;
        }
        dec_times.push(dec_ms);
        total_times.push(tot_ms);
        if total_times.len() % 10 == 0 {
            if let Some(b) = read_amd_gpu_busy() {
                busy_samples.push(b);
            }
        }
        let el_s = t_start.elapsed().as_secs();
        if duration_secs >= 120 && el_s >= next_ckpt_s {
            let cur_rss = read_rss_kb();
            rss_peak = rss_peak.max(cur_rss);
            let cur_temps = read_hwmon_temps_c();
            let cur_fps = total_times.len() as f64 / t_start.elapsed().as_secs_f64();
            let ck = serde_json::json!({
                "t_s": el_s,
                "frames": total_times.len(),
                "fps": (cur_fps * 100.0).round() / 100.0,
                "drops_24fps": dropped_24fps,
                "rss_kb": cur_rss,
                "temps_c": cur_temps,
            });
            eprintln!("SOAK_CKPT {ck}");
            checkpoints.push(ck);
            next_ckpt_s += 60;
        }
    }
    let elapsed_s = t_start.elapsed().as_secs_f64();
    let rss_end = read_rss_kb();
    rss_peak = rss_peak.max(rss_end);
    let temps_end = read_hwmon_temps_c();
    let ticks_end = read_cpu_ticks();
    let cpu_percent = ((ticks_end.saturating_sub(ticks_start) as f64) / 100.0) / elapsed_s * 100.0;
    let n = total_times.len().max(1) as f64;
    let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let mut sorted = total_times.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p99_ms = sorted
        .get(((sorted.len() as f64 * 0.99) as usize).min(sorted.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);
    let max_ms = sorted.last().copied().unwrap_or(0.0);
    let min_fps = if max_ms > 0.0 { 1000.0 / max_ms } else { 0.0 };
    let p1_low_fps = if p99_ms > 0.0 { 1000.0 / p99_ms } else { 0.0 };
    let avg_gpu_busy = if busy_samples.is_empty() {
        None
    } else {
        Some(busy_samples.iter().sum::<u64>() as f64 / busy_samples.len() as f64)
    };
    let (out_w, out_h) = if do_upscale {
        // Anime4K CNNx2M is a 2x pass; the adaptive render cap applies upstream.
        (src_w * 2, src_h * 2)
    } else {
        (src_w, src_h)
    };
    Ok(serde_json::json!({
        "label": label,
        "adapter": upscaler.adapter_name,
        "hwdec": hwdec,
        "decode_path": if hw_decode { "hardware" } else { "software" },
        "upscale": do_upscale,
        "preset": preset,
        "warmup_frames_excluded": WARMUP_FRAMES,
        "includes_readback": true,
        "includes_compositor_presentation": false,
        "input_resolution": format!("{src_w}x{src_h}"),
        "output_resolution": format!("{out_w}x{out_h}"),
        "frames": total_times.len(),
        "elapsed_secs": elapsed_s,
        "effective_fps": n / elapsed_s,
        "min_fps": min_fps,
        "p1_low_fps": p1_low_fps,
        "avg_decode_ms": avg(&dec_times),
        "avg_gpu_upload_ms": avg(&upload_times),
        "avg_gpu_shader_ms": avg(&shader_times),
        "avg_gpu_upload_and_cnn_ms": avg(&gpu_times),
        "avg_gpu_readback_ms": avg(&rb_times),
        "avg_total_frame_ms": avg(&total_times),
        "p99_frame_ms": p99_ms,
        "max_frame_ms": max_ms,
        "dropped_24fps_budget": dropped_24fps,
        "dropped_60fps_budget": dropped_60fps,
        "cpu_percent": cpu_percent,
        "rss_start_kb": rss_start,
        "rss_end_kb": rss_end,
        "rss_peak_kb": rss_peak,
        "temps_start_c": temps_start,
        "temps_end_c": temps_end,
        "avg_gpu_busy_percent": avg_gpu_busy,
        "checkpoints": checkpoints,
    }))
}

fn run_playback_matrix(soak_secs: u64) -> anyhow::Result<()> {
    let mut upscaler = LiveGpuUpscaler::init_sync()?;
    let mut out = Vec::new();
    let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
    let f1080 = Path::new("tests/e2e/fixtures/test-1080p.mp4");
    let f4k = Path::new("tests/e2e/fixtures/test-4k.mp4");
    if f720.exists() {
        out.push(bench_realtime_clip_cfg(
            "720p HW-Decode Baseline (no AI upscale)",
            f720,
            1280,
            720,
            true,
            false,
            "none",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p SW-Decode Baseline (hwdec=no, no AI upscale)",
            f720,
            1280,
            720,
            false,
            false,
            "none",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p->1440p HW-Decode + CNNx2M (AI enabled, known-good config)",
            f720,
            1280,
            720,
            true,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p->1440p SW-Decode (hwdec=no) + CNNx2M (decode fallback)",
            f720,
            1280,
            720,
            false,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "720p->1440p CNNx2M Sustained Soak",
            f720,
            1280,
            720,
            true,
            true,
            "anime4k_cnn_x2_m",
            &mut upscaler,
            soak_secs,
        )?);
    }
    if f1080.exists() {
        out.push(bench_realtime_clip_cfg(
            "1080p HW-Decode Baseline (Adaptive AI Bypass active - NOT AI-upscaled)",
            f1080,
            1920,
            1080,
            true,
            false,
            "none (adaptive bypass)",
            &mut upscaler,
            10,
        )?);
        out.push(bench_realtime_clip_cfg(
            "1080p->4K CNNx2M (Manual Override - AI forced, expected degradation)",
            f1080,
            1920,
            1080,
            true,
            true,
            "anime4k_cnn_x2_m (manual override)",
            &mut upscaler,
            10,
        )?);
    }
    if f4k.exists() {
        out.push(bench_realtime_clip_cfg(
            "4K HW-Decode Baseline (1080p RenderCap, no AI upscale)",
            f4k,
            1920,
            1080,
            true,
            false,
            "none",
            &mut upscaler,
            10,
        )?);
    }
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

fn run_realtime_bench(soak_secs: u64) -> anyhow::Result<()> {
    let mut upscaler = LiveGpuUpscaler::init_sync()?;
    let mut out = Vec::new();
    let f720 = Path::new("tests/e2e/fixtures/test-720p.mp4");
    if f720.exists() {
        out.push(bench_realtime_clip(
            "720p->1440p Anime4K CNNx2M RealTime Soak",
            f720,
            1280,
            720,
            &mut upscaler,
            soak_secs,
        )?);
    }
    let f1080 = Path::new("tests/e2e/fixtures/test-1080p.mp4");
    if f1080.exists() {
        out.push(bench_realtime_clip(
            "1080p->4K Anime4K CNNx2M RealTime",
            f1080,
            1920,
            1080,
            &mut upscaler,
            10,
        )?);
    }
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_trust_keyring_contains_valid_public_keys_only() {
        use base64::Engine as _;
        let keys = update_trust_keyring();
        assert!(!keys.is_empty(), "trust keyring must never be empty");
        assert_eq!(keys[0], UPDATE_TRUST_PRIMARY_KEY);
        for k in keys {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(k.trim())
                .expect("trust key must be valid base64");
            assert_eq!(
                bytes.len(),
                32,
                "trust keys must be PUBLIC Ed25519 keys (32 bytes)"
            );
        }
    }

    #[test]
    fn update_state_seq_round_trips_and_is_fail_closed() {
        let dir = std::env::temp_dir().join(format!("zenkai_seq_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Missing file → 0 (fresh installation).
        assert_eq!(read_update_state_seq(&dir).unwrap(), 0);

        // Round trip.
        persist_update_state_seq(&dir, 42, "1.2.4").unwrap();
        assert_eq!(read_update_state_seq(&dir).unwrap(), 42);

        // Atomic write: no .tmp residue after a successful persist.
        assert!(!update_state_path(&dir).with_extension("json.tmp").exists());

        // Corrupt state file must FAIL (never silently reset the replay seq).
        std::fs::write(update_state_path(&dir), b"{truncated").unwrap();
        assert!(
            read_update_state_seq(&dir).is_err(),
            "corrupt anti-replay state must fail closed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
