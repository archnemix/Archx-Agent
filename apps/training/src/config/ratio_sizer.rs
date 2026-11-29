//! Purpose: Tokens-per-parameter ratio sizing data types: ModelSpecEstimate, SizePrediction and TokenParamRatioSummary.

use serde::{Deserialize, Serialize};

/// Real-time analytical parameter, RAM, KV-cache, and FLOPs breakdown.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModelSpecEstimate {
    pub total_params: usize,
    pub active_params: usize,
    pub weights_mb: f64,
    pub optimizer_mb: f64,
    pub activations_mb: f64,
    pub kv_cache_kb: f64,
    pub total_train_mb: f64,
    pub flops_per_step: f64,
}

/// Exact disk & runtime memory size forecast for exported checkpoints and local inference.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SizePrediction {
    pub total_params: usize,
    pub active_params: usize,
    /// Exact `.safetensors` single-checkpoint size in FP32 (`4 bytes/param` + JSON header).
    pub fp32_safetensors_mb: f64,
    /// Half-precision (`BF16` / `FP16`) checkpoint size (`2 bytes/param` + header).
    pub fp16_bf16_mb: f64,
    /// 8-bit quantized deployment estimate (`~1.05 bytes/param` including scales).
    pub int8_quant_mb: f64,
    /// 4-bit group-quantized deployment estimate (`~0.56 bytes/param` including scales).
    pub int4_quant_mb: f64,
    /// Total disk space for a full run folder (`best/` + `latest/` + optional `genesis/` + `tokenizer.json` + logs).
    pub full_run_folder_mb: f64,
    /// Peak RAM/VRAM required during training (accounting for micro-batching, chunked CE & checkpointing).
    pub peak_train_ram_mb: f64,
    /// RAM required to chat with the model in Playground (`FP32` weights + context KV cache).
    pub chat_fp32_ram_mb: f64,
    /// RAM required for `FP16`/`BF16` inference (`2B` weights + context KV cache).
    pub chat_fp16_ram_mb: f64,
}

/// Chinchilla / Llama scaling-law analysis of scheduled training tokens vs. active model parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenParamRatioSummary {
    pub active_params: usize,
    pub tokens_per_step: usize,
    pub scheduled_tokens: usize,
    pub tokens_per_param: f64,
    pub chinchilla_optimal_tokens: usize,
    pub chinchilla_optimal_steps: usize,
    pub corpus_tokens: Option<usize>,
    pub epochs_over_corpus: Option<f64>,
    pub status_badge: &'static str,
    pub plain_advice: String,
    pub is_balanced: bool,
}

