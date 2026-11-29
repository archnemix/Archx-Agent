//! Purpose: Tokenizer configuration: kind, pre-tokenization, digit/unicode policies, vocab rules and TokenizerConfig defaults.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenizerKind {
    ByteLevelBpe,
    WordPiece,
    Unigram,
    CharLevel,
    PretrainedFile,
}

impl TokenizerKind {
    pub const ALL: [Self; 5] = [
        Self::ByteLevelBpe,
        Self::WordPiece,
        Self::Unigram,
        Self::CharLevel,
        Self::PretrainedFile,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ByteLevelBpe => "Byte-Level BPE",
            Self::WordPiece => "WordPiece",
            Self::Unigram => "Unigram (Viterbi)",
            Self::CharLevel => "Character-Level",
            Self::PretrainedFile => "Load tokenizer.json",
        }
    }

    pub fn family_badge(self) -> &'static str {
        match self {
            Self::ByteLevelBpe => "GPT-4 / Llama-3 / Qwen",
            Self::WordPiece => "BERT / Electra",
            Self::Unigram => "SentencePiece / Gemma / T5",
            Self::CharLevel => "Karpathy / Algorithmic",
            Self::PretrainedFile => "External HF JSON",
        }
    }
}

/// Pre-tokenization boundary rule applied before subword merges or scoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PreTokenizeMode {
    #[default]
    Gpt4Regex,
    WhitespacePunct,
    CodeIndentAware,
    RawStream,
}

impl PreTokenizeMode {
    pub const ALL: [Self; 4] = [
        Self::Gpt4Regex,
        Self::WhitespacePunct,
        Self::CodeIndentAware,
        Self::RawStream,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Gpt4Regex => "GPT-4 / Llama-3 Boundaries",
            Self::WhitespacePunct => "Whitespace + Punctuation",
            Self::CodeIndentAware => "Code & Indent Aware",
            Self::RawStream => "Cross-Boundary Raw Stream",
        }
    }
}

/// Controls how numeric literals are segmented before subword merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DigitPolicy {
    IndividualDigits,
    #[default]
    ChunksOf3,
    WholeNumbers,
}

impl DigitPolicy {
    pub const ALL: [Self; 3] = [Self::IndividualDigits, Self::ChunksOf3, Self::WholeNumbers];

    pub fn label(self) -> &'static str {
        match self {
            Self::IndividualDigits => "Single Digits (0-9 · Math Optimal)",
            Self::ChunksOf3 => "1-to-3 Digit Groups (GPT-4 / Llama-3)",
            Self::WholeNumbers => "Merge Full Numbers",
        }
    }
}

/// Text normalization applied prior to pre-tokenization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UnicodeNorm {
    #[default]
    None,
    CleanWhitespace,
    Lowercase,
}

impl UnicodeNorm {
    pub const ALL: [Self; 3] = [Self::None, Self::CleanWhitespace, Self::Lowercase];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Raw UTF-8 (Lossless)",
            Self::CleanWhitespace => "Normalize Control & CRLF",
            Self::Lowercase => "Case-Folded Lowercase",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenizerConfig {
    pub kind: TokenizerKind,
    pub vocab_size: usize,
    pub min_frequency: usize,
    pub pretrained_path: String,
    pub sequence_packing: bool,
    pub add_bos_eos: bool,
    pub lowercase: bool,
    #[serde(default)]
    pub pre_tokenize: PreTokenizeMode,
    #[serde(default)]
    pub digit_policy: DigitPolicy,
    #[serde(default)]
    pub normalization: UnicodeNorm,
    #[serde(default = "default_true")]
    pub byte_fallback: bool,
    #[serde(default = "default_pad_multiple")]
    pub pad_to_multiple: usize,
    #[serde(default)]
    pub subword_dropout: f32,
    #[serde(default)]
    pub custom_special_tokens: String,
}

fn default_true() -> bool {
    true
}

fn default_pad_multiple() -> usize {
    64
}

impl Default for TokenizerConfig {
    fn default() -> Self {
        Self {
            kind: TokenizerKind::ByteLevelBpe,
            vocab_size: 512,
            min_frequency: 2,
            pretrained_path: String::new(),
            sequence_packing: true,
            add_bos_eos: true,
            lowercase: false,
            pre_tokenize: PreTokenizeMode::Gpt4Regex,
            digit_policy: DigitPolicy::ChunksOf3,
            normalization: UnicodeNorm::None,
            byte_fallback: true,
            pad_to_multiple: 64,
            subword_dropout: 0.0,
            custom_special_tokens: "<think>,</think>".to_owned(),
        }
    }
}

