//! Purpose: Causal Transformer model: TransformerModel (build from seeded config, forward + loss, streaming generate, .safetensors checkpoint I/O) and ForwardOutput; re-exports of the block/attention/MoE/RoPE/KV-cache modules.

use std::path::Path;

use candle_core::{Device, DType, Tensor, Result as CandleResult};
use candle_nn::{Embedding, LayerNorm, Linear, Module, VarMap};

use crate::config::{EmbedScaleMode, NormPlacement, PosEncoding, ResidualScaleMode, Routing, TransformerConfig};
use crate::engine::rng::Rng;

pub mod attention;
pub mod block;
pub mod kv_cache;
pub mod moe;
pub mod rope;

pub(crate) use self::attention::*;
pub(crate) use self::block::*;
pub use self::kv_cache::*;
pub(crate) use self::moe::*;
pub(crate) use self::rope::*;

pub struct ForwardOutput {
    pub logits: Tensor,
    pub ce_loss: Option<Tensor>,
    pub aux_loss: Tensor,
    pub total_loss: Option<Tensor>,
    pub expert_counts: Vec<usize>,
}

/// Complete pure-Rust Autoregressive Transformer model paired with its `VarMap`.
pub struct TransformerModel {
    pub cfg: TransformerConfig,
    pub varmap: VarMap,
    pub device: Device,
    tok_embeddings: Embedding,
    pos_embeddings: Option<Tensor>,
    cached_causal_mask: Tensor,
    cached_mask_seq: usize,
    layers: Vec<TransformerBlock>,
    final_norm: LayerNorm,
    lm_head: Option<Linear>,
}

impl TransformerModel {
    pub fn new(raw_cfg: &TransformerConfig, device: Device) -> CandleResult<Self> {
        let cfg = raw_cfg.sanitized();
        let varmap = VarMap::new();
        let mut sb = SeededBuilder::new(&varmap, &device, &cfg);

        let tok_w = sb.matrix("tok_embeddings.weight", cfg.vocab_size, cfg.d_model, 1.0)?;
        let tok_embeddings = Embedding::new(tok_w, cfg.d_model);

        let rope = if cfg.pos_encoding == PosEncoding::RoPE {
            Some(RotaryCache::new(
                cfg.seq_len.max(512) * 2,
                cfg.head_dim(),
                cfg.rope_theta,
                cfg.rope_scaling,
                &device,
            )?)
        } else {
            None
        };

        let pos_embeddings = match cfg.pos_encoding {
            PosEncoding::Learned => Some(sb.matrix(
                "pos_embeddings.weight",
                cfg.seq_len.max(512) * 2,
                cfg.d_model,
                1.0,
            )?),
            PosEncoding::Sinusoidal => Some(build_sinusoidal_table(
                cfg.seq_len.max(512) * 2,
                cfg.d_model,
                &device,
            )?),
            PosEncoding::RoPE | PosEncoding::None => None,
        };

        let resid_scale = if !cfg.residual_scale {
            1.0
        } else {
            match cfg.residual_scale_mode {
                ResidualScaleMode::Standard => 1.0,
                ResidualScaleMode::Gpt2DepthScaled => 1.0 / (2.0 * cfg.n_layers as f32).sqrt(),
                ResidualScaleMode::MuPWidthScaled => {
                    let depth = 1.0 / (2.0 * cfg.n_layers as f32).sqrt();
                    let width = (128.0 / (cfg.d_model.max(64) as f32)).sqrt();
                    depth * width
                }
            }
        };

        let mut layers = Vec::with_capacity(cfg.n_layers);
        for l in 0..cfg.n_layers {
            let p = format!("layers.{l}");
            let attn_norm = sb.norm(&format!("{p}.attn_norm"), cfg.d_model, cfg.norm, cfg.norm_eps)?;
            let post_attn_norm = if cfg.norm_placement == NormPlacement::SandwichNorm {
                Some(sb.norm(
                    &format!("{p}.post_attn_norm"),
                    cfg.d_model,
                    cfg.norm,
                    cfg.norm_eps,
                )?)
            } else {
                None
            };
            let attn = CausalSelfAttention::build(
                &mut sb,
                &format!("{p}.attn"),
                &cfg,
                resid_scale,
                rope.clone(),
            )?;
            let ffn_norm = sb.norm(&format!("{p}.ffn_norm"), cfg.d_model, cfg.norm, cfg.norm_eps)?;
            let post_ffn_norm = if cfg.norm_placement == NormPlacement::SandwichNorm {
                Some(sb.norm(
                    &format!("{p}.post_ffn_norm"),
                    cfg.d_model,
                    cfg.norm,
                    cfg.norm_eps,
                )?)
            } else {
                None
            };
            let ffn = match cfg.routing {
                Routing::Dense => BlockFfn::Dense(FeedForward::build(
                    &mut sb,
                    &format!("{p}.mlp"),
                    &cfg,
                    resid_scale,
                )?),
                Routing::MoE => BlockFfn::MoE(SparseMoE::build(
                    &mut sb,
                    &format!("{p}.moe"),
                    &cfg,
                    resid_scale,
                )?),
            };
            layers.push(TransformerBlock {
                attn_norm,
                post_attn_norm,
                attn,
                ffn_norm,
                post_ffn_norm,
                ffn,
                placement: cfg.norm_placement,
            });
        }

        let final_norm = sb.norm("final_norm", cfg.d_model, cfg.norm, cfg.norm_eps)?;
        let lm_head = if cfg.tie_embeddings {
            None
        } else {
            Some(sb.linear("lm_head", cfg.d_model, cfg.vocab_size, false, 1.0)?)
        };
        let cached_mask_seq = cfg.seq_len.max(256);
        let cached_causal_mask = if cfg.bidirectional {
            build_full_mask(cached_mask_seq, &device)?
        } else {
            build_causal_mask(cached_mask_seq, cfg.sliding_window, &device)?
        };

        Ok(Self {
            cfg,
            varmap,
            device,
            tok_embeddings,
            pos_embeddings,
            cached_causal_mask,
            cached_mask_seq,
            layers,
            final_norm,
            lm_head,
        })
    }

    /// Saves only the raw `VarMap` weights to a standalone `.safetensors` file (used for `genesis_step0.safetensors`).
    pub fn save_weights_safetensors(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|_| format!("Could not create folder {}", parent.display()))?;
        }
        self.varmap
            .save(path)
            .map_err(|e| format!("Failed saving {}: {e}", path.display()))
    }

    /// Overwrites all model variables in-place from an existing `.safetensors` file (e.g. `genesis_step0.safetensors`).
    pub fn load_weights_safetensors(&mut self, path: &Path) -> Result<(), String> {
        self.varmap
            .load(path)
            .map_err(|e| format!("Failed loading weights from {}: {e}", path.display()))
    }

    pub fn save_checkpoint(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir)
            .map_err(|_| format!("Could not create checkpoint folder {}", dir.display()))?;
        self.varmap
            .save(dir.join("model.safetensors"))
            .map_err(|e| format!("Failed saving model.safetensors: {e}"))?;
        let cfg_bytes = serde_json::to_vec_pretty(&self.cfg)
            .map_err(|_| "Failed serializing config.json".to_owned())?;
        std::fs::write(dir.join("config.json"), cfg_bytes)
            .map_err(|_| "Failed writing config.json".to_owned())?;
        Ok(())
    }

    pub fn load_checkpoint(dir: &Path, device: Device) -> Result<Self, String> {
        let cfg_bytes = std::fs::read(dir.join("config.json"))
            .map_err(|_| format!("Missing config.json in {}", dir.display()))?;
        let cfg: TransformerConfig = serde_json::from_slice(&cfg_bytes)
            .map_err(|_| "Corrupt checkpoint config.json".to_owned())?;
        let mut model = Self::new(&cfg, device)
            .map_err(|e| format!("Failed constructing Transformer graph: {e}"))?;
        model
            .varmap
            .load(dir.join("model.safetensors"))
            .map_err(|e| format!("Failed loading model.safetensors: {e}"))?;
        Ok(model)
    }

    fn causal_mask_slice(&self, seq: usize) -> CandleResult<Tensor> {
        if seq <= self.cached_mask_seq {
            self.cached_causal_mask
                .narrow(2, 0, seq)?
                .narrow(3, 0, seq)
        } else if self.cfg.bidirectional {
            build_full_mask(seq, &self.device)
        } else {
            build_causal_mask(seq, self.cfg.sliding_window, &self.device)
        }
    }

    fn project_2d_hidden_to_logits(&self, h_2d: &Tensor) -> CandleResult<Tensor> {
        let raw = match &self.lm_head {
            Some(head) => head.forward(h_2d)?,
            None => Linear::new(self.tok_embeddings.embeddings().clone(), None).forward(h_2d)?,
        };
        apply_logit_softcap(raw, self.cfg.final_logit_softcap)
    }

    pub fn new_kv_cache(&self) -> KvCache {
        KvCache::with_layers(self.layers.len())
    }

    /// O(1)-per-token KV-cached autoregressive inference step:
    /// On the first call (`cache.seq_offset == 0`), prefills `new_tokens` with a causal mask;
    /// on subsequent single-token calls (`new_tokens.len() == 1`), appends to `KvCache` with zero mask overhead!
    pub fn forward_cached_next_logits(
        &self,
        new_tokens: &[u32],
        cache: &mut KvCache,
    ) -> CandleResult<Vec<f32>> {
        let max_ctx = self.cfg.seq_len.max(16) * 2;
        if cache.seq_offset + new_tokens.len() >= max_ctx {
            cache.clear();
        }
        let seq = new_tokens.len().max(1);
        let offset = cache.seq_offset;
        let input = Tensor::from_vec(new_tokens.to_vec(), (1, seq), &self.device)?;
        let mut h = self.tok_embeddings.forward(&input)?;
        if self.cfg.embed_scale == EmbedScaleMode::SqrtDModel {
            h = h.affine((self.cfg.d_model as f64).sqrt(), 0.0)?;
        }
        if let Some(pos_table) = &self.pos_embeddings {
            let pos = pos_table.narrow(0, offset, seq)?.unsqueeze(0)?;
            h = h.broadcast_add(&pos)?;
        }

        let prefill_mask = if seq > 1 && offset == 0 {
            Some(self.causal_mask_slice(seq)?)
        } else {
            None
        };

        for (l_idx, block) in self.layers.iter().enumerate() {
            let kv_slot = &mut cache.layers[l_idx];
            h = match block.placement {
                NormPlacement::PreNorm => {
                    let attn_out = block.attn.forward_cached(
                        &block.attn_norm.forward(&h)?,
                        offset,
                        kv_slot,
                        prefill_mask.as_ref(),
                    )?;
                    (&h + &attn_out)?
                }
                NormPlacement::PostNorm => {
                    let attn_out =
                        block
                            .attn
                            .forward_cached(&h, offset, kv_slot, prefill_mask.as_ref())?;
                    block.attn_norm.forward(&(&h + &attn_out)?)?
                }
                NormPlacement::SandwichNorm => {
                    let mut attn_out = block.attn.forward_cached(
                        &block.attn_norm.forward(&h)?,
                        offset,
                        kv_slot,
                        prefill_mask.as_ref(),
                    )?;
                    if let Some(pn) = &block.post_attn_norm {
                        attn_out = pn.forward(&attn_out)?;
                    }
                    (&h + &attn_out)?
                }
            };

            let ffn_in = match block.placement {
                NormPlacement::PreNorm | NormPlacement::SandwichNorm => block.ffn_norm.forward(&h)?,
                NormPlacement::PostNorm => h.clone(),
            };
            let mut ffn_out = match &block.ffn {
                BlockFfn::Dense(mlp) => mlp.forward(&ffn_in)?,
                BlockFfn::MoE(moe) => moe.forward(&ffn_in, None)?.0,
            };
            h = match block.placement {
                NormPlacement::PreNorm => (&h + &ffn_out)?,
                NormPlacement::PostNorm => block.ffn_norm.forward(&(&h + &ffn_out)?)?,
                NormPlacement::SandwichNorm => {
                    if let Some(pn) = &block.post_ffn_norm {
                        ffn_out = pn.forward(&ffn_out)?;
                    }
                    (&h + &ffn_out)?
                }
            };
        }

        cache.seq_offset += seq;
        let h = self.final_norm.forward(&h)?;
        let last_h = h.narrow(1, seq - 1, 1)?.reshape((1, self.cfg.d_model))?;
        let last_logits = self.project_2d_hidden_to_logits(&last_h)?.squeeze(0)?;
        last_logits.to_vec1::<f32>()
    }

    fn forward_trunk(
        &self,
        input_ids: &Tensor,
        mut training_rng: Option<&mut Rng>,
    ) -> CandleResult<(Tensor, Tensor, Vec<usize>)> {
        let (_, seq) = input_ids.dims2()?;
        let mut h = self.tok_embeddings.forward(input_ids)?;
        if self.cfg.embed_scale == EmbedScaleMode::SqrtDModel {
            h = h.affine((self.cfg.d_model as f64).sqrt(), 0.0)?;
        }
        if let Some(pos_table) = &self.pos_embeddings {
            let pos = pos_table.narrow(0, 0, seq)?.unsqueeze(0)?;
            h = h.broadcast_add(&pos)?;
        }

        let mask = self.causal_mask_slice(seq)?;
        let mut aux_total = Tensor::zeros((), DType::F32, &self.device)?;
        let mut agg_expert_counts = if self.cfg.routing == Routing::MoE {
            vec![0usize; self.cfg.moe.n_experts]
        } else {
            Vec::new()
        };

        for block in &self.layers {
            h = match block.placement {
                NormPlacement::PreNorm => {
                    let attn_out = block.attn.forward(&block.attn_norm.forward(&h)?, &mask)?;
                    (&h + &attn_out)?
                }
                NormPlacement::PostNorm => {
                    let attn_out = block.attn.forward(&h, &mask)?;
                    block.attn_norm.forward(&(&h + &attn_out)?)?
                }
                NormPlacement::SandwichNorm => {
                    let mut attn_out = block.attn.forward(&block.attn_norm.forward(&h)?, &mask)?;
                    if let Some(pn) = &block.post_attn_norm {
                        attn_out = pn.forward(&attn_out)?;
                    }
                    (&h + &attn_out)?
                }
            };

            let ffn_in = match block.placement {
                NormPlacement::PreNorm | NormPlacement::SandwichNorm => block.ffn_norm.forward(&h)?,
                NormPlacement::PostNorm => h.clone(),
            };

            let mut ffn_out = match &block.ffn {
                BlockFfn::Dense(mlp) => mlp.forward(&ffn_in)?,
                BlockFfn::MoE(moe) => {
                    let rng_ref = training_rng.as_deref_mut();
                    let (moe_out, reg_loss, counts) = moe.forward(&ffn_in, rng_ref)?;
                    aux_total = (&aux_total + &reg_loss)?;
                    for (slot, c) in agg_expert_counts.iter_mut().zip(counts) {
                        *slot += c;
                    }
                    moe_out
                }
            };

            h = match block.placement {
                NormPlacement::PreNorm => (&h + &ffn_out)?,
                NormPlacement::PostNorm => block.ffn_norm.forward(&(&h + &ffn_out)?)?,
                NormPlacement::SandwichNorm => {
                    if let Some(pn) = &block.post_ffn_norm {
                        ffn_out = pn.forward(&ffn_out)?;
                    }
                    (&h + &ffn_out)?
                }
            };
        }

        let h = self.final_norm.forward(&h)?;
        Ok((h, aux_total, agg_expert_counts))
    }

    pub fn forward_step(
        &self,
        input_ids: &Tensor,
        targets: Option<&Tensor>,
        label_smoothing: f32,
        training_rng: Option<&mut Rng>,
    ) -> CandleResult<ForwardOutput> {
        self.forward_step_chunked(input_ids, targets, label_smoothing, 0, training_rng)
    }

    /// Bidirectional-encoder training step: the model sees `masked_input` (original tokens with
    /// the masked slots replaced by the reserved mask id) and is scored ONLY on the masked
    /// positions against `targets` (the original, unmasked token ids).
    pub fn forward_masked_token_step(
        &self,
        masked_input: &Tensor,
        targets: &Tensor,
        mask_positions: &Tensor,
        training_rng: Option<&mut Rng>,
    ) -> CandleResult<ForwardOutput> {
        let (b, seq) = masked_input.dims2()?;
        let (h, aux_total, agg_expert_counts) = self.forward_trunk(masked_input, training_rng)?;
        let h_flat = h.reshape((b * seq, self.cfg.d_model))?;
        let logits = self
            .project_2d_hidden_to_logits(&h_flat)?
            .reshape((b, seq, self.cfg.vocab_size))?;
        let ce = masked_token_cross_entropy(&logits, targets, mask_positions)?;
        let total = (&ce + &aux_total)?;
        Ok(ForwardOutput {
            logits,
            ce_loss: Some(ce),
            aux_loss: aux_total,
            total_loss: Some(total),
            expert_counts: agg_expert_counts,
        })
    }

    /// Runs a forward step with optional chunked LM-head cross-entropy (`ce_chunk_tokens > 0`).
    /// When `targets.is_some()` and `b * seq > ce_chunk_tokens > 0`, LM-head logits are computed
    /// slice-by-slice so the full `[b * seq, vocab_size]` tensor never needs to reside in RAM at once.
    pub fn forward_step_chunked(
        &self,
        input_ids: &Tensor,
        targets: Option<&Tensor>,
        label_smoothing: f32,
        ce_chunk_tokens: usize,
        training_rng: Option<&mut Rng>,
    ) -> CandleResult<ForwardOutput> {
        let (b, seq) = input_ids.dims2()?;
        let (h, aux_total, agg_expert_counts) = self.forward_trunk(input_ids, training_rng)?;

        if let Some(target_ids) = targets {
            let n_tokens = b * seq;
            if ce_chunk_tokens > 0 && n_tokens > ce_chunk_tokens {
                let h_flat = h.reshape((n_tokens, self.cfg.d_model))?;
                let flat_targets = target_ids.flatten_all()?.to_vec1::<u32>()?;
                let ce = chunked_lm_cross_entropy(
                    self,
                    &h_flat,
                    &flat_targets,
                    ce_chunk_tokens,
                    label_smoothing,
                )?;
                let total = (&ce + &aux_total)?;
                let placeholder_logits = Tensor::zeros((1,), DType::F32, &self.device)?;
                return Ok(ForwardOutput {
                    logits: placeholder_logits,
                    ce_loss: Some(ce),
                    aux_loss: aux_total,
                    total_loss: Some(total),
                    expert_counts: agg_expert_counts,
                });
            }

            let h_flat = h.reshape((n_tokens, self.cfg.d_model))?;
            let logits = self
                .project_2d_hidden_to_logits(&h_flat)?
                .reshape((b, seq, self.cfg.vocab_size))?;
            let ce = masked_cross_entropy(
                &logits,
                target_ids,
                self.cfg.vocab_size,
                label_smoothing,
            )?;
            let total = (&ce + &aux_total)?;
            Ok(ForwardOutput {
                logits,
                ce_loss: Some(ce),
                aux_loss: aux_total,
                total_loss: Some(total),
                expert_counts: agg_expert_counts,
            })
        } else {
            let h_flat = h.reshape((b * seq, self.cfg.d_model))?;
            let logits = self
                .project_2d_hidden_to_logits(&h_flat)?
                .reshape((b, seq, self.cfg.vocab_size))?;
            Ok(ForwardOutput {
                logits,
                ce_loss: None,
                aux_loss: aux_total,
                total_loss: None,
                expert_counts: agg_expert_counts,
            })
        }
    }

    /// Fast autoregressive next-token inference: runs the causal trunk and projects ONLY the
    /// final context token `[1, d_model]` through the vocabulary head (`seq_len×` fewer LM-head FLOPs).
    pub fn next_token_logits(&self, context_ids: &[u32]) -> CandleResult<Vec<f32>> {
        let max_ctx = self.cfg.seq_len.max(16);
        let tail = if context_ids.len() > max_ctx {
            &context_ids[context_ids.len() - max_ctx..]
        } else {
            context_ids
        };
        let input = Tensor::from_vec(tail.to_vec(), (1, tail.len()), &self.device)?;
        let (h, _, _) = self.forward_trunk(&input, None)?;
        let last_h = h
            .narrow(1, tail.len() - 1, 1)?
            .reshape((1, self.cfg.d_model))?;
        let last_logits = self.project_2d_hidden_to_logits(&last_h)?.squeeze(0)?;
        last_logits.to_vec1::<f32>()
    }
}

#[cfg(test)]
mod tests {
    use crate::config::RopeScalingMode;
    use crate::tokenization::PAD_ID;
    use super::*;
    use crate::rng::PrngAlgorithm;

    #[test]
    fn seeded_init_is_deterministic_and_genesis_safetensors_reloads_across_seeds() {
        let mut cfg = TransformerConfig::from_preset(crate::config::Preset::Nano, Routing::Dense);
        cfg.vocab_size = 64;
        cfg.seq_len = 16;
        cfg.init_seed = 123;
        cfg.prng_algorithm = PrngAlgorithm::Pcg64Dxsm;

        let m1 = TransformerModel::new(&cfg, Device::Cpu).expect("m1");
        let m2 = TransformerModel::new(&cfg, Device::Cpu).expect("m2");
        let mut cfg_other = cfg.clone();
        cfg_other.init_seed = 999;
        let mut m3 = TransformerModel::new(&cfg_other, Device::Cpu).expect("m3");

        let ctx = [1u32, 8, 12, 19];
        let l1 = m1.next_token_logits(&ctx).expect("logits 1");
        let l2 = m2.next_token_logits(&ctx).expect("logits 2");
        let l3 = m3.next_token_logits(&ctx).expect("logits 3");
        assert_eq!(l1, l2);
        assert_ne!(l1, l3);

        // Save Genesis initial random state from m1 and reload it into m3 (different seed) -> bit-identical logits!
        let dir = std::env::temp_dir().join(format!("archx-ckpt-test-{}", std::process::id()));
        let genesis_file = dir.join("genesis_step0.safetensors");
        m1.save_weights_safetensors(&genesis_file).expect("save genesis");
        m3.load_weights_safetensors(&genesis_file).expect("reload genesis");
        assert_eq!(m3.next_token_logits(&ctx).expect("m3 after genesis reload"), l1);

        m1.save_checkpoint(&dir).expect("save");
        let restored = TransformerModel::load_checkpoint(&dir, Device::Cpu).expect("load");
        assert_eq!(restored.next_token_logits(&ctx).expect("restored"), l1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sandwich_norm_softcap_and_sparse_moe_backpropagate_cleanly() {
        let mut cfg = TransformerConfig::from_preset(crate::config::Preset::Nano, Routing::MoE);
        cfg.vocab_size = 48;
        cfg.seq_len = 12;
        cfg.n_layers = 2;
        cfg.d_model = 32;
        cfg.n_heads = 4;
        cfg.n_kv_heads = 2;
        cfg.d_ff = 64;
        cfg.norm_placement = NormPlacement::SandwichNorm;
        cfg.rope_scaling = RopeScalingMode::NtkDynamic;
        cfg.embed_scale = EmbedScaleMode::SqrtDModel;
        cfg.attn_logit_softcap = 30.0;
        cfg.final_logit_softcap = 20.0;

        let model = TransformerModel::new(&cfg, Device::Cpu).expect("moe model");
        let x = Tensor::from_vec(vec![3u32; 24], (2, 12), &Device::Cpu).expect("x");
        let y = Tensor::from_vec(vec![5u32; 24], (2, 12), &Device::Cpu).expect("y");
        let mut rng = Rng::new(7);
        let out = model.forward_step(&x, Some(&y), 0.05, Some(&mut rng)).expect("fwd");
        let loss = out.total_loss.expect("total loss");
        let grads = loss.backward().expect("backward");
        assert!(loss.to_scalar::<f32>().expect("scalar").is_finite());
        assert_eq!(out.expert_counts.len(), cfg.moe.n_experts);
        assert!(out.expert_counts.iter().sum::<usize>() > 0);

        let map = model.varmap.data().lock().unwrap();
        let router_var = map.get("layers.0.moe.router.weight").expect("router var");
        assert!(grads.get(router_var).is_some());
    }

    #[test]
    fn chunked_cross_entropy_matches_full_logits_and_gradients() {
        let mut cfg = TransformerConfig::from_preset(crate::config::Preset::Nano, Routing::Dense);
        cfg.vocab_size = 64;
        cfg.seq_len = 16;
        cfg.init_seed = 777;
        let model = TransformerModel::new(&cfg, Device::Cpu).expect("model");

        let x_vec: Vec<u32> = (0..32).map(|i| ((i * 5 + 3) % 60) as u32 + 1).collect();
        let mut y_vec: Vec<u32> = (0..32).map(|i| ((i * 7 + 9) % 60) as u32 + 1).collect();
        y_vec[5] = PAD_ID;
        y_vec[19] = PAD_ID;
        let x = Tensor::from_vec(x_vec, (2, 16), &Device::Cpu).unwrap();
        let y = Tensor::from_vec(y_vec, (2, 16), &Device::Cpu).unwrap();

        let out_full = model
            .forward_step_chunked(&x, Some(&y), 0.05, 0, None)
            .unwrap();
        let out_chunk = model
            .forward_step_chunked(&x, Some(&y), 0.05, 7, None)
            .unwrap();

        let l_full = out_full.total_loss.as_ref().unwrap().to_scalar::<f32>().unwrap();
        let l_chunk = out_chunk.total_loss.as_ref().unwrap().to_scalar::<f32>().unwrap();
        assert!(
            (l_full - l_chunk).abs() < 1e-5,
            "Chunked CE loss {l_chunk} != full CE loss {l_full}"
        );

        let g_full = out_full.total_loss.unwrap().backward().unwrap();
        let g_chunk = out_chunk.total_loss.unwrap().backward().unwrap();
        let map = model.varmap.data().lock().unwrap();
        let emb_var = map.get("tok_embeddings.weight").unwrap();
        let gf = g_full.get(emb_var).unwrap().flatten_all().unwrap().to_vec1::<f32>().unwrap();
        let gc = g_chunk.get(emb_var).unwrap().flatten_all().unwrap().to_vec1::<f32>().unwrap();
        for (a, b) in gf.iter().zip(gc.iter()) {
            assert!((a - b).abs() < 1e-5, "Grad mismatch {a} vs {b}");
        }
    }
}

