//! Purpose: RunConfig composition root: the full run configuration, UI tier, size formatting helpers, and re-exports of the split config modules (taxonomy, presets, dataset, tokenizer, architecture, hardware, hyperparams, ratio sizer).

use serde::{Deserialize, Serialize};

use crate::rng::SeedHierarchy;

pub mod architecture;
pub mod dataset;
pub mod hardware;
pub mod hyperparams;
pub mod presets;
pub mod ratio_sizer;
pub mod taxonomy;
pub mod tokenizer;

pub use self::architecture::*;
pub use self::dataset::*;
pub use self::hardware::*;
pub use self::hyperparams::*;
pub use self::presets::*;
pub use self::ratio_sizer::*;
pub use self::taxonomy::*;
pub use self::tokenizer::*;

fn default_true() -> bool {
    true
}

fn default_target_ratio() -> f64 {
    20.0
}

/// What to do with the numbered checkpoint history of a run.
///
/// `KeepAll` never deletes a snapshot (disk-hungry). `KeepLast3` is the
/// storage-safe default: it keeps `best/`, `latest/` and the three most
/// recent `step-…/` snapshots and deletes anything older.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckpointPolicy {
    KeepAll,
    KeepLast3,
}

impl CheckpointPolicy {
    pub const ALL: [Self; 2] = [Self::KeepAll, Self::KeepLast3];

    pub fn label(self) -> &'static str {
        match self {
            Self::KeepAll => "Keep all",
            Self::KeepLast3 => "Keep last 3",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::KeepAll => "every snapshot stays \u{2014} uses more disk",
            Self::KeepLast3 => "storage-safe: older snapshots are deleted",
        }
    }
}

impl Default for CheckpointPolicy {
    fn default() -> Self {
        Self::KeepLast3
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunConfig {
    pub name: String,
    #[serde(default)]
    pub model_category: ModelCategory,
    #[serde(default)]
    pub model_subcategory: ModelSubcategory,
    pub modality: Modality,
    pub mechanism: Mechanism,
    pub backbone: Backbone,
    pub preset: Preset,
    pub dataset: DatasetConfig,
    pub tokenizer: TokenizerConfig,
    pub model: TransformerConfig,
    #[serde(default)]
    pub hardware_exec: HardwareExecConfig,
    #[serde(default)]
    pub seeds: SeedHierarchy,
    pub hyper: Hyperparams,
    pub sampling: SamplingConfig,
    #[serde(default = "default_true")]
    pub auto_size_from_ratio: bool,
    #[serde(default = "default_target_ratio")]
    pub target_tokens_per_param: f64,
    #[serde(default)]
    pub checkpoint_policy: CheckpointPolicy,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            name: "tiny-transformer-v1".to_owned(),
            model_category: ModelCategory::Transformer,
            model_subcategory: ModelSubcategory::DenseDecoder,
            modality: Modality::Text,
            mechanism: Mechanism::Autoregressive,
            backbone: Backbone::Transformer,
            preset: Preset::Nano,
            dataset: DatasetConfig::default(),
            tokenizer: TokenizerConfig::default(),
            model: TransformerConfig::default(),
            hardware_exec: HardwareExecConfig::default(),
            seeds: SeedHierarchy::default(),
            hyper: Hyperparams::default(),
            sampling: SamplingConfig::default(),
            auto_size_from_ratio: true,
            target_tokens_per_param: 20.0,
            checkpoint_policy: CheckpointPolicy::default(),
        }
    }
}

/// Progressive UI complexity tier so non-technical users get a calm, plain-English
/// workflow while everyday builders and ML researchers still control every parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiComplexity {
    #[default]
    Simple,
    Standard,
    Expert,
}

impl UiComplexity {
    pub const ALL: [Self; 3] = [Self::Simple, Self::Standard, Self::Expert];

    pub fn label(self) -> &'static str {
        match self {
            Self::Simple => "Simple",
            Self::Standard => "Normal",
            Self::Expert => "Advanced",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Simple => "Guided plain-English setup — train a model in 3 clicks without technical jargon.",
            Self::Standard => "Everyday builder controls — size predictor, token-to-param ratio, layers, batch & seed.",
            Self::Expert => "Full research lab — every tokenizer rule, RoPE/norm topology, MoE router, GPU kernel & SHA-256 knob.",
        }
    }
}

impl RunConfig {
    pub fn estimate_specs(&self) -> ModelSpecEstimate {
        let m = self.model.sanitized();
        let d = m.d_model;
        let head_dim = m.head_dim();
        let kv_dim = m.n_kv_heads * head_dim;

        let mut embed_params = m.vocab_size * d;
        if m.pos_encoding == PosEncoding::Learned {
            embed_params += m.seq_len * d;
        }
        let lm_head_params = if m.tie_embeddings { 0 } else { m.vocab_size * d };

        let bias_attn = if m.use_bias { d + 2 * kv_dim + d } else { 0 };
        let qk_norm_params = if m.qk_norm { 2 * head_dim } else { 0 };
        let attn_params = 2 * d * d + 2 * d * kv_dim + bias_attn + qk_norm_params;

        let ffn_matrices = if m.activation.is_gated() { 3 } else { 2 };
        let single_ffn = ffn_matrices * d * m.d_ff
            + if m.use_bias {
                (ffn_matrices - 1) * m.d_ff + d
            } else {
                0
            };

        let (ffn_total_per_layer, ffn_active_per_layer) = match m.routing {
            Routing::Dense => (single_ffn, single_ffn),
            Routing::MoE => {
                let router = d * m.moe.n_experts;
                let total = router + (m.moe.n_experts + m.moe.n_shared_experts) * single_ffn;
                let active = router + (m.moe.top_k + m.moe.n_shared_experts) * single_ffn;
                (total, active)
            }
        };

        let norms_per_block = match m.norm_placement {
            NormPlacement::PreNorm | NormPlacement::PostNorm => 2,
            NormPlacement::SandwichNorm => 4,
        };
        let norm_per_layer = match m.norm {
            NormKind::RmsNorm => norms_per_block * d,
            NormKind::LayerNorm => norms_per_block * 2 * d,
        };
        let final_norm = match m.norm {
            NormKind::RmsNorm => d,
            NormKind::LayerNorm => 2 * d,
        };

        let total_params = embed_params
            + lm_head_params
            + final_norm
            + m.n_layers * (attn_params + ffn_total_per_layer + norm_per_layer);
        let active_params = embed_params
            + lm_head_params
            + final_norm
            + m.n_layers * (attn_params + ffn_active_per_layer + norm_per_layer);

        let bytes_per_f32 = 4.0;
        let weights_mb = (total_params as f64 * bytes_per_f32) / (1024.0 * 1024.0);
        let grads_mb = weights_mb;
        let optimizer_mb = weights_mb * self.hyper.optimizer.state_floats_per_param();

        let eff_micro_batch = if self.hardware_exec.activation_checkpointing && self.hyper.batch_size >= 2 {
            (self.hyper.batch_size / 2).max(1)
        } else {
            self.hyper.batch_size.max(1)
        };
        let tokens_per_micro = (eff_micro_batch * m.seq_len) as f64;
        let ckpt_factor = if self.hardware_exec.activation_checkpointing {
            ((m.n_layers as f64).sqrt() / (m.n_layers.max(1) as f64)).min(0.65)
        } else {
            1.0
        };
        let act_bytes = self.hardware_exec.precision.activation_bytes_per_elem();
        let act_floats_per_tok = m.n_layers as f64
            * (4.0 * d as f64 + 2.0 * m.d_ff as f64 + m.seq_len as f64 * m.n_heads as f64);
        let ce_tokens = if self.hardware_exec.fused_ce_chunk_tokens > 0 {
            tokens_per_micro.min(self.hardware_exec.fused_ce_chunk_tokens as f64)
        } else {
            tokens_per_micro
        };
        let logits_mb = (ce_tokens * m.vocab_size as f64 * 4.0) / (1024.0 * 1024.0);
        let activations_mb =
            (tokens_per_micro * act_floats_per_tok * act_bytes * ckpt_factor) / (1024.0 * 1024.0)
                + logits_mb;

        let kv_cache_kb = (m.n_layers * 2 * kv_dim * m.seq_len) as f64 * bytes_per_f32 / 1024.0;
        let total_train_mb = weights_mb + grads_mb + optimizer_mb + activations_mb;

        let effective_tokens =
            (self.hyper.batch_size.max(1) * m.seq_len * self.hyper.grad_accum_steps.max(1)) as f64;
        let flops_per_step = 6.0 * (active_params as f64) * effective_tokens;

        ModelSpecEstimate {
            total_params,
            active_params,
            weights_mb,
            optimizer_mb,
            activations_mb,
            kv_cache_kb,
            total_train_mb,
            flops_per_step,
        }
    }

    /// Predicts exact exported checkpoint file sizes across precisions and full run disk usage.
    pub fn predict_sizes(&self) -> SizePrediction {
        let est = self.estimate_specs();
        let header_mb = 0.025; // ~25 KB safetensors JSON tensor metadata header
        let mb = 1024.0 * 1024.0;
        let fp32_safetensors_mb = (est.total_params as f64 * 4.0) / mb + header_mb;
        let fp16_bf16_mb = (est.total_params as f64 * 2.0) / mb + header_mb;
        let int8_quant_mb = (est.total_params as f64 * 1.05) / mb + header_mb;
        let int4_quant_mb = (est.total_params as f64 * 0.56) / mb + header_mb;

        let ckpt_copies = if self.seeds.auto_export_genesis_init {
            3.0 // best + latest + genesis_step0
        } else {
            2.0 // best + latest
        };
        let tokenizer_and_meta_mb = (self.model.vocab_size as f64 * 28.0) / mb + 0.15;
        let full_run_folder_mb = fp32_safetensors_mb * ckpt_copies + tokenizer_and_meta_mb;

        let kv_mb = est.kv_cache_kb / 1024.0;
        let chat_fp32_ram_mb = fp32_safetensors_mb + kv_mb + 4.0;
        let chat_fp16_ram_mb = fp16_bf16_mb + kv_mb * 0.5 + 4.0;

        SizePrediction {
            total_params: est.total_params,
            active_params: est.active_params,
            fp32_safetensors_mb,
            fp16_bf16_mb,
            int8_quant_mb,
            int4_quant_mb,
            full_run_folder_mb,
            peak_train_ram_mb: est.total_train_mb,
            chat_fp32_ram_mb,
            chat_fp16_ram_mb,
        }
    }

    /// Computes live Tokens-per-Parameter ratio (Chinchilla 20× golden rule & corpus epoch check).
    pub fn token_param_ratio(&self, corpus_tokens: Option<usize>) -> TokenParamRatioSummary {
        let est = self.estimate_specs();
        let m = self.model.sanitized();
        let active_params = est.active_params.max(1);
        let tokens_per_step =
            (self.hyper.batch_size.max(1) * self.hyper.grad_accum_steps.max(1) * m.seq_len).max(1);
        let scheduled_tokens = self.hyper.total_steps.max(1).saturating_mul(tokens_per_step);
        let tokens_per_param = scheduled_tokens as f64 / active_params as f64;

        let chinchilla_optimal_tokens = active_params.saturating_mul(20);
        let chinchilla_optimal_steps =
            ((chinchilla_optimal_tokens + tokens_per_step - 1) / tokens_per_step).max(10);

        let epochs_over_corpus = corpus_tokens
            .filter(|&c| c > 0)
            .map(|c| scheduled_tokens as f64 / c as f64);

        let (status_badge, is_balanced, mut advice) = if tokens_per_param < 2.0 {
            (
                "Smoke Test (<2 tok/param)",
                false,
                format!(
                    "Only {:.1} tokens per parameter — good for a quick 10-second test, but increase steps to ~{} for Chinchilla-optimal learning (20 tok/param).",
                    tokens_per_param, chinchilla_optimal_steps
                ),
            )
        } else if tokens_per_param < 12.0 {
            (
                "Light Draft (Fast)",
                true,
                format!(
                    "{:.1} tokens per parameter — learns basic patterns quickly. Click '20× Optimal' ({} steps) for full Chinchilla convergence.",
                    tokens_per_param, chinchilla_optimal_steps
                ),
            )
        } else if tokens_per_param <= 30.0 {
            (
                "Chinchilla Optimal (~20×)",
                true,
                format!(
                    "{:.1} tokens per parameter — right inside the 15×–30× compute-optimal scaling sweet spot.",
                    tokens_per_param
                ),
            )
        } else if tokens_per_param <= 85.0 {
            (
                "Over-Trained · Smart Small Model",
                true,
                format!(
                    "{:.1} tokens per parameter — Llama/Qwen inference-optimal regime (packs maximum quality into a compact model).",
                    tokens_per_param
                ),
            )
        } else {
            (
                "Heavy Saturation (>85×)",
                false,
                format!(
                    "{:.1} tokens per parameter — diminishing returns unless your dataset is very large; consider scaling model width/layers up.",
                    tokens_per_param
                ),
            )
        };

        if let Some(ep) = epochs_over_corpus {
            if ep > 12.0 {
                advice.push_str(&format!(
                    " Note: repeats active dataset {:.1}× (risk of memorizing exact sentences — add more text or click 'Size Model to Dataset').",
                    ep
                ));
            } else {
                advice.push_str(&format!(" Passes over dataset ~{:.1}×.", ep));
            }
        }

        TokenParamRatioSummary {
            active_params,
            tokens_per_step,
            scheduled_tokens,
            tokens_per_param,
            chinchilla_optimal_tokens,
            chinchilla_optimal_steps,
            corpus_tokens,
            epochs_over_corpus,
            status_badge,
            plain_advice: advice,
            is_balanced,
        }
    }

    /// Updates `hyper.total_steps` (and proportional `warmup_steps`) so `scheduled_tokens / active_params`
    /// matches `target_ratio` (e.g. `20.0` for Chinchilla compute-optimal).
    pub fn apply_target_tokens_per_param(&mut self, target_ratio: f64) {
        let ratio = target_ratio.clamp(0.5, 200.0);
        let est = self.estimate_specs();
        let m = self.model.sanitized();
        let tok_per_step =
            (self.hyper.batch_size.max(1) * self.hyper.grad_accum_steps.max(1) * m.seq_len).max(1);
        let desired_tokens = ((est.active_params as f64) * ratio).round() as usize;
        let steps = ((desired_tokens + tok_per_step - 1) / tok_per_step).clamp(8, 200_000);
        self.hyper.total_steps = steps;
        self.hyper.warmup_steps = ((steps as f64 * 0.08).round() as usize).clamp(2, 2_000);
    }

    /// Actively resizes the Transformer architecture (`n_layers`, `d_model`, `n_heads`, `n_kv_heads`, `d_ff`)
    /// using non-embedding trunk parameter scaling (`N_trunk ≈ corpus_tokens / target_ratio`) so
    /// changing the ratio (`5×` -> `10×` -> `20×` -> `40×` -> `80×`) or changing dataset token count
    /// actively resizes the model across both compact desktop corpora and multi-MB corpora,
    /// WITHOUT overwriting the user's manually chosen `hyper.total_steps`.
    pub fn fit_architecture_to_dataset_tokens(&mut self, corpus_tokens: usize, target_ratio: f64) {
        let ratio = target_ratio.clamp(1.0, 200.0);
        self.target_tokens_per_param = ratio;
        let effective_tokens = corpus_tokens.max(4_096);
        let desired_trunk_params = ((effective_tokens as f64) / ratio).round().max(1_000.0);

        // 19-rung RoPE- & GQA-valid architecture ladder: (n_layers, d_model, n_heads, n_kv_heads, d_ff, seq_len, preset)
        const LADDER: [(usize, usize, usize, usize, usize, usize, Preset); 19] = [
            (1, 12, 2, 1, 24, 64, Preset::Custom),
            (1, 16, 2, 1, 32, 64, Preset::Custom),
            (1, 24, 2, 1, 48, 64, Preset::Custom),
            (2, 24, 2, 1, 64, 64, Preset::Custom),
            (2, 32, 4, 2, 80, 96, Preset::Custom),
            (2, 40, 4, 2, 112, 96, Preset::Custom),
            (3, 48, 4, 2, 128, 96, Preset::Custom),
            (3, 64, 4, 2, 176, 128, Preset::Custom),
            (3, 80, 4, 2, 224, 128, Preset::Custom),
            (3, 96, 4, 2, 256, 128, Preset::Nano),
            (4, 112, 4, 2, 304, 160, Preset::Custom),
            (4, 144, 6, 2, 384, 160, Preset::Custom),
            (4, 192, 6, 2, 512, 160, Preset::Micro),
            (6, 256, 8, 4, 688, 256, Preset::Custom),
            (7, 320, 8, 4, 864, 256, Preset::Custom),
            (8, 384, 8, 4, 1024, 256, Preset::Small),
            (10, 512, 8, 4, 1408, 384, Preset::Base),
            (12, 640, 10, 2, 1728, 512, Preset::Custom),
            (12, 768, 12, 4, 2048, 512, Preset::Custom),
        ];

        let mut best_choice = LADDER[0];
        let mut best_log_err = f64::INFINITY;
        for cand in LADDER {
            let mut probe = self.clone();
            probe.model.n_layers = cand.0;
            probe.model.d_model = cand.1;
            probe.model.n_heads = cand.2;
            probe.model.n_kv_heads = cand.3;
            probe.model.d_ff = cand.4;
            probe.model.seq_len = cand.5;
            let est = probe.estimate_specs();
            let embed_factor = if probe.model.tie_embeddings { 1 } else { 2 };
            let embed_params = probe.model.vocab_size * cand.1 * embed_factor;
            let trunk_active = est.active_params.saturating_sub(embed_params).max(512) as f64;
            let log_err = (trunk_active.ln() - desired_trunk_params.ln()).abs();
            if log_err < best_log_err {
                best_log_err = log_err;
                best_choice = cand;
            }
        }

        self.model.n_layers = best_choice.0;
        self.model.d_model = best_choice.1;
        self.model.n_heads = best_choice.2;
        self.model.n_kv_heads = best_choice.3;
        self.model.d_ff = best_choice.4;
        self.model.seq_len = best_choice.5;
        self.preset = best_choice.6;
    }

    /// Computes how many steps equal `epochs` passes over `corpus_tokens` at current batch × accum × seq_len,
    /// without mutating `self.hyper.total_steps` unless the user explicitly clicks to apply it.
    pub fn steps_for_epochs(&self, corpus_tokens: usize, epochs: f64) -> usize {
        let m = self.model.sanitized();
        let tok_per_step =
            (self.hyper.batch_size.max(1) * self.hyper.grad_accum_steps.max(1) * m.seq_len).max(1);
        let target_tokens = ((corpus_tokens.max(tok_per_step) as f64) * epochs.max(0.25)).round() as usize;
        ((target_tokens + tok_per_step - 1) / tok_per_step).clamp(8, 500_000)
    }

    /// Automatically sizes Transformer depth/width AND step count to fit `corpus_tokens`
    /// at `target_ratio` tokens/parameter over `target_epochs` passes through the dataset.
    pub fn auto_size_model_for_dataset(
        &mut self,
        corpus_tokens: usize,
        target_ratio: f64,
        target_epochs: f64,
    ) {
        let epochs = target_epochs.clamp(1.0, 8.0);
        let budget_tokens = ((corpus_tokens.max(4_096) as f64) * epochs) as usize;
        self.fit_architecture_to_dataset_tokens(budget_tokens, target_ratio);
        let steps = self.steps_for_epochs(corpus_tokens, epochs);
        self.hyper.total_steps = steps;
        self.hyper.warmup_steps = ((steps as f64 * 0.08).round() as usize).clamp(2, 2_000);
    }
}

pub fn format_size_mb(mb: f64) -> String {
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{:.1} MB", mb)
    } else if mb >= 1.0 {
        format!("{:.2} MB", mb)
    } else {
        format!("{:.0} KB", (mb * 1024.0).max(1.0))
    }
}

pub fn format_count(n: usize) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

pub fn format_flops(flops: f64) -> String {
    if flops >= 1e12 {
        format!("{:.2} TFLOPs", flops / 1e12)
    } else if flops >= 1e9 {
        format!("{:.2} GFLOPs", flops / 1e9)
    } else if flops >= 1e6 {
        format!("{:.1} MFLOPs", flops / 1e6)
    } else {
        format!("{:.0} FLOPs", flops)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_keeps_head_and_kv_divisibility_valid() {
        let mut cfg = TransformerConfig::default();
        cfg.d_model = 100;
        cfg.n_heads = 6;
        cfg.n_kv_heads = 4;
        let clean = cfg.sanitized();
        assert_eq!(clean.d_model % (clean.n_heads * 2), 0);
        assert_eq!(clean.n_heads % clean.n_kv_heads, 0);
    }

    #[test]
    fn moe_increases_total_params_more_than_active_params() {
        let mut dense = RunConfig::default();
        dense.model.routing = Routing::Dense;
        let mut moe = dense.clone();
        moe.model.routing = Routing::MoE;
        moe.model.moe.n_experts = 6;
        moe.model.moe.top_k = 2;
        moe.model.moe.n_shared_experts = 0;

        let d_est = dense.estimate_specs();
        let m_est = moe.estimate_specs();
        assert!(m_est.total_params > m_est.active_params);
        assert!(m_est.total_params > d_est.total_params * 2);
    }

    #[test]
    fn lion_uses_less_optimizer_memory_than_adamw_and_checkpointing_shrinks_activations() {
        let mut a = RunConfig::default();
        a.model.n_layers = 8;
        a.hyper.optimizer = OptimizerKind::AdamW;
        let mut b = a.clone();
        b.hyper.optimizer = OptimizerKind::Lion;
        b.hardware_exec.activation_checkpointing = true;
        assert!(b.estimate_specs().optimizer_mb < a.estimate_specs().optimizer_mb);
        assert!(b.estimate_specs().activations_mb < a.estimate_specs().activations_mb);
    }

    #[test]
    fn size_prediction_and_chinchilla_ratio_adjuster_work() {
        let mut cfg = RunConfig::default();
        let sz = cfg.predict_sizes();
        assert!(sz.fp32_safetensors_mb > sz.fp16_bf16_mb);
        assert!(sz.fp16_bf16_mb > sz.int8_quant_mb);
        assert!(sz.int8_quant_mb > sz.int4_quant_mb);
        assert!(sz.full_run_folder_mb >= sz.fp32_safetensors_mb * 2.0);

        cfg.apply_target_tokens_per_param(20.0);
        let rep = cfg.token_param_ratio(Some(500_000));
        assert!(
            (rep.tokens_per_param - 20.0).abs() < 1.5,
            "Expected ~20 tok/param, got {}",
            rep.tokens_per_param
        );
        assert!(rep.is_balanced);

        cfg.auto_size_model_for_dataset(100_000_000, 20.0, 1.0);
        assert!(cfg.estimate_specs().total_params > 1_000_000);
    }

    #[test]
    fn ratio_actively_resizes_model_without_overwriting_user_steps() {
        let mut cfg = RunConfig::default();
        cfg.hyper.total_steps = 250;

        cfg.fit_architecture_to_dataset_tokens(400_000, 5.0);
        let params_at_5x = cfg.estimate_specs().active_params;
        assert_eq!(cfg.hyper.total_steps, 250, "user steps must remain untouched");

        cfg.fit_architecture_to_dataset_tokens(400_000, 20.0);
        let params_at_20x = cfg.estimate_specs().active_params;
        assert!(
            params_at_20x < params_at_5x,
            "20x ratio must produce smaller model ({params_at_20x}) than 5x ({params_at_5x})"
        );

        // Verify strict monotonic downsizing across 5x -> 10x -> 20x -> 40x -> 80x even on compact 110K-token corpora!
        let mut prev = usize::MAX;
        for ratio in [5.0, 10.0, 20.0, 40.0, 80.0] {
            cfg.fit_architecture_to_dataset_tokens(110_000, ratio);
            let cur = cfg.estimate_specs().total_params;
            assert!(
                cur < prev,
                "ratio {ratio}x must shrink model size ({cur} < {prev}) on 110K corpus"
            );
            prev = cur;
        }
    }
}

