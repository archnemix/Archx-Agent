//! Purpose: Transformer block graph: seeded tensor builder, FeedForward (SwiGLU/GeGLU/GELU/SiLU/ReLU-squared), BlockFfn dense/MoE switch, TransformerBlock (norm/attention/ffn/residual) and the cross-entropy helpers.

use candle_core::{DType, Device, Result as CandleResult, Tensor, Var, D};
use candle_nn::{LayerNorm, Linear, Module, VarMap, ops};
use crate::config::{ActivationKind, InitDist, NormKind, NormPlacement, TransformerConfig};
use crate::engine::rng::{Rng};
use crate::tokenization::{PAD_ID};
use crate::models::{CausalSelfAttention, SparseMoE, TransformerModel};

/// Deterministic variable allocator writing seeded float tensors directly into `VarMap`.
pub(crate) struct SeededBuilder<'a> {
    varmap: &'a VarMap,
    device: &'a Device,
    rng: Rng,
    dist: InitDist,
    base_std: f32,
    trunc_sigma: f32,
}

impl<'a> SeededBuilder<'a> {
    pub(crate) fn new(varmap: &'a VarMap, device: &'a Device, cfg: &TransformerConfig) -> Self {
        Self {
            varmap,
            device,
            rng: Rng::with_algorithm(cfg.init_seed, cfg.prng_algorithm),
            dist: cfg.init_dist,
            base_std: cfg.init_std,
            trunc_sigma: cfg.truncated_sigma,
        }
    }

    fn insert_var(&mut self, name: &str, vals: Vec<f32>, shape: &[usize]) -> CandleResult<Tensor> {
        let mut map = self.varmap.data().lock().unwrap();
        if let Some(existing) = map.get(name) {
            return Ok(existing.as_tensor().clone());
        }
        let tensor = Tensor::from_vec(vals, shape, self.device)?;
        let var = Var::from_tensor(&tensor)?;
        let out = var.as_tensor().clone();
        map.insert(name.to_owned(), var);
        Ok(out)
    }

    pub(crate) fn matrix(&mut self, name: &str, out_dim: usize, in_dim: usize, scale: f32) -> CandleResult<Tensor> {
        let count = out_dim * in_dim;
        let vals = match self.dist {
            InitDist::Normal => self.rng.normal_vec(count, 0.0, self.base_std * scale),
            InitDist::TruncatedNormal => {
                self.rng
                    .truncated_normal_vec(count, 0.0, self.base_std * scale, self.trunc_sigma)
            }
            InitDist::XavierUniform => self.rng.xavier_uniform_vec(in_dim, out_dim, count, scale),
            InitDist::KaimingNormal => self.rng.kaiming_normal_vec(in_dim, count, scale * 0.5),
        };
        self.insert_var(name, vals, &[out_dim, in_dim])
    }

    fn ones(&mut self, name: &str, dim: usize) -> CandleResult<Tensor> {
        self.insert_var(name, vec![1.0f32; dim], &[dim])
    }

    fn zeros(&mut self, name: &str, dim: usize) -> CandleResult<Tensor> {
        self.insert_var(name, vec![0.0f32; dim], &[dim])
    }

    pub(crate) fn linear(
        &mut self,
        prefix: &str,
        in_dim: usize,
        out_dim: usize,
        use_bias: bool,
        scale: f32,
    ) -> CandleResult<Linear> {
        let w = self.matrix(&format!("{prefix}.weight"), out_dim, in_dim, scale)?;
        let b = if use_bias {
            Some(self.zeros(&format!("{prefix}.bias"), out_dim)?)
        } else {
            None
        };
        Ok(Linear::new(w, b))
    }

    pub(crate) fn norm(&mut self, prefix: &str, dim: usize, kind: NormKind, eps: f64) -> CandleResult<LayerNorm> {
        let w = self.ones(&format!("{prefix}.weight"), dim)?;
        match kind {
            NormKind::RmsNorm => Ok(LayerNorm::rms_norm(w, eps)),
            NormKind::LayerNorm => {
                let b = self.zeros(&format!("{prefix}.bias"), dim)?;
                Ok(LayerNorm::new(w, b, eps))
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct FeedForward {
    gate: Option<Linear>,
    up: Linear,
    down: Linear,
    activation: ActivationKind,
}

impl FeedForward {
    pub(crate) fn build(
        sb: &mut SeededBuilder<'_>,
        prefix: &str,
        cfg: &TransformerConfig,
        resid_scale: f32,
    ) -> CandleResult<Self> {
        let gate = if cfg.activation.is_gated() {
            Some(sb.linear(
                &format!("{prefix}.w_gate"),
                cfg.d_model,
                cfg.d_ff,
                cfg.use_bias,
                1.0,
            )?)
        } else {
            None
        };
        let up = sb.linear(&format!("{prefix}.w_up"), cfg.d_model, cfg.d_ff, cfg.use_bias, 1.0)?;
        let down = sb.linear(
            &format!("{prefix}.w_down"),
            cfg.d_ff,
            cfg.d_model,
            cfg.use_bias,
            resid_scale,
        )?;
        Ok(Self {
            gate,
            up,
            down,
            activation: cfg.activation,
        })
    }

    pub(crate) fn forward(&self, x: &Tensor) -> CandleResult<Tensor> {
        let up_v = self.up.forward(x)?;
        let hidden = match (&self.gate, self.activation) {
            (Some(g), ActivationKind::SwiGlu) => (g.forward(x)?.silu()? * up_v)?,
            (Some(g), ActivationKind::GeGlu) => (g.forward(x)?.gelu()? * up_v)?,
            (_, ActivationKind::Gelu) => up_v.gelu()?,
            (_, ActivationKind::Silu) => up_v.silu()?,
            (_, ActivationKind::Relu2) => up_v.relu()?.sqr()?,
            _ => up_v.silu()?,
        };
        self.down.forward(&hidden)
    }
}

#[derive(Clone)]
pub(crate) enum BlockFfn {
    Dense(FeedForward),
    MoE(SparseMoE),
}

#[derive(Clone)]
pub(crate) struct TransformerBlock {
    pub(crate) attn_norm: LayerNorm,
    pub(crate) post_attn_norm: Option<LayerNorm>,
    pub(crate) attn: CausalSelfAttention,
    pub(crate) ffn_norm: LayerNorm,
    pub(crate) post_ffn_norm: Option<LayerNorm>,
    pub(crate) ffn: BlockFfn,
    pub(crate) placement: NormPlacement,
}

pub(crate) fn chunked_lm_cross_entropy(
    model: &TransformerModel,
    h_flat: &Tensor,
    flat_targets: &[u32],
    chunk_size: usize,
    label_smoothing: f32,
) -> CandleResult<Tensor> {
    let n_total = flat_targets.len();
    let vocab_size = model.cfg.vocab_size;
    let eps = label_smoothing.clamp(0.0, 0.25);

    let mut weighted_sum = Tensor::zeros((), DType::F32, h_flat.device())?;
    let mut total_active = 0usize;

    let mut start = 0usize;
    while start < n_total {
        let len = (n_total - start).min(chunk_size.max(1));
        let sub_targets = &flat_targets[start..start + len];

        let mut active_local_idx = Vec::with_capacity(len);
        let mut active_tgt = Vec::with_capacity(len);
        for (i, &tok) in sub_targets.iter().enumerate() {
            if tok != PAD_ID && (tok as usize) < vocab_size {
                active_local_idx.push(i as u32);
                active_tgt.push(tok);
            }
        }

        if !active_local_idx.is_empty() {
            let h_chunk = h_flat.narrow(0, start, len)?.contiguous()?;
            let idx_t = Tensor::from_vec(active_local_idx, active_tgt.len(), h_flat.device())?;
            let tgt_t = Tensor::from_vec(active_tgt.clone(), active_tgt.len(), h_flat.device())?;
            let h_sel = h_chunk.index_select(&idx_t, 0)?;
            let chunk_logits = model.project_2d_hidden_to_logits(&h_sel)?;
            let log_probs = ops::log_softmax(&chunk_logits, D::Minus1)?;
            let nll = candle_nn::loss::nll(&log_probs, &tgt_t)?;
            let chunk_loss = if eps > 1e-5 {
                let smooth_loss = log_probs.mean_all()?.neg()?;
                (&nll.affine(f64::from(1.0 - eps), 0.0)?
                    + &smooth_loss.affine(f64::from(eps), 0.0)?)?
            } else {
                nll
            };
            let count = active_tgt.len();
            total_active += count;
            weighted_sum = (&weighted_sum + &chunk_loss.affine(count as f64, 0.0)?)?;
        }
        start += len;
    }

    if total_active == 0 {
        return Tensor::zeros((), DType::F32, h_flat.device());
    }
    weighted_sum.affine(1.0 / (total_active as f64), 0.0)
}

pub(crate) fn masked_cross_entropy(
    logits: &Tensor,
    targets: &Tensor,
    vocab_size: usize,
    label_smoothing: f32,
) -> CandleResult<Tensor> {
    let (b, seq, _) = logits.dims3()?;
    let n = b * seq;
    let flat_logits = logits.reshape((n, vocab_size))?;
    let flat_targets_vec = targets.flatten_all()?.to_vec1::<u32>()?;

    let mut active_indices = Vec::with_capacity(n);
    let mut active_targets = Vec::with_capacity(n);
    for (idx, &tok) in flat_targets_vec.iter().enumerate() {
        if tok != PAD_ID && (tok as usize) < vocab_size {
            active_indices.push(idx as u32);
            active_targets.push(tok);
        }
    }
    if active_indices.is_empty() {
        return Tensor::zeros((), DType::F32, logits.device());
    }

    let idx_t = Tensor::from_vec(active_indices, active_targets.len(), logits.device())?;
    let tgt_t = Tensor::from_vec(active_targets, idx_t.dims1()?, logits.device())?;
    let sel_logits = flat_logits.index_select(&idx_t, 0)?;
    let log_probs = ops::log_softmax(&sel_logits, D::Minus1)?;
    let nll = candle_nn::loss::nll(&log_probs, &tgt_t)?;

    let eps = label_smoothing.clamp(0.0, 0.25);
    if eps > 1e-5 {
        let smooth_loss = log_probs.mean_all()?.neg()?;
        &nll.affine(f64::from(1.0 - eps), 0.0)? + &smooth_loss.affine(f64::from(eps), 0.0)?
    } else {
        Ok(nll)
    }
}

/// Cross-entropy averaged ONLY over positions where `mask_positions` is 1 (the masked tokens)
/// — the bidirectional encoder's training objective (predict masked tokens from full context).
pub(crate) fn masked_token_cross_entropy(
    logits: &Tensor,
    targets: &Tensor,
    mask_positions: &Tensor,
) -> CandleResult<Tensor> {
    let (b, seq, vocab_size) = logits.dims3()?;
    let n = b * seq;
    let flat_logits = logits.reshape((n, vocab_size))?;
    let flat_targets = targets.flatten_all()?.to_vec1::<u32>()?;
    let flat_mask = mask_positions.flatten_all()?.to_vec1::<f32>()?;

    let mut idx: Vec<u32> = Vec::new();
    let mut tgt: Vec<u32> = Vec::new();
    for (i, (&tok, &m)) in flat_targets.iter().zip(flat_mask.iter()).enumerate() {
        if m > 0.5 && (tok as usize) < vocab_size {
            idx.push(i as u32);
            tgt.push(tok);
        }
    }
    if idx.is_empty() {
        return Tensor::zeros((), DType::F32, logits.device());
    }
    let n_idx = idx.len();
    let n_tgt = tgt.len();
    let idx_t = Tensor::from_vec(idx, n_idx, logits.device())?;
    let tgt_t = Tensor::from_vec(tgt, n_tgt, logits.device())?;
    let sel = flat_logits.index_select(&idx_t, 0)?;
    let log_probs = ops::log_softmax(&sel, D::Minus1)?;
    candle_nn::loss::nll(&log_probs, &tgt_t)
}

