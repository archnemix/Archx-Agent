//! Purpose: Causal self-attention: MHA/GQA/MQA projections, QK-norm, RoPE application, causal + sliding-window masks, softcaps, KV repetition.

use candle_core::{D, DType, Device, Result as CandleResult, Tensor};
use candle_nn::{LayerNorm, Linear, Module, ops};
use crate::config::{TransformerConfig};
use crate::models::{RotaryCache, SeededBuilder};

#[inline]
pub(crate) fn apply_logit_softcap(x: Tensor, cap: f32) -> CandleResult<Tensor> {
    if cap > 0.5 {
        let c = f64::from(cap);
        x.affine(1.0 / c, 0.0)?.tanh()?.affine(c, 0.0)
    } else {
        Ok(x)
    }
}

#[derive(Clone)]
pub(crate) struct CausalSelfAttention {
    wq: Linear,
    wk: Linear,
    wv: Linear,
    wo: Linear,
    q_norm: Option<LayerNorm>,
    k_norm: Option<LayerNorm>,
    n_heads: usize,
    n_kv_heads: usize,
    head_dim: usize,
    attn_softcap: f32,
    rope: Option<RotaryCache>,
}

impl CausalSelfAttention {
    pub(crate) fn build(
        sb: &mut SeededBuilder<'_>,
        prefix: &str,
        cfg: &TransformerConfig,
        resid_scale: f32,
        rope: Option<RotaryCache>,
    ) -> CandleResult<Self> {
        let head_dim = cfg.head_dim();
        let kv_dim = cfg.n_kv_heads * head_dim;
        let wq = sb.linear(&format!("{prefix}.wq"), cfg.d_model, cfg.d_model, cfg.use_bias, 1.0)?;
        let wk = sb.linear(&format!("{prefix}.wk"), cfg.d_model, kv_dim, cfg.use_bias, 1.0)?;
        let wv = sb.linear(&format!("{prefix}.wv"), cfg.d_model, kv_dim, cfg.use_bias, 1.0)?;
        let wo = sb.linear(&format!("{prefix}.wo"), cfg.d_model, cfg.d_model, cfg.use_bias, resid_scale)?;

        let (q_norm, k_norm) = if cfg.qk_norm {
            (
                Some(sb.norm(&format!("{prefix}.q_norm"), head_dim, cfg.norm, cfg.norm_eps)?),
                Some(sb.norm(&format!("{prefix}.k_norm"), head_dim, cfg.norm, cfg.norm_eps)?),
            )
        } else {
            (None, None)
        };

        Ok(Self {
            wq,
            wk,
            wv,
            wo,
            q_norm,
            k_norm,
            n_heads: cfg.n_heads,
            n_kv_heads: cfg.n_kv_heads,
            head_dim,
            attn_softcap: cfg.attn_logit_softcap,
            rope,
        })
    }

    pub(crate) fn forward(&self, x: &Tensor, causal_mask: &Tensor) -> CandleResult<Tensor> {
        let (b, seq, _) = x.dims3()?;
        let mut q = self
            .wq
            .forward(x)?
            .reshape((b, seq, self.n_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;
        let mut k = self
            .wk
            .forward(x)?
            .reshape((b, seq, self.n_kv_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;
        let v = self
            .wv
            .forward(x)?
            .reshape((b, seq, self.n_kv_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;

        if let (Some(qn), Some(kn)) = (&self.q_norm, &self.k_norm) {
            q = qn.forward(&q)?;
            k = kn.forward(&k)?;
        }

        if let Some(rope) = &self.rope {
            q = rope.apply(&q, seq)?;
            k = rope.apply(&k, seq)?;
        }

        let groups = self.n_heads / self.n_kv_heads;
        let k = repeat_kv(k, groups)?;
        let v = repeat_kv(v, groups)?;

        let scale = 1.0 / (self.head_dim as f64).sqrt();
        let raw_scores = q
            .matmul(&k.transpose(2, 3)?.contiguous()?)?
            .affine(scale, 0.0)?;
        let capped_scores = apply_logit_softcap(raw_scores, self.attn_softcap)?;
        let scores = capped_scores.broadcast_add(causal_mask)?;
        let probs = ops::softmax(&scores, D::Minus1)?;
        let ctx = probs
            .matmul(&v)?
            .transpose(1, 2)?
            .contiguous()?
            .reshape((b, seq, self.n_heads * self.head_dim))?;
        self.wo.forward(&ctx)
    }

    pub(crate) fn forward_cached(
        &self,
        x: &Tensor,
        pos_offset: usize,
        kv_slot: &mut Option<(Tensor, Tensor)>,
        causal_mask: Option<&Tensor>,
    ) -> CandleResult<Tensor> {
        let (b, seq, _) = x.dims3()?;
        let mut q = self
            .wq
            .forward(x)?
            .reshape((b, seq, self.n_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;
        let mut k_new = self
            .wk
            .forward(x)?
            .reshape((b, seq, self.n_kv_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;
        let v_new = self
            .wv
            .forward(x)?
            .reshape((b, seq, self.n_kv_heads, self.head_dim))?
            .transpose(1, 2)?
            .contiguous()?;

        if let (Some(qn), Some(kn)) = (&self.q_norm, &self.k_norm) {
            q = qn.forward(&q)?;
            k_new = kn.forward(&k_new)?;
        }

        if let Some(rope) = &self.rope {
            q = rope.apply_at(&q, pos_offset, seq)?;
            k_new = rope.apply_at(&k_new, pos_offset, seq)?;
        }

        let (k_full, v_full) = match kv_slot.take() {
            Some((k_prev, v_prev)) => (
                Tensor::cat(&[&k_prev, &k_new], 2)?,
                Tensor::cat(&[&v_prev, &v_new], 2)?,
            ),
            None => (k_new, v_new),
        };
        *kv_slot = Some((k_full.clone(), v_full.clone()));

        let groups = self.n_heads / self.n_kv_heads;
        let k = repeat_kv(k_full, groups)?;
        let v = repeat_kv(v_full, groups)?;

        let scale = 1.0 / (self.head_dim as f64).sqrt();
        let raw_scores = q
            .matmul(&k.transpose(2, 3)?.contiguous()?)?
            .affine(scale, 0.0)?;
        let capped = apply_logit_softcap(raw_scores, self.attn_softcap)?;
        let scores = if let Some(mask) = causal_mask {
            capped.broadcast_add(mask)?
        } else {
            capped
        };
        let probs = ops::softmax(&scores, D::Minus1)?;
        let ctx = probs
            .matmul(&v)?
            .transpose(1, 2)?
            .contiguous()?
            .reshape((b, seq, self.n_heads * self.head_dim))?;
        self.wo.forward(&ctx)
    }
}

fn repeat_kv(x: Tensor, n_rep: usize) -> CandleResult<Tensor> {
    if n_rep <= 1 {
        return Ok(x);
    }
    let (b, kv_heads, seq, head_dim) = x.dims4()?;
    x.unsqueeze(2)?
        .broadcast_as((b, kv_heads, n_rep, seq, head_dim))?
        .contiguous()?
        .reshape((b, kv_heads * n_rep, seq, head_dim))
}

pub(crate) fn build_causal_mask(seq: usize, sliding_window: usize, device: &Device) -> CandleResult<Tensor> {
    let mut vals = Vec::with_capacity(seq * seq);
    for i in 0..seq {
        for j in 0..seq {
            let future = j > i;
            let outside_window = sliding_window > 0 && i.saturating_sub(j) >= sliding_window;
            if future || outside_window {
                vals.push(-1e9f32);
            } else {
                vals.push(0.0f32);
            }
        }
    }
    Tensor::from_vec(vals, (1, 1, seq, seq), device)
}

/// Full-attention mask (all zeros): every position attends to every other position —
/// used by the bidirectional encoder (no causal / sliding-window restriction).
pub(crate) fn build_full_mask(seq: usize, device: &Device) -> CandleResult<Tensor> {
    Tensor::zeros((1, 1, seq, seq), DType::F32, device)
}

pub(crate) fn build_sinusoidal_table(max_seq: usize, d_model: usize, device: &Device) -> CandleResult<Tensor> {
    let mut vals = vec![0.0f32; max_seq * d_model];
    for pos in 0..max_seq {
        for i in (0..d_model).step_by(2) {
            let div = 10_000f32.powf(i as f32 / d_model.max(2) as f32);
            vals[pos * d_model + i] = ((pos as f32) / div).sin();
            if i + 1 < d_model {
                vals[pos * d_model + i + 1] = ((pos as f32) / div).cos();
            }
        }
    }
    Tensor::from_vec(vals, (max_seq, d_model), device)
}

