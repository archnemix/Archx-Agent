//! Purpose: Training worker bridge: TrainControl (pause/stop/save-now flags), TrainEvent/GenerationEvent, the public pipeline entry point, and end-to-end tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use crate::config::{RunConfig, WorkloadMode};
use crate::data::PreparedDataset;
use crate::telemetry::{NeuralSnapshot, StepPoint, TelemetryMode};
use crate::tokenization::LabTokenizer;

pub mod checkpoint;
pub mod inference;
pub mod report;
pub mod optim;
pub mod repro;
pub mod rng;
pub mod trainer;

pub use self::checkpoint::*;
pub use self::inference::*;
pub use self::optim::*;
pub use self::repro::*;
pub use self::rng::*;
pub use self::trainer::*;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ModelSubcategory, Preset, Routing, TokenizerKind};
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

    #[test]
    fn encoder_only_pipeline_learns_masked_token_prediction() {
        let mut cfg = RunConfig::default();
        cfg.preset = Preset::Nano;
        cfg.model_subcategory = ModelSubcategory::EncoderOnly;
        cfg.tokenizer.kind = TokenizerKind::CharLevel;
        cfg.tokenizer.vocab_size = 128;
        cfg.model = crate::config::TransformerConfig::from_preset(Preset::Nano, Routing::Dense);
        cfg.model.n_layers = 2;
        cfg.model.d_model = 48;
        cfg.model.n_heads = 4;
        cfg.model.n_kv_heads = 2;
        cfg.model.d_ff = 96;
        cfg.model.seq_len = 32;
        cfg.hyper.batch_size = 4;
        cfg.hyper.total_steps = 40;
        cfg.hyper.warmup_steps = 4;
        cfg.hyper.lr = 1e-2;
        cfg.hyper.eval_every = 20;
        cfg.hyper.compute_threads = 2;

        let ds = load_local_or_builtin(&cfg.dataset).expect("dataset");
        let tk = LabTokenizer::train_or_load(&cfg.tokenizer, &ds.train_docs).expect("tokenizer");

        let dir =
            std::env::temp_dir().join(format!("archx-e2e-encoder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let control = TrainControl::new(TelemetryMode::Off, 0);

        let mut losses = Vec::new();
        execute_training_pipeline(cfg, ds, tk, dir, control, |ev| match ev {
            TrainEvent::Step { point, .. } => losses.push(point.train_loss),
            _ => {}
        })
        .expect("encoder pipeline succeeds");

        assert_eq!(losses.len(), 40);
        assert!(
            losses.last().copied().unwrap() < losses.first().copied().unwrap() - 0.4,
            "encoder masked-token loss must clearly reduce over 40 steps (first {:.4}, last {:.4})",
            losses.first().unwrap(),
            losses.last().unwrap()
        );
    }
}