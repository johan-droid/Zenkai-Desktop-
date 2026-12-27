//! Hardware capability-based enhancement policy, adaptive resolution guards,
//! and honest, thread-safe pipeline metrics aggregation.
//!
//! All logic in this module is pure and GPU-independent so it can be thoroughly
//! unit-tested headlessly across simulated AMD, Intel, NVIDIA, Apple, and
//! software/virtual adapters without claiming physical hardware verification.

use crate::{Anime4kPreset, GpuAdapterReport};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnhancementPolicy {
    pub upscale_enabled: bool,
    pub recommended_preset: Option<Anime4kPreset>,
    pub adaptive_bypass_reason: Option<String>,
    pub cpu_fallback: bool,
    pub render_cap_width: u32,
    pub render_cap_height: u32,
}

/// Snapshot of real observed pipeline timings and counters.
/// Unavailable measurements stay `None` — never fabricated.
/// Distinguishes wall-clock CPU observation from hardware GPU timestamp execution.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct GpuPipelineMetrics {
    pub frames_processed: u64,
    pub frames_upscaled: u64,
    pub dropped_frames: u64,
    pub adaptive_bypass_count: u64,
    pub preset_changes: u64,
    pub decode_ms: Option<f64>,
    pub upload_ms: Option<f64>,
    pub enhancement_ms: Option<f64>,
    pub readback_ms: Option<f64>,
    pub presentation_handoff_ms: Option<f64>,
    /// True GPU timestamp query time when supported; `None` otherwise.
    pub gpu_execution_ms: Option<f64>,
    /// CPU-observed end-to-end frame wall time.
    pub total_wall_ms: Option<f64>,
    /// Only `true` when physical GPU execution evidence is recorded.
    pub hardware_verified: bool,
    /// Only `true` when the OS compositor confirms actual presentation.
    pub presented_confirmed: bool,
}

impl GpuPipelineMetrics {
    pub fn total_measured_ms(&self) -> f64 {
        self.decode_ms.unwrap_or(0.0)
            + self.upload_ms.unwrap_or(0.0)
            + self.enhancement_ms.unwrap_or(0.0)
            + self.readback_ms.unwrap_or(0.0)
            + self.presentation_handoff_ms.unwrap_or(0.0)
    }
}

#[derive(Default)]
struct MetricsInner {
    frames_processed: u64,
    frames_upscaled: u64,
    dropped_frames: u64,
    adaptive_bypass_count: u64,
    preset_changes: u64,
    last_preset: Option<String>,
    last_decode_ms: Option<f64>,
    last_upload_ms: Option<f64>,
    last_enhancement_ms: Option<f64>,
    last_readback_ms: Option<f64>,
    last_presentation_handoff_ms: Option<f64>,
    last_total_wall_ms: Option<f64>,
}

/// Thread-safe, low-overhead metrics aggregator with no sensitive data.
#[derive(Default)]
pub struct GpuMetricsCollector {
    inner: Mutex<MetricsInner>,
}

impl GpuMetricsCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_bypass(&self, decode_ms: f64, total_wall_ms: f64, adaptive: bool) {
        if let Ok(mut g) = self.inner.lock() {
            g.frames_processed = g.frames_processed.saturating_add(1);
            if adaptive {
                g.adaptive_bypass_count = g.adaptive_bypass_count.saturating_add(1);
            }
            g.last_decode_ms = Some(decode_ms.max(0.0));
            g.last_upload_ms = None;
            g.last_enhancement_ms = None;
            g.last_readback_ms = None;
            g.last_presentation_handoff_ms = None;
            g.last_total_wall_ms = Some(total_wall_ms.max(0.0));
            if total_wall_ms > 41.67 {
                g.dropped_frames = g.dropped_frames.saturating_add(1);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_upscaled_frame(
        &self,
        preset: Anime4kPreset,
        decode_ms: f64,
        upload_ms: f64,
        enhancement_ms: f64,
        readback_ms: f64,
        total_wall_ms: f64,
    ) {
        if let Ok(mut g) = self.inner.lock() {
            g.frames_processed = g.frames_processed.saturating_add(1);
            g.frames_upscaled = g.frames_upscaled.saturating_add(1);
            let p_name = preset.as_str().to_string();
            if g.last_preset.as_deref() != Some(p_name.as_str()) {
                if g.last_preset.is_some() {
                    g.preset_changes = g.preset_changes.saturating_add(1);
                }
                g.last_preset = Some(p_name);
            }
            g.last_decode_ms = Some(decode_ms.max(0.0));
            g.last_upload_ms = Some(upload_ms.max(0.0));
            g.last_enhancement_ms = Some(enhancement_ms.max(0.0));
            g.last_readback_ms = Some(readback_ms.max(0.0));
            g.last_presentation_handoff_ms = None;
            g.last_total_wall_ms = Some(total_wall_ms.max(0.0));
            if total_wall_ms > 41.67 {
                g.dropped_frames = g.dropped_frames.saturating_add(1);
            }
        }
    }

    pub fn snapshot(&self) -> GpuPipelineMetrics {
        let Ok(g) = self.inner.lock() else {
            return GpuPipelineMetrics::default();
        };
        GpuPipelineMetrics {
            frames_processed: g.frames_processed,
            frames_upscaled: g.frames_upscaled,
            dropped_frames: g.dropped_frames,
            adaptive_bypass_count: g.adaptive_bypass_count,
            preset_changes: g.preset_changes,
            decode_ms: g.last_decode_ms,
            upload_ms: g.last_upload_ms,
            enhancement_ms: g.last_enhancement_ms,
            readback_ms: g.last_readback_ms,
            presentation_handoff_ms: g.last_presentation_handoff_ms,
            gpu_execution_ms: None, // wgpu timestamp queries not enabled on live path
            total_wall_ms: g.last_total_wall_ms,
            hardware_verified: false,
            presented_confirmed: false,
        }
    }
}

/// Evaluates whether real-time AI upscaling should engage for the given adapter,
/// source resolution, and user preference. Never promises 4K/8K real-time AI.
pub fn recommend_enhancement_policy(
    adapter: Option<&GpuAdapterReport>,
    src_w: u32,
    src_h: u32,
    user_requested_ai: bool,
    gpu_preference: &str,
    manual_override: bool,
) -> EnhancementPolicy {
    let cap_w = src_w.clamp(16, 1920);
    let cap_h = src_h.clamp(16, 1080);

    if !user_requested_ai {
        return EnhancementPolicy {
            upscale_enabled: false,
            recommended_preset: None,
            adaptive_bypass_reason: Some("disabled_by_user".into()),
            cpu_fallback: false,
            render_cap_width: cap_w,
            render_cap_height: cap_h,
        };
    }

    let Some(ad) = adapter else {
        return EnhancementPolicy {
            upscale_enabled: false,
            recommended_preset: None,
            adaptive_bypass_reason: Some("no_gpu_adapter_detected".into()),
            cpu_fallback: true,
            render_cap_width: cap_w,
            render_cap_height: cap_h,
        };
    };

    let dev_type = ad.device_type.to_ascii_lowercase();
    if !ad.wgsl_compiled
        || !ad.device_initialized
        || dev_type.contains("cpu")
        || dev_type.contains("virtual")
    {
        return EnhancementPolicy {
            upscale_enabled: false,
            recommended_preset: None,
            adaptive_bypass_reason: Some("software_or_unready_adapter".into()),
            cpu_fallback: true,
            render_cap_width: cap_w,
            render_cap_height: cap_h,
        };
    }

    // Adaptive bypass: avoid real-time 2x CNN/shader upscaling on >=1080p unless explicitly overridden.
    if !manual_override && (src_w >= 1920 || src_h >= 1080) {
        return EnhancementPolicy {
            upscale_enabled: false,
            recommended_preset: None,
            adaptive_bypass_reason: Some("adaptive_resolution_cap_1080p_plus".into()),
            cpu_fallback: false,
            render_cap_width: cap_w,
            render_cap_height: cap_h,
        };
    }

    let is_discrete = dev_type.contains("discrete");
    let low_power = gpu_preference.eq_ignore_ascii_case("power-saving");
    let preset = if low_power || !is_discrete {
        Anime4kPreset::Fast
    } else {
        Anime4kPreset::ModeA
    };

    EnhancementPolicy {
        upscale_enabled: true,
        recommended_preset: Some(preset),
        adaptive_bypass_reason: None,
        cpu_fallback: false,
        render_cap_width: cap_w,
        render_cap_height: cap_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_adapter(vendor: u32, device_type: &str, wgsl: bool) -> GpuAdapterReport {
        GpuAdapterReport {
            name: "Simulated GPU".into(),
            vendor,
            device: 0x0001,
            backend: "Vulkan".into(),
            device_type: device_type.into(),
            device_initialized: true,
            buffer_allocated: true,
            wgsl_compiled: wgsl,
        }
    }

    #[test]
    fn discrete_nvidia_amd_and_intel_integrated_select_safe_presets() {
        let nvidia = mock_adapter(0x10de, "DiscreteGpu", true);
        let p_nv = recommend_enhancement_policy(Some(&nvidia), 1280, 720, true, "auto", false);
        assert!(p_nv.upscale_enabled);
        assert_eq!(p_nv.recommended_preset, Some(Anime4kPreset::ModeA));
        assert!(!p_nv.cpu_fallback);

        let amd_lp = mock_adapter(0x1002, "DiscreteGpu", true);
        let p_amd_lp =
            recommend_enhancement_policy(Some(&amd_lp), 1280, 720, true, "power-saving", false);
        assert!(p_amd_lp.upscale_enabled);
        assert_eq!(p_amd_lp.recommended_preset, Some(Anime4kPreset::Fast));

        let intel_igpu = mock_adapter(0x8086, "IntegratedGpu", true);
        let p_intel =
            recommend_enhancement_policy(Some(&intel_igpu), 1280, 720, true, "auto", false);
        assert!(p_intel.upscale_enabled);
        assert_eq!(p_intel.recommended_preset, Some(Anime4kPreset::Fast));

        let p_1080 = recommend_enhancement_policy(Some(&nvidia), 1920, 1080, true, "auto", false);
        assert!(!p_1080.upscale_enabled);
        assert_eq!(
            p_1080.adaptive_bypass_reason.as_deref(),
            Some("adaptive_resolution_cap_1080p_plus")
        );
        let p_1080_ov = recommend_enhancement_policy(Some(&nvidia), 1920, 1080, true, "auto", true);
        assert!(p_1080_ov.upscale_enabled);

        let sw = mock_adapter(0x0000, "Cpu", true);
        let p_sw = recommend_enhancement_policy(Some(&sw), 1280, 720, true, "auto", false);
        assert!(!p_sw.upscale_enabled);
        assert!(p_sw.cpu_fallback);

        let no_wgsl = mock_adapter(0x106b, "IntegratedGpu", false);
        let p_nw = recommend_enhancement_policy(Some(&no_wgsl), 1280, 720, true, "auto", false);
        assert!(!p_nw.upscale_enabled);
        assert!(p_nw.cpu_fallback);
    }

    #[test]
    fn collector_tracks_stages_drops_bypasses_and_honest_none_fields() {
        let c = GpuMetricsCollector::new();
        c.record_upscaled_frame(Anime4kPreset::Fast, 2.0, 1.5, 6.5, 3.0, 13.0);
        c.record_upscaled_frame(Anime4kPreset::ModeA, 2.0, 2.0, 45.0, 4.0, 53.0);
        c.record_bypass(1.5, 1.6, true);

        let snap = c.snapshot();
        assert_eq!(snap.frames_processed, 3);
        assert_eq!(snap.frames_upscaled, 2);
        assert_eq!(snap.preset_changes, 1);
        assert_eq!(snap.adaptive_bypass_count, 1);
        assert_eq!(snap.dropped_frames, 1);
        assert_eq!(snap.gpu_execution_ms, None);
        assert_eq!(snap.presentation_handoff_ms, None);
        assert!(!snap.hardware_verified);
        assert!(!snap.presented_confirmed);
        assert!((snap.total_measured_ms() - 1.5).abs() < 1e-6);
    }
}
