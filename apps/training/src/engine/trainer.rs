//! Purpose: The training step loop: batch iteration, forward/backward through the optimizer, validation, NaN rollback, checkpoint cadence and resume.

use std::collections::{HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc};
use std::sync::atomic::{Ordering};
use std::time::{Duration, Instant};
use candle_core::{Device, Tensor};
use candle_nn::{VarMap};
use crate::config::{ComputeTarget, ModelSubcategory, RunConfig};
use crate::data::{PreparedDataset};
use crate::compute::{HardwareProfile, OptimizationPlan, run_wgsl_tiled_sgemm};
use crate::engine::optim::{StepOptimizer, scheduled_lr};
use crate::engine::repro::{inspect_varmap_genesis};
use crate::engine::rng::{Rng};
use crate::telemetry::{StepPoint, TelemetryMode, capture_neural_snapshot};
use crate::tokenization::{LabTokenizer};
use crate::models::{TransformerModel};
use crate::engine::{
    TrainControl, TrainEvent, clear_resume_state, load_resume_state, prune_checkpoint_history,
    save_bundle, save_resume_bundle, write_provenance_file,
};

/// Runs or resumes the hardware-aware training pipeline on a dedicated Rayon pool.
/// When `resume_from_disk == true`, restores exact weights, AdamW/Muon/Lion moments, batch cursor,
/// and loss curve from `run_dir/resume/` so users can pause tonight and continue tomorrow seamlessly.
pub fn execute_training_pipeline_with_resume<F>(
    mut run_cfg: RunConfig,
    dataset: PreparedDataset,
    tokenizer: LabTokenizer,
    run_dir: PathBuf,
    control: Arc<TrainControl>,
    resume_from_disk: bool,
    mut emit: F,
) -> Result<(), String>
where
    F: FnMut(TrainEvent) + Send,
{
    if dataset.train_docs.is_empty() {
        return Err("Dataset has no training documents.".to_owned());
    }

    if run_cfg.seeds.lock_subsystems_to_master {
        run_cfg.seeds.master_seed = run_cfg.hyper.master_seed;
        run_cfg.seeds.sync_from_master();
    }
    let weight_seed = run_cfg.seeds.effective_weight_seed();
    let data_seed = run_cfg.seeds.effective_data_seed();
    let stochastic_seed = run_cfg.seeds.effective_stochastic_seed();
    let prng_algo = run_cfg.seeds.algorithm;

    // Probe host hardware and compile custom execution plan for provenance archival.
    let hw = HardwareProfile::probe();
    let base_vocab = tokenizer.vocab_size();
    run_cfg.model.vocab_size = if run_cfg.hardware_exec.pad_vocab_for_hardware {
        let align = if run_cfg.hardware_exec.target == ComputeTarget::Gpu
            || (run_cfg.hardware_exec.target == ComputeTarget::Auto
                && hw.best_hardware_gpu().is_some())
        {
            128usize
        } else {
            64usize
        };
        base_vocab.div_ceil(align) * align
    } else {
        base_vocab
    };
    run_cfg.model.init_seed = weight_seed;
    run_cfg.model.prng_algorithm = prng_algo;
    // Encoder & Representation lab: bidirectional attention + a reserved mask id (the
    // tokenizer never emits it) — the training objective becomes masked-token prediction.
    let encoder_mode = run_cfg.model_subcategory == ModelSubcategory::EncoderOnly;
    let mut model_cfg = run_cfg.model.sanitized();
    let mask_id: u32 = if encoder_mode {
        model_cfg.bidirectional = true;
        model_cfg.vocab_size += 1;
        model_cfg.vocab_size as u32 - 1
    } else {
        0
    };

    std::fs::create_dir_all(&run_dir)
        .map_err(|_| format!("Could not create run folder {}", run_dir.display()))?;
    tokenizer.save_to_path(&run_dir.join("tokenizer.json"))?;

    let plan = OptimizationPlan::compile(&hw, &run_cfg);
    let _ = std::fs::write(run_dir.join("optimization_plan.toml"), &plan.custom_script_toml);

    emit(TrainEvent::Journal(format!(
        "Hardware Plan: {} via {} · tile {:?} · budget {:.0} MB ({:.1}% headroom).",
        plan.summary.resolved_device_label,
        plan.summary.backend_api,
        plan.summary.tile_m_n_k,
        plan.summary.device_budget_mb,
        plan.summary.headroom_pct
    )));

    if plan.summary.resolved_target == ComputeTarget::Gpu {
        let probe_dim = 64usize;
        let ones = vec![0.125f32; probe_dim * probe_dim];
        match run_wgsl_tiled_sgemm(
            run_cfg.hardware_exec.preferred_gpu_index,
            probe_dim,
            probe_dim,
            probe_dim,
            &ones,
            &ones,
        ) {
            Ok((_, ms, gpu_name, backend)) => {
                emit(TrainEvent::Journal(format!(
                    "WGSL GPU Compute Kernel validated on {gpu_name} ({backend}) in {ms:.2} ms."
                )));
            }
            Err(note) => {
                emit(TrainEvent::Journal(format!(
                    "GPU compute note: {note}; executing autograd steps on SIMD Rayon pool."
                )));
            }
        }
    }

    let mut subword_rng = Rng::with_algorithm(stochastic_seed ^ 0x55AA_33CC, prng_algo);
    let train_windows = tokenizer.build_windows_with_dropout(
        &dataset.train_docs,
        model_cfg.seq_len,
        run_cfg.tokenizer.sequence_packing,
        run_cfg.tokenizer.add_bos_eos,
        run_cfg.tokenizer.subword_dropout,
        Some(&mut subword_rng),
    );
    let val_windows = tokenizer.build_windows(
        &dataset.val_docs,
        model_cfg.seq_len,
        run_cfg.tokenizer.sequence_packing,
        run_cfg.tokenizer.add_bos_eos,
    );
    if train_windows.is_empty() {
        return Err("No token windows could be constructed from the dataset.".to_owned());
    }

    emit(TrainEvent::Started {
        vocab_size: tokenizer.vocab_size(),
        train_windows: train_windows.len(),
        val_windows: val_windows.len(),
        run_dir: run_dir.clone(),
    });

    let threads = run_cfg.hyper.compute_threads.clamp(1, 32);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| format!("Could not build compute thread pool: {e}"))?;

    pool.install(|| -> Result<(), String> {
        let device = Device::Cpu;
        let mut model = TransformerModel::new(&model_cfg, device.clone())
            .map_err(|e| format!("Failed initializing Transformer: {e}"))?;

        let reload_path = run_cfg.seeds.genesis_reload_path.trim().to_owned();
        let genesis_source = if !reload_path.is_empty() {
            let p = Path::new(&reload_path);
            model.load_weights_safetensors(p)?;
            emit(TrainEvent::Journal(format!(
                "Reloaded exact step-0 initial weights from {}",
                p.display()
            )));
            format!("Reloaded from {}", p.display())
        } else {
            format!("Generated by {} (seed={weight_seed})", prng_algo.label())
        };

        // Inspect step=0 random tensor state before any gradient modifies a single parameter!
        let genesis_report = inspect_varmap_genesis(
            &model,
            genesis_source.clone(),
            prng_algo.label().to_owned(),
            weight_seed,
        )?;

        let mut genesis_rel_file = None;
        if run_cfg.seeds.auto_export_genesis_init {
            let genesis_dir = run_dir.join("genesis");
            let _ = std::fs::create_dir_all(&genesis_dir);
            let st_path = genesis_dir.join("genesis_step0.safetensors");
            if model.save_weights_safetensors(&st_path).is_ok() {
                if let Ok(jb) = serde_json::to_vec_pretty(&genesis_report) {
                    let _ = std::fs::write(genesis_dir.join("genesis_manifest.json"), jb);
                }
                genesis_rel_file = Some("genesis/genesis_step0.safetensors".to_owned());
                emit(TrainEvent::Checkpoint {
                    tag: "genesis-step0".to_owned(),
                    step: 0,
                    loss: 0.0,
                    path: genesis_dir,
                });
                emit(TrainEvent::Journal(format!(
                    "Archived initial random state genesis_step0.safetensors (SHA-256: {}…).",
                    &genesis_report.sha256_hex[..16]
                )));
            }
        }

        write_provenance_file(
            &run_dir,
            &run_cfg,
            &hw,
            &plan,
            &tokenizer,
            dataset.train_docs.len(),
            dataset.val_docs.len(),
            0,
            None,
            &genesis_report.sha256_hex,
            &genesis_source,
            &genesis_report.first_16_embedding_floats,
            genesis_rel_file.clone(),
        );

        let mut optimizer = StepOptimizer::new(&model.varmap, &run_cfg.hyper)
            .map_err(|e| format!("Failed initializing optimizer: {e}"))?;

        let total_steps = run_cfg.hyper.total_steps.max(1);
        let raw_batch_size = run_cfg.hyper.batch_size.max(1);
        let raw_accum_steps = run_cfg.hyper.grad_accum_steps.max(1);
        let (batch_size, accum_steps) =
            if run_cfg.hardware_exec.activation_checkpointing && raw_batch_size >= 2 {
                let half = (raw_batch_size / 2).max(1);
                let factor = (raw_batch_size + half - 1) / half;
                (half, raw_accum_steps * factor)
            } else {
                (raw_batch_size, raw_accum_steps)
            };
        let ce_chunk = run_cfg.hardware_exec.fused_ce_chunk_tokens;
        let seq_len = model_cfg.seq_len;

        let mut data_rng = Rng::with_algorithm(data_seed, prng_algo);
        let mut stoch_rng = Rng::with_algorithm(stochastic_seed, prng_algo);
        let mut best_loss = f32::INFINITY;
        let mut lr_backoff = 1.0f64;
        let mut order: Vec<usize> = (0..train_windows.len()).collect();
        data_rng.shuffle(&mut order);
        let mut cursor = 0usize;
        let mut start_step = 1usize;
        let mut history_log: Vec<StepPoint> = Vec::with_capacity(total_steps);

        if resume_from_disk {
            if let Some(meta) = load_resume_state(&run_dir) {
                let resume_dir = run_dir.join("resume");
                if meta.completed_step < total_steps
                    && model
                        .load_weights_safetensors(&resume_dir.join("model.safetensors"))
                        .is_ok()
                    && optimizer
                        .load_state_safetensors(&resume_dir.join("optimizer.safetensors"))
                        .is_ok()
                {
                    start_step = meta.completed_step + 1;
                    if let Some(bl) = meta.best_loss {
                        best_loss = bl;
                    }
                    lr_backoff = meta.lr_backoff.clamp(0.05, 1.0);
                    if meta.order.len() == train_windows.len() {
                        order = meta.order;
                        cursor = meta.cursor.min(order.len());
                    }
                    history_log = meta.history;
                    data_rng = Rng::with_algorithm(
                        data_seed.wrapping_add((meta.completed_step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
                        prng_algo,
                    );
                    stoch_rng = Rng::with_algorithm(
                        stochastic_seed.wrapping_add((meta.completed_step as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)),
                        prng_algo,
                    );
                    emit(TrainEvent::Journal(format!(
                        "Resumed saved run from step {} / {} with exact optimizer momentum.",
                        meta.completed_step, total_steps
                    )));
                }
            }
        } else {
            clear_resume_state(&run_dir);
        }

        let mut healthy_backup = snapshot_varmap(&model.varmap);
        control.set_workload_pacing(run_cfg.hardware_exec.workload_mode);

        for step in start_step..=total_steps {
            while control.paused.load(Ordering::Relaxed) && !control.stop.load(Ordering::Relaxed) {
                if control.save_resume_on_pause.swap(false, Ordering::Relaxed) {
                    let done = step.saturating_sub(1);
                    if done > 0 {
                        if let Ok(r_dir) = save_resume_bundle(
                            &run_dir,
                            &model,
                            &optimizer,
                            &tokenizer,
                            &run_cfg,
                            done,
                            total_steps,
                            best_loss,
                            lr_backoff,
                            cursor,
                            &order,
                            &history_log,
                        ) {
                            emit(TrainEvent::ResumeSaved {
                                step: done,
                                total_steps,
                                path: r_dir,
                            });
                        }
                    }
                }
                if control.snapshot_now.swap(false, Ordering::Relaxed) {
                    let inspected = control.inspected_layer.load(Ordering::Relaxed);
                    let snap = capture_neural_snapshot(
                        &model.varmap,
                        None,
                        model_cfg.n_layers,
                        inspected,
                        &[],
                        step,
                    );
                    emit(TrainEvent::Step {
                        point: StepPoint {
                            step,
                            train_loss: best_loss.min(10.0),
                            val_loss: None,
                            perplexity: best_loss.min(10.0).exp(),
                            lr: scheduled_lr(step, &run_cfg.hyper) * lr_backoff,
                            grad_norm: 0.0,
                            tokens_per_sec: 0.0,
                        },
                        neural: Some(snap),
                    });
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            if control.stop.load(Ordering::Relaxed) {
                let done = step.saturating_sub(1);
                let latest_dir = run_dir.join("latest");
                let _ = save_bundle(&model, &tokenizer, &run_cfg, &latest_dir);
                if done > 0 && done < total_steps {
                    if let Ok(r_dir) = save_resume_bundle(
                        &run_dir,
                        &model,
                        &optimizer,
                        &tokenizer,
                        &run_cfg,
                        done,
                        total_steps,
                        best_loss,
                        lr_backoff,
                        cursor,
                        &order,
                        &history_log,
                    ) {
                        emit(TrainEvent::ResumeSaved {
                            step: done,
                            total_steps,
                            path: r_dir,
                        });
                    }
                }
                write_provenance_file(
                    &run_dir,
                    &run_cfg,
                    &hw,
                    &plan,
                    &tokenizer,
                    dataset.train_docs.len(),
                    dataset.val_docs.len(),
                    done,
                    best_loss.is_finite().then_some(best_loss),
                    &genesis_report.sha256_hex,
                    &genesis_source,
                    &genesis_report.first_16_embedding_floats,
                    genesis_rel_file,
                );
                emit(TrainEvent::Finished {
                    final_step: done,
                    best_loss,
                    stopped_early: true,
                    run_dir: run_dir.clone(),
                });
                return Ok(());
            }

            let step_start = Instant::now();
            optimizer.zero_accum();
            let mode = TelemetryMode::from_u8(control.telemetry_mode.load(Ordering::Relaxed));
            let force_snap = control.snapshot_now.swap(false, Ordering::Relaxed);
            let want_neural = mode.should_sample(step, force_snap);
            let mut last_micro_grads = None;

            let mut ce_sum = 0.0f32;
            let mut expert_totals = if model_cfg.routing == crate::config::Routing::MoE {
                vec![0usize; model_cfg.moe.n_experts]
            } else {
                Vec::new()
            };

            for micro_idx in 0..accum_steps {
                let (x_batch, y_batch) = next_batch(
                    &train_windows,
                    &mut order,
                    &mut cursor,
                    &mut data_rng,
                    batch_size,
                    seq_len,
                    &device,
                )
                .map_err(|e| format!("Batch construction failed: {e}"))?;

                let fwd = if encoder_mode {
                    let s = seq_len;
                    let x_flat = x_batch
                        .flatten_all()
                        .and_then(|t| t.to_vec1::<u32>())
                        .map_err(|e| format!("Batch read failed: {e}"))?;
                    let b = x_flat.len() / s.max(1);
                    let mut masked_ids = x_flat.clone();
                    let mut mp = vec![0.0f32; masked_ids.len()];
                    for (i, v) in masked_ids.iter_mut().enumerate() {
                        if stoch_rng.next_f32() < 0.15 {
                            *v = mask_id;
                            mp[i] = 1.0;
                        }
                    }
                    let mx = Tensor::from_vec(masked_ids, (b, s), &device)
                        .map_err(|e| format!("Masked batch build failed: {e}"))?;
                    let mt = Tensor::from_vec(mp, (b, s), &device)
                        .map_err(|e| format!("Mask indicator build failed: {e}"))?;
                    model
                        .forward_masked_token_step(&mx, &x_batch, &mt, Some(&mut stoch_rng))
                        .map_err(|e| format!("Forward pass failed at step {step}: {e}"))?
                } else {
                    model
                        .forward_step_chunked(
                            &x_batch,
                            Some(&y_batch),
                            run_cfg.hyper.label_smoothing,
                            ce_chunk,
                            Some(&mut stoch_rng),
                        )
                        .map_err(|e| format!("Forward pass failed at step {step}: {e}"))?
                };

                let micro_total = fwd.total_loss.expect("targets supplied");
                let micro_ce = fwd
                    .ce_loss
                    .expect("ce")
                    .to_scalar::<f32>()
                    .map_err(|e| format!("Scalar read failed: {e}"))?;
                ce_sum += micro_ce / (accum_steps as f32);

                for (slot, c) in expert_totals.iter_mut().zip(fwd.expert_counts) {
                    *slot += c;
                }

                let scaled = micro_total
                    .affine(1.0 / (accum_steps as f64), 0.0)
                    .map_err(|e| format!("Loss scale failed: {e}"))?;
                // Immediate backward() inside each micro-batch frees the forward activation graph right away!
                let micro_grads = scaled
                    .backward()
                    .map_err(|e| format!("Backward pass failed at step {step}: {e}"))?;
                optimizer
                    .accumulate_grads(&micro_grads)
                    .map_err(|e| format!("Gradient accum failed at step {step}: {e}"))?;
                if want_neural && micro_idx + 1 == accum_steps {
                    last_micro_grads = Some(micro_grads);
                }
            }

            if !ce_sum.is_finite()
                || (run_cfg.hyper.nan_rollback
                    && best_loss.is_finite()
                    && step > 5
                    && ce_sum > best_loss * 5.5 + 2.0)
            {
                optimizer.zero_accum();
                restore_varmap(&model.varmap, &healthy_backup);
                lr_backoff = (lr_backoff * 0.5).max(0.05);
                emit(TrainEvent::Journal(format!(
                    "Step {step}: instability detected (loss={ce_sum:.4}); restored last healthy weights and scaled LR by 0.5×."
                )));
                continue;
            }

            let lr = scheduled_lr(step, &run_cfg.hyper) * lr_backoff;
            let grad_norm = optimizer
                .step_accumulated(lr, run_cfg.hyper.grad_clip_norm)
                .map_err(|e| format!("Optimizer step failed at step {step}: {e}"))?;
            optimizer
                .apply_mixed_precision_projection(run_cfg.hardware_exec.precision)
                .map_err(|e| format!("Mixed precision projection failed at step {step}: {e}"))?;

            let elapsed = step_start.elapsed().as_secs_f32().max(1e-4);
            let tokens_processed = (batch_size * accum_steps * seq_len) as f32;
            let tokens_per_sec = tokens_processed / elapsed;

            let val_loss = if !val_windows.is_empty()
                && (step == 1
                    || step == total_steps
                    || (run_cfg.hyper.eval_every > 0 && step % run_cfg.hyper.eval_every == 0))
            {
                Some(evaluate_validation(
                    &model,
                    &val_windows,
                    batch_size,
                    seq_len,
                    &device,
                    encoder_mode,
                    mask_id,
                ))
            } else {
                None
            };

            let tracked_metric = val_loss.unwrap_or(ce_sum);
            if tracked_metric.is_finite() && tracked_metric < best_loss {
                best_loss = tracked_metric;
                healthy_backup = snapshot_varmap(&model.varmap);
                let best_dir = run_dir.join("best");
                if save_bundle(&model, &tokenizer, &run_cfg, &best_dir).is_ok()
                    && (step == 1 || step == total_steps || step % 10 == 0)
                {
                    emit(TrainEvent::Checkpoint {
                        tag: "best".to_owned(),
                        step,
                        loss: best_loss,
                        path: best_dir,
                    });
                }
            }

            let want_periodic =
                run_cfg.hyper.checkpoint_every > 0 && step % run_cfg.hyper.checkpoint_every == 0;
            let manual_save = control.save_now.swap(false, Ordering::Relaxed);
            if want_periodic || manual_save || step == total_steps {
                let latest_dir = run_dir.join("latest");
                if save_bundle(&model, &tokenizer, &run_cfg, &latest_dir).is_ok() {
                    emit(TrainEvent::Checkpoint {
                        tag: if manual_save {
                            "manual".into()
                        } else {
                            "latest".into()
                        },
                        step,
                        loss: ce_sum,
                        path: latest_dir,
                    });
                }
                // Numbered history snapshot, then apply the checkpoint policy.
                if want_periodic || step == total_steps {
                    let snap_dir = run_dir.join(format!("step-{:06}", step));
                    if save_bundle(&model, &tokenizer, &run_cfg, &snap_dir).is_ok() {
                        emit(TrainEvent::Checkpoint {
                            tag: "snapshot".into(),
                            step,
                            loss: ce_sum,
                            path: snap_dir,
                        });
                    }
                    prune_checkpoint_history(&run_dir, run_cfg.checkpoint_policy);
                }
            }

            let neural = if want_neural {
                let inspected = control.inspected_layer.load(Ordering::Relaxed);
                Some(capture_neural_snapshot(
                    &model.varmap,
                    last_micro_grads.as_ref(),
                    model_cfg.n_layers,
                    inspected,
                    &expert_totals,
                    step,
                ))
            } else {
                None
            };

            let ppl = ce_sum.min(12.0).exp();
            let step_point = StepPoint {
                step,
                train_loss: ce_sum,
                val_loss,
                perplexity: ppl,
                lr,
                grad_norm,
                tokens_per_sec,
            };
            history_log.push(step_point.clone());

            if (want_periodic || manual_save) && step < total_steps {
                let _ = save_resume_bundle(
                    &run_dir,
                    &model,
                    &optimizer,
                    &tokenizer,
                    &run_cfg,
                    step,
                    total_steps,
                    best_loss,
                    lr_backoff,
                    cursor,
                    &order,
                    &history_log,
                );
            }

            emit(TrainEvent::Step {
                point: step_point,
                neural,
            });

            let pace_ms = control.pacing_sleep_ms.load(Ordering::Relaxed);
            if pace_ms > 0 && !control.stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(pace_ms as u64));
            }
        }

        clear_resume_state(&run_dir);
        write_provenance_file(
            &run_dir,
            &run_cfg,
            &hw,
            &plan,
            &tokenizer,
            dataset.train_docs.len(),
            dataset.val_docs.len(),
            total_steps,
            best_loss.is_finite().then_some(best_loss),
            &genesis_report.sha256_hex,
            &genesis_source,
            &genesis_report.first_16_embedding_floats,
            genesis_rel_file,
        );

        emit(TrainEvent::Finished {
            final_step: total_steps,
            best_loss,
            stopped_early: false,
            run_dir,
        });
        Ok(())
    })
}

fn next_batch(
    windows: &[Vec<u32>],
    order: &mut [usize],
    cursor: &mut usize,
    rng: &mut Rng,
    batch_size: usize,
    seq_len: usize,
    device: &Device,
) -> candle_core::Result<(Tensor, Tensor)> {
    let mut x_vals = Vec::with_capacity(batch_size * seq_len);
    let mut y_vals = Vec::with_capacity(batch_size * seq_len);
    for _ in 0..batch_size {
        if *cursor >= order.len() {
            rng.shuffle(order);
            *cursor = 0;
        }
        let win = &windows[order[*cursor]];
        *cursor += 1;
        x_vals.extend_from_slice(&win[..seq_len]);
        y_vals.extend_from_slice(&win[1..seq_len + 1]);
    }
    let x = Tensor::from_vec(x_vals, (batch_size, seq_len), device)?;
    let y = Tensor::from_vec(y_vals, (batch_size, seq_len), device)?;
    Ok((x, y))
}

fn evaluate_validation(
    model: &TransformerModel,
    val_windows: &[Vec<u32>],
    batch_size: usize,
    seq_len: usize,
    device: &Device,
    encoder_mode: bool,
    mask_id: u32,
) -> f32 {
    let take = val_windows.len().min(batch_size.max(2));
    if take == 0 {
        return 0.0;
    }
    let mut x_vals = Vec::with_capacity(take * seq_len);
    let mut y_vals = Vec::with_capacity(take * seq_len);
    for win in val_windows.iter().take(take) {
        x_vals.extend_from_slice(&win[..seq_len]);
        if encoder_mode {
            // deterministic validation mask: every 7th token (same on every evaluation)
            for v in x_vals[x_vals.len() - seq_len..].iter() {
                y_vals.push(*v);
            }
        } else {
            y_vals.extend_from_slice(&win[1..seq_len + 1]);
        }
    }
    let x_owned = if encoder_mode { x_vals.clone() } else { Vec::new() };
    let Ok(x) = Tensor::from_vec(x_vals, (take, seq_len), device) else {
        return 0.0;
    };
    if encoder_mode {
        let mut mx_vals = x_owned;
        let mut mp = vec![0.0f32; mx_vals.len()];
        for (k, v) in mx_vals.iter_mut().enumerate() {
            if k % 7 == 0 {
                *v = mask_id;
                mp[k] = 1.0;
            }
        }
        let Ok(mx) = Tensor::from_vec(mx_vals, (take, seq_len), device) else {
            return 0.0;
        };
        let Ok(mt) = Tensor::from_vec(mp, (take, seq_len), device) else {
            return 0.0;
        };
        let Ok(yt) = Tensor::from_vec(y_vals, (take, seq_len), device) else {
            return 0.0;
        };
        return model
            .forward_masked_token_step(&mx, &yt, &mt, None)
            .ok()
            .and_then(|out| out.ce_loss)
            .and_then(|ce| ce.to_scalar::<f32>().ok())
            .unwrap_or(0.0);
    }
    let Ok(y) = Tensor::from_vec(y_vals, (take, seq_len), device) else {
        return 0.0;
    };
    model
        .forward_step(&x, Some(&y), 0.0, None)
        .ok()
        .and_then(|out| out.ce_loss)
        .and_then(|ce| ce.to_scalar::<f32>().ok())
        .unwrap_or(0.0)
}

fn snapshot_varmap(varmap: &VarMap) -> HashMap<String, Vec<f32>> {
    let map = varmap.data().lock().unwrap();
    let mut out = HashMap::with_capacity(map.len());
    for (name, var) in map.iter() {
        if let Ok(vals) = var.as_tensor().flatten_all().and_then(|t| t.to_vec1::<f32>()) {
            out.insert(name.clone(), vals);
        }
    }
    out
}

fn restore_varmap(varmap: &VarMap, backup: &HashMap<String, Vec<f32>>) {
    let map = varmap.data().lock().unwrap();
    for (name, vals) in backup {
        if let Some(var) = map.get(name) {
            if let Ok(t) = Tensor::from_vec(vals.clone(), var.shape(), var.device()) {
                let _ = var.set(&t);
            }
        }
    }
}

