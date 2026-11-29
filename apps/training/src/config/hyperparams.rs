//! Purpose: Training hyperparameters: optimizer, LR schedule, batch/accumulation/steps/warmup/eval/checkpoint cadence, and sampling configuration.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptimizerKind {
    AdamW,
    Muon,
    Lion,
    SgdNesterov,
}

impl OptimizerKind {
    pub const ALL: [Self; 4] = [Self::AdamW, Self::Muon, Self::Lion, Self::SgdNesterov];

    pub fn label(self) -> &'static str {
        match self {
            Self::AdamW => "AdamW",
            Self::Muon => "Muon + AdamW",
            Self::Lion => "Lion (Low RAM)",
            Self::SgdNesterov => "SGD + Nesterov",
        }
    }

    pub fn state_floats_per_param(self) -> f64 {
        match self {
            Self::AdamW => 2.0,
            Self::Muon => 1.25,
            Self::Lion => 1.0,
            Self::SgdNesterov => 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LrSchedule {
    Cosine,
    Wsd,
    Linear,
    InvSqrt,
    Constant,
}

impl LrSchedule {
    pub const ALL: [Self; 5] = [Self::Cosine, Self::Wsd, Self::Linear, Self::InvSqrt, Self::Constant];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cosine => "Warmup + Cosine",
            Self::Wsd => "Warmup-Stable-Decay",
            Self::Linear => "Warmup + Linear",
            Self::InvSqrt => "Inverse Sqrt",
            Self::Constant => "Warmup + Constant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hyperparams {
    pub master_seed: u64,
    pub optimizer: OptimizerKind,
    pub lr_schedule: LrSchedule,
    pub lr: f64,
    pub min_lr_ratio: f64,
    pub weight_decay: f64,
    pub beta1: f64,
    pub beta2: f64,
    pub grad_clip_norm: f32,
    pub label_smoothing: f32,
    pub batch_size: usize,
    pub grad_accum_steps: usize,
    pub total_steps: usize,
    pub warmup_steps: usize,
    pub eval_every: usize,
    pub checkpoint_every: usize,
    pub nan_rollback: bool,
    pub compute_threads: usize,
}

impl Default for Hyperparams {
    fn default() -> Self {
        let default_threads = std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1).clamp(1, 8))
            .unwrap_or(2);
        Self {
            master_seed: 42,
            optimizer: OptimizerKind::AdamW,
            lr_schedule: LrSchedule::Cosine,
            lr: 3e-3,
            min_lr_ratio: 0.1,
            weight_decay: 0.01,
            beta1: 0.9,
            beta2: 0.95,
            grad_clip_norm: 1.0,
            label_smoothing: 0.0,
            batch_size: 8,
            grad_accum_steps: 1,
            total_steps: 120,
            warmup_steps: 12,
            eval_every: 20,
            checkpoint_every: 40,
            nan_rollback: true,
            compute_threads: default_threads,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplingConfig {
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: usize,
    pub repetition_penalty: f32,
    pub max_new_tokens: usize,
    pub seed: u64,
    pub ab_compare: bool,
}

impl Default for SamplingConfig {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            top_p: 0.9,
            top_k: 32,
            repetition_penalty: 1.08,
            max_new_tokens: 96,
            seed: 42,
            ab_compare: false,
        }
    }
}

