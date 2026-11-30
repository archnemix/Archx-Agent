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
            LabId::EncoderRepresentation => "Live engine",
            LabId::SsmLinearTime => "Engine · next slice",
            LabId::VisionDiffusion => "Engine · next slice",
            LabId::SpeechAudioRl => "Blueprint",
        }
    }

    pub fn has_live_engine(self) -> bool {
        matches!(self, LabId::LanguageReasoning | LabId::CodeAgentic | LabId::EncoderRepresentation)
    }

    /// One-glyph mark for the gallery card.
    pub fn glyph(self) -> &'static str {
        match self {
            LabId::LanguageReasoning => "Λ",
            LabId::CodeAgentic => "</>",
            LabId::EncoderRepresentation => "◫",
            LabId::SsmLinearTime => "∿",
            LabId::VisionDiffusion => "◉",
            LabId::SpeechAudioRl => "♪",
        }
    }

    /// Compact label for the lab-context pill (topbar).
    pub fn short_name(self) -> &'static str {
        match self {
            LabId::LanguageReasoning => "Language",
            LabId::CodeAgentic => "Code",
            LabId::EncoderRepresentation => "Encoder",
            LabId::SsmLinearTime => "SSM",
            LabId::VisionDiffusion => "Vision",
            LabId::SpeechAudioRl => "Speech",
        }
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

/// A Model Lab descriptor — the per-lab data the Data Studio and Training
/// Studio consume (corpus relevance, defaults, metrics). One descriptor per
/// `LabId`; adding a lab is adding one entry here.
#[derive(Debug, Clone, Copy)]
pub struct Lab {
    pub id: LabId,
    /// Built-in corpora to list first on the Sources screen (lab relevance).
    pub builtin_priority: [crate::config::DatasetSource; 4],
    /// Default tokenizer kind for this lab's data.
    pub default_tokenizer: crate::config::TokenizerKind,
    /// Suggested starting preset.
    pub default_preset: crate::config::Preset,
    /// Suggested model subcategory (the Encoder lab opens on the bidirectional encoder).
    pub default_subcategory: crate::config::ModelSubcategory,
    /// Metric labels shown in the lab's Evaluate stage.
    pub metrics: &'static [&'static str],
}

impl Lab {
    pub fn for_id(id: LabId) -> Lab {
        match id {
            LabId::LanguageReasoning => Lab {
                id,
                builtin_priority: [
                    crate::config::DatasetSource::BuiltinTinyDialogues,
                    crate::config::DatasetSource::BuiltinLogicQa,
                    crate::config::DatasetSource::BuiltinClassicVerse,
                    crate::config::DatasetSource::BuiltinRustCode,
                ],
                default_tokenizer: crate::config::TokenizerKind::ByteLevelBpe,
                default_preset: crate::config::Preset::Nano,
                default_subcategory: crate::config::ModelSubcategory::DenseDecoder,
                metrics: &["train loss", "val loss", "perplexity", "tokens/s"],
            },
            LabId::CodeAgentic => Lab {
                id,
                builtin_priority: [
                    crate::config::DatasetSource::BuiltinRustCode,
                    crate::config::DatasetSource::BuiltinLogicQa,
                    crate::config::DatasetSource::BuiltinTinyDialogues,
                    crate::config::DatasetSource::BuiltinClassicVerse,
                ],
                default_tokenizer: crate::config::TokenizerKind::ByteLevelBpe,
                default_preset: crate::config::Preset::Nano,
                default_subcategory: crate::config::ModelSubcategory::DenseDecoder,
                metrics: &["train loss", "val loss", "code eval (pass-rate)", "tokens/s"],
            },
            LabId::EncoderRepresentation => Lab {
                id,
                builtin_priority: [
                    crate::config::DatasetSource::BuiltinClassicVerse,
                    crate::config::DatasetSource::BuiltinTinyDialogues,
                    crate::config::DatasetSource::BuiltinLogicQa,
                    crate::config::DatasetSource::BuiltinRustCode,
                ],
                default_tokenizer: crate::config::TokenizerKind::ByteLevelBpe,
                default_preset: crate::config::Preset::Micro,
                default_subcategory: crate::config::ModelSubcategory::EncoderOnly,
                metrics: &["train loss", "val loss", "embedding cosine sim"],
            },
            LabId::SsmLinearTime => Lab {
                id,
                builtin_priority: [
                    crate::config::DatasetSource::BuiltinTinyDialogues,
                    crate::config::DatasetSource::BuiltinClassicVerse,
                    crate::config::DatasetSource::BuiltinLogicQa,
                    crate::config::DatasetSource::BuiltinRustCode,
                ],
                default_tokenizer: crate::config::TokenizerKind::ByteLevelBpe,
                default_preset: crate::config::Preset::Nano,
                default_subcategory: crate::config::ModelSubcategory::DenseDecoder,
                metrics: &["train loss", "val loss", "tokens/s"],
            },
            LabId::VisionDiffusion => Lab {
                id,
                builtin_priority: [
                    crate::config::DatasetSource::BuiltinClassicVerse,
                    crate::config::DatasetSource::BuiltinTinyDialogues,
                    crate::config::DatasetSource::BuiltinLogicQa,
                    crate::config::DatasetSource::BuiltinRustCode,
                ],
                default_tokenizer: crate::config::TokenizerKind::ByteLevelBpe,
                default_preset: crate::config::Preset::Nano,
                default_subcategory: crate::config::ModelSubcategory::DenseDecoder,
                metrics: &["reconstruction loss", "flow-match loss", "FID (eval)"],
            },
            LabId::SpeechAudioRl => Lab {
                id,
                builtin_priority: [
                    crate::config::DatasetSource::BuiltinTinyDialogues,
                    crate::config::DatasetSource::BuiltinLogicQa,
                    crate::config::DatasetSource::BuiltinClassicVerse,
                    crate::config::DatasetSource::BuiltinRustCode,
                ],
                default_tokenizer: crate::config::TokenizerKind::ByteLevelBpe,
                default_preset: crate::config::Preset::Nano,
                default_subcategory: crate::config::ModelSubcategory::DenseDecoder,
                metrics: &["policy reward (RL)", "val loss"],
            },
        }
    }

    /// All six labs, in gallery order.
    pub fn all() -> [Lab; 6] {
        let mut out = [Self::for_id(LabId::ALL[0]); 6];
        for (i, id) in LabId::ALL.iter().enumerate() {
            out[i] = Self::for_id(*id);
        }
        out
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
    fn live_engines_cover_the_language_code_and_encoder_labs() {
        assert!(LabId::LanguageReasoning.has_live_engine());
        assert!(LabId::CodeAgentic.has_live_engine());
        assert!(LabId::EncoderRepresentation.has_live_engine());
        assert!(!LabId::SsmLinearTime.has_live_engine());
        assert!(!LabId::VisionDiffusion.has_live_engine());
        assert!(!LabId::SpeechAudioRl.has_live_engine());
    }

    #[test]
    fn every_lab_has_a_full_descriptor() {
        for lab in Lab::all() {
            assert_eq!(lab.id, lab.id); // identity
            assert!(!lab.metrics.is_empty());
            // builtin priority must be exactly the four built-ins, each once
            let b = lab.builtin_priority;
            let builtins: usize = b.iter().filter(|s| matches!(
                **s,
                crate::config::DatasetSource::BuiltinTinyDialogues
                    | crate::config::DatasetSource::BuiltinRustCode
                    | crate::config::DatasetSource::BuiltinLogicQa
                    | crate::config::DatasetSource::BuiltinClassicVerse
            )).count();
            assert_eq!(builtins, 4, "lab {:?} priority must be all built-ins", lab.id);
            for i in 0..b.len() {
                for j in (i + 1)..b.len() {
                    assert_ne!(b[i], b[j], "duplicate corpus in {:?} priority", lab.id);
                }
            }
        }
    }

    #[test]
    fn code_lab_leads_with_code_corpus_language_lab_with_dialogues() {
        assert_eq!(Lab::for_id(LabId::CodeAgentic).builtin_priority[0], crate::config::DatasetSource::BuiltinRustCode);
        assert_eq!(Lab::for_id(LabId::LanguageReasoning).builtin_priority[0], crate::config::DatasetSource::BuiltinTinyDialogues);
    }
}
