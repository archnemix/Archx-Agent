//! Purpose: Top-k SparseMoE: router (jitter, aux/z-loss), expert dispatch, shared experts, load statistics.

use candle_core::{DType, Result as CandleResult, Tensor, D};
use candle_nn::{Linear, Module, ops};
use crate::config::{TransformerConfig};
use crate::engine::rng::{Rng};
use crate::models::{FeedForward, SeededBuilder};

#[derive(Clone)]
pub(crate) struct SparseMoE {
    router: Linear,
    experts: Vec<FeedForward>,
    shared: Vec<FeedForward>,
    top_k: usize,
    aux_weight: f32,
    z_weight: f32,
    jitter: f32,
}

impl SparseMoE {
    pub(crate) fn build(
        sb: &mut SeededBuilder<'_>,
        prefix: &str,
        cfg: &TransformerConfig,
        resid_scale: f32,
    ) -> CandleResult<Self> {
        let router = sb.linear(
            &format!("{prefix}.router"),
            cfg.d_model,
            cfg.moe.n_experts,
            false,
            1.0,
        )?;
        let mut experts = Vec::with_capacity(cfg.moe.n_experts);
        for e in 0..cfg.moe.n_experts {
            experts.push(FeedForward::build(
                sb,
                &format!("{prefix}.experts.{e}"),
                cfg,
                resid_scale,
            )?);
        }
        let mut shared = Vec::with_capacity(cfg.moe.n_shared_experts);
        for s in 0..cfg.moe.n_shared_experts {
            shared.push(FeedForward::build(
                sb,
                &format!("{prefix}.shared.{s}"),
                cfg,
                resid_scale,
            )?);
        }
        Ok(Self {
            router,
            experts,
            shared,
            top_k: cfg.moe.top_k.clamp(1, cfg.moe.n_experts),
            aux_weight: cfg.moe.aux_loss_weight,
            z_weight: cfg.moe.z_loss_weight,
            jitter: cfg.moe.router_jitter,
        })
    }

    pub(crate) fn forward(
        &self,
        x: &Tensor,
        training_rng: Option<&mut Rng>,
    ) -> CandleResult<(Tensor, Tensor, Vec<usize>)> {
        let (b, seq, d) = x.dims3()?;
        let n_tokens = b * seq;
        let n_experts = self.experts.len();
        let x_flat = x.contiguous()?.reshape((n_tokens, d))?;

        let mut router_logits = self.router.forward(&x_flat)?;
        if let Some(rng) = training_rng {
            if self.jitter > 0.0 {
                let noise_vals: Vec<f32> = (0..(n_tokens * n_experts))
                    .map(|_| rng.uniform(-self.jitter, self.jitter))
                    .collect();
                let noise = Tensor::from_vec(noise_vals, (n_tokens, n_experts), x.device())?;
                router_logits = (router_logits + noise)?;
            }
        }

        let probs = ops::softmax(&router_logits, D::Minus1)?;
        let prob_rows = probs.to_vec2::<f32>()?;

        let mut mask_vals = vec![0.0f32; n_tokens * n_experts];
        let mut per_expert_tokens: Vec<Vec<u32>> = vec![Vec::new(); n_experts];
        let mut expert_counts = vec![0usize; n_experts];

        for (tok_idx, row) in prob_rows.iter().enumerate() {
            let mut order: Vec<(usize, f32)> = row.iter().copied().enumerate().collect();
            order.sort_by(|a, b| b.1.total_cmp(&a.1));
            for &(exp_id, _) in order.iter().take(self.top_k) {
                mask_vals[tok_idx * n_experts + exp_id] = 1.0;
                per_expert_tokens[exp_id].push(tok_idx as u32);
                expert_counts[exp_id] += 1;
            }
        }

        let mask = Tensor::from_vec(mask_vals, (n_tokens, n_experts), x.device())?;
        let masked_probs = (&probs * &mask)?;
        let denom = masked_probs.sum_keepdim(D::Minus1)?.affine(1.0, 1e-8)?;
        let gates = masked_probs.broadcast_div(&denom)?;

        let frac = mask.mean(0)?;
        let mean_prob = probs.mean(0)?;
        let balance_loss = (&frac * &mean_prob)?.sum_all()?.affine(n_experts as f64, 0.0)?;

        let max_l = router_logits.max_keepdim(D::Minus1)?;
        let lse = (&max_l.squeeze(D::Minus1)?
            + &router_logits
                .broadcast_sub(&max_l)?
                .exp()?
                .sum(D::Minus1)?
                .log()?)?;
        let z_loss = lse.sqr()?.mean_all()?;

        let reg_loss = (&balance_loss.affine(f64::from(self.aux_weight), 0.0)?
            + &z_loss.affine(f64::from(self.z_weight), 0.0)?)?;

        let mut out_flat = Tensor::zeros((n_tokens, d), DType::F32, x.device())?;
        for (exp_id, indices) in per_expert_tokens.iter().enumerate() {
            if indices.is_empty() {
                continue;
            }
            let idx_t = Tensor::from_vec(indices.clone(), indices.len(), x.device())?;
            let sub_x = x_flat.index_select(&idx_t, 0)?;
            let sub_y = self.experts[exp_id].forward(&sub_x)?;
            let sub_gate = gates
                .narrow(1, exp_id, 1)?
                .contiguous()?
                .index_select(&idx_t, 0)?;
            let weighted = sub_y.broadcast_mul(&sub_gate)?.contiguous()?;
            out_flat = out_flat.index_add(&idx_t, &weighted, 0)?;
        }

        for shared_ffn in &self.shared {
            out_flat = (&out_flat + &shared_ffn.forward(&x_flat)?)?;
        }

        Ok((out_flat.reshape((b, seq, d))?, reg_loss, expert_counts))
    }
}

