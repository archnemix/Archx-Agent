//! Purpose: The Model Lab registry — one descriptor per model family (Language & Reasoning, Code & Agentic, Encoder & Representation, SSM / Linear-Time, Vision & Diffusion, Speech/Audio & RL) that the Training Studio organizes its pipelines, data preparation, metrics and playgrounds around. Labs are data, not code: a new lab is one descriptor plus, when its engine lands, one engine module.

use serde::{Deserialize, Serialize};

/// Identity of a Model Lab (a model family the user is building from scratch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LabId {
    /// Autoregressive dense & MoE Transformers (live engine: Slice 1).
    LanguageReasoning,
    /// Code corpora, code BPE vocabularies, long context, syntax-aware eval (live engine: causal, code-tuned presets).
    CodeAgentic,
    /// Bidirectional encoders, embeddings & classification heads (engine: next slice).
    EncoderRepresentation,
    /// Mamba / linear-recurrence sequence models (engine: next slice).
    SsmLinearTime,
    /// Patch/image pipelines, DiT/UNet backbones, flow/diffusion training (engine: next slice).
    VisionDiffusion,
    /// Audio codecs, speech policies & RL training loops (blueprint: later slices).
    SpeechAudioRl,
}

impl LabId {
    pub const ALL: [LabId; 6] = [
        LabId::LanguageReasoning,
        LabId::CodeAgentic,
        LabId::EncoderRepresentation,
        LabId::SsmLinearTime,
        LabId::VisionDiffusion,
        LabId::SpeechAudioRl,
    ];

    pub fn name(self) -> &'static str {
        match self {
            LabId::LanguageReasoning => "Language & Reasoning",
            LabId::CodeAgentic => "Code & Agentic",
            LabId::EncoderRepresentation => "Encoder & Representation",
            LabId::SsmLinearTime => "State-Space / Linear-Time",
            LabId::VisionDiffusion => "Vision & Generative Diffusion",
            LabId::SpeechAudioRl => "Speech / Audio & RL Policy",
        }
    }

    /// One-line description shown on the lab home gallery card.
    pub fn summary(self) -> &'static str {
        match self {
            LabId::LanguageReasoning => "Autoregressive dense & MoE Transformers trained on your mixed corpora.",
            LabId::CodeAgentic => "Causal models on code corpora with code BPE vocabularies and long context.",
            LabId::EncoderRepresentation => "Bidirectional encoders, embeddings and classification heads.",
            LabId::SsmLinearTime => "Mamba-style selective SSM and linear-recurrence sequence models.",
            LabId::VisionDiffusion => "Patch pipelines, DiT/UNet backbones and flow/diffusion training.",
            LabId::SpeechAudioRl => "Audio codecs, speech policies and reinforcement-learning training loops.",
        }
    }

    /// Engine availability shown as a chip on the gallery card.
    pub fn engine_status(self) -> &'static str {
        match self {
            LabId::LanguageReasoning => "Live engine",
            LabId::CodeAgentic => "Live engine",
            LabId::EncoderRepresentation => "Engine · next slice",
            LabId::SsmLinearTime => "Engine · next slice",
            LabId::VisionDiffusion => "Engine · next slice",
            LabId::SpeechAudioRl => "Blueprint",
        }
    }

    pub fn has_live_engine(self) -> bool {
        matches!(self, LabId::LanguageReasoning | LabId::CodeAgentic)
    }

    /// The modality this lab's Data Studio prepares (drives source relevance & codec controls).
    pub fn data_kind(self) -> &'static str {
        match self {
            LabId::VisionDiffusion => "images + captions",
            LabId::SpeechAudioRl => "audio",
            _ => "text",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_six_labs_are_distinct_with_names_and_status() {
        let names: Vec<&str> = LabId::ALL.iter().map(|l| l.name()).collect();
        assert_eq!(names.len(), 6);
        assert_eq!(names.len(), names.into_iter().collect::<std::collections::HashSet<_>>().len());
        for lab in LabId::ALL {
            assert!(!lab.summary().is_empty());
            assert!(!lab.engine_status().is_empty());
        }
    }

    #[test]
    fn live_engines_cover_the_language_and_code_labs() {
        assert!(LabId::LanguageReasoning.has_live_engine());
        assert!(LabId::CodeAgentic.has_live_engine());
        assert!(!LabId::EncoderRepresentation.has_live_engine());
        assert!(!LabId::SsmLinearTime.has_live_engine());
        assert!(!LabId::VisionDiffusion.has_live_engine());
        assert!(!LabId::SpeechAudioRl.has_live_engine());
    }
}
