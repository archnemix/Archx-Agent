//! Purpose: Side-by-side tokenizer arena: trains every kind on the same corpus and compares token counts on a sample.

use serde::{Deserialize, Serialize};
use std::time::{Instant};
use crate::config::{TokenizerConfig, TokenizerKind};
use crate::tokenization::{LabTokenizer, UNK_ID};

/// Side-by-side benchmark row produced by the 4-way Tokenizer Comparison Arena.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenizerArenaRow {
    pub kind: TokenizerKind,
    pub actual_vocab_size: usize,
    pub train_ms: f64,
    pub token_count: usize,
    pub chars_per_token: f32,
    pub bytes_per_token: f32,
    pub fertility_tok_per_word: f32,
    pub unk_count: usize,
    pub est_words_per_ctx: usize,
    pub preview_tokens: Vec<(u32, String)>,
}

/// Trains all 4 scratch tokenizer families on `docs` using `base_cfg` rules and compares them on `probe_text`.
pub fn run_tokenizer_arena(
    base_cfg: &TokenizerConfig,
    docs: &[String],
    probe_text: &str,
    seq_len: usize,
) -> Vec<TokenizerArenaRow> {
    let sample = if probe_text.trim().is_empty() {
        "fn attention_score(q: f32, k: f32) -> f32 { (q * k) / 2026.0 } // Transformer Engine #1"
    } else {
        probe_text
    };
    let word_count = sample.split_whitespace().count().max(1);
    let char_count = sample.chars().count().max(1);
    let byte_count = sample.len().max(1);

    let mut rows = Vec::with_capacity(4);
    for kind in [
        TokenizerKind::ByteLevelBpe,
        TokenizerKind::WordPiece,
        TokenizerKind::Unigram,
        TokenizerKind::CharLevel,
    ] {
        let mut cfg = base_cfg.clone();
        cfg.kind = kind;
        if kind == TokenizerKind::CharLevel {
            cfg.vocab_size = base_cfg.vocab_size.min(512).max(128);
        }
        let t0 = Instant::now();
        if let Ok(tk) = LabTokenizer::train_or_load(&cfg, docs) {
            let train_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let body_ids = tk.encode(sample, false);
            let tok_len = body_ids.len().max(1);
            let unk_count = body_ids.iter().filter(|&&id| id == UNK_ID).count();
            let chars_per_token = char_count as f32 / tok_len as f32;
            let bytes_per_token = byte_count as f32 / tok_len as f32;
            let fertility = tok_len as f32 / word_count as f32;
            let est_words_per_ctx = ((seq_len.max(16) as f32) / fertility.max(0.1)).round() as usize;
            let preview_tokens: Vec<(u32, String)> = body_ids
                .iter()
                .take(28)
                .map(|&id| (id, tk.token_display(id)))
                .collect();

            rows.push(TokenizerArenaRow {
                kind,
                actual_vocab_size: tk.vocab_size(),
                train_ms,
                token_count: body_ids.len(),
                chars_per_token,
                bytes_per_token,
                fertility_tok_per_word: fertility,
                unk_count,
                est_words_per_ctx,
                preview_tokens,
            });
        }
    }
    rows
}

