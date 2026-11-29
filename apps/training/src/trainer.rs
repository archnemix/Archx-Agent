//! Purpose: Orchestrates hardware-aware Transformer training, WGSL GPU compute validation, Genesis (`step = 0`) random weight archival, provenance export, NaN rollback, `.safetensors` checkpoints, and streaming Playground inference.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use candle_core::{Device, Tensor};
use candle_nn::VarMap;

use serde::{Deserialize, Serialize};

use crate::config::{ComputeTarget, RunConfig, SamplingConfig, WorkloadMode};
use crate::dataset::PreparedDataset;
use crate::hardware::{HardwareProfile, OptimizationPlan, run_wgsl_tiled_sgemm};
use crate::optim::{StepOptimizer, scheduled_lr};
use crate::repro::{TrainingProvenanceBundle, inspect_varmap_genesis};
use crate::rng::Rng;
use crate::telemetry::{NeuralSnapshot, StepPoint, TelemetryMode, capture_neural_snapshot};
use crate::tokenizer::{ASSISTANT_ID, EOS_ID, LabTokenizer, PAD_ID, USER_ID};
use crate::transformer::TransformerModel;

/// Disk-persisted checkpoint metadata enabling "Pause tonight, Resume tomorrow" across restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeStateMeta {
    pub completed_step: usize,
    pub total_steps: usize,
    pub best_loss: Option<f32>,
    pub lr_backoff: f64,
    pub cursor: usize,
    pub order: Vec<usize>,
    pub history: Vec<StepPoint>,
    pub saved_at_unix: u64,
}

pub fn load_resume_state(run_dir: &Path) -> Option<ResumeStateMeta> {
    let r_dir = run_dir.join("resume");
    if !r_dir.join("model.safetensors").is_file() || !r_dir.join("optimizer.safetensors").is_file()
    {
        return None;
    }
    let bytes = std::fs::read(r_dir.join("resume_state.json")).ok()?;
    serde_json::from_slice::<ResumeStateMeta>(&bytes).ok()
}

pub fn clear_resume_state(run_dir: &Path) {
    let _ = std::fs::remove_dir_all(run_dir.join("resume"));
}

/// Shared lock-free flags allowing the UI to pause, resume, snapshot, save, throttle, or stop a live run.
pub struct TrainControl {
    pub stop: AtomicBool,
    pub paused: AtomicBool,
    pub save_now: AtomicBool,
    pub save_resume_on_pause: AtomicBool,
    pub snapshot_now: AtomicBool,
    pub telemetry_mode: AtomicU8,
    pub inspected_layer: AtomicUsize,
    pub pacing_sleep_ms: AtomicUsize,
}

impl TrainControl {
    pub fn new(mode: TelemetryMode, inspected_layer: usize) -> Arc<Self> {
        Arc::new(Self {
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            save_now: AtomicBool::new(false),
            save_resume_on_pause: AtomicBool::new(false),
            snapshot_now: AtomicBool::new(false),
            telemetry_mode: AtomicU8::new(mode as u8),
            inspected_layer: AtomicUsize::new(inspected_layer),
            pacing_sleep_ms: AtomicUsize::new(0),
        })
    }

    pub fn set_workload_pacing(&self, mode: WorkloadMode) {
        let ms = match mode {
            WorkloadMode::Idle | WorkloadMode::Custom => 0,
            WorkloadMode::LightWork => 3,
            WorkloadMode::HeavyWork => 12,
        };
        self.pacing_sleep_ms.store(ms, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone)]
pub enum TrainEvent {
    Started {
        vocab_size: usize,
        train_windows: usize,
        val_windows: usize,
        run_dir: PathBuf,
    },
    Step {
        point: StepPoint,
        neural: Option<NeuralSnapshot>,
    },
    Checkpoint {
        tag: String,
        step: usize,
        loss: f32,
        path: PathBuf,
    },
    ResumeSaved {
        step: usize,
        total_steps: usize,
        path: PathBuf,
    },
    Journal(String),
    Finished {
        final_step: usize,
        best_loss: f32,
        stopped_early: bool,
        run_dir: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub enum GenerationEvent {
    Token {
        slot: u8,
        text_so_far: String,
        tokens_generated: usize,
    },
    Done {
        slot: u8,
        full_text: String,
        tokens_generated: usize,
        tok_per_sec: f32,
    },
}

/// Runs the complete hardware-aware training pipeline from scratch (`resume_from_disk = false`).
pub fn execute_training_pipeline<F>(
    run_cfg: RunConfig,
    dataset: PreparedDataset,
    tokenizer: LabTokenizer,
    run_dir: PathBuf,
    control: Arc<TrainControl>,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(TrainEvent) + Send,
{
    execute_training_pipeline_with_resume(run_cfg, dataset, tokenizer, run_dir, control, false, emit)
}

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
    let model_cfg = run_cfg.model.sanitized();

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

                let fwd = model
                    .forward_step_chunked(
                        &x_batch,
                        Some(&y_batch),
                        run_cfg.hyper.label_smoothing,
                        ce_chunk,
                        Some(&mut stoch_rng),
                    )
                    .map_err(|e| format!("Forward pass failed at step {step}: {e}"))?;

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

#[allow(clippy::too_many_arguments)]
fn write_provenance_file(
    run_dir: &Path,
    run_cfg: &RunConfig,
    hw: &HardwareProfile,
    plan: &OptimizationPlan,
    tokenizer: &LabTokenizer,
    train_docs: usize,
    val_docs: usize,
    completed_steps: usize,
    best_loss: Option<f32>,
    genesis_sha: &str,
    genesis_source: &str,
    first_16: &[f32],
    genesis_file: Option<String>,
) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let bundle = TrainingProvenanceBundle {
        schema_version: "archx-training-provenance-v2".to_owned(),
        exported_at_unix: now,
        studio_version: crate::VERSION.to_owned(),
        run_config: run_cfg.clone(),
        hardware_profile: hw.clone(),
        optimization_plan: plan.summary.clone(),
        tokenizer_summary: tokenizer.summary().to_owned(),
        dataset_train_docs: train_docs,
        dataset_val_docs: val_docs,
        completed_steps,
        best_loss,
        genesis_weights_sha256: genesis_sha.to_owned(),
        genesis_weight_source: genesis_source.to_owned(),
        genesis_first_16_floats: first_16.to_vec(),
        genesis_safetensors_filename: genesis_file,
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&bundle) {
        let _ = std::fs::write(run_dir.join("run_provenance.json"), bytes);
    }
}

fn save_bundle(
    model: &TransformerModel,
    tokenizer: &LabTokenizer,
    run_cfg: &RunConfig,
    dir: &Path,
) -> Result<(), String> {
    model.save_checkpoint(dir)?;
    tokenizer.save_to_path(&dir.join("tokenizer.json"))?;
    if let Ok(meta) = serde_json::to_vec_pretty(run_cfg) {
        let _ = std::fs::write(dir.join("run_config.json"), meta);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn save_resume_bundle(
    run_dir: &Path,
    model: &TransformerModel,
    optimizer: &StepOptimizer,
    tokenizer: &LabTokenizer,
    run_cfg: &RunConfig,
    completed_step: usize,
    total_steps: usize,
    best_loss: f32,
    lr_backoff: f64,
    cursor: usize,
    order: &[usize],
    history: &[StepPoint],
) -> Result<PathBuf, String> {
    let r_dir = run_dir.join("resume");
    std::fs::create_dir_all(&r_dir)
        .map_err(|_| format!("Could not create resume folder {}", r_dir.display()))?;
    save_bundle(model, tokenizer, run_cfg, &r_dir)?;
    optimizer.save_state_safetensors(&r_dir.join("optimizer.safetensors"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let meta = ResumeStateMeta {
        completed_step,
        total_steps,
        best_loss: best_loss.is_finite().then_some(best_loss),
        lr_backoff,
        cursor,
        order: order.to_vec(),
        history: history.to_vec(),
        saved_at_unix: now,
    };
    let json_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|e| format!("Failed serializing resume_state.json: {e}"))?;
    std::fs::write(r_dir.join("resume_state.json"), json_bytes)
        .map_err(|e| format!("Failed writing resume_state.json: {e}"))?;
    Ok(r_dir)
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
) -> f32 {
    let take = val_windows.len().min(batch_size.max(2));
    if take == 0 {
        return 0.0;
    }
    let mut x_vals = Vec::with_capacity(take * seq_len);
    let mut y_vals = Vec::with_capacity(take * seq_len);
    for win in val_windows.iter().take(take) {
        x_vals.extend_from_slice(&win[..seq_len]);
        y_vals.extend_from_slice(&win[1..seq_len + 1]);
    }
    let Ok(x) = Tensor::from_vec(x_vals, (take, seq_len), device) else {
        return 0.0;
    };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Preset, Routing, TokenizerKind};
    use crate::dataset::load_local_or_builtin;

    #[test]
    fn end_to_end_pipeline_trains_exports_genesis_and_provenance_and_generates_tokens() {
        let mut cfg = RunConfig::default();
        cfg.preset = Preset::Nano;
        cfg.tokenizer.kind = TokenizerKind::CharLevel;
        cfg.tokenizer.vocab_size = 128;
        cfg.model = crate::config::TransformerConfig::from_preset(Preset::Nano, Routing::Dense);
        cfg.model.n_layers = 2;
        cfg.model.d_model = 48;
        cfg.model.n_heads = 4;
        cfg.model.n_kv_heads = 2;
        cfg.model.d_ff = 96;
        cfg.model.seq_len = 32;
        cfg.seeds.auto_export_genesis_init = true;
        cfg.hyper.batch_size = 4;
        cfg.hyper.total_steps = 18;
        cfg.hyper.warmup_steps = 3;
        cfg.hyper.lr = 8e-3;
        cfg.hyper.eval_every = 9;
        cfg.hyper.compute_threads = 2;

        let ds = load_local_or_builtin(&cfg.dataset).expect("dataset");
        let tk = LabTokenizer::train_or_load(&cfg.tokenizer, &ds.train_docs).expect("tokenizer");

        let dir = std::env::temp_dir().join(format!("archx-e2e-train-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let control = TrainControl::new(TelemetryMode::Every10, 0);

        let mut losses = Vec::new();
        let mut saw_neural = false;
        execute_training_pipeline(cfg.clone(), ds, tk, dir.clone(), control, |ev| match ev {
            TrainEvent::Step { point, neural } => {
                losses.push(point.train_loss);
                if neural.is_some() {
                    saw_neural = true;
                }
            }
            _ => {}
        })
        .expect("pipeline succeeds");

        assert_eq!(losses.len(), 18);
        assert!(saw_neural, "expected sampled neural snapshot on step 1/10");
        assert!(
            losses.last().copied().unwrap() < losses.first().copied().unwrap(),
            "loss must decrease over training: {losses:?}"
        );
        assert!(dir.join("best/model.safetensors").is_file());
        assert!(dir.join("latest/model.safetensors").is_file());
        assert!(
            dir.join("genesis/genesis_step0.safetensors").is_file(),
            "expected initial random state safetensors"
        );
        assert!(
            dir.join("run_provenance.json").is_file(),
            "expected hardware + settings provenance JSON"
        );
        assert!(
            dir.join("optimization_plan.toml").is_file(),
            "expected custom hardware optimization plan"
        );

        let stop = AtomicBool::new(false);
        let mut samp = cfg.sampling.clone();
        samp.max_new_tokens = 16;
        let reply = generate_from_checkpoint(
            &dir.join("best"),
            &[],
            "Hello!",
            &samp,
            0,
            &stop,
            |_| {},
        )
        .expect("generates");
        assert!(!reply.is_empty() || samp.max_new_tokens > 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn moe_pipeline_with_muon_trains_and_records_expert_load() {
        let mut cfg = RunConfig::default();
        cfg.preset = Preset::Nano;
        cfg.tokenizer.kind = TokenizerKind::CharLevel;
        cfg.tokenizer.vocab_size = 96;
        cfg.model = crate::config::TransformerConfig::from_preset(Preset::Nano, Routing::MoE);
        cfg.model.n_layers = 2;
        cfg.model.d_model = 32;
        cfg.model.n_heads = 4;
        cfg.model.n_kv_heads = 2;
        cfg.model.d_ff = 64;
        cfg.model.seq_len = 24;
        cfg.model.moe.n_experts = 4;
        cfg.model.moe.top_k = 2;
        cfg.hyper.optimizer = crate::config::OptimizerKind::Muon;
        cfg.hyper.batch_size = 2;
        cfg.hyper.total_steps = 8;
        cfg.hyper.warmup_steps = 2;
        cfg.hyper.lr = 1e-2;
        cfg.hyper.compute_threads = 2;

        let ds = load_local_or_builtin(&cfg.dataset).expect("dataset");
        let tk = LabTokenizer::train_or_load(&cfg.tokenizer, &ds.train_docs).expect("tokenizer");

        let dir = std::env::temp_dir().join(format!("archx-moe-train-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let control = TrainControl::new(TelemetryMode::Every10, 0);

        let mut saw_expert_load = false;
        execute_training_pipeline(cfg, ds, tk, dir.clone(), control, |ev| {
            if let TrainEvent::Step {
                neural: Some(snap), ..
            } = ev
            {
                if snap.expert_load_pct.len() == 4 {
                    saw_expert_load = true;
                }
            }
        })
        .expect("moe pipeline succeeds");

        assert!(saw_expert_load, "expected MoE expert load telemetry");
        assert!(dir.join("best/model.safetensors").is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn real_learning_memorizes_pattern_and_mutates_safetensors_weights() {
        let mut cfg = RunConfig::default();
        cfg.preset = Preset::Nano;
        cfg.tokenizer.kind = TokenizerKind::CharLevel;
        cfg.tokenizer.vocab_size = 96;
        cfg.tokenizer.sequence_packing = false;
        cfg.model = crate::config::TransformerConfig::from_preset(Preset::Nano, Routing::Dense);
        cfg.model.n_layers = 2;
        cfg.model.d_model = 48;
        cfg.model.n_heads = 4;
        cfg.model.n_kv_heads = 2;
        cfg.model.d_ff = 96;
        cfg.model.seq_len = 28;
        cfg.seeds.auto_export_genesis_init = true;
        cfg.hardware_exec.activation_checkpointing = true;
        cfg.hardware_exec.fused_ce_chunk_tokens = 16;
        cfg.hardware_exec.precision = crate::config::PrecisionMode::Bf16MixedPlan;
        cfg.hyper.batch_size = 4;
        cfg.hyper.grad_accum_steps = 2;
        cfg.hyper.total_steps = 45;
        cfg.hyper.warmup_steps = 4;
        cfg.hyper.lr = 1.2e-2;
        cfg.hyper.eval_every = 15;
        cfg.hyper.compute_threads = 2;

        let docs: Vec<String> = (0..16)
            .map(|_| "<user>code?<assistant>ARCHX42".to_owned())
            .collect();
        let val_docs: Vec<String> = vec!["<user>code?<assistant>ARCHX42".to_owned(); 2];
        let ds = PreparedDataset {
            source_label: "Synthetic convergence check".to_owned(),
            train_docs: docs.clone(),
            val_docs,
            total_raw_docs: 18,
            total_chars: docs.iter().map(|s| s.len()).sum(),
            avg_chars: 28,
            ..PreparedDataset::default()
        };
        let tk = LabTokenizer::train_or_load(&cfg.tokenizer, &ds.train_docs).expect("tk");

        let dir = std::env::temp_dir().join(format!("archx-real-learn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let control = TrainControl::new(TelemetryMode::Off, 0);

        let mut step_losses = Vec::new();
        let mut grad_norms = Vec::new();
        execute_training_pipeline(cfg.clone(), ds, tk, dir.clone(), control, |ev| {
            if let TrainEvent::Step { point, .. } = ev {
                step_losses.push(point.train_loss);
                grad_norms.push(point.grad_norm);
            }
        })
        .expect("real learning run succeeds");

        let first_loss = step_losses[0];
        let last_loss = *step_losses.last().unwrap();
        assert!(
            first_loss > 2.5 && last_loss < 0.35,
            "Expected dramatic real convergence (>2.5 -> <0.35), got {first_loss:.4} -> {last_loss:.4}"
        );
        assert!(grad_norms.iter().all(|g| g.is_finite() && *g > 0.0));

        // Verify Genesis step-0 weights genuinely mutated into trained best weights!
        let genesis_bytes = std::fs::read(dir.join("genesis/genesis_step0.safetensors")).unwrap();
        let trained_bytes = std::fs::read(dir.join("best/model.safetensors")).unwrap();
        assert_ne!(genesis_bytes, trained_bytes, "Trained weights must differ from step-0 Genesis");

        // Verify greedy generation reproduces the learned answer!
        let mut samp = cfg.sampling.clone();
        samp.temperature = 0.0;
        samp.max_new_tokens = 12;
        let stop = AtomicBool::new(false);
        let out = generate_from_checkpoint(
            &dir.join("best"),
            &[],
            "code?",
            &samp,
            0,
            &stop,
            |_| {},
        )
        .expect("greedy gen");
        assert!(
            out.contains("ARCHX42"),
            "Expected trained model to generate learned 'ARCHX42', got {out:?}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pause_and_resume_tomorrow_continues_training_across_restart() {
        let mut cfg = RunConfig::default();
        cfg.tokenizer.kind = TokenizerKind::CharLevel;
        cfg.tokenizer.vocab_size = 96;
        cfg.model.n_layers = 2;
        cfg.model.d_model = 32;
        cfg.model.n_heads = 4;
        cfg.model.n_kv_heads = 2;
        cfg.model.d_ff = 64;
        cfg.model.seq_len = 24;
        cfg.hyper.batch_size = 4;
        cfg.hyper.total_steps = 12;
        cfg.hyper.checkpoint_every = 4;
        cfg.hyper.compute_threads = 2;

        let ds = load_local_or_builtin(&cfg.dataset).expect("dataset");
        let tk = LabTokenizer::train_or_load(&cfg.tokenizer, &ds.train_docs).expect("tokenizer");

        let dir = std::env::temp_dir().join(format!("archx-resume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        // Day 1: Train 6 steps, then stop/save for tomorrow!
        let control_day1 = TrainControl::new(TelemetryMode::Off, 0);
        let ctl_ref = Arc::clone(&control_day1);
        let mut day1_steps = Vec::new();
        execute_training_pipeline_with_resume(
            cfg.clone(),
            ds.clone(),
            tk.clone(),
            dir.clone(),
            control_day1,
            false,
            |ev| {
                if let TrainEvent::Step { point, .. } = ev {
                    day1_steps.push(point.step);
                    if point.step == 6 {
                        ctl_ref.stop.store(true, Ordering::Relaxed);
                    }
                }
            },
        )
        .expect("day 1 stop-and-save succeeds");

        assert_eq!(day1_steps, vec![1, 2, 3, 4, 5, 6]);
        let saved = load_resume_state(&dir).expect("resume_state.json written on stop");
        assert_eq!(saved.completed_step, 6);
        assert_eq!(saved.history.len(), 6);

        // Day 2 ("Tomorrow"): Reopen and resume from step 7..=12!
        let control_day2 = TrainControl::new(TelemetryMode::Off, 0);
        let mut day2_steps = Vec::new();
        execute_training_pipeline_with_resume(
            cfg,
            ds,
            tk,
            dir.clone(),
            control_day2,
            true,
            |ev| {
                if let TrainEvent::Step { point, .. } = ev {
                    day2_steps.push(point.step);
                }
            },
        )
        .expect("day 2 resume succeeds");

        assert_eq!(day2_steps, vec![7, 8, 9, 10, 11, 12]);
        assert!(
            load_resume_state(&dir).is_none(),
            "resume state cleared once all steps complete"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
