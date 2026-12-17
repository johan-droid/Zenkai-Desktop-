// Live 4K/1080p GPU enhancement benchmark harness (audit evidence)
use std::time::Instant;
use zenkai_gpu::{Anime4kPreset, LiveGpuUpscaler, UpscaleKind};

fn main() {
    let mut up = LiveGpuUpscaler::init_sync().expect("GPU init");
    println!("adapter={}", up.adapter_name);
    for &(w, h) in &[(1280u32, 720u32), (1920, 1080), (2560, 1440), (3840, 2160)] {
        let frames = 30;
        let src = vec![128u8; (w * h * 4) as usize];
        // warm-up
        let _ = up.process_rgba(UpscaleKind::Anime4k(Anime4kPreset::Fast), &src, w, h);
        let t0 = Instant::now();
        let mut total_upload = 0.0f64;
        let mut total_shader = 0.0f64;
        let mut total_rb = 0.0f64;
        let mut n = 0;
        for _ in 0..frames {
            if let Ok((_, _, _, t)) =
                up.process_rgba(UpscaleKind::Anime4k(Anime4kPreset::Fast), &src, w, h)
            {
                total_upload += t.upload_ms;
                total_shader += t.shader_ms;
                total_rb += t.readback_ms;
                n += 1;
            }
        }
        let e2e_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{w}x{h}: frames={n} avg_upload_ms={:.2} avg_shader_ms={:.2} avg_readback_ms={:.2} e2e_ms_per_frame={:.2} fps={:.1}",
            total_upload / n as f64, total_shader / n as f64, total_rb / n as f64,
            e2e_ms / n as f64, n as f64 / (e2e_ms / 1000.0)
        );
    }
}
