use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

pub mod anime4k_cnn;
pub mod anime4k_presets;
pub mod anime4k_runner;
pub mod policy;
pub use anime4k_runner::{upscale_single_frame_preset, Anime4kPreset, Anime4kPresetPipeline};
pub use policy::{
    recommend_enhancement_policy, EnhancementPolicy, GpuMetricsCollector, GpuPipelineMetrics,
};

/// Acceptance-test-only fault injection. Compiled solely with the default-off
/// `test-fault-injection` feature; release/production builds cannot reach it.
#[cfg(feature = "test-fault-injection")]
pub mod test_hooks {
    use std::sync::atomic::{AtomicBool, Ordering};

    static FAIL_INIT: AtomicBool = AtomicBool::new(false);
    static FAIL_RENDER: AtomicBool = AtomicBool::new(false);

    pub fn set(fail_init: bool, fail_render: bool) {
        FAIL_INIT.store(fail_init, Ordering::SeqCst);
        FAIL_RENDER.store(fail_render, Ordering::SeqCst);
    }

    pub(crate) fn init_fails() -> bool {
        FAIL_INIT.load(Ordering::SeqCst)
    }

    pub(crate) fn render_fails() -> bool {
        FAIL_RENDER.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CnnStageProfile {
    pub adapter_name: String,
    pub backend: String,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub texture_bytes_allocated: u64,
    pub upload_ms: f64,
    pub conv_stage_ms: Vec<f64>,
    pub depth_to_space_ms: f64,
    pub overlay_ms: f64,
    pub readback_ms: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CnnBenchReport {
    pub label: String,
    pub model: String,
    pub adapter_name: String,
    pub backend: String,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub frames: usize,
    pub gpu_upload_and_shader_ms: f64,
    pub gpu_with_readback_ms: f64,
    pub ms_per_frame_gpu: f64,
    pub mae_vs_bilinear: f64,
    pub psnr_vs_bilinear_db: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuAdapterReport {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub backend: String,
    pub device_type: String,
    pub device_initialized: bool,
    pub buffer_allocated: bool,
    pub wgsl_compiled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameBenchReport {
    pub label: String,
    pub adapter_name: String,
    pub backend: String,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub frames: usize,
    pub cpu_ms: f64,
    pub gpu_upload_and_shader_ms: f64,
    pub gpu_with_readback_ms: f64,
    pub ms_per_frame_gpu: f64,
}

const ANIME4K_PROBE_WGSL: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4<f32>(pos[idx], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.1, 0.2, 0.3, 1.0);
}
"#;

/// Pass 1: Extract Rec.709 Luma + Sobel edge gradients into Rgba16Float feature map.
const ANIME4K_GRADIENT_WGSL: &str = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var grad_tex: texture_storage_2d<rgba16float, write>;

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src_tex);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let xm = max(x - 1, 0);
    let xp = min(x + 1, i32(dims.x) - 1);
    let ym = max(y - 1, 0);
    let yp = min(y + 1, i32(dims.y) - 1);

    let tl = luma(textureLoad(src_tex, vec2(xm, ym), 0).rgb);
    let tc = luma(textureLoad(src_tex, vec2(x,  ym), 0).rgb);
    let tr = luma(textureLoad(src_tex, vec2(xp, ym), 0).rgb);
    let ml = luma(textureLoad(src_tex, vec2(xm, y),  0).rgb);
    let mc = luma(textureLoad(src_tex, vec2(x,  y),  0).rgb);
    let mr = luma(textureLoad(src_tex, vec2(xp, y),  0).rgb);
    let bl = luma(textureLoad(src_tex, vec2(xm, yp), 0).rgb);
    let bc = luma(textureLoad(src_tex, vec2(x,  yp), 0).rgb);
    let br = luma(textureLoad(src_tex, vec2(xp, yp), 0).rgb);

    let gx = -tl - 2.0 * ml - bl + tr + 2.0 * mr + br;
    let gy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
    let mag = sqrt(gx * gx + gy * gy);
    textureStore(grad_tex, vec2(x, y), vec4<f32>(mc, gx, gy, mag));
}
"#;

/// Pass 2: Directional 2x edge-thinning + anti-ringing clamp upscale to 2x target texture.
const ANIME4K_UPSCALE_2X_WGSL: &str = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var grad_tex: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dims = textureDimensions(dst_tex);
    if (gid.x >= dst_dims.x || gid.y >= dst_dims.y) { return; }
    let src_dims = textureDimensions(src_tex);

    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dst_dims);
    let fcoord = uv * vec2<f32>(src_dims) - 0.5;
    let p0 = vec2<i32>(floor(fcoord));
    let frac = fcoord - vec2<f32>(p0);

    let max_p = vec2<i32>(src_dims) - 1;
    let c00 = textureLoad(src_tex, clamp(p0, vec2(0), max_p), 0);
    let c10 = textureLoad(src_tex, clamp(p0 + vec2(1, 0), vec2(0), max_p), 0);
    let c01 = textureLoad(src_tex, clamp(p0 + vec2(0, 1), vec2(0), max_p), 0);
    let c11 = textureLoad(src_tex, clamp(p0 + vec2(1, 1), vec2(0), max_p), 0);

    let bilinear = mix(mix(c00, c10, frac.x), mix(c01, c11, frac.x), frac.y);
    let g = textureLoad(grad_tex, clamp(p0, vec2(0), max_p), 0);

    let min_c = min(min(c00, c10), min(c01, c11));
    let max_c = max(max(c00, c10), max(c01, c11));

    // Edge-guided thin/sharpen boost bounded by neighborhood extrema to prevent halo ringing
    let strength = clamp(g.a * 0.45, 0.0, 0.35);
    let center = textureLoad(src_tex, clamp(p0, vec2(0), max_p), 0);
    let restored = clamp(bilinear + (bilinear - center) * strength, min_c, max_c);
    textureStore(dst_tex, vec2<i32>(gid.xy), vec4<f32>(restored.rgb, 1.0));
}
"#;

pub async fn probe_gpu() -> Result<Vec<GpuAdapterReport>> {
    let instance = wgpu::Instance::default();
    let adapters = instance.enumerate_adapters(wgpu::Backends::all());
    let mut reports = Vec::new();

    for adapter in adapters {
        let info = adapter.get_info();
        let mut report = GpuAdapterReport {
            name: info.name.clone(),
            vendor: info.vendor,
            device: info.device,
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            device_initialized: false,
            buffer_allocated: false,
            wgsl_compiled: false,
        };

        if let Ok((device, _queue)) = adapter
            .request_device(&wgpu::DeviceDescriptor::default(), None)
            .await
        {
            report.device_initialized = true;
            let _buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("zenkai-gpu-probe"),
                size: 1024,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            report.buffer_allocated = true;

            let _shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("anime4k-probe-wgsl"),
                source: wgpu::ShaderSource::Wgsl(ANIME4K_PROBE_WGSL.into()),
            });
            report.wgsl_compiled = true;
        }
        reports.push(report);
    }

    if reports.is_empty() {
        anyhow::bail!("No wgpu adapters found");
    }
    Ok(reports)
}

pub fn decode_sample_frames(
    video_path: &Path,
    width: u32,
    height: u32,
    max_frames: usize,
) -> Result<Vec<Vec<u8>>> {
    let out = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-i",
            video_path.to_str().context("invalid video path")?,
            "-frames:v",
            &max_frames.to_string(),
            "-vf",
            &format!("scale={width}:{height}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .output()
        .context("failed to execute ffmpeg")?;
    if !out.status.success() {
        anyhow::bail!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    let frame_bytes = (width as usize) * (height as usize) * 4;
    let frames: Vec<Vec<u8>> = out
        .stdout
        .chunks_exact(frame_bytes)
        .map(|c| c.to_vec())
        .collect();
    if frames.is_empty() {
        anyhow::bail!("no decoded frames produced from {}", video_path.display());
    }
    Ok(frames)
}

fn cpu_sharpen_frames(frames: &[Vec<u8>], width: usize, height: usize) -> f64 {
    let start = Instant::now();
    let mut out = vec![0u8; width * height * 4];
    for frame in frames {
        for y in 0..height {
            for x in 0..width {
                let idx = (y * width + x) * 4;
                let lx = x.saturating_sub(1);
                let rx = (x + 1).min(width - 1);
                let uy = y.saturating_sub(1);
                let dy = (y + 1).min(height - 1);
                for ch in 0..3 {
                    let c = frame[idx + ch] as i32;
                    let l = frame[(y * width + lx) * 4 + ch] as i32;
                    let r = frame[(y * width + rx) * 4 + ch] as i32;
                    let u = frame[(uy * width + x) * 4 + ch] as i32;
                    let d = frame[(dy * width + x) * 4 + ch] as i32;
                    out[idx + ch] = (c * 5 - (l + r + u + d)).clamp(0, 255) as u8;
                }
                out[idx + 3] = frame[idx + 3];
            }
        }
    }
    start.elapsed().as_secs_f64() * 1000.0
}

/// Legacy Sobel 2x directional sharpen prototype (NOT neural Anime4K CNN).
pub async fn benchmark_sobel_2x_frames(
    label: &str,
    video_path: &Path,
    src_width: u32,
    src_height: u32,
    scale_2x: bool,
    max_frames: usize,
) -> Result<FrameBenchReport> {
    let frames = decode_sample_frames(video_path, src_width, src_height, max_frames)?;
    let cpu_ms = cpu_sharpen_frames(&frames, src_width as usize, src_height as usize);

    let dst_width = if scale_2x { src_width * 2 } else { src_width };
    let dst_height = if scale_2x { src_height * 2 } else { src_height };

    let instance = wgpu::Instance::default();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })
        .await
        .context("no high-performance wgpu adapter")?;
    let info = adapter.get_info();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default(), None)
        .await
        .context("request_device failed")?;

    let grad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("anime4k-grad"),
        source: wgpu::ShaderSource::Wgsl(ANIME4K_GRADIENT_WGSL.into()),
    });
    let up_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("anime4k-up2x"),
        source: wgpu::ShaderSource::Wgsl(ANIME4K_UPSCALE_2X_WGSL.into()),
    });

    let src_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("src-frame"),
        size: wgpu::Extent3d {
            width: src_width,
            height: src_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let grad_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("grad-frame"),
        size: wgpu::Extent3d {
            width: src_width,
            height: src_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    });
    let dst_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("dst-frame"),
        size: wgpu::Extent3d {
            width: dst_width,
            height: dst_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });

    let grad_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("grad-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba16Float,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    });
    let grad_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("grad-pl"),
        bind_group_layouts: &[&grad_bgl],
        push_constant_ranges: &[],
    });
    let grad_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("grad-pipe"),
        layout: Some(&grad_pl),
        module: &grad_shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let grad_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("grad-bg"),
        layout: &grad_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &src_tex.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &grad_tex.create_view(&Default::default()),
                ),
            },
        ],
    });

    let up_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("up-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
                count: None,
            },
        ],
    });
    let up_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("up-pl"),
        bind_group_layouts: &[&up_bgl],
        push_constant_ranges: &[],
    });
    let up_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("up-pipe"),
        layout: Some(&up_pl),
        module: &up_shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let up_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("up-bg"),
        layout: &up_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &src_tex.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &grad_tex.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(
                    &dst_tex.create_view(&Default::default()),
                ),
            },
        ],
    });

    let gpu_start = Instant::now();
    for frame in &frames {
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &src_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            frame,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(src_width * 4),
                rows_per_image: Some(src_height),
            },
            wgpu::Extent3d {
                width: src_width,
                height: src_height,
                depth_or_array_layers: 1,
            },
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut p1 = encoder.begin_compute_pass(&Default::default());
            p1.set_pipeline(&grad_pipe);
            p1.set_bind_group(0, &grad_bg, &[]);
            p1.dispatch_workgroups(src_width.div_ceil(8), src_height.div_ceil(8), 1);
        }
        {
            let mut p2 = encoder.begin_compute_pass(&Default::default());
            p2.set_pipeline(&up_pipe);
            p2.set_bind_group(0, &up_bg, &[]);
            p2.dispatch_workgroups(dst_width.div_ceil(8), dst_height.div_ceil(8), 1);
        }
        queue.submit(Some(encoder.finish()));
    }
    device.poll(wgpu::Maintain::Wait);
    let gpu_upload_and_shader_ms = gpu_start.elapsed().as_secs_f64() * 1000.0;

    let padded_bpr = (dst_width * 4).div_ceil(256) * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded_bpr * dst_height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let rb_start = Instant::now();
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &dst_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &readback,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(dst_height),
            },
        },
        wgpu::Extent3d {
            width: dst_width,
            height: dst_height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv().context("map_async recv")??;
    let _mapped = slice.get_mapped_range();
    drop(_mapped);
    readback.unmap();
    let gpu_with_readback_ms = gpu_upload_and_shader_ms + rb_start.elapsed().as_secs_f64() * 1000.0;

    let n = frames.len() as f64;
    Ok(FrameBenchReport {
        label: label.to_string(),
        adapter_name: info.name,
        backend: format!("{:?}", info.backend),
        src_width,
        src_height,
        dst_width,
        dst_height,
        frames: frames.len(),
        cpu_ms,
        gpu_upload_and_shader_ms,
        gpu_with_readback_ms,
        ms_per_frame_gpu: gpu_upload_and_shader_ms / n,
    })
}

/// Precompiled genuine Anime4K v3.2 CNN-x2-(M) multi-pass WebGPU pipeline:
/// 8x Conv2d (`rgba16float`) -> DepthToSpace 2x -> Overlay residual blend.
pub struct Anime4kCnnX2m {
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    src_tex: wgpu::Texture,
    pub dst_tex: wgpu::Texture,
    conv_passes: Vec<(wgpu::ComputePipeline, wgpu::BindGroup)>,
    dts_pipe: wgpu::ComputePipeline,
    dts_bg: wgpu::BindGroup,
    overlay_pipe: wgpu::RenderPipeline,
    overlay_bg: wgpu::BindGroup,
    overlay_view: wgpu::TextureView,
}

impl Anime4kCnnX2m {
    pub fn new(device: &wgpu::Device, src_width: u32, src_height: u32) -> Self {
        let dst_width = src_width * 2;
        let dst_height = src_height * 2;

        let make_tex = |label: &str, w: u32, h: u32, fmt: wgpu::TextureFormat, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage,
                view_formats: &[],
            })
        };

        let src_tex = make_tex(
            "cnn-src",
            src_width,
            src_height,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let conv_usage =
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING;
        let conv_texs: Vec<wgpu::Texture> = (0..8)
            .map(|i| {
                make_tex(
                    &format!("cnn-conv-{i}"),
                    src_width,
                    src_height,
                    wgpu::TextureFormat::Rgba16Float,
                    conv_usage,
                )
            })
            .collect();
        let dts_tex = make_tex(
            "cnn-dts",
            dst_width,
            dst_height,
            wgpu::TextureFormat::Rgba16Float,
            conv_usage,
        );
        let dst_tex = make_tex(
            "cnn-dst",
            dst_width,
            dst_height,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
        );

        let ro_tex_entry = |binding: u32, filterable: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: if filterable {
                wgpu::ShaderStages::FRAGMENT
            } else {
                wgpu::ShaderStages::COMPUTE
            },
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let rw_f16_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rgba16Float,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        };

        let conv_views: Vec<wgpu::TextureView> = conv_texs
            .iter()
            .map(|t| t.create_view(&Default::default()))
            .collect();
        let src_view = src_tex.create_view(&Default::default());
        let dts_view = dts_tex.create_view(&Default::default());
        let overlay_view = dst_tex.create_view(&Default::default());

        let build_compute =
            |label: &str, wgsl: &str, inputs: &[&wgpu::TextureView], out: &wgpu::TextureView| {
                let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(wgsl.into()),
                });
                let mut layout_entries = Vec::with_capacity(inputs.len() + 1);
                for idx in 0..inputs.len() {
                    layout_entries.push(ro_tex_entry(idx as u32, false));
                }
                layout_entries.push(rw_f16_entry(inputs.len() as u32));
                let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(label),
                    entries: &layout_entries,
                });
                let mut bg_entries = Vec::with_capacity(inputs.len() + 1);
                for (idx, view) in inputs.iter().enumerate() {
                    bg_entries.push(wgpu::BindGroupEntry {
                        binding: idx as u32,
                        resource: wgpu::BindingResource::TextureView(view),
                    });
                }
                bg_entries.push(wgpu::BindGroupEntry {
                    binding: inputs.len() as u32,
                    resource: wgpu::BindingResource::TextureView(out),
                });
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &bgl,
                    entries: &bg_entries,
                });
                let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(label),
                    bind_group_layouts: &[&bgl],
                    push_constant_ranges: &[],
                });
                let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pl),
                    module: &shader,
                    entry_point: Some("computeMain"),
                    compilation_options: Default::default(),
                    cache: None,
                });
                (pipe, bg)
            };

        let mut conv_passes = Vec::with_capacity(8);
        conv_passes.push(build_compute(
            "cnn-conv-0",
            anime4k_cnn::CNN_X2_M_CONV_SHADERS[0],
            &[&src_view],
            &conv_views[0],
        ));
        for i in 1..7 {
            conv_passes.push(build_compute(
                &format!("cnn-conv-{i}"),
                anime4k_cnn::CNN_X2_M_CONV_SHADERS[i],
                &[&conv_views[i - 1]],
                &conv_views[i],
            ));
        }
        let last_inputs: Vec<&wgpu::TextureView> = conv_views[0..7].iter().collect();
        conv_passes.push(build_compute(
            "cnn-conv-last",
            anime4k_cnn::CNN_X2_M_CONV_SHADERS[7],
            &last_inputs,
            &conv_views[7],
        ));

        let (dts_pipe, dts_bg) = build_compute(
            "cnn-depth-to-space",
            anime4k_cnn::DEPTH_TO_SPACE_WGSL,
            &[&conv_views[7], &conv_views[7], &conv_views[7]],
            &dts_view,
        );

        let ov_vert = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cnn-overlay-vert"),
            source: wgpu::ShaderSource::Wgsl(anime4k_cnn::OVERLAY_VERT_WGSL.into()),
        });
        let ov_frag = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cnn-overlay-frag"),
            source: wgpu::ShaderSource::Wgsl(anime4k_cnn::OVERLAY_FRAG_WGSL.into()),
        });
        let ov_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cnn-linear-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let ov_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cnn-overlay-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                ro_tex_entry(1, true),
                ro_tex_entry(2, true),
            ],
        });
        let overlay_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cnn-overlay-bg"),
            layout: &ov_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&ov_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&dts_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&src_view),
                },
            ],
        });
        let ov_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cnn-overlay-pl"),
            bind_group_layouts: &[&ov_bgl],
            push_constant_ranges: &[],
        });
        let overlay_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cnn-overlay-pipe"),
            layout: Some(&ov_pl),
            vertex: wgpu::VertexState {
                module: &ov_vert,
                entry_point: Some("vert_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &ov_frag,
                entry_point: Some("main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Self {
            src_width,
            src_height,
            dst_width,
            dst_height,
            src_tex,
            dst_tex,
            conv_passes,
            dts_pipe,
            dts_bg,
            overlay_pipe,
            overlay_bg,
            overlay_view,
        }
    }

    pub fn upload_rgba(&self, queue: &wgpu::Queue, rgba: &[u8]) {
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &self.src_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(self.src_width * 4),
                rows_per_image: Some(self.src_height),
            },
            wgpu::Extent3d {
                width: self.src_width,
                height: self.src_height,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn encode_passes(&self, device: &wgpu::Device) -> wgpu::CommandBuffer {
        let mut encoder = device.create_command_encoder(&Default::default());
        for (pipe, bg) in &self.conv_passes {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups(self.src_width.div_ceil(8), self.src_height.div_ceil(8), 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.dts_pipe);
            pass.set_bind_group(0, &self.dts_bg, &[]);
            pass.dispatch_workgroups(self.dst_width.div_ceil(8), self.dst_height.div_ceil(8), 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cnn-overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.overlay_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.overlay_pipe);
            pass.set_bind_group(0, &self.overlay_bg, &[]);
            pass.draw(0..6, 0..1);
        }
        encoder.finish()
    }

    pub fn encode_frame(
        &self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        rgba: &[u8],
    ) -> wgpu::CommandBuffer {
        self.upload_rgba(queue, rgba);
        self.encode_passes(device)
    }

    pub fn readback_rgba(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<(Vec<u8>, f64)> {
        let padded_bpr = (self.dst_width * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cnn-readback"),
            size: (padded_bpr * self.dst_height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let rb_start = Instant::now();
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &self.dst_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &readback,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(self.dst_height),
                },
            },
            wgpu::Extent3d {
                width: self.dst_width,
                height: self.dst_height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv().context("map_async recv")??;
        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((self.dst_width * self.dst_height * 4) as usize);
        for row in 0..self.dst_height as usize {
            let start = row * padded_bpr as usize;
            rgba.extend_from_slice(&mapped[start..start + (self.dst_width as usize * 4)]);
        }
        drop(mapped);
        readback.unmap();
        Ok((rgba, rb_start.elapsed().as_secs_f64() * 1000.0))
    }

    pub fn estimated_vram_bytes(&self) -> u64 {
        let src_px = (self.src_width as u64) * (self.src_height as u64);
        let dst_px = (self.dst_width as u64) * (self.dst_height as u64);
        src_px * 4 + src_px * 8 * 8 + dst_px * 8 + dst_px * 4
    }
}

/// Runs genuine Anime4K CNNx2M on one raw RGBA frame while isolating and timing every pass.
pub async fn upscale_single_frame_cnn_x2m_profiled(
    rgba: &[u8],
    src_width: u32,
    src_height: u32,
) -> Result<(Vec<u8>, CnnStageProfile)> {
    anyhow::ensure!(
        rgba.len() == (src_width as usize) * (src_height as usize) * 4,
        "unexpected input RGBA byte length"
    );
    let instance = wgpu::Instance::default();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })
        .await
        .context("no high-performance wgpu adapter")?;
    let info = adapter.get_info();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default(), None)
        .await
        .context("request_device failed")?;

    let cnn = Anime4kCnnX2m::new(&device, src_width, src_height);
    let total_start = Instant::now();

    let up_start = Instant::now();
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: &cnn.src_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(src_width * 4),
            rows_per_image: Some(src_height),
        },
        wgpu::Extent3d {
            width: src_width,
            height: src_height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::empty());
    device.poll(wgpu::Maintain::Wait);
    let upload_ms = up_start.elapsed().as_secs_f64() * 1000.0;

    let mut conv_stage_ms = Vec::with_capacity(cnn.conv_passes.len());
    for (pipe, bg) in &cnn.conv_passes {
        let t0 = Instant::now();
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups(src_width.div_ceil(8), src_height.div_ceil(8), 1);
        }
        queue.submit(Some(enc.finish()));
        device.poll(wgpu::Maintain::Wait);
        conv_stage_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    let t_dts = Instant::now();
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&cnn.dts_pipe);
        pass.set_bind_group(0, &cnn.dts_bg, &[]);
        pass.dispatch_workgroups(cnn.dst_width.div_ceil(8), cnn.dst_height.div_ceil(8), 1);
    }
    queue.submit(Some(enc.finish()));
    device.poll(wgpu::Maintain::Wait);
    let depth_to_space_ms = t_dts.elapsed().as_secs_f64() * 1000.0;

    let t_ov = Instant::now();
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("cnn-overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &cnn.overlay_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&cnn.overlay_pipe);
        pass.set_bind_group(0, &cnn.overlay_bg, &[]);
        pass.draw(0..6, 0..1);
    }
    queue.submit(Some(enc.finish()));
    device.poll(wgpu::Maintain::Wait);
    let overlay_ms = t_ov.elapsed().as_secs_f64() * 1000.0;

    let (out_rgba, readback_ms) = cnn.readback_rgba(&device, &queue)?;
    let total_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    Ok((
        out_rgba,
        CnnStageProfile {
            adapter_name: info.name,
            backend: format!("{:?}", info.backend),
            src_width,
            src_height,
            dst_width: cnn.dst_width,
            dst_height: cnn.dst_height,
            texture_bytes_allocated: cnn.estimated_vram_bytes(),
            upload_ms,
            conv_stage_ms,
            depth_to_space_ms,
            overlay_ms,
            readback_ms,
            total_ms,
        },
    ))
}

fn bilinear_2x_cpu(src: &[u8], sw: usize, sh: usize) -> Vec<u8> {
    let dw = sw * 2;
    let dh = sh * 2;
    let mut out = vec![255u8; dw * dh * 4];
    for dy in 0..dh {
        let fy = ((dy as f64 + 0.5) / dh as f64) * sh as f64 - 0.5;
        let y0 = (fy.floor() as isize).clamp(0, sh as isize - 1) as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let ty = (fy - fy.floor()).clamp(0.0, 1.0);
        for dx in 0..dw {
            let fx = ((dx as f64 + 0.5) / dw as f64) * sw as f64 - 0.5;
            let x0 = (fx.floor() as isize).clamp(0, sw as isize - 1) as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let tx = (fx - fx.floor()).clamp(0.0, 1.0);
            let di = (dy * dw + dx) * 4;
            for c in 0..3 {
                let p00 = src[(y0 * sw + x0) * 4 + c] as f64;
                let p10 = src[(y0 * sw + x1) * 4 + c] as f64;
                let p01 = src[(y1 * sw + x0) * 4 + c] as f64;
                let p11 = src[(y1 * sw + x1) * 4 + c] as f64;
                let v =
                    (p00 * (1.0 - tx) + p10 * tx) * (1.0 - ty) + (p01 * (1.0 - tx) + p11 * tx) * ty;
                out[di + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn mae_psnr_rgb(a: &[u8], b: &[u8]) -> (f64, f64) {
    let mut sum_abs = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut count = 0usize;
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        for c in 0..3 {
            let d = (pa[c] as f64) - (pb[c] as f64);
            sum_abs += d.abs();
            sum_sq += d * d;
            count += 1;
        }
    }
    let mae = sum_abs / count as f64;
    let mse = (sum_sq / count as f64).max(1e-9);
    let psnr = 10.0 * ((255.0 * 255.0) / mse).log10();
    (mae, psnr)
}

pub async fn benchmark_anime4k_cnn_x2m(
    label: &str,
    video_path: &Path,
    src_width: u32,
    src_height: u32,
    max_frames: usize,
) -> Result<CnnBenchReport> {
    let frames = decode_sample_frames(video_path, src_width, src_height, max_frames)?;
    let instance = wgpu::Instance::default();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })
        .await
        .context("no high-performance wgpu adapter")?;
    let info = adapter.get_info();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default(), None)
        .await
        .context("request_device failed")?;

    let cnn = Anime4kCnnX2m::new(&device, src_width, src_height);
    let gpu_start = Instant::now();
    for frame in &frames {
        let cmd = cnn.encode_frame(&queue, &device, frame);
        queue.submit(Some(cmd));
    }
    device.poll(wgpu::Maintain::Wait);
    let gpu_upload_and_shader_ms = gpu_start.elapsed().as_secs_f64() * 1000.0;

    let dst_width = cnn.dst_width;
    let dst_height = cnn.dst_height;
    let padded_bpr = (dst_width * 4).div_ceil(256) * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("cnn-readback"),
        size: (padded_bpr * dst_height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let rb_start = Instant::now();
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &cnn.dst_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &readback,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(dst_height),
            },
        },
        wgpu::Extent3d {
            width: dst_width,
            height: dst_height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv().context("map_async recv")??;
    let mapped = slice.get_mapped_range();
    let mut cnn_rgba = Vec::with_capacity((dst_width * dst_height * 4) as usize);
    for row in 0..dst_height as usize {
        let start = row * padded_bpr as usize;
        cnn_rgba.extend_from_slice(&mapped[start..start + (dst_width as usize * 4)]);
    }
    drop(mapped);
    readback.unmap();
    let gpu_with_readback_ms = gpu_upload_and_shader_ms + rb_start.elapsed().as_secs_f64() * 1000.0;

    let last_frame = frames
        .last()
        .context("bench_cnn_on_gpu requires at least one input frame")?;
    let bilinear = bilinear_2x_cpu(last_frame, src_width as usize, src_height as usize);
    let (mae_vs_bilinear, psnr_vs_bilinear_db) = mae_psnr_rgb(&cnn_rgba, &bilinear);

    let n = frames.len() as f64;
    Ok(CnnBenchReport {
        label: label.to_string(),
        model: "Anime4K-v3.2-Upscale-CNN-x2-(M)".to_string(),
        adapter_name: info.name,
        backend: format!("{:?}", info.backend),
        src_width,
        src_height,
        dst_width,
        dst_height,
        frames: frames.len(),
        gpu_upload_and_shader_ms,
        gpu_with_readback_ms,
        ms_per_frame_gpu: gpu_upload_and_shader_ms / n,
        mae_vs_bilinear,
        psnr_vs_bilinear_db,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpscaleKind {
    Sobel2x,
    Anime4kCnnX2m,
    Anime4k(Anime4kPreset),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStageTimings {
    pub upload_ms: f64,
    pub shader_ms: f64,
    pub upload_and_shader_ms: f64,
    pub readback_ms: f64,
}

struct CachedSobel2x {
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    src_tex: wgpu::Texture,
    dst_tex: wgpu::Texture,
    grad_pipe: wgpu::ComputePipeline,
    grad_bg: wgpu::BindGroup,
    up_pipe: wgpu::ComputePipeline,
    up_bg: wgpu::BindGroup,
}

impl CachedSobel2x {
    fn new(device: &wgpu::Device, src_w: u32, src_h: u32) -> Self {
        let dst_w = src_w * 2;
        let dst_h = src_h * 2;
        let grad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("live-sobel-grad"),
            source: wgpu::ShaderSource::Wgsl(ANIME4K_GRADIENT_WGSL.into()),
        });
        let up_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("live-sobel-up2x"),
            source: wgpu::ShaderSource::Wgsl(ANIME4K_UPSCALE_2X_WGSL.into()),
        });
        let mk = |label, w, h, fmt, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage,
                view_formats: &[],
            })
        };
        let src_tex = mk(
            "sobel-src",
            src_w,
            src_h,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let grad_tex = mk(
            "sobel-grad",
            src_w,
            src_h,
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
        );
        let dst_tex = mk(
            "sobel-dst",
            dst_w,
            dst_h,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        );
        let ro = |b| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let rw = |b, fmt| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: fmt,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        };
        let grad_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[ro(0), rw(1, wgpu::TextureFormat::Rgba16Float)],
        });
        let up_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[ro(0), ro(1), rw(2, wgpu::TextureFormat::Rgba8Unorm)],
        });
        let grad_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &grad_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &src_tex.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &grad_tex.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let up_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &up_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &src_tex.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &grad_tex.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &dst_tex.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let grad_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&grad_bgl],
            push_constant_ranges: &[],
        });
        let up_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&up_bgl],
            push_constant_ranges: &[],
        });
        let grad_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: Some(&grad_pl),
            module: &grad_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let up_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: Some(&up_pl),
            module: &up_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self {
            src_w,
            src_h,
            dst_w,
            dst_h,
            src_tex,
            dst_tex,
            grad_pipe,
            grad_bg,
            up_pipe,
            up_bg,
        }
    }
}

/// Persistent GPU upscaler reusing compiled WGSL pipelines and staging buffers across frames.
pub struct LiveGpuUpscaler {
    pub adapter_name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    cnn: Option<Anime4kCnnX2m>,
    preset: Option<Anime4kPresetPipeline>,
    sobel: Option<CachedSobel2x>,
    readback_buf: Option<wgpu::Buffer>,
    readback_size: u64,
}

impl LiveGpuUpscaler {
    pub fn init_sync() -> Result<Self> {
        Self::init_sync_with_preference("high-performance")
    }

    pub fn init_sync_with_preference(pref: &str) -> Result<Self> {
        #[cfg(feature = "test-fault-injection")]
        if test_hooks::init_fails() {
            anyhow::bail!("injected GPU shader initialization failure");
        }
        let power_preference = match pref.trim().to_ascii_lowercase().as_str() {
            "power-saving" | "low-power" => wgpu::PowerPreference::LowPower,
            "auto" => wgpu::PowerPreference::None,
            _ => wgpu::PowerPreference::HighPerformance,
        };
        let instance = wgpu::Instance::default();
        let adapter = pollster_block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .context("no wgpu adapter")?;
        let adapter_name = adapter.get_info().name;
        let (device, queue) =
            pollster_block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .context("request_device")?;
        Ok(Self {
            adapter_name,
            device,
            queue,
            cnn: None,
            preset: None,
            sobel: None,
            readback_buf: None,
            readback_size: 0,
        })
    }

    pub fn process_rgba(
        &mut self,
        kind: UpscaleKind,
        rgba: &[u8],
        src_w: u32,
        src_h: u32,
    ) -> Result<(Vec<u8>, u32, u32, FrameStageTimings)> {
        #[cfg(feature = "test-fault-injection")]
        if test_hooks::render_fails() {
            anyhow::bail!("injected GPU shader rendering failure");
        }
        anyhow::ensure!(
            (1..=3840).contains(&src_w) && (1..=2160).contains(&src_h),
            "input dimensions out of bounds: {src_w}x{src_h}"
        );
        anyhow::ensure!(
            rgba.len() == (src_w as usize) * (src_h as usize) * 4,
            "input RGBA length mismatch"
        );
        let t_gpu = Instant::now();
        let (upload_ms, shader_ms, dst_w, dst_h, dst_tex_ref) = match kind {
            UpscaleKind::Anime4kCnnX2m | UpscaleKind::Anime4k(Anime4kPreset::Fast) => {
                if self
                    .cnn
                    .as_ref()
                    .is_none_or(|c| c.src_width != src_w || c.src_height != src_h)
                {
                    self.cnn = Some(Anime4kCnnX2m::new(&self.device, src_w, src_h));
                }
                let cnn = self
                    .cnn
                    .as_ref()
                    .context("CNNx2M pipeline not initialized")?;
                let tu = Instant::now();
                cnn.upload_rgba(&self.queue, rgba);
                self.queue.submit([]);
                self.device.poll(wgpu::Maintain::Wait);
                let up_ms = tu.elapsed().as_secs_f64() * 1000.0;
                let ts = Instant::now();
                let cmd = cnn.encode_passes(&self.device);
                self.queue.submit(Some(cmd));
                self.device.poll(wgpu::Maintain::Wait);
                let sh_ms = ts.elapsed().as_secs_f64() * 1000.0;
                (up_ms, sh_ms, cnn.dst_width, cnn.dst_height, &cnn.dst_tex)
            }
            UpscaleKind::Anime4k(preset) => {
                if self.preset.as_ref().is_none_or(|p| {
                    p.preset != preset || p.src_width != src_w || p.src_height != src_h
                }) {
                    self.preset = Some(Anime4kPresetPipeline::new(
                        &self.device,
                        preset,
                        src_w,
                        src_h,
                    ));
                }
                let p = self
                    .preset
                    .as_ref()
                    .context("Anime4K preset pipeline not initialized")?;
                let tu = Instant::now();
                p.upload_rgba(&self.queue, rgba);
                self.queue.submit([]);
                self.device.poll(wgpu::Maintain::Wait);
                let up_ms = tu.elapsed().as_secs_f64() * 1000.0;
                let ts = Instant::now();
                let cmd = p.encode_passes(&self.device);
                self.queue.submit(Some(cmd));
                self.device.poll(wgpu::Maintain::Wait);
                let sh_ms = ts.elapsed().as_secs_f64() * 1000.0;
                (up_ms, sh_ms, p.dst_width, p.dst_height, &p.dst_tex)
            }
            UpscaleKind::Sobel2x => {
                if self
                    .sobel
                    .as_ref()
                    .is_none_or(|s| s.src_w != src_w || s.src_h != src_h)
                {
                    self.sobel = Some(CachedSobel2x::new(&self.device, src_w, src_h));
                }
                let sb = self
                    .sobel
                    .as_ref()
                    .context("Sobel2x pipeline not initialized")?;
                let tu = Instant::now();
                self.queue.write_texture(
                    wgpu::ImageCopyTexture {
                        texture: &sb.src_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    rgba,
                    wgpu::ImageDataLayout {
                        offset: 0,
                        bytes_per_row: Some(src_w * 4),
                        rows_per_image: Some(src_h),
                    },
                    wgpu::Extent3d {
                        width: src_w,
                        height: src_h,
                        depth_or_array_layers: 1,
                    },
                );
                self.queue.submit([]);
                self.device.poll(wgpu::Maintain::Wait);
                let up_ms = tu.elapsed().as_secs_f64() * 1000.0;
                let ts = Instant::now();
                let mut enc = self.device.create_command_encoder(&Default::default());
                {
                    let mut p = enc.begin_compute_pass(&Default::default());
                    p.set_pipeline(&sb.grad_pipe);
                    p.set_bind_group(0, &sb.grad_bg, &[]);
                    p.dispatch_workgroups(src_w.div_ceil(8), src_h.div_ceil(8), 1);
                }
                {
                    let mut p = enc.begin_compute_pass(&Default::default());
                    p.set_pipeline(&sb.up_pipe);
                    p.set_bind_group(0, &sb.up_bg, &[]);
                    p.dispatch_workgroups(sb.dst_w.div_ceil(8), sb.dst_h.div_ceil(8), 1);
                }
                self.queue.submit(Some(enc.finish()));
                self.device.poll(wgpu::Maintain::Wait);
                let sh_ms = ts.elapsed().as_secs_f64() * 1000.0;
                (up_ms, sh_ms, sb.dst_w, sb.dst_h, &sb.dst_tex)
            }
        };
        let upload_and_shader_ms = t_gpu.elapsed().as_secs_f64() * 1000.0;

        let padded_bpr = (dst_w * 4).div_ceil(256) * 256;
        let needed = (padded_bpr * dst_h) as u64;
        if self.readback_buf.is_none() || self.readback_size < needed {
            self.readback_buf = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("live-upscaler-readback"),
                size: needed,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            self.readback_size = needed;
        }
        let rb = self
            .readback_buf
            .as_ref()
            .context("readback buffer not initialized")?;
        let t_rb = Instant::now();
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: dst_tex_ref,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: rb,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(dst_h),
                },
            },
            wgpu::Extent3d {
                width: dst_w,
                height: dst_h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = rb.slice(0..needed);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv().context("map_async recv")??;
        let mapped = slice.get_mapped_range();
        let mut out = Vec::with_capacity((dst_w * dst_h * 4) as usize);
        for row in 0..dst_h as usize {
            let start = row * padded_bpr as usize;
            out.extend_from_slice(&mapped[start..start + (dst_w as usize * 4)]);
        }
        drop(mapped);
        rb.unmap();
        let readback_ms = t_rb.elapsed().as_secs_f64() * 1000.0;

        Ok((
            out,
            dst_w,
            dst_h,
            FrameStageTimings {
                upload_ms,
                shader_ms,
                upload_and_shader_ms,
                readback_ms,
            },
        ))
    }
}

fn pollster_block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn noop(_: *const ()) {}
    fn clone(p: *const ()) -> RawWaker {
        RawWaker::new(p, &VTABLE)
    }
    const VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    let mut spins: u32 = 0;
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => {
                spins = spins.saturating_add(1);
                if spins < 64 {
                    std::thread::yield_now();
                } else {
                    std::thread::sleep(std::time::Duration::from_micros(50));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_and_initializes_wgpu_adapter() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let reports = rt.block_on(probe_gpu()).expect("wgpu probe");
        assert!(!reports.is_empty());
        assert!(reports
            .iter()
            .any(|r| r.device_initialized && r.buffer_allocated && r.wgsl_compiled));
    }

    #[test]
    fn benchmarks_sobel_and_genuine_anime4k_cnn_x2m_on_gpu() {
        let repo_fixture720 = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/e2e/fixtures/test-720p.mp4");
        let generated_fixture = if repo_fixture720.exists() {
            None
        } else {
            let tmp = std::env::temp_dir()
                .join(format!("zenkai_gpu_bench_720p_{}.mp4", std::process::id()));
            let status = std::process::Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=1280x720:rate=30",
                    "-frames:v",
                    "15",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&tmp)
                .status()
                .expect("test-720p.mp4 missing and ffmpeg unavailable to generate fallback");
            assert!(
                status.success(),
                "ffmpeg failed generating 720p benchmark fixture"
            );
            Some(tmp)
        };
        let fixture720 = generated_fixture
            .as_deref()
            .unwrap_or(repo_fixture720.as_path());
        let rt = tokio::runtime::Runtime::new().unwrap();
        let sobel = rt
            .block_on(benchmark_sobel_2x_frames(
                "Sobel2x 720p->1440p",
                fixture720,
                1280,
                720,
                true,
                15,
            ))
            .expect("720p sobel2x");
        assert_eq!(sobel.dst_width, 2560);
        assert!(sobel.ms_per_frame_gpu > 0.0);

        let cnn = rt
            .block_on(benchmark_anime4k_cnn_x2m(
                "Anime4K CNNx2M 720p->1440p",
                fixture720,
                1280,
                720,
                15,
            ))
            .expect("720p Anime4K CNNx2M");
        println!(
            "CNN_BENCH: {} adapter={} backend={} {:.2}ms/frame mae={:.3} psnr={:.2}dB",
            cnn.model,
            cnn.adapter_name,
            cnn.backend,
            cnn.ms_per_frame_gpu,
            cnn.mae_vs_bilinear,
            cnn.psnr_vs_bilinear_db
        );
        assert_eq!(cnn.dst_width, 2560);
        assert_eq!(cnn.dst_height, 1440);
        if let Some(tmp) = generated_fixture {
            let _ = std::fs::remove_file(tmp);
        }
        assert!(cnn.ms_per_frame_gpu > 0.0);
        assert!(
            cnn.mae_vs_bilinear > 0.05 && cnn.mae_vs_bilinear < 80.0,
            "CNNx2M residual output must actively enhance image without collapsing"
        );
    }

    #[test]
    fn executes_all_anime4k_presets_on_real_gpu() {
        let mut rgba = vec![0u8; 64 * 64 * 4];
        for y in 0..64usize {
            for x in 0..64usize {
                let i = (y * 64 + x) * 4;
                rgba[i] = ((x * 4) % 256) as u8;
                rgba[i + 1] = ((y * 4) % 256) as u8;
                rgba[i + 2] = if (x + y) % 8 < 2 { 230 } else { 40 };
                rgba[i + 3] = 255;
            }
        }
        let mut upscaler = LiveGpuUpscaler::init_sync().expect("wgpu init");
        for preset in [
            Anime4kPreset::Fast,
            Anime4kPreset::Denoise,
            Anime4kPreset::ModeA,
            Anime4kPreset::ModeB,
            Anime4kPreset::ModeC,
            Anime4kPreset::ModeAA,
        ] {
            let (out, w, h, timings) = upscaler
                .process_rgba(UpscaleKind::Anime4k(preset), &rgba, 64, 64)
                .unwrap_or_else(|e| panic!("preset {:?} failed: {e}", preset));
            assert_eq!((w, h), (128, 128));
            assert_eq!(out.len(), 128 * 128 * 4);
            assert!(timings.upload_and_shader_ms > 0.0);
        }
    }

    #[test]
    fn empty_frames_bench_returns_error_instead_of_panicking() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let res = rt.block_on(benchmark_anime4k_cnn_x2m(
            "empty",
            Path::new("/nonexistent/missing.mp4"),
            64,
            64,
            0,
        ));
        assert!(
            res.is_err(),
            "zero-frame / missing input must return an explicit Err instead of panicking"
        );
        let mut upscaler = LiveGpuUpscaler::init_sync().expect("wgpu init");
        let bad =
            upscaler.process_rgba(UpscaleKind::Anime4k(Anime4kPreset::Fast), &[0u8; 4], 64, 64);
        assert!(bad.is_err());
    }
}
