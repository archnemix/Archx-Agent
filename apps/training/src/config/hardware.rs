//! Purpose: Hardware execution configuration: compute target, precision mode, workload mode and HardwareExecConfig defaults.

use serde::{Deserialize, Serialize};

/// User-selected hardware compute execution target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ComputeTarget {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

impl ComputeTarget {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Cpu, Self::Gpu];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto · Best Detected Hardware",
            Self::Cpu => "CPU · Multi-Threaded SIMD",
            Self::Gpu => "GPU · WGSL Compute (Vulkan / DX12 / Metal)",
        }
    }
}

/// Numeric precision execution plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PrecisionMode {
    #[default]
    Fp32Strict,
    Bf16MixedPlan,
    Fp16Wgsl,
}

impl PrecisionMode {
    pub const ALL: [Self; 3] = [Self::Fp32Strict, Self::Bf16MixedPlan, Self::Fp16Wgsl];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fp32Strict => "FP32 Master & Compute (Exact)",
            Self::Bf16MixedPlan => "BF16 Weights + FP32 Accumulator",
            Self::Fp16Wgsl => "FP16 WGSL Shader + FP32 Master",
        }
    }

    pub fn activation_bytes_per_elem(self) -> f64 {
        match self {
            Self::Fp32Strict => 4.0,
            Self::Bf16MixedPlan | Self::Fp16Wgsl => 2.0,
        }
    }
}

/// Background activity tier selected by the user (derived from hardware benchmark).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WorkloadMode {
    Idle,
    #[default]
    LightWork,
    HeavyWork,
    Custom,
}

impl WorkloadMode {
    pub const THREE: [Self; 3] = [Self::Idle, Self::LightWork, Self::HeavyWork];

    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle PC",
            Self::LightWork => "Light Work",
            Self::HeavyWork => "Heavy Work",
            Self::Custom => "Custom",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Idle => "Max throughput when away or overnight",
            Self::LightWork => "Smooth browsing, coding & normal use",
            Self::HeavyWork => "Least resource intensive · heavy background apps",
            Self::Custom => "Manual thread & batch overrides",
        }
    }
}

/// Coarse CPU budget shared by every long-running process in the app
/// (tokenization, benchmarking, training). `Medium` is the default: it
/// leaves headroom so the user can keep doing other work. Picking a
/// profile rewrites `compute_threads`; adjusting the thread stepper by
/// hand switches the profile back to custom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResourceProfile {
    Low,
    Medium,
    High,
    Max,
}

impl ResourceProfile {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Max];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Max => "Max",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Low => "Quiet \u{2014} keep the machine free for other work",
            Self::Medium => "Balanced \u{2014} the default",
            Self::High => "Most cores, a little headroom left",
            Self::Max => "Every core \u{2014} fastest, nothing left over",
        }
    }

    /// Thread count for a machine with `cores` usable cores.
    pub fn threads_for(self, cores: usize) -> usize {
        let cores = cores.max(1);
        let pct = match self {
            Self::Low => 25,
            Self::Medium => 50,
            Self::High => 75,
            Self::Max => 100,
        };
        (cores as u64 * pct as u64 / 100).max(1) as usize
    }
}

/// Hardware execution & custom optimization preferences stored with the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareExecConfig {
    pub target: ComputeTarget,
    pub preferred_gpu_index: usize,
    pub precision: PrecisionMode,
    pub auto_tune_batch_and_threads: bool,
    pub activation_checkpointing: bool,
    pub pad_vocab_for_hardware: bool,
    pub fused_ce_chunk_tokens: usize,
    #[serde(default)]
    pub workload_mode: WorkloadMode,
    #[serde(default)]
    pub resource_profile: Option<ResourceProfile>,
}

impl Default for HardwareExecConfig {
    fn default() -> Self {
        Self {
            target: ComputeTarget::Auto,
            preferred_gpu_index: 0,
            precision: PrecisionMode::Fp32Strict,
            auto_tune_batch_and_threads: true,
            activation_checkpointing: false,
            pad_vocab_for_hardware: true,
            fused_ce_chunk_tokens: 512,
            workload_mode: WorkloadMode::LightWork,
            resource_profile: None,
        }
    }
}

