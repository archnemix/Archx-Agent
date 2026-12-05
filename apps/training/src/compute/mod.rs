//! Purpose: Compute domain core: HardwareProfile (probed CPU/RAM/GPU), benchmark report, optimization plan (workload tiers, vocab padding, custom script export) and re-exports.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::{ComputeTarget, OptimizerKind, PosEncoding, PrecisionMode, Routing, RunConfig, TokenizerKind, WorkloadMode};
use self::probe::{probe_cpu, probe_gpus, probe_memory};

pub mod benchmark;
pub mod probe;
pub mod profiles;

pub use self::benchmark::*;
pub use self::probe::*;
pub use self::profiles::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub probed_at_unix: u64,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub gpus: Vec<GpuAdapterInfo>,
}

impl HardwareProfile {
    /// Probes live host CPU, ISA vector extensions, system RAM, and all Vulkan/DX12/Metal GPUs.
    pub fn probe() -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            probed_at_unix: now,
            cpu: probe_cpu(),
            memory: probe_memory(),
            gpus: probe_gpus(),
        }
    }

    /// Deterministic hardware fixture used only during `ARCHX_SNAPSHOT` screenshot runs
    /// so visual review artifacts never depend on the build machine's hardware names.
    pub fn snapshot_fixture() -> Self {
        Self {
            probed_at_unix: 1_764_115_200,
            cpu: CpuInfo {
                brand: "Archx Reference 16-Core Workstation CPU".to_owned(),
                arch: "x86_64".to_owned(),
                os: "native".to_owned(),
                logical_cores: 16,
                recommended_threads: 14,
                simd_features: vec![
                    "AVX2".to_owned(),
                    "FMA".to_owned(),
                    "F16C".to_owned(),
                    "SSE4.2".to_owned(),
                ],
            },
            memory: MemoryInfo {
                total_ram_mb: 32_768,
                available_ram_mb: 24_576,
            },
            gpus: vec![GpuAdapterInfo {
                index: 0,
                name: "Discrete Vulkan / DX12 Compute Adapter".to_owned(),
                vendor_id: 0x10DE,
                device_id: 0x2684,
                device_type: "Discrete GPU".to_owned(),
                is_hardware_gpu: true,
                backend: "Vulkan / DX12".to_owned(),
                driver: "Native WGPU 27".to_owned(),
                driver_info: "WGSL Compute Ready".to_owned(),
                max_buffer_mb: 8_192,
                max_storage_binding_mb: 2_048,
                max_workgroup_size_x: 1024,
                max_invocations_per_workgroup: 1024,
                supports_compute: true,
                supports_f16: true,
                supports_subgroups: true,
            }],
        }
    }

    pub fn best_hardware_gpu(&self) -> Option<&GpuAdapterInfo> {
        self.gpus
            .iter()
            .find(|g| g.is_hardware_gpu && g.supports_compute)
    }

    pub fn has_real_gpu(&self) -> bool {
        self.best_hardware_gpu().is_some()
    }

    pub fn hardware_gpus(&self) -> Vec<&GpuAdapterInfo> {
        self.gpus
            .iter()
            .filter(|g| g.is_hardware_gpu && g.supports_compute)
            .collect()
    }

    /// Deterministic CPU-only workstation fixture (zero hardware GPUs) for clean visual snapshots.
    pub fn snapshot_cpu_only_fixture() -> Self {
        let mut hw = Self::snapshot_fixture();
        hw.gpus.clear();
        hw
    }

    pub fn selected_gpu(&self, preferred_idx: usize) -> Option<&GpuAdapterInfo> {
        self.gpus
            .iter()
            .find(|g| g.index == preferred_idx && g.is_hardware_gpu && g.supports_compute)
            .or_else(|| self.best_hardware_gpu())
    }
}

/// Concrete resource & throughput plan for one background-activity mode (`Idle`, `LightWork`, `HeavyWork`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkloadTierSpec {
    pub mode: WorkloadMode,
    pub threads: usize,
    pub batch_size: usize,
    pub grad_accum: usize,
    pub activation_slicing: bool,
    pub cpu_share_pct: u8,
    pub measured_gflops: f64,
    pub est_tokens_per_sec: f64,
    pub est_peak_ram_mb: f64,
    pub est_duration_secs: f64,
}

/// One plain-English check from the optimization self-test.
pub struct SelfTestCheck {
    pub label: &'static str,
    /// `true` = pass, `false` = needs attention.
    pub ok: bool,
    pub detail: String,
}

/// The result of the optimization self-test: do the selected threads, batch
/// and memory settings fit on this machine?
pub struct OptimizationSelfTestReport {
    pub checks: Vec<SelfTestCheck>,
    pub ran_at_unix: u64,
}

impl OptimizationSelfTestReport {
    pub fn all_pass(&self) -> bool {
        self.checks.iter().all(|c| c.ok)
    }
}

/// Runs the optimization self-test against the live hardware: thread budget
/// vs. cores, batch vs. the benchmarked tier, peak RAM vs. available RAM, and
/// a throughput sanity line for the planned steps.
pub fn run_optimization_self_test(
    hw: &HardwareProfile,
    cfg: &RunConfig,
    bench: Option<&ComputeBenchmarkReport>,
) -> OptimizationSelfTestReport {
    let [idle, light, heavy] = compute_workload_tiers(hw, cfg, bench);
    let active = match cfg.hardware_exec.workload_mode {
        WorkloadMode::Idle => idle,
        WorkloadMode::LightWork => light,
        WorkloadMode::HeavyWork => heavy,
        WorkloadMode::Custom => light,
    };
    let cores = hw.cpu.logical_cores.max(1);
    let available_mb = hw.memory.available_ram_mb as f64;
    let mut checks = Vec::new();

    // Threads: the active workload's thread count must fit the core count.
    checks.push(SelfTestCheck {
        label: "Threads",
        ok: active.threads <= cores,
        detail: if active.threads <= cores {
            format!("{} threads on {} cores — within the machine's budget.", active.threads, cores)
        } else {
            format!(
                "{} threads on {} cores — oversubscribed; expect scheduling churn.",
                active.threads, cores
            )
        },
    });

    // Batch: selected micro-batch vs. the tier's benchmarked batch.
    let batch = cfg.hyper.batch_size.max(1);
    checks.push(SelfTestCheck {
        label: "Batch",
        ok: batch <= active.batch_size,
        detail: if batch <= active.batch_size {
            format!(
                "batch {} (tier benchmarked at {}) — inside the measured envelope.",
                batch, active.batch_size
            )
        } else {
            format!(
                "batch {} exceeds the benchmarked tier batch {} — expect slower steps and higher RAM.",
                batch, active.batch_size
            )
        },
    });

    // Memory: predicted peak training RAM vs. available host RAM.
    let peak_mb = cfg.predict_sizes().peak_train_ram_mb;
    let (mem_ok, mem_detail) = if available_mb <= 0.0 {
        (
            true,
            "Could not read available RAM — assuming there is enough.".to_owned(),
        )
    } else if peak_mb <= available_mb * 0.85 {
        (
            true,
            format!(
                "peak {:.1} MB of {:.1} GB available ({:.0}%).",
                peak_mb,
                available_mb / 1024.0,
                peak_mb / available_mb * 100.0
            ),
        )
    } else {
        (
            false,
            format!(
                "peak {:.1} MB vs. {:.1} GB available ({:.0}%) — will likely run out of memory; reduce batch or model size.",
                peak_mb,
                available_mb / 1024.0,
                peak_mb / available_mb * 100.0
            ),
        )
    };
    checks.push(SelfTestCheck { label: "Memory", ok: mem_ok, detail: mem_detail });

    // Throughput: sanity line for the planned steps.
    let steps = cfg.hyper.total_steps.max(1);
    let tps = active.est_tokens_per_sec.max(1.0);
    let secs = (steps as f64 / tps).max(0.0);
    let secs_str = if secs < 60.0 {
        format!("{secs:.0} s")
    } else if secs < 3600.0 {
        format!("{:.1} min", secs / 60.0)
    } else {
        format!("{:.1} h", secs / 3600.0)
    };
    checks.push(SelfTestCheck {
        label: "Throughput",
        ok: true,
        detail: if bench.is_some() {
            format!(
                "≈ {} tok/s (measured) — {} steps in about {}.",
                crate::config::format_count(tps as usize),
                steps,
                secs_str
            )
        } else {
            format!(
                "≈ {} tok/s (analytical estimate) — run the benchmark above to verify.",
                crate::config::format_count(tps as usize)
            )
        },
    });

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    OptimizationSelfTestReport { checks, ran_at_unix: now }
}

/// Result of running a live CPU (3-tier thread sweep) and real-GPU tiled matrix multiplication benchmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputeBenchmarkReport {
    pub matrix_dim: usize,
    pub cpu_threads: usize,
    pub cpu_ms: f64,
    pub cpu_gflops: f64,
    #[serde(default)]
    pub idle_threads: usize,
    #[serde(default)]
    pub light_threads: usize,
    #[serde(default)]
    pub heavy_threads: usize,
    #[serde(default)]
    pub idle_gflops: f64,
    #[serde(default)]
    pub light_gflops: f64,
    #[serde(default)]
    pub heavy_gflops: f64,
    pub gpu_adapter_name: Option<String>,
    pub gpu_backend: Option<String>,
    pub gpu_ms: Option<f64>,
    pub gpu_gflops: Option<f64>,
    pub max_abs_diff: Option<f32>,
    pub recommended_winner: String,
    pub note: String,
}

impl ComputeBenchmarkReport {
    /// The workload tier that achieved the highest measured throughput.
    pub fn best_workload_mode(&self) -> WorkloadMode {
        let i = self.idle_gflops;
        let l = self.light_gflops;
        let h = self.heavy_gflops;
        if i >= l && i >= h {
            WorkloadMode::Idle
        } else if l >= i && l >= h {
            WorkloadMode::LightWork
        } else {
            WorkloadMode::HeavyWork
        }
    }

    /// Highest measured GF/s across the three tiers.
    pub fn best_gflops(&self) -> f64 {
        self.idle_gflops.max(self.light_gflops).max(self.heavy_gflops)
    }
}

/// Compact serializable summary embedded inside `TrainingProvenanceBundle`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizationPlanSummary {
    pub resolved_target: ComputeTarget,
    pub resolved_device_label: String,
    pub backend_api: String,
    pub recommended_threads: usize,
    pub recommended_batch_size: usize,
    pub recommended_grad_accum: usize,
    pub effective_tokens_per_step: usize,
    pub recommended_vocab_size: usize,
    pub recommended_precision: PrecisionMode,
    pub recommended_activation_checkpointing: bool,
    pub recommended_fused_ce_chunk: usize,
    pub tile_m_n_k: (u32, u32, u32),
    pub workgroup_dims: (u32, u32, u32),
    pub attention_strategy: String,
    pub device_budget_mb: f64,
    pub estimated_peak_mb: f64,
    pub headroom_pct: f32,
    pub fits_in_budget: bool,
}

/// Complete hardware-adaptive optimization strategy & generated custom execution script.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizationPlan {
    pub summary: OptimizationPlanSummary,
    pub rationale: Vec<String>,
    pub custom_script_toml: String,
}

impl OptimizationPlan {
    /// Compiles a custom hardware + model + tokenizer optimization strategy and TOML execution plan.
    pub fn compile(hw: &HardwareProfile, cfg: &RunConfig) -> Self {
        let model = cfg.model.sanitized();
        let spec = cfg.estimate_specs();

        let chosen_gpu = hw.selected_gpu(cfg.hardware_exec.preferred_gpu_index);
        let (resolved_target, resolved_device_label, backend_api) = match cfg.hardware_exec.target {
            ComputeTarget::Cpu => (
                ComputeTarget::Cpu,
                format!("CPU · {} ({})", hw.cpu.brand, hw.cpu.simd_tier()),
                format!("Rayon SIMD ({} threads)", hw.cpu.recommended_threads),
            ),
            ComputeTarget::Gpu => {
                if let Some(gpu) = chosen_gpu {
                    (
                        ComputeTarget::Gpu,
                        format!("GPU #{} · {} ({})", gpu.index, gpu.name, gpu.device_type),
                        format!("WGSL {} Compute", gpu.backend),
                    )
                } else {
                    (
                        ComputeTarget::Cpu,
                        format!(
                            "CPU Fallback · {} (no compute GPU detected)",
                            hw.cpu.brand
                        ),
                        format!("Rayon SIMD ({} threads)", hw.cpu.recommended_threads),
                    )
                }
            }
            ComputeTarget::Auto => {
                if let Some(gpu) = hw.best_hardware_gpu() {
                    let single_binding_ok =
                        (spec.weights_mb as u64) < gpu.max_storage_binding_mb.max(128);
                    if single_binding_ok && spec.total_params >= 250_000 {
                        (
                            ComputeTarget::Gpu,
                            format!("Auto -> GPU #{} · {}", gpu.index, gpu.name),
                            format!("WGSL {} Compute", gpu.backend),
                        )
                    } else {
                        (
                            ComputeTarget::Cpu,
                            format!(
                                "Auto -> CPU · {} (low-latency cache resident for {} params)",
                                hw.cpu.brand,
                                crate::config::format_count(spec.total_params)
                            ),
                            format!("Rayon {} ({} threads)", hw.cpu.simd_tier(), hw.cpu.recommended_threads),
                        )
                    }
                } else {
                    (
                        ComputeTarget::Cpu,
                        format!("Auto -> CPU · {} ({})", hw.cpu.brand, hw.cpu.simd_tier()),
                        format!("Rayon SIMD ({} threads)", hw.cpu.recommended_threads),
                    )
                }
            }
        };

        let device_budget_mb = match resolved_target {
            ComputeTarget::Gpu => chosen_gpu
                .map(|g| (g.max_buffer_mb.max(512) as f64).min(hw.memory.available_ram_mb.max(1024) as f64))
                .unwrap_or(hw.memory.available_ram_mb.max(1024) as f64 * 0.75),
            _ => (hw.memory.available_ram_mb.max(1024) as f64) * 0.80,
        };

        let recommended_threads = hw.cpu.recommended_threads.clamp(1, 32);

        // Determine hardware-aligned vocabulary multiple (128 for GPU workgroups, 64 for SIMD CPU).
        let vocab_multiple = if resolved_target == ComputeTarget::Gpu { 128 } else { 64 };
        let base_vocab = cfg.tokenizer.vocab_size.max(64);
        let recommended_vocab_size = if cfg.hardware_exec.pad_vocab_for_hardware {
            ((base_vocab + vocab_multiple - 1) / vocab_multiple) * vocab_multiple
        } else {
            base_vocab
        };

        // Target effective batch tokens scaled to model size & corpus regime.
        let target_tokens_per_step: usize = if spec.total_params < 1_500_000 {
            1_024
        } else if spec.total_params < 12_000_000 {
            2_048
        } else if spec.total_params < 50_000_000 {
            4_096
        } else {
            8_192
        };

        // Per-sample activation memory at seq_len to pick max safe micro-batch without exceeding 55% of budget.
        let fixed_model_mb = spec.weights_mb * (2.0 + cfg.hyper.optimizer.state_floats_per_param());
        let avail_for_act_mb = (device_budget_mb * 0.55 - fixed_model_mb).max(16.0);
        let per_seq_act_mb = (spec.activations_mb / (cfg.hyper.batch_size.max(1) as f64)).max(0.05);
        let max_safe_micro = ((avail_for_act_mb / per_seq_act_mb).floor() as usize).clamp(1, 64);

        let ideal_micro = if resolved_target == ComputeTarget::Gpu {
            max_safe_micro.clamp(4, 32)
        } else if hw.cpu.simd_features.iter().any(|f| f == "AVX2" || f.starts_with("AVX-512")) {
            max_safe_micro.clamp(2, 16)
        } else {
            max_safe_micro.clamp(1, 8)
        };
        // Round micro-batch to power-of-two or even multiple for clean SIMD/workgroup occupancy.
        let recommended_batch_size = if ideal_micro >= 16 {
            16
        } else if ideal_micro >= 8 {
            8
        } else if ideal_micro >= 4 {
            4
        } else if ideal_micro >= 2 {
            2
        } else {
            1
        };

        let tokens_per_micro = (recommended_batch_size * model.seq_len).max(1);
        let recommended_grad_accum = target_tokens_per_step
            .div_ceil(tokens_per_micro)
            .clamp(1, 32);
        let effective_tokens_per_step = tokens_per_micro * recommended_grad_accum;

        let recommended_precision = match resolved_target {
            ComputeTarget::Gpu => {
                if chosen_gpu.is_some_and(|g| g.supports_f16) && spec.total_params >= 5_000_000 {
                    PrecisionMode::Fp16Wgsl
                } else {
                    PrecisionMode::Fp32Strict
                }
            }
            _ => {
                if hw.cpu.simd_features.iter().any(|f| f == "AVX-512BF16") {
                    PrecisionMode::Bf16MixedPlan
                } else {
                    PrecisionMode::Fp32Strict
                }
            }
        };

        let recommended_activation_checkpointing =
            model.seq_len >= 512 || spec.total_train_mb > device_budget_mb * 0.50;

        let recommended_fused_ce_chunk = if recommended_vocab_size >= 16_384 {
            256
        } else if recommended_vocab_size >= 4_096 {
            512
        } else {
            1_024
        };

        let (tile_m_n_k, workgroup_dims) = match resolved_target {
            ComputeTarget::Gpu => ((64, 64, 16), (16, 16, 1)),
            _ => {
                if hw.cpu.simd_features.iter().any(|f| f.starts_with("AVX-512")) {
                    ((64, 64, 64), (recommended_threads as u32, 1, 1))
                } else if hw.cpu.simd_features.iter().any(|f| f == "AVX2") {
                    ((32, 64, 32), (recommended_threads as u32, 1, 1))
                } else {
                    ((16, 32, 16), (recommended_threads as u32, 1, 1))
                }
            }
        };

        let attention_strategy = if model.sliding_window > 0 && model.sliding_window < model.seq_len {
            format!(
                "Sliding-Window Banded Causal Attention (W = {}, O(N·W) memory)",
                model.sliding_window
            )
        } else if model.seq_len >= 512 {
            "Flash-Tiled Causal Block Attention (128-token Q/KV tiles)".to_owned()
        } else {
            format!(
                "Register-Blocked {} Causal Attention (d_head = {})",
                model.attention_mode_label(),
                model.head_dim()
            )
        };

        let fits_in_budget = spec.total_train_mb <= device_budget_mb;
        let used_pct = ((spec.total_train_mb / device_budget_mb.max(1.0)) * 100.0).clamp(0.1, 999.0) as f32;
        let headroom_pct = (100.0 - used_pct).max(0.0);

        let mut rationale = Vec::new();
        rationale.push(format!(
            "Target Backend: {} via {} — selected for {} total parameters ({} active per token).",
            resolved_device_label,
            backend_api,
            crate::config::format_count(spec.total_params),
            crate::config::format_count(spec.active_params),
        ));
        rationale.push(format!(
            "Memory Budget: {:.1} MB estimated training footprint against {:.0} MB safe device budget ({:.1}% headroom).",
            spec.total_train_mb, device_budget_mb, headroom_pct
        ));
        rationale.push(format!(
            "Batch & Accumulation: micro-batch = {} × seq_len = {} ({} tok/pass) × {} accum steps = {} effective tokens/update.",
            recommended_batch_size,
            model.seq_len,
            tokens_per_micro,
            recommended_grad_accum,
            effective_tokens_per_step
        ));
        if recommended_vocab_size != cfg.tokenizer.vocab_size {
            rationale.push(format!(
                "Tokenizer-Hardware Alignment: pad vocab {} -> {} (multiple of {}) to eliminate tail-lane divergence in embedding & LM-head matmuls.",
                cfg.tokenizer.vocab_size, recommended_vocab_size, vocab_multiple
            ));
        } else {
            rationale.push(format!(
                "Tokenizer-Hardware Alignment: vocab {} is already aligned to {}-wide compute tiles ({}).",
                cfg.tokenizer.vocab_size,
                vocab_multiple,
                cfg.tokenizer.kind.label()
            ));
        }
        match cfg.tokenizer.kind {
            TokenizerKind::CharLevel => rationale.push(
                "Character-Level Tokenizer Impact: ~3.8x more tokens per word increases quadratic attention cost; Sliding-Window or RoPE + higher seq_len is prioritized."
                    .to_owned(),
            ),
            TokenizerKind::Unigram => rationale.push(
                "Unigram Tokenizer Impact: compact subword fertility lowers sequence length; subword dropout regularization pairs well with small/medium scratch corpora."
                    .to_owned(),
            ),
            TokenizerKind::WordPiece => rationale.push(
                "WordPiece Tokenizer Impact: greedy ##-continuation roots keep embedding table compact; ensure byte_fallback stays enabled for unseen symbols."
                    .to_owned(),
            ),
            TokenizerKind::ByteLevelBpe | TokenizerKind::PretrainedFile => rationale.push(
                "Byte-Level BPE Impact: zero-<unk> UTF-8 coverage with ~3.6–4.2 chars/token maximizes context efficiency per FLOP."
                    .to_owned(),
            ),
        }
        if model.routing == Routing::MoE {
            rationale.push(format!(
                "Sparse MoE Kernel Routing: Top-{} of {} experts (+ {} shared) keeps FLOPs/step at {} while scaling capacity; router index_select/index_add contiguous buffers enabled.",
                model.moe.top_k,
                model.moe.n_experts,
                model.moe.n_shared_experts,
                crate::config::format_flops(spec.flops_per_step)
            ));
        }
        if cfg.hyper.optimizer == OptimizerKind::AdamW && spec.total_train_mb > device_budget_mb * 0.70 {
            rationale.push(
                "Optimizer Memory Advisory: switching from AdamW (8 B/param state) to Lion or Muon cuts optimizer state RAM by 37–50%."
                    .to_owned(),
            );
        }
        if model.pos_encoding == PosEncoding::RoPE && model.qk_norm {
            rationale.push(
                "Stability Fusion: QK-Norm + RoPE active — bounds pre-softmax logit growth, permitting higher peak learning rates without NaN spikes."
                    .to_owned(),
            );
        }
        if let Some(hw_note) = detect_known_hardware_note(hw) {
            rationale.insert(0, hw_note);
        }

        let summary = OptimizationPlanSummary {
            resolved_target,
            resolved_device_label,
            backend_api,
            recommended_threads,
            recommended_batch_size,
            recommended_grad_accum,
            effective_tokens_per_step,
            recommended_vocab_size,
            recommended_precision,
            recommended_activation_checkpointing,
            recommended_fused_ce_chunk,
            tile_m_n_k,
            workgroup_dims,
            attention_strategy,
            device_budget_mb,
            estimated_peak_mb: spec.total_train_mb,
            headroom_pct,
            fits_in_budget,
        };

        let custom_script_toml = render_custom_script(hw, cfg, &summary, &rationale);

        Self {
            summary,
            rationale,
            custom_script_toml,
        }
    }
}

fn render_custom_script(
    hw: &HardwareProfile,
    cfg: &RunConfig,
    plan: &OptimizationPlanSummary,
    rationale: &[String],
) -> String {
    let m = cfg.model.sanitized();
    let gpu_section = if let Some(gpu) = hw.selected_gpu(cfg.hardware_exec.preferred_gpu_index) {
        format!(
            "adapter_index = {}\nadapter_name = {:?}\nbackend = {:?}\ndevice_type = {:?}\nmax_storage_binding_mb = {}\nshader_f16 = {}",
            gpu.index,
            gpu.name,
            gpu.backend,
            gpu.device_type,
            gpu.max_storage_binding_mb,
            gpu.supports_f16
        )
    } else {
        "adapter_name = \"none\"\nbackend = \"cpu-only\"".to_owned()
    };

    let mut notes = String::new();
    for (i, line) in rationale.iter().enumerate() {
        notes.push_str(&format!("# {}. {}\n", i + 1, line));
    }

    format!(
        "# Archx Model Training — Custom Hardware-Adaptive Execution Plan\n\
         # Auto-synthesized for run {:?}\n\
         {}\n\
         [hardware_host]\n\
         os = {:?}\n\
         arch = {:?}\n\
         cpu_brand = {:?}\n\
         logical_cores = {}\n\
         simd_isa = {:?}\n\
         total_ram_mb = {}\n\
         available_ram_mb = {}\n\n\
         [gpu_device]\n\
         {}\n\n\
         [execution_target]\n\
         user_selection = {:?}\n\
         resolved_target = {:?}\n\
         backend_api = {:?}\n\
         compute_threads = {}\n\
         precision_mode = {:?}\n\
         tile_m_n_k = [{}, {}, {}]\n\
         workgroup_xyz = [{}, {}, {}]\n\n\
         [memory_and_batch_schedule]\n\
         device_budget_mb = {:.1}\n\
         estimated_peak_mb = {:.2}\n\
         fits_in_budget = {}\n\
         micro_batch_size = {}\n\
         grad_accum_steps = {}\n\
         seq_len = {}\n\
         effective_tokens_per_step = {}\n\
         activation_checkpointing = {}\n\
         fused_cross_entropy_chunk = {}\n\n\
         [transformer_and_tokenizer_fusion]\n\
         tokenizer_kind = {:?}\n\
         pre_tokenize = {:?}\n\
         digit_policy = {:?}\n\
         configured_vocab = {}\n\
         hardware_padded_vocab = {}\n\
         attention_kernel = {:?}\n\
         norm_placement = {:?}\n\
         residual_scaling = {:?}\n\
         qk_norm = {}\n\
         attn_logit_softcap = {:.1}\n\
         final_logit_softcap = {:.1}\n\
         routing = {:?}\n",
        cfg.name,
        notes,
        hw.cpu.os,
        hw.cpu.arch,
        hw.cpu.brand,
        hw.cpu.logical_cores,
        hw.cpu.simd_features,
        hw.memory.total_ram_mb,
        hw.memory.available_ram_mb,
        gpu_section,
        cfg.hardware_exec.target.label(),
        plan.resolved_target.label(),
        plan.backend_api,
        plan.recommended_threads,
        plan.recommended_precision.label(),
        plan.tile_m_n_k.0,
        plan.tile_m_n_k.1,
        plan.tile_m_n_k.2,
        plan.workgroup_dims.0,
        plan.workgroup_dims.1,
        plan.workgroup_dims.2,
        plan.device_budget_mb,
        plan.estimated_peak_mb,
        plan.fits_in_budget,
        plan.recommended_batch_size,
        plan.recommended_grad_accum,
        m.seq_len,
        plan.effective_tokens_per_step,
        plan.recommended_activation_checkpointing,
        plan.recommended_fused_ce_chunk,
        cfg.tokenizer.kind.label(),
        cfg.tokenizer.pre_tokenize.label(),
        cfg.tokenizer.digit_policy.label(),
        cfg.tokenizer.vocab_size,
        plan.recommended_vocab_size,
        plan.attention_strategy,
        m.norm_placement.label(),
        m.residual_scale_mode.label(),
        m.qk_norm,
        m.attn_logit_softcap,
        m.final_logit_softcap,
        m.routing.label(),
    )
}

// ============================================================================
// Live WGSL Tiled 16x16 GPU Compute Kernel & CPU-vs-GPU SGEMM Benchmark
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_hardware_probe_and_optimization_plan_succeed() {
        let hw = HardwareProfile::probe();
        assert!(hw.cpu.logical_cores >= 1);
        assert!(hw.memory.total_ram_mb >= 256);

        let mut cfg = RunConfig::default();
        cfg.hardware_exec.target = ComputeTarget::Cpu;
        cfg.tokenizer.vocab_size = 500; // unaligned -> should recommend 512 on CPU
        let plan_cpu = OptimizationPlan::compile(&hw, &cfg);
        assert_eq!(plan_cpu.summary.resolved_target, ComputeTarget::Cpu);
        assert_eq!(plan_cpu.summary.recommended_vocab_size, 512);
        assert!(plan_cpu.custom_script_toml.contains("[execution_target]"));

        // Verify GPU optimization plan on deterministic discrete GPU fixture.
        let gpu_hw = HardwareProfile::snapshot_fixture();
        cfg.hardware_exec.target = ComputeTarget::Gpu;
        let plan_gpu = OptimizationPlan::compile(&gpu_hw, &cfg);
        assert_eq!(plan_gpu.summary.resolved_target, ComputeTarget::Gpu);
        assert_eq!(plan_gpu.summary.recommended_vocab_size, 512); // multiple of 128
        assert_eq!(plan_gpu.summary.workgroup_dims, (16, 16, 1));
    }

    #[test]
    fn live_compute_benchmark_runs_cleanly_on_any_host() {
        let hw = HardwareProfile::probe();
        let report = run_live_compute_benchmark(&hw, 0, 2, 64);
        assert_eq!(report.matrix_dim, 64);
        assert!(report.cpu_gflops > 0.0);
        if let Some(diff) = report.max_abs_diff {
            assert!(diff < 1e-3, "WGSL GPU SGEMM diverged from CPU: {diff}");
        }
    }

    #[test]
    fn benchmark_save_best_selects_highest_tier_and_breaks_ties_deterministically() {
        let mut report = ComputeBenchmarkReport {
            matrix_dim: 64,
            cpu_threads: 4,
            cpu_ms: 1.0,
            cpu_gflops: 1.0,
            idle_threads: 8,
            light_threads: 4,
            heavy_threads: 2,
            idle_gflops: 20.0,
            light_gflops: 35.0,
            heavy_gflops: 12.0,
            gpu_adapter_name: None,
            gpu_backend: None,
            gpu_ms: None,
            gpu_gflops: None,
            max_abs_diff: None,
            recommended_winner: "CPU".to_owned(),
            note: String::new(),
        };
        assert_eq!(report.best_workload_mode(), WorkloadMode::LightWork);
        assert_eq!(report.best_gflops(), 35.0);
        report.idle_gflops = 35.0;
        assert_eq!(report.best_workload_mode(), WorkloadMode::Idle, "ties prefer Idle");
        report.idle_gflops = 10.0;
        report.heavy_gflops = 35.0;
        assert_eq!(report.best_workload_mode(), WorkloadMode::LightWork, "Light wins a Light/Heavy tie");
    }

    #[test]
    fn optimization_self_test_covers_every_check_and_flags_oversized_batch() {
        let hw = HardwareProfile::snapshot_cpu_only_fixture();
        let mut cfg = RunConfig::default();
        cfg.hardware_exec.target = ComputeTarget::Cpu;
        let ok = run_optimization_self_test(&hw, &cfg, None);
        assert_eq!(ok.checks.iter().map(|c| c.label).collect::<Vec<_>>(), vec!["Threads", "Batch", "Memory", "Throughput"]);
        assert!(ok.all_pass(), "the default CPU profile should pass its self-test: {:?}", ok.checks.iter().map(|c| (&c.label, &c.detail)).collect::<Vec<_>>());

        cfg.hyper.batch_size = 128;
        let overloaded = run_optimization_self_test(&hw, &cfg, None);
        assert!(!overloaded.checks.iter().find(|c| c.label == "Batch").unwrap().ok);
        assert!(overloaded.checks.iter().find(|c| c.label == "Memory").unwrap().detail.contains("MB"));
    }

    #[test]
    fn three_workload_tiers_scale_resources_and_respect_cpu_only_hosts() {
        let cpu_hw = HardwareProfile::snapshot_cpu_only_fixture();
        assert!(!cpu_hw.has_real_gpu());
        let rep = run_live_compute_benchmark(&cpu_hw, 0, 8, 64);
        assert!(rep.gpu_adapter_name.is_none(), "CPU-only host must never report GPU");

        let mut cfg = RunConfig::default();
        let [idle, light, heavy] = compute_workload_tiers(&cpu_hw, &cfg, Some(&rep));
        assert!(idle.threads > light.threads);
        assert!(light.threads > heavy.threads);
        assert!(idle.est_peak_ram_mb > light.est_peak_ram_mb);
        assert!(light.est_peak_ram_mb > heavy.est_peak_ram_mb);

        apply_workload_mode(&cpu_hw, &mut cfg, Some(&rep), WorkloadMode::HeavyWork);
        assert_eq!(cfg.hyper.compute_threads, heavy.threads);
        assert_eq!(cfg.hyper.batch_size, heavy.batch_size);
        assert!(cfg.hardware_exec.activation_checkpointing);
    }
}

