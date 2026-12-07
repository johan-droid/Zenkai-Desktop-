use anyhow::Result;
use std::time::Instant;
use zenkai_gpu::{upscale_single_frame_preset, Anime4kPreset, LiveGpuUpscaler, UpscaleKind};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("fast");
    let preset = Anime4kPreset::from_mode_str(mode)
        .ok_or_else(|| anyhow::anyhow!("Unknown preset: {mode}"))?;
    let w: u32 = args
        .get(2)
        .ok_or_else(|| anyhow::anyhow!("missing w"))?
        .parse()?;
    let h: u32 = args
        .get(3)
        .ok_or_else(|| anyhow::anyhow!("missing h"))?
        .parse()?;
    let in_path = args
        .get(4)
        .ok_or_else(|| anyhow::anyhow!("missing input"))?;
    let out_path = args
        .get(5)
        .ok_or_else(|| anyhow::anyhow!("missing output"))?;
    let bench_frames: usize = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(0);

    let in_rgba = std::fs::read(in_path)?;
    let rt = tokio::runtime::Runtime::new()?;
    let (out_rgba, dst_w, dst_h, cold_gpu_ms, vram_bytes, passes) =
        rt.block_on(upscale_single_frame_preset(preset, &in_rgba, w, h))?;
    std::fs::write(out_path, &out_rgba)?;

    let (warm_upload_ms, warm_shader_ms, warm_readback_ms, adapter_name) = if bench_frames > 0 {
        let mut upscaler = LiveGpuUpscaler::init_sync()?;
        // Warmup run (compile + allocate staging)
        let _ = upscaler.process_rgba(UpscaleKind::Anime4k(preset), &in_rgba, w, h)?;
        let mut sum_up = 0.0;
        let mut sum_shader = 0.0;
        let mut sum_rb = 0.0;
        for _ in 0..bench_frames {
            let (_o, _dw, _dh, t) =
                upscaler.process_rgba(UpscaleKind::Anime4k(preset), &in_rgba, w, h)?;
            sum_up += t.upload_ms;
            sum_shader += t.shader_ms;
            sum_rb += t.readback_ms;
        }
        (
            sum_up / bench_frames as f64,
            sum_shader / bench_frames as f64,
            sum_rb / bench_frames as f64,
            upscaler.adapter_name,
        )
    } else {
        (0.0, 0.0, 0.0, String::new())
    };

    let t0 = Instant::now();
    let _ = t0.elapsed();
    println!(
        "{}",
        serde_json::to_string(&serde_json::json!({
            "preset": preset.as_str(),
            "adapter": adapter_name,
            "src": [w, h],
            "dst": [dst_w, dst_h],
            "passes": passes,
            "vram_bytes": vram_bytes,
            "cold_gpu_ms": cold_gpu_ms,
            "warm_upload_ms": warm_upload_ms,
            "warm_shader_ms": warm_shader_ms,
            "warm_readback_ms": warm_readback_ms,
            "warm_total_ms": warm_upload_ms + warm_shader_ms + warm_readback_ms,
        }))?
    );
    Ok(())
}
