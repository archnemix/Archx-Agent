//! Purpose: KV-cached streaming generation from a checkpoint with sampling and chat-turn context.

use std::path::{Path};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant};
use candle_core::{Device};
use crate::config::{SamplingConfig};
use crate::engine::rng::{Rng};
use crate::tokenization::{ASSISTANT_ID, EOS_ID, LabTokenizer, PAD_ID, USER_ID};
use crate::models::{TransformerModel};
use crate::engine::{GenerationEvent};

/// Streams autoregressive tokens from a saved checkpoint directory (`best/` or `latest/`).
pub fn generate_from_checkpoint<F>(
    checkpoint_dir: &Path,
    turns: &[(String, String)],
    prompt: &str,
    sampling: &SamplingConfig,
    slot: u8,
    stop_flag: &AtomicBool,
    mut emit: F,
) -> Result<String, String>
where
    F: FnMut(GenerationEvent),
{
    let model = TransformerModel::load_checkpoint(checkpoint_dir, Device::Cpu)?;
    let tk_path = if checkpoint_dir.join("tokenizer.json").is_file() {
        checkpoint_dir.join("tokenizer.json")
    } else {
        checkpoint_dir
            .parent()
            .map(|p| p.join("tokenizer.json"))
            .unwrap_or_else(|| checkpoint_dir.join("tokenizer.json"))
    };
    let tokenizer = LabTokenizer::load_from_path(&tk_path)?;

    let mut context = tokenizer.encode_chat_turns(turns, prompt);
    let max_ctx = model.cfg.seq_len.max(16);
    if context.len() > max_ctx {
        context = context[context.len() - max_ctx..].to_vec();
    }
    let mut generated: Vec<u32> = Vec::new();
    let mut rng = Rng::with_algorithm(sampling.seed, model.cfg.prng_algorithm);
    let max_new = sampling.max_new_tokens.clamp(1, 512);
    let started = Instant::now();
    let mut kv_cache = model.new_kv_cache();

    for step_idx in 0..max_new {
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }
        let mut logits = if step_idx == 0 {
            model
                .forward_cached_next_logits(&context, &mut kv_cache)
                .map_err(|e| format!("Inference error: {e}"))?
        } else if kv_cache.seq_offset < max_ctx {
            let last_tok = *context.last().unwrap_or(&PAD_ID);
            model
                .forward_cached_next_logits(&[last_tok], &mut kv_cache)
                .map_err(|e| format!("Inference error: {e}"))?
        } else {
            // Context window rolled past `seq_len`: fall back cleanly to sliding-window trunk.
            model
                .next_token_logits(&context)
                .map_err(|e| format!("Inference error: {e}"))?
        };
        logits.truncate(tokenizer.vocab_size());
        if let Some(p) = logits.get_mut(PAD_ID as usize) {
            *p = -1e9;
        }
        let recent_start = context.len().saturating_sub(48);
        let next = rng.sample_logits(
            &logits,
            &context[recent_start..],
            sampling.temperature,
            sampling.top_k,
            sampling.top_p,
            sampling.repetition_penalty,
        );
        if next == EOS_ID || next == USER_ID || next == ASSISTANT_ID {
            break;
        }
        context.push(next);
        generated.push(next);

        let text_so_far = tokenizer.decode(&generated, true);
        emit(GenerationEvent::Token {
            slot,
            text_so_far,
            tokens_generated: generated.len(),
        });
    }

    let full_text = tokenizer.decode(&generated, true).trim().to_owned();
    let elapsed = started.elapsed().as_secs_f32().max(1e-4);
    let tok_per_sec = generated.len() as f32 / elapsed;
    emit(GenerationEvent::Done {
        slot,
        full_text: full_text.clone(),
        tokens_generated: generated.len(),
        tok_per_sec,
    });
    Ok(full_text)
}

