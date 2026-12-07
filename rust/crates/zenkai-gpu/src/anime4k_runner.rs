use crate::anime4k_cnn::{
    CNN_X2_M_CONV_SHADERS, DEPTH_TO_SPACE_WGSL, OVERLAY_FRAG_WGSL, OVERLAY_VERT_WGSL,
};
use crate::anime4k_presets::{
    CLAMP_SHADERS, CNNM_SHADERS, CNNSOFTVL_SHADERS, CNNVL_SHADERS, CNNX2VL_SHADERS,
    DENOISE_CNNX2VL_SHADERS,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Anime4kPreset {
    Fast,
    Denoise,
    ModeA,
    ModeB,
    ModeC,
    ModeAA,
}

impl Anime4kPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Denoise => "denoise",
            Self::ModeA => "modeA",
            Self::ModeB => "modeB",
            Self::ModeC => "modeC",
            Self::ModeAA => "modeAA",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Fast => "Fast (CNNx2M)",
            Self::Denoise => "Denoise (CNNx2VL)",
            Self::ModeA => "Mode A (Restore VL + CNNx2VL)",
            Self::ModeB => "Mode B (Soft VL + CNNx2VL)",
            Self::ModeC => "Mode C (Clamp + Denoise VL)",
            Self::ModeAA => "Mode AA (Ultra + CNNM)",
        }
    }

    pub fn from_mode_str(mode: &str) -> Option<Self> {
        match mode.trim().to_ascii_lowercase().as_str() {
            "fast" | "anime4k_cnn_x2_m" => Some(Self::Fast),
            "denoise" => Some(Self::Denoise),
            "modea" | "mode_a" => Some(Self::ModeA),
            "modeb" | "mode_b" => Some(Self::ModeB),
            "modec" | "mode_c" => Some(Self::ModeC),
            "modeaa" | "mode_aa" => Some(Self::ModeAA),
            _ => None,
        }
    }
}

enum GraphStep {
    Compute {
        pipe: wgpu::ComputePipeline,
        bg: wgpu::BindGroup,
        w: u32,
        h: u32,
    },
    Render {
        pipe: wgpu::RenderPipeline,
        bg: wgpu::BindGroup,
        target: wgpu::TextureView,
    },
}

/// Composable GPU pipeline executing any official Anime4K preset (`Fast`, `Denoise`, `ModeA`, `ModeB`, `ModeC`, `ModeAA`).
pub struct Anime4kPresetPipeline {
    pub preset: Anime4kPreset,
    pub src_width: u32,
    pub src_height: u32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub src_tex: wgpu::Texture,
    pub dst_tex: wgpu::Texture,
    steps: Vec<GraphStep>,
    _textures: Vec<wgpu::Texture>,
    vram_bytes: u64,
}

impl Anime4kPresetPipeline {
    pub fn new(device: &wgpu::Device, preset: Anime4kPreset, src_w: u32, src_h: u32) -> Self {
        let dst_w = src_w * 2;
        let dst_h = src_h * 2;

        let mut b = GraphBuilder::new(device);
        let (src_tex, src_view) = b.make_tex(
            "preset-src",
            src_w,
            src_h,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let (dst_tex, _dst_view) = b.make_tex(
            "preset-dst",
            dst_w,
            dst_h,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
        );

        match preset {
            Anime4kPreset::Fast => {
                b.add_upscale_2x_m(
                    &src_view,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba8Unorm,
                    Some(&dst_tex),
                );
            }
            Anime4kPreset::Denoise => {
                b.add_upscale_2x_vl(
                    "denoise-vl",
                    &DENOISE_CNNX2VL_SHADERS,
                    &src_view,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba8Unorm,
                    Some(&dst_tex),
                );
            }
            Anime4kPreset::ModeA => {
                let clamped = b.add_clamp_highlights(&src_view, src_w, src_h);
                let restored = b.add_restore_vl(
                    "modea-cnnv",
                    &CNNVL_SHADERS,
                    &clamped,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba16Float,
                    None,
                );
                b.add_upscale_2x_vl(
                    "modea-up2x",
                    &CNNX2VL_SHADERS,
                    &restored,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba8Unorm,
                    Some(&dst_tex),
                );
            }
            Anime4kPreset::ModeB => {
                let clamped = b.add_clamp_highlights(&src_view, src_w, src_h);
                let restored = b.add_restore_vl(
                    "modeb-cnnsoft",
                    &CNNSOFTVL_SHADERS,
                    &clamped,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba16Float,
                    None,
                );
                b.add_upscale_2x_vl(
                    "modeb-up2x",
                    &CNNX2VL_SHADERS,
                    &restored,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba8Unorm,
                    Some(&dst_tex),
                );
            }
            Anime4kPreset::ModeC => {
                let clamped = b.add_clamp_highlights(&src_view, src_w, src_h);
                b.add_upscale_2x_vl(
                    "modec-denoise",
                    &DENOISE_CNNX2VL_SHADERS,
                    &clamped,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba8Unorm,
                    Some(&dst_tex),
                );
            }
            Anime4kPreset::ModeAA => {
                let clamped = b.add_clamp_highlights(&src_view, src_w, src_h);
                let restored = b.add_restore_vl(
                    "modeaa-cnnv",
                    &CNNVL_SHADERS,
                    &clamped,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba16Float,
                    None,
                );
                let up2x = b.add_upscale_2x_vl(
                    "modeaa-up2x",
                    &CNNX2VL_SHADERS,
                    &restored,
                    src_w,
                    src_h,
                    wgpu::TextureFormat::Rgba16Float,
                    None,
                );
                b.add_restore_m(
                    "modeaa-cnnm",
                    &CNNM_SHADERS,
                    &up2x,
                    dst_w,
                    dst_h,
                    wgpu::TextureFormat::Rgba8Unorm,
                    Some(&dst_tex),
                );
            }
        }

        let vram_bytes = b.vram_bytes;
        let _textures = b.textures;
        let steps = b.steps;
        Self {
            preset,
            src_width: src_w,
            src_height: src_h,
            dst_width: dst_w,
            dst_height: dst_h,
            src_tex,
            dst_tex,
            steps,
            _textures,
            vram_bytes,
        }
    }

    pub fn pass_count(&self) -> usize {
        self.steps.len()
    }

    pub fn estimated_vram_bytes(&self) -> u64 {
        self.vram_bytes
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
        let mut enc = device.create_command_encoder(&Default::default());
        for step in &self.steps {
            match step {
                GraphStep::Compute { pipe, bg, w, h } => {
                    let mut p = enc.begin_compute_pass(&Default::default());
                    p.set_pipeline(pipe);
                    p.set_bind_group(0, bg, &[]);
                    p.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
                }
                GraphStep::Render { pipe, bg, target } => {
                    let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("preset-overlay"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    p.set_pipeline(pipe);
                    p.set_bind_group(0, bg, &[]);
                    p.draw(0..6, 0..1);
                }
            }
        }
        enc.finish()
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
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preset-readback"),
            size: (padded_bpr * self.dst_height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let rb_start = Instant::now();
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &self.dst_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &buf,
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
        queue.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv().context("map_async recv")??;
        let mapped = slice.get_mapped_range();
        let mut out = Vec::with_capacity((self.dst_width * self.dst_height * 4) as usize);
        for row in 0..self.dst_height as usize {
            let start = row * padded_bpr as usize;
            out.extend_from_slice(&mapped[start..start + (self.dst_width as usize * 4)]);
        }
        drop(mapped);
        buf.unmap();
        Ok((out, rb_start.elapsed().as_secs_f64() * 1000.0))
    }
}

struct GraphBuilder<'a> {
    device: &'a wgpu::Device,
    ov_vert: wgpu::ShaderModule,
    ov_frag: wgpu::ShaderModule,
    ov_sampler: wgpu::Sampler,
    steps: Vec<GraphStep>,
    textures: Vec<wgpu::Texture>,
    vram_bytes: u64,
}

impl<'a> GraphBuilder<'a> {
    fn new(device: &'a wgpu::Device) -> Self {
        let ov_vert = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("preset-ov-vert"),
            source: wgpu::ShaderSource::Wgsl(OVERLAY_VERT_WGSL.into()),
        });
        let ov_frag = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("preset-ov-frag"),
            source: wgpu::ShaderSource::Wgsl(OVERLAY_FRAG_WGSL.into()),
        });
        let ov_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("preset-linear-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            device,
            ov_vert,
            ov_frag,
            ov_sampler,
            steps: Vec::new(),
            textures: Vec::new(),
            vram_bytes: 0,
        }
    }

    fn make_tex(
        &mut self,
        label: &str,
        w: u32,
        h: u32,
        fmt: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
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
        });
        let bpp = match fmt {
            wgpu::TextureFormat::Rgba16Float => 8u64,
            _ => 4u64,
        };
        self.vram_bytes += (w as u64) * (h as u64) * bpp;
        let view = tex.create_view(&Default::default());
        (tex, view)
    }

    fn alloc_f16(&mut self, label: &str, w: u32, h: u32) -> wgpu::TextureView {
        let (tex, view) = self.make_tex(
            label,
            w,
            h,
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
        );
        self.textures.push(tex);
        view
    }

    fn add_compute(
        &mut self,
        label: &str,
        wgsl: &str,
        inputs: &[&wgpu::TextureView],
        out: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) {
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
        let mut layout_entries = Vec::with_capacity(inputs.len() + 1);
        for idx in 0..inputs.len() {
            layout_entries.push(wgpu::BindGroupLayoutEntry {
                binding: idx as u32,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
        }
        layout_entries.push(wgpu::BindGroupLayoutEntry {
            binding: inputs.len() as u32,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rgba16Float,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        });
        let bgl = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &bgl,
            entries: &bg_entries,
        });
        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[&bgl],
                push_constant_ranges: &[],
            });
        let pipe = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                module: &shader,
                entry_point: Some("computeMain"),
                compilation_options: Default::default(),
                cache: None,
            });
        self.steps.push(GraphStep::Compute { pipe, bg, w, h });
    }

    // GPU pass descriptors legitimately exceed the arg-count threshold; keep params flat.
    #[allow(clippy::too_many_arguments)]
    fn add_overlay(
        &mut self,
        label: &str,
        orig: &wgpu::TextureView,
        residual: &wgpu::TextureView,
        out_w: u32,
        out_h: u32,
        fmt: wgpu::TextureFormat,
        existing_target: Option<&wgpu::Texture>,
    ) -> wgpu::TextureView {
        let ro_frag = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let bgl = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    ro_frag(1),
                    ro_frag(2),
                ],
            });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&self.ov_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(residual),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(orig),
                },
            ],
        });
        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[&bgl],
                push_constant_ranges: &[],
            });
        let pipe = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &self.ov_vert,
                    entry_point: Some("vert_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.ov_frag,
                    entry_point: Some("main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: fmt,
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
        let (target_view, ret) = if let Some(ext_tex) = existing_target {
            (
                ext_tex.create_view(&Default::default()),
                ext_tex.create_view(&Default::default()),
            )
        } else {
            let (tex, view) = self.make_tex(
                label,
                out_w,
                out_h,
                fmt,
                wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::STORAGE_BINDING,
            );
            let ret = tex.create_view(&Default::default());
            self.textures.push(tex);
            (view, ret)
        };
        self.steps.push(GraphStep::Render {
            pipe,
            bg,
            target: target_view,
        });
        ret
    }

    fn add_clamp_highlights(
        &mut self,
        input: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) -> wgpu::TextureView {
        let stats_x = self.alloc_f16("clamp-stats-x", w, h);
        let stats_y = self.alloc_f16("clamp-stats-y", w, h);
        let clamped = self.alloc_f16("clamp-out", w, h);
        self.add_compute("clamp-lumi-x", CLAMP_SHADERS[0], &[input], &stats_x, w, h);
        self.add_compute(
            "clamp-lumi-y",
            CLAMP_SHADERS[1],
            &[&stats_x],
            &stats_y,
            w,
            h,
        );
        self.add_compute(
            "clamp-apply",
            CLAMP_SHADERS[2],
            &[input, &stats_y],
            &clamped,
            w,
            h,
        );
        clamped
    }

    #[allow(clippy::too_many_arguments)]
    fn add_restore_vl(
        &mut self,
        label: &str,
        shaders: &[&str; 17],
        input: &wgpu::TextureView,
        w: u32,
        h: u32,
        out_fmt: wgpu::TextureFormat,
        out_target: Option<&wgpu::Texture>,
    ) -> wgpu::TextureView {
        let mut convs = Vec::with_capacity(17);
        for i in 0..17 {
            convs.push(self.alloc_f16(&format!("{label}-c{i}"), w, h));
        }
        self.add_compute(
            &format!("{label}-c0"),
            shaders[0],
            &[input],
            &convs[0],
            w,
            h,
        );
        self.add_compute(
            &format!("{label}-c1"),
            shaders[1],
            &[input],
            &convs[1],
            w,
            h,
        );
        for e in 1..8 {
            let p0 = &convs[2 * (e - 1)];
            let p1 = &convs[2 * (e - 1) + 1];
            self.add_compute(
                &format!("{label}-c{}", 2 * e),
                shaders[2 * e],
                &[p0, p1],
                &convs[2 * e],
                w,
                h,
            );
            self.add_compute(
                &format!("{label}-c{}", 2 * e + 1),
                shaders[2 * e + 1],
                &[p0, p1],
                &convs[2 * e + 1],
                w,
                h,
            );
        }
        let last_inputs: Vec<&wgpu::TextureView> = convs[2..16].iter().collect();
        self.add_compute(
            &format!("{label}-out"),
            shaders[16],
            &last_inputs,
            &convs[16],
            w,
            h,
        );
        self.add_overlay(
            &format!("{label}-ov"),
            input,
            &convs[16],
            w,
            h,
            out_fmt,
            out_target,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn add_restore_m(
        &mut self,
        label: &str,
        shaders: &[&str; 8],
        input: &wgpu::TextureView,
        w: u32,
        h: u32,
        out_fmt: wgpu::TextureFormat,
        out_target: Option<&wgpu::Texture>,
    ) -> wgpu::TextureView {
        let mut convs = Vec::with_capacity(8);
        for i in 0..8 {
            convs.push(self.alloc_f16(&format!("{label}-c{i}"), w, h));
        }
        self.add_compute(
            &format!("{label}-c0"),
            shaders[0],
            &[input],
            &convs[0],
            w,
            h,
        );
        for i in 1..7 {
            self.add_compute(
                &format!("{label}-c{i}"),
                shaders[i],
                &[&convs[i - 1]],
                &convs[i],
                w,
                h,
            );
        }
        let last_inputs: Vec<&wgpu::TextureView> = convs[0..7].iter().collect();
        self.add_compute(
            &format!("{label}-out"),
            shaders[7],
            &last_inputs,
            &convs[7],
            w,
            h,
        );
        self.add_overlay(
            &format!("{label}-ov"),
            input,
            &convs[7],
            w,
            h,
            out_fmt,
            out_target,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn add_upscale_2x_vl(
        &mut self,
        label: &str,
        shaders: &[&str; 17],
        input: &wgpu::TextureView,
        w: u32,
        h: u32,
        out_fmt: wgpu::TextureFormat,
        out_target: Option<&wgpu::Texture>,
    ) -> wgpu::TextureView {
        let mut convs = Vec::with_capacity(17);
        for i in 0..17 {
            convs.push(self.alloc_f16(&format!("{label}-c{i}"), w, h));
        }
        self.add_compute(
            &format!("{label}-c0"),
            shaders[0],
            &[input],
            &convs[0],
            w,
            h,
        );
        self.add_compute(
            &format!("{label}-c1"),
            shaders[1],
            &[input],
            &convs[1],
            w,
            h,
        );
        for e in 1..7 {
            let p0 = &convs[2 * (e - 1)];
            let p1 = &convs[2 * (e - 1) + 1];
            self.add_compute(
                &format!("{label}-c{}", 2 * e),
                shaders[2 * e],
                &[p0, p1],
                &convs[2 * e],
                w,
                h,
            );
            self.add_compute(
                &format!("{label}-c{}", 2 * e + 1),
                shaders[2 * e + 1],
                &[p0, p1],
                &convs[2 * e + 1],
                w,
                h,
            );
        }
        let all_feats: Vec<&wgpu::TextureView> = convs[0..14].iter().collect();
        for k in 0..3 {
            self.add_compute(
                &format!("{label}-last-{k}"),
                shaders[14 + k],
                &all_feats,
                &convs[14 + k],
                w,
                h,
            );
        }
        let dts_out = self.alloc_f16(&format!("{label}-dts"), w * 2, h * 2);
        self.add_compute(
            &format!("{label}-dts"),
            DEPTH_TO_SPACE_WGSL,
            &[&convs[14], &convs[15], &convs[16]],
            &dts_out,
            w * 2,
            h * 2,
        );
        self.add_overlay(
            &format!("{label}-ov"),
            input,
            &dts_out,
            w * 2,
            h * 2,
            out_fmt,
            out_target,
        )
    }

    fn add_upscale_2x_m(
        &mut self,
        input: &wgpu::TextureView,
        w: u32,
        h: u32,
        out_fmt: wgpu::TextureFormat,
        out_target: Option<&wgpu::Texture>,
    ) -> wgpu::TextureView {
        let mut convs = Vec::with_capacity(8);
        for i in 0..8 {
            convs.push(self.alloc_f16(&format!("fast-c{i}"), w, h));
        }
        self.add_compute(
            "fast-c0",
            CNN_X2_M_CONV_SHADERS[0],
            &[input],
            &convs[0],
            w,
            h,
        );
        for i in 1..7 {
            self.add_compute(
                &format!("fast-c{i}"),
                CNN_X2_M_CONV_SHADERS[i],
                &[&convs[i - 1]],
                &convs[i],
                w,
                h,
            );
        }
        let feat_inputs: Vec<&wgpu::TextureView> = convs[0..7].iter().collect();
        self.add_compute(
            "fast-last",
            CNN_X2_M_CONV_SHADERS[7],
            &feat_inputs,
            &convs[7],
            w,
            h,
        );
        let dts_out = self.alloc_f16("fast-dts", w * 2, h * 2);
        self.add_compute(
            "fast-dts",
            DEPTH_TO_SPACE_WGSL,
            &[&convs[7], &convs[7], &convs[7]],
            &dts_out,
            w * 2,
            h * 2,
        );
        self.add_overlay(
            "fast-ov",
            input,
            &dts_out,
            w * 2,
            h * 2,
            out_fmt,
            out_target,
        )
    }
}

pub async fn upscale_single_frame_preset(
    preset: Anime4kPreset,
    rgba: &[u8],
    src_width: u32,
    src_height: u32,
) -> Result<(Vec<u8>, u32, u32, f64, u64, usize)> {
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
        .context("no wgpu adapter")?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default(), None)
        .await?;

    let pipe = Anime4kPresetPipeline::new(&device, preset, src_width, src_height);
    let t0 = Instant::now();
    let cmd = pipe.encode_frame(&queue, &device, rgba);
    queue.submit(Some(cmd));
    device.poll(wgpu::Maintain::Wait);
    let gpu_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let (out, _rb_ms) = pipe.readback_rgba(&device, &queue)?;
    Ok((
        out,
        pipe.dst_width,
        pipe.dst_height,
        gpu_ms,
        pipe.estimated_vram_bytes(),
        pipe.pass_count(),
    ))
}
