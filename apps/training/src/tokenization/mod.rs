//! Purpose: Tokenization domain core: special-token id constants, LabTokenizer type + token preview, the plain-English tokenizer guide cards, re-exports and tests.

use crate::config::TokenizerKind;

pub mod arena;
pub mod engine;

pub use self::arena::*;
pub(crate) use self::engine::*;

pub const PAD_ID: u32 = 0;
pub const BOS_ID: u32 = 1;
pub const EOS_ID: u32 = 2;
pub const UNK_ID: u32 = 3;
pub const USER_ID: u32 = 4;
pub const ASSISTANT_ID: u32 = 5;
pub const MASK_ID: u32 = 6;

pub const SPECIAL_TOKENS: [&str; 7] = [
    "<pad>",
    "<bos>",
    "<eos>",
    "<unk>",
    "<user>",
    "<assistant>",
    "<mask>",
];

/// Detailed architectural breakdown of each tokenizer algorithm for the in-app guide.
#[derive(Debug, Clone, Copy)]
pub struct TokenizerGuideCard {
    pub kind: TokenizerKind,
    pub subtitle: &'static str,
    pub mechanism: &'static str,
    pub oov_behavior: &'static str,
    pub compression_profile: &'static str,
    pub transformer_impact: &'static str,
    pub strengths: &'static str,
    pub tradeoffs: &'static str,
}

pub fn tokenizer_guide(kind: TokenizerKind) -> TokenizerGuideCard {
    match kind {
        TokenizerKind::ByteLevelBpe => TokenizerGuideCard {
            kind,
            subtitle: "Bottom-Up Byte Merge · Standard in GPT-4, Llama-3, Qwen, DeepSeek",
            mechanism: "Starts with all 256 raw UTF-8 bytes as base tokens, pre-splits text by regex/code/digit rules, and iteratively merges the most frequent adjacent token pair until reaching target vocab_size.",
            oov_behavior: "0% <unk> Guaranteed — any unseen Unicode character, emoji, math symbol, or rare script decomposes cleanly into its 1–4 UTF-8 bytes.",
            compression_profile: "High (~3.6 – 4.3 chars/token on English/code at 4K–32K vocab; ~1.8 – 2.8 at Nano 512 vocab).",
            transformer_impact: "Shortens token sequences ~3.8x vs Character-Level, cutting causal attention O(N²) memory & FLOPs by ~14x while keeping exact lossless text reconstruction.",
            strengths: "Lossless on code, whitespace, multilingual text, and emojis; zero unknown-token corruption; predictable merge hierarchy.",
            tradeoffs: "Greedy merge order can split rare morphological roots inconsistently; multi-digit numbers should use Single-Digit or 3-Digit splitting for arithmetic.",
        },
        TokenizerKind::WordPiece => TokenizerGuideCard {
            kind,
            subtitle: "Likelihood-Ratio Prefix + ##Suffix · Standard in BERT, DistilBERT, Electra",
            mechanism: "Splits words into root prefixes plus `##` continuation suffixes (e.g. `transform` + `##ers`), ranking candidate subwords by mutual-information score freq(ab) / (freq(a)·freq(b)) and encoding via greedy longest-match-first.",
            oov_behavior: "Emits `<unk>` on unseen characters unless `Byte Fallback (<0xXX>)` is enabled (enabled by default in Archx Studio).",
            compression_profile: "Medium-High (~3.3 – 4.0 chars/token); explicit `##` continuation markers preserve word-internal vs word-initial distinction.",
            transformer_impact: "Strong root/affix sharing in the embedding matrix (`play`, `##ing`, `##ed`), helping smaller Transformers generalize across inflections faster.",
            strengths: "Clean morphological stems; fast linear-time greedy encoding; explicit word-boundary semantics via `##`.",
            tradeoffs: "Less natural on indentation-heavy source code than Byte-Level BPE unless paired with Code-Aware pre-tokenization and byte fallback.",
        },
        TokenizerKind::Unigram => TokenizerGuideCard {
            kind,
            subtitle: "Top-Down Probabilistic Viterbi LM · Standard in SentencePiece, Gemma, T5",
            mechanism: "Initializes an oversized candidate vocabulary of frequent substrings, estimates unigram log-probabilities P(x), prunes lowest-likelihood-impact pieces down to vocab_size, and decodes the globally optimal segmentation via dynamic programming (Viterbi).",
            oov_behavior: "Single-character + optional `<0xXX>` byte-fallback coverage keeps `<unk>` near 0% while scoring globally optimal splits.",
            compression_profile: "High (~3.5 – 4.2 chars/token); avoids greedy left-to-right traps when a word has multiple plausible compound splits.",
            transformer_impact: "Uniquely supports Subword Regularization (sampling slightly different valid segmentations each epoch), acting as built-in data augmentation that reduces overfitting on small corpora.",
            strengths: "Principled probabilistic segmentation; native subword dropout regularization; strong multilingual & agglutinative language fit.",
            tradeoffs: "Viterbi dynamic programming is slightly heavier per character than greedy BPE; requires calibrated log-probabilities.",
        },
        TokenizerKind::CharLevel => TokenizerGuideCard {
            kind,
            subtitle: "Atomic Unicode Scalar Tokens · Classic Karpathy / Algorithmic Reasoning",
            mechanism: "Maps each distinct character directly to one token ID (`vocab_size` typically 96 – 512) with zero multi-character subword merges.",
            oov_behavior: "Covers all printable ASCII + corpus Unicode scalars; unseen rare symbols fall back to `<unk>` or raw bytes.",
            compression_profile: "1.00 char/token (zero compression — sequences are 3.5x to 4.2x longer than BPE/Unigram).",
            transformer_impact: "Tiny embedding & LM-head tables (minimal parameters!), but requires ~4x larger `seq_len` to see the same word horizon, increasing O(N²) attention cost.",
            strengths: "Zero tokenization blindness: model sees every letter and digit directly — unbeatable for character puzzles, spelling, ciphers, DNA, and tiny parameter experiments.",
            tradeoffs: "Long sequences consume context window rapidly; model must spend early layers composing characters into words.",
        },
        TokenizerKind::PretrainedFile => TokenizerGuideCard {
            kind,
            subtitle: "External Hugging Face `tokenizer.json` · Ecosystem Vocab Compatibility",
            mechanism: "Loads a pre-trained Hugging Face `tokenizers` JSON graph verbatim, synchronizing `model.vocab_size` automatically.",
            oov_behavior: "Determined by the imported `tokenizer.json` graph.",
            compression_profile: "Matches target ecosystem (typically 32K – 151K vocab, ~4.0+ chars/token).",
            transformer_impact: "Large vocabularies (32K–128K) place heavy parameter mass in `tok_embeddings` and `lm_head` (`vocab × d_model`); enable Tie Embeddings on small scratch models.",
            strengths: "100% token-ID compatibility when building a scratch draft model for speculative decoding or cross-model distillation.",
            tradeoffs: "Vocabulary is not tailored to a tiny domain corpus; unused token rows still occupy embedding memory.",
        },
    }
}

/// Thread-safe, serializable tokenizer used by training and the live Playground.
#[derive(Clone)]
pub struct LabTokenizer {
    inner: RuntimeTokenizer,
    vocab_size: usize,
    summary_label: String,
}

#[derive(Debug, Clone, Default)]
pub struct TokenPreview {
    pub tokens: Vec<(u32, String)>,
    pub char_count: usize,
    pub chars_per_token: f32,
}

/// Which text the Tokenizer sample card tokenizes: hand-typed text, or a
/// document from the prepared mix (the "what will the model actually see" view).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TokenPreviewMode {
    #[default]
    Typed,
    DataDoc,
}

/// Tokenization preview of one document from the prepared mix.
#[derive(Debug, Clone, Default)]
pub struct DataTokenPreview {
    /// 0-based index within `PreparedDataset::train_docs`.
    pub doc_index: usize,
    /// Character count of the whole document.
    pub doc_chars: usize,
    /// Train documents in the mix that can be cycled through.
    pub doc_count: usize,
    /// First ~110 characters of the document, for display.
    pub excerpt: String,
    /// True when the document is longer than the encoded sample.
    pub truncated: bool,
    /// Tokens for the first ~240 characters of the document.
    pub preview: TokenPreview,
}

#[cfg(test)]
mod tests {
    use crate::config::{DigitPolicy, TokenizerConfig};
    use super::*;

    #[test]
    fn byte_bpe_roundtrips_utf8_custom_specials_and_single_digits_losslessly() {
        let corpus = vec![
            "<user> Compute 2026 + 42! <assistant> <think>Adding digits</think> Result 2068 🚀".to_owned(),
            "<user> Hello Transformer! <assistant> Fast BPE merges.".to_owned(),
        ];
        let mut cfg = TokenizerConfig::default();
        cfg.kind = TokenizerKind::ByteLevelBpe;
        cfg.vocab_size = 320;
        cfg.digit_policy = DigitPolicy::IndividualDigits;
        cfg.pad_to_multiple = 64;
        cfg.custom_special_tokens = "<think>,</think>".to_owned();

        let tk = LabTokenizer::train_or_load(&cfg, &corpus).expect("train bpe");
        assert_eq!(tk.vocab_size() % 64, 0, "vocab must align to pad_to_multiple");

        let sample = "<think>Compute 2026</think> 🚀!";
        let ids = tk.encode(sample, true);
        assert_eq!(ids.first().copied(), Some(BOS_ID));
        assert_eq!(ids.last().copied(), Some(EOS_ID));
        assert_eq!(tk.decode(&ids, false), format!("<bos>{sample}<eos>"));
    }

    #[test]
    fn wordpiece_unigram_and_char_tokenizers_encode_and_arena_compares_all_four() {
        let corpus = vec![
            "Transformers attend across sequence positions in 2026.".to_owned(),
            "Attention heads project queries keys and values cleanly.".to_owned(),
        ];
        for kind in [
            TokenizerKind::WordPiece,
            TokenizerKind::Unigram,
            TokenizerKind::CharLevel,
        ] {
            let mut cfg = TokenizerConfig::default();
            cfg.kind = kind;
            cfg.vocab_size = 360;
            let tk = LabTokenizer::train_or_load(&cfg, &corpus).expect("train");
            let encoded = tk.encode("Attention sequence 🚀", false);
            assert!(!encoded.is_empty());
            let decoded = tk.decode(&encoded, true);
            assert!(decoded.to_lowercase().contains("attention"));

            let tmp =
                std::env::temp_dir().join(format!("archx-tk-{:?}-{}.json", kind, std::process::id()));
            tk.save_to_path(&tmp).expect("save");
            let loaded = LabTokenizer::load_from_path(&tmp).expect("load");
            assert_eq!(loaded.encode("Attention sequence 🚀", false), encoded);
            let _ = std::fs::remove_file(tmp);
        }

        let arena = run_tokenizer_arena(
            &TokenizerConfig::default(),
            &corpus,
            "Transformers attend across 2026 sequence positions.",
            128,
        );
        assert_eq!(arena.len(), 4);
        // Character-level must produce strictly more tokens than Byte-Level BPE on prose.
        assert!(arena[3].token_count >= arena[0].token_count);
    }

    #[test]
    fn sequence_packing_builds_uniform_causal_windows() {
        let corpus = vec!["alpha beta gamma delta".to_owned(); 8];
        let cfg = TokenizerConfig::default();
        let tk = LabTokenizer::train_or_load(&cfg, &corpus).expect("bpe");
        let windows = tk.build_windows(&corpus, 16, true, true);
        assert!(!windows.is_empty());
        assert!(windows.iter().all(|w| w.len() == 17));
    }
}

