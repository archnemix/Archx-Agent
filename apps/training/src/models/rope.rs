//! Purpose: Rotary position embeddings: cached RoPE cos/sin tables incl. scaling modes and the sinusoidal table builder.

use candle_core::{Device, Result as CandleResult, Tensor};
use crate::config::{RopeScalingMode};

#[derive(Clone)]
pub(crate) struct RotaryCache {
    cos: Tensor, // [max_seq, head_dim / 2]
    sin: Tensor, // [max_seq, head_dim / 2]
}

impl RotaryCache {
    pub(crate) fn new(
        max_seq: usize,
        head_dim: usize,
        theta: f32,
        scaling: RopeScalingMode,
        device: &Device,
    ) -> CandleResult<Self> {
        let half = head_dim / 2;
        let d_f = head_dim.max(2) as f32;
        let effective_theta = match scaling {
            RopeScalingMode::NtkDynamic => {
                let exp = d_f / (head_dim.saturating_sub(2).max(2) as f32);
                theta * 4.0f32.powf(exp)
            }
            _ => theta,
        };
        let pos_div = match scaling {
            RopeScalingMode::Linear2x => 2.0f32,
            RopeScalingMode::Linear4x => 4.0f32,
            RopeScalingMode::None | RopeScalingMode::NtkDynamic => 1.0f32,
        };

        let mut cos_vals = Vec::with_capacity(max_seq * half);
        let mut sin_vals = Vec::with_capacity(max_seq * half);
        for pos in 0..max_seq {
            let scaled_pos = (pos as f32) / pos_div;
            for i in 0..half {
                let freq = 1.0 / effective_theta.powf((2 * i) as f32 / d_f);
                let angle = scaled_pos * freq;
                cos_vals.push(angle.cos());
                sin_vals.push(angle.sin());
            }
        }
        Ok(Self {
            cos: Tensor::from_vec(cos_vals, (1, 1, max_seq, half), device)?,
            sin: Tensor::from_vec(sin_vals, (1, 1, max_seq, half), device)?,
        })
    }

    pub(crate) fn apply_at(&self, x: &Tensor, pos_offset: usize, seq_len: usize) -> CandleResult<Tensor> {
        let half = x.dim(3)? / 2;
        let x1 = x.narrow(3, 0, half)?;
        let x2 = x.narrow(3, half, half)?;
        let cos = self.cos.narrow(2, pos_offset, seq_len)?;
        let sin = self.sin.narrow(2, pos_offset, seq_len)?;

        let rot1 = (x1.broadcast_mul(&cos)? - x2.broadcast_mul(&sin)?)?;
        let rot2 = (x1.broadcast_mul(&sin)? + x2.broadcast_mul(&cos)?)?;
        Tensor::cat(&[&rot1, &rot2], 3)
    }

    pub(crate) fn apply(&self, x: &Tensor, seq_len: usize) -> CandleResult<Tensor> {
        self.apply_at(x, 0, seq_len)
    }
}

