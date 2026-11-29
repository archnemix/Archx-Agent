//! Purpose: Generation-time KV cache (per-layer k/v accumulation).

use candle_core::{Tensor};

/// Per-layer Key/Value cache enabling O(1) incremental token decoding in Playground chat.
#[derive(Default, Clone)]
pub struct KvCache {
    pub layers: Vec<Option<(Tensor, Tensor)>>,
    pub seq_offset: usize,
}

impl KvCache {
    pub fn with_layers(n_layers: usize) -> Self {
        Self {
            layers: vec![None; n_layers],
            seq_offset: 0,
        }
    }

    pub fn clear(&mut self) {
        for slot in &mut self.layers {
            *slot = None;
        }
        self.seq_offset = 0;
    }
}

