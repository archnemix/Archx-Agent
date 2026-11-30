//! Purpose: Transformer architecture configuration: norm/activation/position/init kinds, MoEConfig, TransformerConfig and its sizing-aware defaults.

use serde::{Deserialize, Serialize};
use crate::rng::{PrngAlgorithm};
use crate::config::{Preset, Routing};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NormKind {
    RmsNorm,
    LayerNorm,
}

impl NormKind {
    pub const ALL: [Self; 2] = [Self::RmsNorm, Self::LayerNorm];

    pub fn label(self) -> &'static str {
        match self {
            Self::RmsNorm => "RMSNorm",
            Self::LayerNorm => "LayerNorm",
        }
    }
}

/// Layer normalization topology inside each Transformer residual block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NormPlacement {
    #[default]
    PreNorm,
    PostNorm,
    SandwichNorm,
}

impl NormPlacement {
    pub const ALL: [Self; 3] = [Self::PreNorm, Self::PostNorm, Self::SandwichNorm];

    pub fn label(self) -> &'static str {
        match self {
            Self::PreNorm => "Pre-Norm (Llama / GPT-2)",
            Self::PostNorm => "Post-Norm (Vaswani 2017)",
            Self::SandwichNorm => "Sandwich-Norm (Gemma-2)",
        }
    }
}

/// Residual projection scaling scheme for deep/wide stability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ResidualScaleMode {
    Standard,
    #[default]
    Gpt2DepthScaled,
    MuPWidthScaled,
}

impl ResidualScaleMode {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Gpt2DepthScaled, Self::MuPWidthScaled];

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "1.0x Unscaled",
            Self::Gpt2DepthScaled => "1 / √(2·L) Depth Scale",
            Self::MuPWidthScaled => "μP Width + Depth Scale",
        }
    }
}

/// RoPE frequency scaling mode for extended context horizons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RopeScalingMode {
    #[default]
    None,
    Linear2x,
    Linear4x,
    NtkDynamic,
}

impl RopeScalingMode {
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::Linear2x,
        Self::Linear4x,
        Self::NtkDynamic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Standard RoPE",
            Self::Linear2x => "Linear 2x Interpolation",
            Self::Linear4x => "Linear 4x Interpolation",
            Self::NtkDynamic => "NTK-Aware Base Scaling",
        }
    }
}

/// Input embedding variance scaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EmbedScaleMode {
    #[default]
    One,
    SqrtDModel,
}

impl EmbedScaleMode {
    pub const ALL: [Self; 2] = [Self::One, Self::SqrtDModel];

    pub fn label(self) -> &'static str {
        match self {
            Self::One => "1.0x Raw",
            Self::SqrtDModel => "√d_model (Gemma / Vaswani)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivationKind {
    SwiGlu,
    GeGlu,
    Gelu,
    Silu,
    Relu2,
}

impl ActivationKind {
    pub const ALL: [Self; 5] = [Self::SwiGlu, Self::GeGlu, Self::Gelu, Self::Silu, Self::Relu2];

    pub fn label(self) -> &'static str {
        match self {
            Self::SwiGlu => "SwiGLU",
            Self::GeGlu => "GeGLU",
            Self::Gelu => "GELU",
            Self::Silu => "SiLU",
            Self::Relu2 => "ReLU²",
        }
    }

    pub fn is_gated(self) -> bool {
        matches!(self, Self::SwiGlu | Self::GeGlu)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PosEncoding {
    RoPE,
    Sinusoidal,
    Learned,
    None,
}

impl PosEncoding {
    pub const ALL: [Self; 4] = [Self::RoPE, Self::Sinusoidal, Self::Learned, Self::None];

    pub fn label(self) -> &'static str {
        match self {
            Self::RoPE => "RoPE (Rotary)",
            Self::Sinusoidal => "Sinusoidal",
            Self::Learned => "Learned Absolute",
            Self::None => "NoPos (Causal Mask)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InitDist {
    Normal,
    TruncatedNormal,
    XavierUniform,
    KaimingNormal,
}

impl InitDist {
    pub const ALL: [Self; 4] = [
        Self::Normal,
        Self::TruncatedNormal,
        Self::XavierUniform,
        Self::KaimingNormal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal (σ)",
            Self::TruncatedNormal => "Truncated Normal (±2σ)",
            Self::XavierUniform => "Xavier Uniform",
            Self::KaimingNormal => "Kaiming Normal",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoEConfig {
    pub n_experts: usize,
    pub top_k: usize,
    pub n_shared_experts: usize,
    pub aux_loss_weight: f32,
    pub z_loss_weight: f32,
    pub router_jitter: f32,
}

impl Default for MoEConfig {
    fn default() -> Self {
        Self {
            n_experts: 4,
            top_k: 2,
            n_shared_experts: 1,
            aux_loss_weight: 0.02,
            z_loss_weight: 0.001,
            router_jitter: 0.01,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformerConfig {
    pub vocab_size: usize,
    pub seq_len: usize,
    pub n_layers: usize,
    pub d_model: usize,
    pub n_heads: usize,
    pub n_kv_heads: usize,
    pub d_ff: usize,
    pub norm: NormKind,
    #[serde(default)]
    pub norm_placement: NormPlacement,
    pub norm_eps: f64,
    pub activation: ActivationKind,
    pub pos_encoding: PosEncoding,
    pub rope_theta: f32,
    #[serde(default)]
    pub rope_scaling: RopeScalingMode,
    #[serde(default)]
    pub embed_scale: EmbedScaleMode,
    pub qk_norm: bool,
    pub tie_embeddings: bool,
    pub use_bias: bool,
    pub dropout: f32,
    pub sliding_window: usize, // 0 = full causal context
    #[serde(default)]
    pub attn_logit_softcap: f32, // 0.0 = disabled; e.g. 30.0 or 50.0 = Gemma-2 tanh softcap
    #[serde(default)]
    pub final_logit_softcap: f32, // 0.0 = disabled; e.g. 30.0 = output logit tanh softcap
    pub routing: Routing,
    /// Bidirectional attention (no causal mask) — the Encoder & Representation lab
    /// trains this with a masked-token prediction objective.
    #[serde(default)]
    pub bidirectional: bool,
    pub moe: MoEConfig,
    pub init_dist: InitDist,
    pub init_std: f32,
    #[serde(default = "default_trunc_sigma")]
    pub truncated_sigma: f32,
    pub residual_scale: bool,
    #[serde(default)]
    pub residual_scale_mode: ResidualScaleMode,
    pub init_seed: u64,
    #[serde(default)]
    pub prng_algorithm: PrngAlgorithm,
}

fn default_trunc_sigma() -> f32 {
    2.0
}

impl Default for TransformerConfig {
    fn default() -> Self {
        Self::from_preset(Preset::Nano, Routing::Dense)
    }
}

impl TransformerConfig {
    pub fn from_preset(preset: Preset, routing: Routing) -> Self {
        let (seq_len, n_layers, d_model, n_heads, n_kv_heads, d_ff) = match preset {
            Preset::Nano => (96, 3, 96, 4, 2, 256),
            Preset::Micro => (160, 4, 192, 6, 2, 512),
            Preset::Small => (256, 6, 384, 6, 2, 1024),
            Preset::Base | Preset::Custom => (512, 8, 512, 8, 4, 1536),
        };
        Self {
            vocab_size: 512,
            seq_len,
            n_layers,
            d_model,
            n_heads,
            n_kv_heads,
            d_ff,
            norm: NormKind::RmsNorm,
            norm_placement: NormPlacement::PreNorm,
            norm_eps: 1e-5,
            activation: ActivationKind::SwiGlu,
            pos_encoding: PosEncoding::RoPE,
            rope_theta: 10_000.0,
            rope_scaling: RopeScalingMode::None,
            embed_scale: EmbedScaleMode::One,
            qk_norm: true,
            tie_embeddings: true,
            use_bias: false,
            dropout: 0.0,
            sliding_window: 0,
            attn_logit_softcap: 0.0,
            final_logit_softcap: 0.0,
            routing,
            bidirectional: false,
            moe: MoEConfig::default(),
            init_dist: InitDist::TruncatedNormal,
            init_std: 0.02,
            truncated_sigma: 2.0,
            residual_scale: true,
            residual_scale_mode: ResidualScaleMode::Gpt2DepthScaled,
            init_seed: 42,
            prng_algorithm: PrngAlgorithm::SplitMix64,
        }
    }

    /// Normalizes invariants so invalid combinations (such as `d_model % n_heads != 0`
    /// or `n_heads % n_kv_heads != 0`) self-heal cleanly before tensor allocation.
    pub fn sanitized(&self) -> Self {
        let mut cfg = self.clone();
        cfg.vocab_size = cfg.vocab_size.clamp(16, 262_144);
        cfg.seq_len = cfg.seq_len.clamp(16, 8192);
        cfg.n_layers = cfg.n_layers.clamp(1, 64);
        cfg.n_heads = cfg.n_heads.clamp(1, 64);
        let unit = (cfg.n_heads * 2).max(2);
        cfg.d_model = ((cfg.d_model.max(unit) + unit - 1) / unit) * unit;
        cfg.n_kv_heads = cfg.n_kv_heads.clamp(1, cfg.n_heads);
        while cfg.n_heads % cfg.n_kv_heads != 0 && cfg.n_kv_heads > 1 {
            cfg.n_kv_heads -= 1;
        }
        cfg.d_ff = cfg.d_ff.clamp(cfg.d_model, 32_768);
        cfg.moe.n_experts = cfg.moe.n_experts.clamp(2, 32);
        cfg.moe.top_k = cfg.moe.top_k.clamp(1, cfg.moe.n_experts);
        cfg.moe.n_shared_experts = cfg.moe.n_shared_experts.min(4);
        cfg.dropout = cfg.dropout.clamp(0.0, 0.5);
        cfg.init_std = cfg.init_std.clamp(0.001, 0.25);
        cfg.truncated_sigma = cfg.truncated_sigma.clamp(1.0, 5.0);
        cfg.attn_logit_softcap = cfg.attn_logit_softcap.clamp(0.0, 200.0);
        cfg.final_logit_softcap = cfg.final_logit_softcap.clamp(0.0, 200.0);
        cfg
    }

    pub fn head_dim(&self) -> usize {
        self.d_model / self.n_heads.max(1)
    }

    pub fn attention_mode_label(&self) -> &'static str {
        if self.n_kv_heads == self.n_heads {
            "MHA"
        } else if self.n_kv_heads == 1 {
            "MQA"
        } else {
            "GQA"
        }
    }
}

