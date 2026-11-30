//! Purpose: Composable model taxonomy: category, subcategory, modality, mechanism, backbone and routing axes with their labels and capability metadata.

use serde::{Deserialize, Serialize};

/// Top-level AI model family (Category -> Subcategory).
/// Only `Transformer` is enabled in the current engine slice; upcoming categories are shown
/// disabled so users see the broader Archx AI model taxonomy cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ModelCategory {
    #[default]
    Transformer,
    Diffusion,
    StateSpace,
    Vision,
    AudioSpeech,
    Reinforcement,
}

impl ModelCategory {
    pub const ALL: [Self; 6] = [
        Self::Transformer,
        Self::Diffusion,
        Self::StateSpace,
        Self::Vision,
        Self::AudioSpeech,
        Self::Reinforcement,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Transformer => "Transformer",
            Self::Diffusion => "Diffusion & Flow",
            Self::StateSpace => "State Space (SSM)",
            Self::Vision => "Vision Backbone",
            Self::AudioSpeech => "Speech & Audio",
            Self::Reinforcement => "RL & Policy",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Transformer => "Attention-based language & sequence models",
            Self::Diffusion => "Iterative denoising & flow-matching generators",
            Self::StateSpace => "Linear-time Mamba / RWKV recurrent state models",
            Self::Vision => "ViT & ConvNeXt image classification/backbone models",
            Self::AudioSpeech => "Conformer ASR & neural audio codec models",
            Self::Reinforcement => "Policy gradient (PPO / GRPO) & reward models",
        }
    }

    pub fn is_enabled(self) -> bool {
        matches!(self, Self::Transformer)
    }
}

/// Second-level model architecture within the selected `ModelCategory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ModelSubcategory {
    #[default]
    DenseDecoder,
    SparseMoeDecoder,
    EncoderOnly,
    EncoderDecoder,
}

impl ModelSubcategory {
    pub const TRANSFORMER_ALL: [Self; 4] = [
        Self::DenseDecoder,
        Self::SparseMoeDecoder,
        Self::EncoderOnly,
        Self::EncoderDecoder,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DenseDecoder => "Causal Decoder (Dense)",
            Self::SparseMoeDecoder => "Sparse MoE Decoder",
            Self::EncoderOnly => "Bidirectional Encoder",
            Self::EncoderDecoder => "Seq2Seq Encoder-Decoder",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::DenseDecoder => "Causal Dense",
            Self::SparseMoeDecoder => "Sparse MoE",
            Self::EncoderOnly => "Encoder",
            Self::EncoderDecoder => "Seq2Seq",
        }
    }

    pub fn is_enabled(self) -> bool {
        matches!(self, Self::DenseDecoder | Self::SparseMoeDecoder | Self::EncoderOnly)
    }

    pub fn to_routing(self) -> Routing {
        match self {
            Self::SparseMoeDecoder => Routing::MoE,
            _ => Routing::Dense,
        }
    }

    pub fn from_routing(r: Routing) -> Self {
        match r {
            Routing::Dense => Self::DenseDecoder,
            Routing::MoE => Self::SparseMoeDecoder,
        }
    }
}

/// Axis A: Input/output modality. Slice 1/2 implements `Text` end-to-end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Modality {
    Text,
    Image,
    Audio,
    Multimodal,
    Ocr,
}

impl Modality {
    pub const ALL: [Self; 5] = [Self::Text, Self::Image, Self::Audio, Self::Multimodal, Self::Ocr];

    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text · Language",
            Self::Image => "Image · Vision",
            Self::Audio => "Audio · Speech",
            Self::Multimodal => "Multimodal",
            Self::Ocr => "OCR · Document",
        }
    }

    pub fn is_live_in_slice(self) -> bool {
        matches!(self, Self::Text)
    }
}

/// Axis B: Generative training objective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mechanism {
    Autoregressive,
    DiscreteDiffusion,
    ContinuousDiffusion,
    FlowMatching,
    Seq2Seq,
}

impl Mechanism {
    pub const ALL: [Self; 5] = [
        Self::Autoregressive,
        Self::DiscreteDiffusion,
        Self::ContinuousDiffusion,
        Self::FlowMatching,
        Self::Seq2Seq,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Autoregressive => "Autoregressive (Causal)",
            Self::DiscreteDiffusion => "Discrete Diffusion (Masked)",
            Self::ContinuousDiffusion => "Continuous Diffusion",
            Self::FlowMatching => "Flow Matching",
            Self::Seq2Seq => "Seq2Seq",
        }
    }

    pub fn is_live_in_slice(self) -> bool {
        matches!(self, Self::Autoregressive)
    }
}

/// Axis C: Sequence/spatial backbone. Engine #1 is `Transformer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backbone {
    Transformer,
    Mamba,
    Jamba,
    Rwkv,
    DiT,
    UNet,
    Hypernetwork,
}

impl Backbone {
    pub const ALL: [Self; 7] = [
        Self::Transformer,
        Self::Mamba,
        Self::Jamba,
        Self::Rwkv,
        Self::DiT,
        Self::UNet,
        Self::Hypernetwork,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Transformer => "Transformer",
            Self::Mamba => "Mamba (SSM)",
            Self::Jamba => "Jamba (Hybrid)",
            Self::Rwkv => "RWKV",
            Self::DiT => "DiT",
            Self::UNet => "UNet",
            Self::Hypernetwork => "Hypernetwork",
        }
    }

    pub fn is_live_in_slice(self) -> bool {
        matches!(self, Self::Transformer)
    }
}

/// Axis D: Feed-forward routing (`Dense` and `MoE` are both live).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Routing {
    Dense,
    MoE,
}

impl Routing {
    pub const ALL: [Self; 2] = [Self::Dense, Self::MoE];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dense => "Dense FFN",
            Self::MoE => "Mixture-of-Experts (MoE)",
        }
    }
}

