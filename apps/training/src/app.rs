//! Purpose: Owns the Model Training state machine, §7b launcher host lifecycle, Hardware & Optimization Planner, Tokenizer Arena, Seed/Genesis Provenance Lab, background `sipper` tasks, OS Vault references, and app-scoped persistence.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::Task;
use iced::task::{Handle, sipper};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeroize::Zeroizing;

use archx_shared::credentials::{Provider, Vault};
use archx_shared::persist::{DisplaySettings, PersistedSettings};
use archx_shared::storage;

use crate::bench::BenchEvent;
use crate::config::{
    ComputeTarget, DatasetEntry, DatasetSource, ModelSubcategory, Preset, ResidualScaleMode,
    RunConfig, TokenizerKind, UiComplexity, UnicodeNorm, WorkloadMode,
};
use crate::dataset::{
    PreparedDataset, delete_prepared_dataset, fetch_entry_remote_docs, fetch_source_preview,
    list_prepared_datasets, load_combined_dataset, save_prepared_dataset,
    load_local_or_builtin,
};
use crate::hardware::{
    ComputeBenchmarkReport, HardwareProfile, OptimizationPlan, ReferenceHardwarePreset,
    apply_workload_mode, run_live_compute_benchmark, run_optimization_self_test,
};
use crate::repro::{GenesisStateReport, build_and_inspect_genesis, export_provenance_and_genesis};
use crate::rng::roll_os_entropy_seed;
use crate::telemetry::{NeuralSnapshot, StepPoint, TelemetryMode};
use crate::tokenizer::{
    DataTokenPreview, LabTokenizer, TokenPreview, TokenPreviewMode, TokenizerArenaRow,
    run_tokenizer_arena,
};
use crate::trainer::{
    GenerationEvent, TrainControl, TrainEvent, clear_resume_state,
    execute_training_pipeline_with_resume, generate_from_checkpoint, load_resume_state,
};

pub const APP_ID: &str = "training";
pub const AREA_SETTINGS: &str = "settings";
pub const AREA_RUNS: &str = "runs";
pub const AREA_JOURNAL: &str = "journal";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Surface {
    Pipeline,
    NeuralLive,
    Playground,
    Settings,
    Journal,
    Docs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DocsTopic {
    #[default]
    QuickStart,
    Datasets,
    ModelScaling,
    Tokenizers,
    HardwareModes,
    PauseResume,
    Troubleshooting,
    OptionTradeoffs,
}

impl DocsTopic {
    pub const ALL: [Self; 8] = [
        Self::QuickStart,
        Self::Datasets,
        Self::ModelScaling,
        Self::Tokenizers,
        Self::HardwareModes,
        Self::PauseResume,
        Self::Troubleshooting,
        Self::OptionTradeoffs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::QuickStart => "Quick Start",
            Self::Datasets => "Datasets",
            Self::ModelScaling => "Model & Ratio",
            Self::Tokenizers => "Tokenizers",
            Self::HardwareModes => "Hardware",
            Self::PauseResume => "Pause & Resume",
            Self::Troubleshooting => "Fixes",
            Self::OptionTradeoffs => "Options — Pros & Cons",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PipelineStage {
    Data,
    Tokenizer,
    Architecture,
    Hardware,
    Repro,
    Train,
}

impl PipelineStage {
    pub const ALL: [Self; 6] = [
        Self::Data,
        Self::Tokenizer,
        Self::Architecture,
        Self::Hardware,
        Self::Repro,
        Self::Train,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Data => "01",
            Self::Tokenizer => "02",
            Self::Architecture => "03",
            Self::Hardware => "04",
            Self::Repro => "05",
            Self::Train => "06",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Data => "Data",
            Self::Tokenizer => "Tokenizer",
            Self::Architecture => "Architecture",
            Self::Hardware => "Hardware & Plan",
            Self::Repro => "Seed & Genesis",
            Self::Train => "Train",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckpointChoice {
    Best,
    Latest,
}

impl CheckpointChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "best.safetensors",
            Self::Latest => "latest.safetensors",
        }
    }

    pub fn folder(self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::Latest => "latest",
        }
    }
}

/// How the live neural-activity panel renders: colour heat, or exact
/// weight numbers with the per-layer activity graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NeuralView {
    #[default]
    Heat,
    Numbers,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedRun {
    pub id: u32,
    pub slug: String,
    pub config: RunConfig,
    pub completed_steps: usize,
    pub best_loss: Option<f32>,
    pub has_best_ckpt: bool,
    pub has_latest_ckpt: bool,
    #[serde(default)]
    pub resumable_step: Option<usize>,
    pub updated_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub timestamp_secs: u64,
    pub category: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaygroundTurn {
    pub user: String,
    pub reply_primary: String,
    pub reply_secondary: Option<String>,
}

/// Redacted wrapper so vault input never leaks through `Debug` formatting.
#[derive(Clone, Default)]
pub struct RedactedInput(pub Zeroizing<String>);

impl std::fmt::Debug for RedactedInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StoredSettingsDoc {
    pub hf_vault_slot: Option<u64>,
    pub kaggle_vault_slot: Option<u64>,
    pub default_threads: Option<usize>,
    pub log_loss_chart: bool,
    #[serde(default)]
    pub ui_complexity: UiComplexity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenPicker {
    TopbarPreset,
    ModelCategory,
    ModelSubcategory,
    DatasetSource,
    TokenizerKind,
    ModelPreset,
    Optimizer,
    LrSchedule,
    HardwarePreset,
    PrngEngine,
    PlaygroundCkpt,
}

pub use crate::message::Message;

/// Live status of the running benchmark level.
#[derive(Debug, Clone, Default)]
pub struct BenchLive {
    pub preset: Option<crate::config::Preset>,
    pub step: usize,
    pub total_steps: usize,
    pub last_ms: f64,
}

pub struct App {
    /// Read by the launcher after `update`: `true` returns the window to Discover.
    pub left_for_launcher: bool,
    pub display: DisplaySettings,
    pub surface: Surface,
    pub docs_topic: DocsTopic,
    pub stage: PipelineStage,
    pub ui_complexity: UiComplexity,
    pub banner: Option<(bool, String)>,

    // Runs & active configuration
    pub runs: Vec<SavedRun>,
    pub active_run_id: u32,
    pub next_run_id: u32,
    pub cfg: RunConfig,

    // Draft text inputs for numeric fields so typing is smooth
    pub seed_input: String,
    pub weight_seed_input: String,
    pub data_seed_input: String,
    pub stochastic_seed_input: String,
    pub shuffle_seed_input: String,
    pub vocab_input: String,
    pub lr_input: String,
    pub steps_input: String,
    pub target_ratio_input: String,
    pub min_chars_input: String,
    pub max_chars_input: String,
    pub max_rows_input: String,
    pub rope_theta_input: String,
    pub init_std_input: String,
    pub aux_loss_input: String,
    pub z_loss_input: String,
    pub jitter_input: String,
    pub grad_clip_input: String,
    pub weight_decay_input: String,
    pub label_smooth_input: String,
    pub sample_seed_input: String,

    // Progressive disclosure drawers
    pub open_picker: Option<OpenPicker>,
    pub advanced_open: bool,
    pub data_advanced_open: bool,
    pub tokenizer_advanced_open: bool,
    pub expert_attn_open: bool,
    pub expert_init_open: bool,
    pub expert_stability_open: bool,

    // Hardware, Optimization Plan, Tokenizer Arena, & Genesis State
    pub live_hardware: HardwareProfile,
    pub hw_preset: ReferenceHardwarePreset,
    pub hardware: HardwareProfile,
    pub optimization_plan: OptimizationPlan,
    pub compute_benchmark: Option<ComputeBenchmarkReport>,
    /// Latest optimization self-test result (threads / batch / memory / throughput).
    pub self_test_report: Option<crate::hardware::OptimizationSelfTestReport>,
    pub tokenizer_arena: Vec<TokenizerArenaRow>,
    pub genesis_report: Option<GenesisStateReport>,

    // Benchmark — real speed test on the user's own machine
    pub bench_busy: bool,
    pub bench_rows: Vec<crate::bench::BenchRow>,
    pub bench_live: Option<BenchLive>,
    pub bench_stop: Arc<AtomicBool>,
    pub bench_seq_len: usize,
    pub bench_batch: usize,
    pub bench_steps: usize,
    pub estimate_scale: f64,
    pub estimate_tokens: usize,
    pub neural_view: NeuralView,
    pub playground_models_open: bool,
    pub source_preview: Option<crate::data::SourcePreview>,

    // Prepared pipeline artifacts in memory
    pub remote_entry_cache: std::collections::HashMap<u32, Vec<String>>,
    pub dataset: Option<PreparedDataset>,
    /// Saved prepared bundles for the active model (per-model folder).
    pub prepared_datasets: Vec<PreparedDataset>,
    pub corpus_train_tokens: usize,
    pub corpus_val_tokens: usize,
    pub dataset_busy: bool,
    pub dataset_handle: Option<Handle>,
    pub tokenizer: Option<LabTokenizer>,
    pub tokenizer_sample: String,
    pub tokenizer_preview: TokenPreview,
    /// Source of the Tokenizer sample card: typed text or a prepared-mix document.
    pub token_preview_mode: TokenPreviewMode,
    /// Current "From your data" token preview (valid only in `DataDoc` mode).
    pub data_token_preview: Option<DataTokenPreview>,
    pub model_name_input: String,

    // Live training state
    pub training_busy: bool,
    pub training_paused: bool,
    pub train_control: Option<Arc<TrainControl>>,
    pub train_handle: Option<Handle>,
    pub history: Vec<StepPoint>,
    pub log_loss_chart: bool,
    pub telemetry_mode: TelemetryMode,
    pub inspected_layer: usize,
    pub latest_neural: Option<NeuralSnapshot>,

    // Live Playground state
    pub playground_ckpt: CheckpointChoice,
    pub playground_turns: Vec<PlaygroundTurn>,
    pub playground_input: String,
    pub generating: bool,
    pub gen_stop: Arc<AtomicBool>,
    pub gen_handle: Option<Handle>,
    pub streaming_primary: String,
    pub streaming_secondary: String,
    pub last_gen_tps: Option<f32>,

    // Settings, Vault slot ids (never secret values), and journal
    pub hf_vault_slot: Option<u64>,
    pub kaggle_vault_slot: Option<u64>,
    pub hf_secret_draft: RedactedInput,
    pub kaggle_secret_draft: RedactedInput,
    pub journal: Vec<JournalEntry>,
    pub snapshot_mode: bool,
    /// Current Data Studio step (Sources/Mix/Tokenize/Ready) for the active lab context.
    pub data_step: crate::pipeline::stages::DataStep,
    /// The active Model Lab (drives corpus priority on Sources, defaults, metrics).
    pub lab: crate::labs::LabId,
    /// `false` until a lab is opened — the Pipeline surface shows the lab gallery first.
    pub lab_open: bool,
    /// (docs, chars) per built-in corpus, index order: TinyDialogues, RustCode, LogicQa, ClassicVerse.
    pub builtin_sizes: [(usize, usize); 4],
}

impl App {
    /// Host constructor specified by `Adding_An_App.md` §7b.
    pub fn new(persisted: Option<PersistedSettings>) -> Self {
        let snapshot_mode = std::env::var_os("ARCHX_SNAPSHOT").is_some();
        let display = persisted.map(|p| p.display).unwrap_or_default();

        let stored_settings: StoredSettingsDoc = if snapshot_mode {
            StoredSettingsDoc::default()
        } else {
            storage::load_app_body(APP_ID, AREA_SETTINGS)
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default()
        };

        let mut runs: Vec<SavedRun> = if snapshot_mode {
            Vec::new()
        } else {
            storage::load_app_body(APP_ID, AREA_RUNS)
                .and_then(|v| v.get("items").cloned())
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default()
        };

        let journal: Vec<JournalEntry> = if snapshot_mode {
            Vec::new()
        } else {
            storage::load_app_body(APP_ID, AREA_JOURNAL)
                .and_then(|v| v.get("entries").cloned())
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default()
        };

        let hardware = if snapshot_mode {
            if std::env::var_os("ARCHX_SNAPSHOT_GPU").is_some() {
                HardwareProfile::snapshot_fixture()
            } else {
                HardwareProfile::snapshot_cpu_only_fixture()
            }
        } else {
            HardwareProfile::probe()
        };

        if runs.is_empty() {
            let mut default_cfg = RunConfig::default();
            apply_workload_mode(
                &hardware,
                &mut default_cfg,
                None,
                WorkloadMode::LightWork,
            );
            if let Some(t) = stored_settings.default_threads {
                default_cfg.hyper.compute_threads = t.clamp(1, 32);
            }
            runs.push(SavedRun {
                id: 1,
                slug: "run-01-tiny-transformer".to_owned(),
                config: default_cfg,
                completed_steps: 0,
                best_loss: None,
                has_best_ckpt: false,
                has_latest_ckpt: false,
                resumable_step: None,
                updated_secs: storage::now_secs(),
            });
        }

        let next_run_id = runs.iter().map(|r| r.id).max().unwrap_or(1) + 1;
        let mut active = runs[0].clone();
        active.config.dataset.ensure_entries();
        if !hardware.has_real_gpu() && active.config.hardware_exec.target == ComputeTarget::Gpu {
            active.config.hardware_exec.target = ComputeTarget::Cpu;
        }
        let sample_text =
            "<user> Compute 2026 * 4 in Rust! <assistant> <think>4 * 2026 = 8104</think> let ans = 8104;"
                .to_owned();

        let remote_entry_cache = std::collections::HashMap::new();
        let model_name_seed = active.config.name.clone();
        let initial_ds = load_combined_dataset(&active.config.dataset, &remote_entry_cache)
            .or_else(|_| load_local_or_builtin(&active.config.dataset))
            .ok();
        let initial_tk = initial_ds
            .as_ref()
            .and_then(|ds| LabTokenizer::train_or_load(&active.config.tokenizer, &ds.train_docs).ok());
        let initial_train_tokens = match (&initial_ds, &initial_tk) {
            (Some(ds), Some(tk)) => tk.count_corpus_tokens(&ds.train_docs, active.config.tokenizer.add_bos_eos),
            _ => 0,
        };
        let initial_val_tokens = match (&initial_ds, &initial_tk) {
            (Some(ds), Some(tk)) => tk.count_corpus_tokens(&ds.val_docs, active.config.tokenizer.add_bos_eos),
            _ => 0,
        };
        if active.config.auto_size_from_ratio && initial_train_tokens > 0 {
            let r = active.config.target_tokens_per_param;
            active
                .config
                .fit_architecture_to_dataset_tokens(initial_train_tokens, r);
        }
        let initial_preview = initial_tk
            .as_ref()
            .map(|tk| tk.preview_text(&sample_text))
            .unwrap_or_default();
        let initial_arena = initial_ds
            .as_ref()
            .map(|ds| {
                run_tokenizer_arena(
                    &active.config.tokenizer,
                    &ds.train_docs,
                    &sample_text,
                    active.config.model.seq_len,
                )
            })
            .unwrap_or_default();

        let optimization_plan = OptimizationPlan::compile(&hardware, &active.config);
        let initial_genesis = build_and_inspect_genesis(&active.config)
            .ok()
            .map(|(_, rep)| rep);

        let live_hardware = hardware.clone();
        let mut app = Self {
            left_for_launcher: false,
            display,
            surface: Surface::Pipeline,
            docs_topic: DocsTopic::QuickStart,
            stage: PipelineStage::Train,
            ui_complexity: stored_settings.ui_complexity,
            banner: None,
            runs,
            active_run_id: active.id,
            next_run_id,
            cfg: active.config,
            seed_input: String::new(),
            weight_seed_input: String::new(),
            data_seed_input: String::new(),
            stochastic_seed_input: String::new(),
            shuffle_seed_input: String::new(),
            vocab_input: String::new(),
            lr_input: String::new(),
            steps_input: String::new(),
            target_ratio_input: String::new(),
            min_chars_input: String::new(),
            max_chars_input: String::new(),
            max_rows_input: String::new(),
            rope_theta_input: String::new(),
            init_std_input: String::new(),
            aux_loss_input: String::new(),
            z_loss_input: String::new(),
            jitter_input: String::new(),
            grad_clip_input: String::new(),
            weight_decay_input: String::new(),
            label_smooth_input: String::new(),
            sample_seed_input: String::new(),
            open_picker: None,
            advanced_open: false,
            data_advanced_open: false,
            tokenizer_advanced_open: false,
            expert_attn_open: false,
            expert_init_open: false,
            expert_stability_open: false,
            live_hardware,
            hw_preset: ReferenceHardwarePreset::MyDetectedPc,
            hardware,
            optimization_plan,
            compute_benchmark: None,
            self_test_report: None,
            tokenizer_arena: initial_arena,
            genesis_report: initial_genesis,
            bench_busy: false,
            bench_rows: Vec::new(),
            bench_live: None,
            bench_stop: Arc::new(AtomicBool::new(false)),
            bench_seq_len: 128,
            bench_batch: 2,
            bench_steps: 20,
            estimate_scale: 1.0,
            estimate_tokens: 100_000_000,
            neural_view: NeuralView::default(),
            playground_models_open: false,
            source_preview: None,
            remote_entry_cache,
            dataset: initial_ds,
            prepared_datasets: Vec::new(),
            corpus_train_tokens: initial_train_tokens,
            corpus_val_tokens: initial_val_tokens,
            dataset_busy: false,
            dataset_handle: None,
            tokenizer: initial_tk,
            tokenizer_sample: sample_text,
            tokenizer_preview: initial_preview,
            token_preview_mode: TokenPreviewMode::Typed,
            data_token_preview: None,
            model_name_input: model_name_seed,
            training_busy: false,
            training_paused: false,
            train_control: None,
            train_handle: None,
            history: Vec::new(),
            log_loss_chart: stored_settings.log_loss_chart,
            telemetry_mode: TelemetryMode::Live,
            inspected_layer: 0,
            latest_neural: None,
            playground_ckpt: CheckpointChoice::Best,
            playground_turns: Vec::new(),
            playground_input: String::new(),
            generating: false,
            gen_stop: Arc::new(AtomicBool::new(false)),
            gen_handle: None,
            streaming_primary: String::new(),
            streaming_secondary: String::new(),
            last_gen_tps: None,
            hf_vault_slot: stored_settings.hf_vault_slot,
            kaggle_vault_slot: stored_settings.kaggle_vault_slot,
            hf_secret_draft: RedactedInput::default(),
            kaggle_secret_draft: RedactedInput::default(),
            journal,
            snapshot_mode,
            data_step: crate::pipeline::stages::DataStep::default(),
            lab: crate::labs::LabId::LanguageReasoning,
            lab_open: false,
            builtin_sizes: Self::measure_builtins(),
        };
        app.sync_text_inputs();
        app.refresh_checkpoint_flags();
        app
    }

    /// Measure the four offline built-in corpora once (docs, chars) for the
    /// Sources screen's live sizes before a dataset is prepared.
    pub fn measure_builtins() -> [(usize, usize); 4] {
        use crate::data::{
            builtin_classic_verse, builtin_logic_qa, builtin_rust_code, builtin_tiny_dialogues,
        };
        fn size(docs: &[String]) -> (usize, usize) {
            (docs.len(), docs.iter().map(|d| d.chars().count()).sum::<usize>())
        }
        [
            size(&builtin_tiny_dialogues()),
            size(&builtin_rust_code()),
            size(&builtin_logic_qa()),
            size(&builtin_classic_verse()),
        ]
    }

    /// Stamp the combined train+val docs with their sha256 bundle identity.
    pub fn with_bundle_hash(mut ds: crate::data::PreparedDataset) -> crate::data::PreparedDataset {
        use std::fmt::Write as _;
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        for d in ds.train_docs.iter().chain(ds.val_docs.iter()) {
            hasher.update(d.as_bytes());
            hasher.update(b"\n");
        }
        let mut hex = String::with_capacity(64);
        for b in hasher.finalize() {
            let _ = write!(&mut hex, "{b:02x}");
        }
        ds.bundle_sha256 = hex;
        ds
    }

    /// Evidence-based pipeline state for the ribbon: which stages have
    /// validated outputs, plus the stage currently running.
    pub fn derive_pipeline_state(&self) -> (crate::pipeline::PipelineState, Option<crate::pipeline::Stage>) {
        use crate::pipeline::{PipelineState, Stage};
        let data_done = self
            .dataset
            .as_ref()
            .map(|d| !d.train_docs.is_empty())
            .unwrap_or(false);
        let train_done = !self.history.is_empty() && !self.training_busy;
        let running = if self.training_busy { Some(Stage::Train) } else { None };
        let st = PipelineState {
            focus: self.stage_to_ribbon(),
            done: [data_done, data_done, data_done, train_done, train_done, false],
            block_reasons: [None, None, None, None, None, None],
        };
        (st, running)
    }

    /// Evidence-based Data Studio state (R1: derived, not stored).
    pub fn derive_data_studio(&self) -> crate::pipeline::stages::DataStudioState {
        use crate::pipeline::stages::DataStudioState;
        let sources_ok = self.cfg.dataset.entries.iter().any(|e| e.enabled);
        let data_done = self.dataset.is_some();
        let tokenize_done = self.tokenizer.is_some();
        DataStudioState {
            focus: self.data_step,
            done: [sources_ok, data_done, tokenize_done, data_done && tokenize_done],
            block_reasons: [None, None, None, None],
        }
    }

    /// Map the legacy 6-tab PipelineStage onto the ribbon's Stage.
    pub fn stage_to_ribbon(&self) -> crate::pipeline::Stage {
        use crate::pipeline::Stage;
        match self.stage {
            PipelineStage::Data | PipelineStage::Tokenizer => Stage::Data,
            PipelineStage::Architecture => Stage::Architecture,
            PipelineStage::Hardware | PipelineStage::Repro => Stage::Compute,
            PipelineStage::Train => Stage::Train,
        }
    }

    /// Host surface switch specified by `Adding_An_App.md` §7b.
    pub fn enter_surface(&mut self, surface: &str) {
        match surface {
            "settings" => self.surface = Surface::Settings,
            "docs" | "guide" | "help" => self.surface = Surface::Docs,
            "debug" | "journal" => self.surface = Surface::Journal,
            "neural" => self.surface = Surface::NeuralLive,
            "playground" | "chat" => self.surface = Surface::Playground,
            "data" => {
                self.surface = Surface::Pipeline;
                self.stage = PipelineStage::Data;
            }
            "tokenizer" => {
                self.surface = Surface::Pipeline;
                self.stage = PipelineStage::Tokenizer;
            }
            "architecture" => {
                self.surface = Surface::Pipeline;
                self.stage = PipelineStage::Architecture;
            }
            "hardware" => {
                self.surface = Surface::Pipeline;
                self.stage = PipelineStage::Hardware;
            }
            "repro" | "seed" | "genesis" => {
                self.surface = Surface::Pipeline;
                self.stage = PipelineStage::Repro;
            }
            "train" => {
                self.surface = Surface::Pipeline;
                self.stage = PipelineStage::Train;
            }
            _ => self.surface = Surface::Pipeline,
        }
    }

    /// Host exit hook specified by `Adding_An_App.md` §7b: halts background work cleanly.
    pub fn leave_app(&mut self) -> Task<Message> {
        self.abort_all_background_work();
        Task::none()
    }

    /// Deterministic screenshot fixture specified by `Adding_An_App.md` §7b.
    pub fn prepare_snapshot(&mut self, surface: &str) {
        self.snapshot_mode = true;
        self.banner = None;
        self.live_hardware = if std::env::var_os("ARCHX_SNAPSHOT_GPU").is_some() {
            HardwareProfile::snapshot_fixture()
        } else {
            HardwareProfile::snapshot_cpu_only_fixture()
        };
        self.hardware = self.live_hardware.clone();
        if let Ok(mode_str) = std::env::var("ARCHX_UI_MODE") {
            let lower = mode_str.trim().to_ascii_lowercase();
            self.ui_complexity = match lower.as_str() {
                "normal" | "standard" => UiComplexity::Standard,
                "advanced" | "expert" => UiComplexity::Expert,
                _ => UiComplexity::Simple,
            };
            self.advanced_open = matches!(lower.as_str(), "advanced" | "expert");
        }
        self.enter_surface(surface);
        if surface.trim().is_empty() || surface.trim().eq_ignore_ascii_case("pipeline") {
            if let Ok(stage_override) = std::env::var("ARCHX_TRAINING_STAGE") {
                if !stage_override.trim().is_empty() {
                    self.enter_surface(stage_override.trim());
                    // Stage captures target the real stage screens — the lab gallery
                    // ("no lab picked yet") would otherwise gate them.
                    self.lab_open = true;
                }
            }
        }
        self.optimization_plan = OptimizationPlan::compile(&self.hardware, &self.cfg);
        let has_gpu = self.hardware.has_real_gpu();
        self.compute_benchmark = Some(ComputeBenchmarkReport {
            matrix_dim: 256,
            cpu_threads: 14,
            cpu_ms: 0.92,
            cpu_gflops: 36.4,
            idle_threads: 15,
            light_threads: 8,
            heavy_threads: 4,
            idle_gflops: 38.6,
            light_gflops: 23.8,
            heavy_gflops: 13.4,
            gpu_adapter_name: has_gpu.then(|| "Discrete Vulkan / DX12 Compute Adapter".to_owned()),
            gpu_backend: has_gpu.then(|| "Vulkan / DX12".to_owned()),
            gpu_ms: has_gpu.then_some(0.18),
            gpu_gflops: has_gpu.then_some(186.5),
            max_abs_diff: has_gpu.then_some(1.19e-6),
            recommended_winner: if has_gpu {
                "GPU (Discrete Vulkan / DX12 Compute Adapter · 186.5 GFLOP/s)".to_owned()
            } else {
                "CPU (15T 38.6 GF/s · 8T 23.8 GF/s · 4T 13.4 GF/s)".to_owned()
            },
            note: "Benchmarked 3 CPU workload setups (Idle 15T / Light 8T / Heavy 4T).".to_owned(),
        });
        if std::env::var_os("ARCHX_SNAPSHOT_MULTI_DATA").is_some() {
            self.cfg.dataset.ensure_entries();
            for entry in &mut self.cfg.dataset.entries {
                if entry.id == 1 || entry.id == 2 {
                    entry.enabled = true;
                }
            }
            self.cfg.dataset.focused_entry_id = 2;
            let _ = self.rebuild_combined_dataset_and_resize();
        }
        if let Ok(step) = std::env::var("ARCHX_DATA_STEP") {
            self.data_step = match step.trim().to_ascii_lowercase().as_str() {
                "mix" | "curate" => crate::pipeline::stages::DataStep::Mix,
                "tokenize" | "tokens" => crate::pipeline::stages::DataStep::Tokenize,
                "ready" | "prepared" => crate::pipeline::stages::DataStep::Ready,
                _ => crate::pipeline::stages::DataStep::Sources,
            };
        }
        if std::env::var_os("ARCHX_SNAPSHOT_REMOTE_PREVIEW").is_some() {
            let remote = crate::config::DatasetEntry {
                id: 5,
                enabled: true,
                source: crate::config::DatasetSource::HuggingFaceHub,
                custom_label: "TinyStories · preview fixture".to_owned(),
                local_path: String::new(),
                hf_repo: "roneneldan/TinyStories".to_owned(),
                hf_split: "train".to_owned(),
                hf_config: "default".to_owned(),
                kaggle_slug: String::new(),
                kaggle_file: String::new(),
                custom_url: String::new(),
                repeat_weight: 1,
            };
            self.cfg.dataset.entries.retain(|entry| entry.id != remote.id);
            self.cfg.dataset.entries.push(remote);
            self.cfg.dataset.focused_entry_id = 5;
            self.data_step = crate::pipeline::stages::DataStep::Sources;
            self.source_preview = Some(crate::data::SourcePreview {
                splits: vec![("train".to_owned(), 2_100_971)],
                fields: vec!["text".to_owned()],
                sample: vec!["Once upon a time, a little fox found a lantern.".to_owned()],
                note: "Hugging Face · TinyStories (offline screenshot fixture)".to_owned(),
            });
        }
        if std::env::var_os("ARCHX_SNAPSHOT_PREPARED_BUNDLE").is_some() {
            if let Some(mut ds) = self.dataset.clone() {
                ds.source_label = "Tiny Dialogues + Rust & Algorithms".to_owned();
                self.prepared_datasets = vec![ds];
            }
        }
        if std::env::var_os("ARCHX_SNAPSHOT_DATA_TOKEN_PREVIEW").is_some() {
            self.token_preview_mode = TokenPreviewMode::DataDoc;
            self.refresh_data_token_preview();
        }
        if std::env::var_os("ARCHX_SNAPSHOT_SELF_TEST").is_some() {
            self.self_test_report = Some(crate::compute::run_optimization_self_test(
                &self.hardware,
                &self.cfg,
                self.compute_benchmark.as_ref(),
            ));
        }
        if let Ok(topic_str) = std::env::var("ARCHX_DOCS_TOPIC") {
            self.docs_topic = match topic_str.trim().to_ascii_lowercase().as_str() {
                "datasets" | "data" => DocsTopic::Datasets,
                "model" | "scaling" => DocsTopic::ModelScaling,
                "tokenizers" | "vocab" => DocsTopic::Tokenizers,
                "hardware" => DocsTopic::HardwareModes,
                "resume" | "pause" => DocsTopic::PauseResume,
                "fixes" => DocsTopic::Troubleshooting,
                _ => DocsTopic::QuickStart,
            };
        }
        if std::env::var_os("ARCHX_SNAPSHOT_RESUMABLE").is_some() {
            if let Some(run) = self.runs.iter_mut().find(|r| r.id == self.active_run_id) {
                run.resumable_step = Some(60);
                run.completed_steps = 60;
            }
        }
        if std::env::var_os("ARCHX_SNAPSHOT_EMPTY").is_some() {
            self.history.clear();
        } else {
            self.history = vec![
                StepPoint {
                    step: 1,
                    train_loss: 4.82,
                    val_loss: Some(4.79),
                    perplexity: 123.9,
                    lr: 0.001,
                    grad_norm: 1.42,
                    tokens_per_sec: 3200.0,
                },
                StepPoint {
                    step: 20,
                    train_loss: 3.14,
                    val_loss: Some(3.22),
                    perplexity: 23.1,
                    lr: 0.0028,
                    grad_norm: 0.91,
                    tokens_per_sec: 3480.0,
                },
                StepPoint {
                    step: 40,
                    train_loss: 2.18,
                    val_loss: Some(2.31),
                    perplexity: 8.84,
                    lr: 0.0024,
                    grad_norm: 0.64,
                    tokens_per_sec: 3510.0,
                },
                StepPoint {
                    step: 60,
                    train_loss: 1.62,
                    val_loss: Some(1.79),
                    perplexity: 5.05,
                    lr: 0.0015,
                    grad_norm: 0.48,
                    tokens_per_sec: 3540.0,
                },
            ];
        }
    }

    fn abort_all_background_work(&mut self) {
        if let Some(ctrl) = &self.train_control {
            ctrl.stop.store(true, Ordering::Relaxed);
            ctrl.paused.store(false, Ordering::Relaxed);
        }
        if let Some(h) = self.train_handle.take() {
            h.abort();
        }
        self.training_busy = false;
        self.training_paused = false;

        self.gen_stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.gen_handle.take() {
            h.abort();
        }
        self.generating = false;

        if let Some(h) = self.dataset_handle.take() {
            h.abort();
        }
        self.dataset_busy = false;
    }

    fn sync_text_inputs(&mut self) {
        self.model_name_input = self.cfg.name.clone();
        self.seed_input = self.cfg.hyper.master_seed.to_string();
        self.weight_seed_input = self.cfg.seeds.effective_weight_seed().to_string();
        self.data_seed_input = self.cfg.seeds.effective_data_seed().to_string();
        self.stochastic_seed_input = self.cfg.seeds.effective_stochastic_seed().to_string();
        self.shuffle_seed_input = self.cfg.dataset.shuffle_seed.to_string();
        self.vocab_input = self.cfg.tokenizer.vocab_size.to_string();
        self.lr_input = format!("{:.4}", self.cfg.hyper.lr);
        self.steps_input = self.cfg.hyper.total_steps.to_string();
        self.target_ratio_input = format!("{:.0}", self.cfg.target_tokens_per_param);
        self.min_chars_input = self.cfg.dataset.min_chars.to_string();
        self.max_chars_input = self.cfg.dataset.max_chars.to_string();
        self.max_rows_input = self.cfg.dataset.max_remote_rows.to_string();
        self.rope_theta_input = format!("{:.0}", self.cfg.model.rope_theta);
        self.init_std_input = format!("{:.3}", self.cfg.model.init_std);
        self.aux_loss_input = format!("{:.3}", self.cfg.model.moe.aux_loss_weight);
        self.z_loss_input = format!("{:.4}", self.cfg.model.moe.z_loss_weight);
        self.jitter_input = format!("{:.3}", self.cfg.model.moe.router_jitter);
        self.grad_clip_input = format!("{:.2}", self.cfg.hyper.grad_clip_norm);
        self.weight_decay_input = format!("{:.3}", self.cfg.hyper.weight_decay);
        self.label_smooth_input = format!("{:.2}", self.cfg.hyper.label_smoothing);
        self.sample_seed_input = self.cfg.sampling.seed.to_string();
    }

    pub fn estimated_corpus_tokens(&self) -> Option<usize> {
        if self.corpus_train_tokens > 0 {
            return Some(self.corpus_train_tokens);
        }
        let ds = self.dataset.as_ref()?;
        let cpt = f64::from(self.tokenizer_preview.chars_per_token).clamp(1.2, 6.0);
        Some(((ds.total_chars as f64) / cpt).round() as usize)
    }

    pub fn active_run(&self) -> Option<&SavedRun> {
        self.runs.iter().find(|r| r.id == self.active_run_id)
    }

    /// Turn a user-facing model name into a folder-safe slug that is
    /// unique among the existing runs (checkpoints live under it).
    fn model_slug(name: &str, taken: &std::collections::HashSet<String>) -> String {
        let raw: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let base = raw
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let base: String = base.chars().take(24).collect();
        let base = if base.is_empty() { "model".to_string() } else { base };
        let mut candidate = base.clone();
        let mut n = 2u32;
        while taken.contains(&candidate) {
            candidate = format!("{}-{}", base, n);
            n += 1;
        }
        candidate
    }

    pub fn active_run_dir(&self) -> PathBuf {
        let slug = self
            .active_run()
            .map(|r| r.slug.as_str())
            .unwrap_or("run-01-tiny-transformer");
        storage::app_dir(APP_ID)
            .unwrap_or_else(|| std::env::temp_dir().join("archx-training"))
            .join("checkpoints")
            .join(slug)
    }

    fn refresh_checkpoint_flags(&mut self) {
        let base = storage::app_dir(APP_ID)
            .unwrap_or_else(|| std::env::temp_dir().join("archx-training"))
            .join("checkpoints");
        let active_id = self.active_run_id;
        let mut active_resume_history = None;
        for run in &mut self.runs {
            let dir = base.join(&run.slug);
            run.has_best_ckpt = dir.join("best/model.safetensors").is_file();
            run.has_latest_ckpt = dir.join("latest/model.safetensors").is_file();
            if let Some(meta) = load_resume_state(&dir) {
                if meta.completed_step > 0 && meta.completed_step < run.config.hyper.total_steps {
                    run.resumable_step = Some(meta.completed_step);
                    run.completed_steps = meta.completed_step;
                    if let Some(bl) = meta.best_loss {
                        run.best_loss = Some(bl);
                    }
                    if run.id == active_id {
                        active_resume_history = Some(meta.history);
                    }
                } else {
                    run.resumable_step = None;
                }
            } else {
                run.resumable_step = None;
            }
        }
        if !self.snapshot_mode && !self.training_busy && self.history.is_empty() {
            if let Some(hist) = active_resume_history {
                self.history = hist;
            }
        }
    }

    /// Rebuilds the combined dataset from `cfg.dataset.entries`, updates exact token counts,
    /// and actively resizes the Transformer architecture if `auto_size_from_ratio` is enabled.
    fn rebuild_combined_dataset_and_resize(&mut self) -> Result<(), String> {
        self.cfg.dataset.ensure_entries();
        let ds = load_combined_dataset(&self.cfg.dataset, &self.remote_entry_cache)?;
        if let Ok(tk) = LabTokenizer::train_or_load(&self.cfg.tokenizer, &ds.train_docs) {
            self.cfg.model.vocab_size = tk.vocab_size();
            self.corpus_train_tokens =
                tk.count_corpus_tokens(&ds.train_docs, self.cfg.tokenizer.add_bos_eos);
            self.corpus_val_tokens =
                tk.count_corpus_tokens(&ds.val_docs, self.cfg.tokenizer.add_bos_eos);
            self.tokenizer_preview = tk.preview_text(&self.tokenizer_sample);
            self.tokenizer = Some(tk);
        }
        self.dataset = Some(Self::with_bundle_hash(ds));
        if self.cfg.auto_size_from_ratio && self.corpus_train_tokens > 0 {
            let ratio = self.cfg.target_tokens_per_param;
            self.cfg
                .fit_architecture_to_dataset_tokens(self.corpus_train_tokens, ratio);
        }
        let wm = self.cfg.hardware_exec.workload_mode;
        if wm != WorkloadMode::Custom {
            apply_workload_mode(
                &self.live_hardware,
                &mut self.cfg,
                self.compute_benchmark.as_ref(),
                wm,
            );
        }
        self.sync_text_inputs();
        self.sync_active_run_record();
        self.refresh_data_token_preview();
        Ok(())
    }

    /// (Re)computes the "From your data" token preview for the current document,
    /// or clears it when there is no tokenizer or no prepared mix to preview.
    fn refresh_data_token_preview(&mut self) {
        if self.token_preview_mode != TokenPreviewMode::DataDoc {
            self.data_token_preview = None;
            return;
        }
        // Read everything we need from the dataset + tokenizer up front, so the
        // borrows are over before we write the preview back.
        let (doc_index, doc_chars, doc_count, excerpt, truncated, preview) =
            match (self.dataset.as_ref(), self.tokenizer.as_ref()) {
                (Some(ds), Some(tk)) if !ds.train_docs.is_empty() => {
                    let cur = self
                        .data_token_preview
                        .as_ref()
                        .map(|p| p.doc_index)
                        .filter(|i| *i < ds.train_docs.len())
                        .unwrap_or(0);
                    let doc = &ds.train_docs[cur];
                    let chars = doc.chars().count();
                    let sample: String = doc.chars().take(240).collect();
                    let ex: String = doc.chars().take(110).collect();
                    let preview = tk.preview_text(&sample);
                    (cur, chars, ds.train_docs.len(), ex, chars > 240, preview)
                }
                _ => {
                    self.data_token_preview = None;
                    return;
                }
            };
        self.data_token_preview = Some(DataTokenPreview {
            doc_index,
            doc_chars,
            doc_count,
            excerpt,
            truncated,
            preview,
        });
    }

    /// The slug of the active model (its per-model folder name).
    fn prepared_slug(&self) -> String {
        self.active_run()
            .map(|r| r.slug.clone())
            .unwrap_or_else(|| "run-01-tiny-transformer".to_owned())
    }

    /// Refreshes the list of saved prepared bundles for the active model.
    fn refresh_prepared_list(&mut self) {
        let slug = self.prepared_slug();
        self.prepared_datasets = list_prepared_datasets(&slug);
    }

    /// Saves the currently prepared bundle to this model's folder + refreshes the list.
    fn save_current_prepared(&mut self) {
        let Some(ds) = self.dataset.as_ref() else {
            return;
        };
        if ds.train_docs.is_empty() {
            return;
        }
        let slug = self.prepared_slug();
        if let Err(e) = save_prepared_dataset(&slug, ds) {
            self.banner = Some((false, e));
        }
        self.refresh_prepared_list();
    }

    fn launch_training_task(&mut self, resume_from_disk: bool) -> Task<Message> {
        if self.training_busy {
            return Task::none();
        }
        if self.dataset.is_none() {
            if let Err(err) = self.rebuild_combined_dataset_and_resize() {
                self.banner = Some((false, err));
                return Task::none();
            }
        }
        let Some(dataset) = self.dataset.clone() else {
            self.banner = Some((false, "Enable or add a dataset first.".into()));
            return Task::none();
        };
        let tokenizer = match &self.tokenizer {
            Some(tk) => tk.clone(),
            None => match LabTokenizer::train_or_load(&self.cfg.tokenizer, &dataset.train_docs) {
                Ok(tk) => {
                    self.tokenizer = Some(tk.clone());
                    tk
                }
                Err(err) => {
                    self.banner = Some((false, err));
                    return Task::none();
                }
            },
        };

        self.cfg.model.vocab_size = tokenizer.vocab_size();
        self.sync_active_run_record();

        let run_dir = self.active_run_dir();
        if resume_from_disk {
            if let Some(meta) = load_resume_state(&run_dir) {
                self.history = meta.history;
            }
        } else {
            clear_resume_state(&run_dir);
            self.history.clear();
            if let Some(run) = self.runs.iter_mut().find(|r| r.id == self.active_run_id) {
                run.completed_steps = 0;
                run.resumable_step = None;
            }
        }

        self.training_busy = true;
        self.training_paused = false;
        self.surface = Surface::Pipeline;
        self.stage = PipelineStage::Train;

        let control = TrainControl::new(self.telemetry_mode, self.inspected_layer);
        control.set_workload_pacing(self.cfg.hardware_exec.workload_mode);
        self.train_control = Some(control.clone());
        let run_cfg = self.cfg.clone();

        self.log_event(
            if resume_from_disk {
                "train-resume"
            } else {
                "train-start"
            },
            format!(
                "{} {} ({} -> {}, {} layers, mode={})",
                if resume_from_disk { "Resumed" } else { "Started" },
                run_cfg.name,
                run_cfg.model_category.label(),
                run_cfg.model_subcategory.label(),
                run_cfg.model.n_layers,
                run_cfg.hardware_exec.workload_mode.label()
            ),
        );

        let task = Task::sip(
            sipper(async move |mut sender| {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TrainEvent>();
                let worker = tokio::task::spawn_blocking(move || {
                    execute_training_pipeline_with_resume(
                        run_cfg,
                        dataset,
                        tokenizer,
                        run_dir,
                        control,
                        resume_from_disk,
                        move |ev| {
                            let _ = tx.send(ev);
                        },
                    )
                });
                while let Some(ev) = rx.recv().await {
                    sender.send(ev).await;
                }
                match worker.await {
                    Ok(res) => res,
                    Err(e) => Err(format!("Training thread panicked: {e}")),
                }
            }),
            Message::TrainProgress,
            Message::TrainDone,
        );
        let (task, handle) = task.abortable();
        self.train_handle = Some(handle);
        task
    }

    fn launch_benchmark_task(&mut self) -> Task<Message> {
        if self.bench_busy {
            return Task::none();
        }
        self.bench_stop = Arc::new(AtomicBool::new(false));
        self.bench_busy = true;
        self.bench_rows.clear();
        self.bench_live = None;
        let stop = self.bench_stop.clone();
        let run_cfg = self.cfg.clone();
        let seq_len = self.bench_seq_len;
        let batch = self.bench_batch;
        let steps = self.bench_steps;
        let levels: [crate::config::Preset; 4] =
            [crate::config::Preset::Nano, crate::config::Preset::Micro, crate::config::Preset::Small, crate::config::Preset::Base];
        self.banner = Some((true, "Benchmark running — real training steps on random data, measuring this machine…".into()));
        let task = Task::sip(
            sipper(async move |mut sender| {
                let (tx, mut rx) =
                    tokio::sync::mpsc::unbounded_channel::<BenchEvent>();
                let worker = tokio::task::spawn_blocking(move || {
                    crate::bench::run_benchmark(
                        &run_cfg,
                        &levels,
                        seq_len,
                        batch,
                        steps,
                        &stop,
                        &|ev| {
                            let _ = tx.send(ev);
                        },
                    )
                });
                while let Some(ev) = rx.recv().await {
                    sender.send(ev).await;
                }
                match worker.await {
                    Ok(rows) => rows,
                    Err(e) => Err(format!("Benchmark thread panicked: {e}")),
                }
            }),
            Message::BenchProgress,
            Message::BenchDone,
        );
        task
    }

    fn recompute_plan(&mut self) {
        self.optimization_plan = OptimizationPlan::compile(&self.hardware, &self.cfg);
    }

    fn sync_active_run_record(&mut self) {
        self.recompute_plan();
        if let Some(run) = self.runs.iter_mut().find(|r| r.id == self.active_run_id) {
            run.config = self.cfg.clone();
            run.updated_secs = storage::now_secs();
        }
        self.persist_runs();
    }

    fn log_event(&mut self, category: &str, detail: impl Into<String>) {
        self.journal.push(JournalEntry {
            timestamp_secs: storage::now_secs(),
            category: category.to_owned(),
            detail: detail.into(),
        });
        if self.journal.len() > 250 {
            let drop_n = self.journal.len() - 250;
            self.journal.drain(0..drop_n);
        }
        self.persist_journal();
    }

    fn persist_settings(&self) {
        if self.snapshot_mode {
            return;
        }
        let doc = StoredSettingsDoc {
            hf_vault_slot: self.hf_vault_slot,
            kaggle_vault_slot: self.kaggle_vault_slot,
            default_threads: Some(self.cfg.hyper.compute_threads),
            log_loss_chart: self.log_loss_chart,
            ui_complexity: self.ui_complexity,
        };
        if let Ok(val) = serde_json::to_value(doc) {
            let _ = storage::save_app(APP_ID, AREA_SETTINGS, val);
        }
    }

    fn persist_runs(&self) {
        if self.snapshot_mode {
            return;
        }
        if let Ok(items) = serde_json::to_value(&self.runs) {
            let _ = storage::save_app(APP_ID, AREA_RUNS, json!({ "items": items }));
        }
    }

    fn persist_journal(&self) {
        if self.snapshot_mode {
            return;
        }
        if let Ok(entries) = serde_json::to_value(&self.journal) {
            let _ = storage::save_app(APP_ID, AREA_JOURNAL, json!({ "entries": entries }));
        }
    }

    fn read_vault_slot(slot: Option<u64>) -> Option<Zeroizing<String>> {
        let id = slot?;
        Vault::os()
            .with_key(Provider::Custom, id, |s| Zeroizing::new(s.to_owned()))
            .ok()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        self.left_for_launcher = false;
        if !matches!(message, Message::TogglePicker(_)) {
            self.open_picker = None;
        }
        match message {
            Message::OpenSurface(s) => {
                self.surface = s;
                self.refresh_checkpoint_flags();
            }
            Message::OpenDocsTopic(topic) => {
                self.docs_topic = topic;
                self.surface = Surface::Docs;
            }
            Message::SelectStage(st) => {
                self.surface = Surface::Pipeline;
                self.stage = st;
                // The user navigated to a stage explicitly (ribbon chip, in-screen
                // button, or doc link) — show the stage, not the lab prompt.
                self.lab_open = true;
            }
            Message::SelectDataStep(step) => {
                self.data_step = step;
                self.refresh_prepared_list();
            }
            Message::SelectLab(lab) => {
                if self.lab != lab {
                    self.lab = lab;
                    // Apply the lab's defaults (corpus priority is derived on render).
                    let d = crate::labs::Lab::for_id(lab);
                    self.cfg.tokenizer.kind = d.default_tokenizer;
                    self.cfg.preset = d.default_preset;
                    self.cfg.model_subcategory = d.default_subcategory;
                    self.cfg.model.routing = d.default_subcategory.to_routing();
                }
            }
            Message::OpenLab(lab) => {
                self.lab = lab;
                let d = crate::labs::Lab::for_id(lab);
                self.cfg.tokenizer.kind = d.default_tokenizer;
                self.cfg.preset = d.default_preset;
                self.cfg.model_subcategory = d.default_subcategory;
                self.cfg.model.routing = d.default_subcategory.to_routing();
                self.lab_open = true;
            }
            Message::SelectUiComplexity(tier) => {
                self.ui_complexity = tier;
                self.advanced_open = tier == UiComplexity::Expert;
                self.persist_settings();
            }
            Message::TogglePicker(target) => {
                self.open_picker = if self.open_picker == target {
                    None
                } else {
                    target
                };
            }
            Message::ToggleAdvancedOptions => {
                self.advanced_open = !self.advanced_open;
            }
            Message::BackToLauncher => {
                if self.snapshot_mode {
                    return Task::none();
                }
                let task = self.leave_app();
                self.left_for_launcher = true;
                return task;
            }
            Message::DismissBanner => self.banner = None,

            // Runs
            Message::NewRun => {
                if self.training_busy {
                    self.banner = Some((
                        false,
                        "Stop the active training run before creating a new run.".into(),
                    ));
                    return Task::none();
                }
                let id = self.next_run_id;
                self.next_run_id += 1;
                let mut cfg = RunConfig::default();
                cfg.name = format!("model {id:02}");
                cfg.hyper.compute_threads = self.cfg.hyper.compute_threads;
                let taken: std::collections::HashSet<String> = self
                    .runs
                    .iter()
                    .map(|r| r.slug.clone())
                    .collect();
                let slug = Self::model_slug(&cfg.name, &taken);
                self.runs.push(SavedRun {
                    id,
                    slug,
                    config: cfg.clone(),
                    completed_steps: 0,
                    best_loss: None,
                    has_best_ckpt: false,
                    has_latest_ckpt: false,
                    resumable_step: None,
                    updated_secs: storage::now_secs(),
                });
                self.active_run_id = id;
                self.cfg = cfg;
                self.history.clear();
                self.latest_neural = None;
                self.playground_turns.clear();
                let _ = self.rebuild_combined_dataset_and_resize();
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.persist_runs();
                self.surface = Surface::Pipeline;
                self.stage = PipelineStage::Train;
            }
            Message::SelectRun(id) => {
                if self.training_busy {
                    self.banner = Some((false, "Pause or stop training before switching runs.".into()));
                    return Task::none();
                }
                if let Some(found) = self.runs.iter().find(|r| r.id == id).cloned() {
                    self.active_run_id = id;
                    self.cfg = found.config;
                    self.cfg.dataset.ensure_entries();
                    self.history.clear();
                    self.latest_neural = None;
                    self.playground_turns.clear();
                    let _ = self.rebuild_combined_dataset_and_resize();
                    self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                    self.refresh_checkpoint_flags();
                    self.refresh_prepared_list();
                }
            }
            Message::DeleteRun(id) => {
                if self.training_busy && self.active_run_id == id {
                    self.banner = Some((false, "Cannot delete the run that is currently training.".into()));
                    return Task::none();
                }
                if self.runs.len() <= 1 {
                    self.banner = Some((false, "At least one workspace run is kept.".into()));
                    return Task::none();
                }
                if let Some(removed) = self.runs.iter().find(|r| r.id == id) {
                    if let Some(app_root) = storage::app_dir(APP_ID) {
                        let _ = std::fs::remove_dir_all(app_root.join("checkpoints").join(&removed.slug));
                    }
                }
                self.runs.retain(|r| r.id != id);
                if self.active_run_id == id {
                    let first = self.runs[0].clone();
                    self.active_run_id = first.id;
                    self.cfg = first.config;
                    self.sync_text_inputs();
                    self.recompute_plan();
                }
                self.persist_runs();
            }
            Message::EditRunName(name) => {
                let clean = name.trim().chars().take(48).collect::<String>();
                if !clean.is_empty() {
                    if !self.training_busy {
                        let current_slug = self
                            .active_run()
                            .map(|r| r.slug.clone())
                            .unwrap_or_default();
                        let taken: std::collections::HashSet<String> = self
                            .runs
                            .iter()
                            .filter(|r| r.slug != current_slug)
                            .map(|r| r.slug.clone())
                            .collect();
                        let slug = Self::model_slug(&clean, &taken);
                        if let Some(run) =
                            self.runs.iter_mut().find(|r| r.id == self.active_run_id)
                        {
                            let old_slug = run.slug.clone();
                            run.slug = slug.clone();
                            run.config.name = clean.clone();
                            // Keep the checkpoint folder named after the model.
                            let base = storage::app_dir(APP_ID)
                                .map(|d| d.join("checkpoints"))
                                .unwrap_or_else(|| {
                                    std::env::temp_dir()
                                        .join("archx-training")
                                        .join("checkpoints")
                                });
                            if base.join(&old_slug).exists() && old_slug != slug {
                                let _ = std::fs::rename(
                                    &base.join(&old_slug),
                                    &base.join(&slug),
                                );
                            }
                        }
                    }
                    self.cfg.name = clean.clone();
                    self.model_name_input = clean;
                    self.persist_settings();
                }
                self.sync_active_run_record();
            }

            // Stage 01: Multi-Dataset Combiner & Data
            Message::SelectDatasetSource(src) => {
                self.cfg.dataset.source = src;
                if src.is_builtin() {
                    self.cfg.dataset.ensure_entries();
                    for e in &mut self.cfg.dataset.entries {
                        if e.source == src {
                            e.enabled = true;
                            self.cfg.dataset.focused_entry_id = e.id;
                        }
                    }
                    let _ = self.rebuild_combined_dataset_and_resize();
                } else {
                    self.sync_active_run_record();
                }
            }
            Message::ToggleDatasetEntry(entry_id) => {
                self.cfg.dataset.ensure_entries();
                let cur_enabled = self.cfg.dataset.enabled_count();
                if let Some(e) = self
                    .cfg
                    .dataset
                    .entries
                    .iter_mut()
                    .find(|e| e.id == entry_id)
                {
                    if e.enabled && cur_enabled <= 1 {
                        self.banner =
                            Some((false, "Keep at least one dataset enabled in the mix.".into()));
                        return Task::none();
                    }
                    e.enabled = !e.enabled;
                    self.cfg.dataset.focused_entry_id = entry_id;
                }
                if let Err(err) = self.rebuild_combined_dataset_and_resize() {
                    self.banner = Some((false, err));
                }
            }
            Message::FocusDatasetEntry(entry_id) => {
                self.cfg.dataset.focused_entry_id = entry_id;
                self.sync_active_run_record();
            }
            Message::AdjustDatasetEntryWeight(entry_id, delta) => {
                self.cfg.dataset.ensure_entries();
                if let Some(e) = self
                    .cfg
                    .dataset
                    .entries
                    .iter_mut()
                    .find(|e| e.id == entry_id)
                {
                    let next = (i16::from(e.repeat_weight) + i16::from(delta)).clamp(1, 5) as u8;
                    e.repeat_weight = next;
                }
                let _ = self.rebuild_combined_dataset_and_resize();
            }
            Message::RemoveDatasetEntry(entry_id) => {
                if entry_id <= 4 {
                    return Task::none();
                }
                self.cfg.dataset.entries.retain(|e| e.id != entry_id);
                self.remote_entry_cache.remove(&entry_id);
                if self.cfg.dataset.enabled_count() == 0 {
                    if let Some(first) = self.cfg.dataset.entries.first_mut() {
                        first.enabled = true;
                    }
                }
                let _ = self.rebuild_combined_dataset_and_resize();
            }
            Message::AddDatasetSourceToMix => {
                self.cfg.dataset.ensure_entries();
                let next_id = self
                    .cfg
                    .dataset
                    .entries
                    .iter()
                    .map(|e| e.id)
                    .max()
                    .unwrap_or(4)
                    + 1;
                let src = if self.cfg.dataset.source.is_builtin() {
                    DatasetSource::LocalPath
                } else {
                    self.cfg.dataset.source
                };
                let entry = DatasetEntry {
                    id: next_id,
                    enabled: true,
                    source: src,
                    custom_label: String::new(),
                    local_path: self.cfg.dataset.local_path.clone(),
                    hf_repo: self.cfg.dataset.hf_repo.clone(),
                    hf_split: self.cfg.dataset.hf_split.clone(),
                    hf_config: self.cfg.dataset.hf_config.clone(),
                    kaggle_slug: self.cfg.dataset.kaggle_slug.clone(),
                    kaggle_file: self.cfg.dataset.kaggle_file.clone(),
                    custom_url: self.cfg.dataset.custom_url.clone(),
                    repeat_weight: 1,
                };

                if src == DatasetSource::LocalPath {
                    match crate::dataset::load_entry_raw_docs(
                        &entry,
                        &self.cfg.dataset,
                        &self.remote_entry_cache,
                    ) {
                        Ok(docs) if !docs.is_empty() => {
                            let label = entry.display_name();
                            self.cfg.dataset.entries.push(entry);
                            self.cfg.dataset.focused_entry_id = next_id;
                            let _ = self.rebuild_combined_dataset_and_resize();
                            self.banner =
                                Some((true, format!("Added {label} ({} docs) to dataset mix.", docs.len())));
                        }
                        Ok(_) => {
                            self.banner = Some((false, "Local file had 0 matching records.".into()));
                        }
                        Err(err) => {
                            self.banner = Some((false, err));
                        }
                    }
                    return Task::none();
                }

                // Remote HF / Kaggle / URL source: fetch asynchronously and add to mix!
                if let Some(h) = self.dataset_handle.take() {
                    h.abort();
                }
                self.cfg.dataset.entries.push(entry.clone());
                self.cfg.dataset.focused_entry_id = next_id;
                self.dataset_busy = true;
                let ds_cfg = self.cfg.dataset.clone();
                let secret = match src {
                    DatasetSource::HuggingFaceHub | DatasetSource::CustomUrl => {
                        Self::read_vault_slot(self.hf_vault_slot)
                    }
                    DatasetSource::KaggleDataset => Self::read_vault_slot(self.kaggle_vault_slot),
                    _ => None,
                };
                let task = Task::perform(
                    async move { fetch_entry_remote_docs(entry, ds_cfg, secret).await },
                    Message::RemoteEntryFetched,
                );
                let (task, handle) = task.abortable();
                self.dataset_handle = Some(handle);
                return task;
            }
            Message::RemoteEntryFetched(res) => {
                self.dataset_busy = false;
                self.dataset_handle = None;
                match res {
                    Ok((entry_id, label, docs)) => {
                        let count = docs.len();
                        if let Some(e) = self
                            .cfg
                            .dataset
                            .entries
                            .iter_mut()
                            .find(|e| e.id == entry_id)
                        {
                            e.custom_label = label.clone();
                            e.enabled = true;
                        }
                        self.remote_entry_cache.insert(entry_id, docs);
                        let _ = self.rebuild_combined_dataset_and_resize();
                        self.banner = Some((
                            true,
                            format!("Combined {label} ({count} rows) into training mix."),
                        ));
                        self.save_current_prepared();
                    }
                    Err(err) => {
                        self.banner = Some((false, err));
                    }
                }
            }
            Message::EditLocalPath(v) => {
                self.cfg.dataset.local_path = v;
                self.sync_active_run_record();
            }
            Message::EditHfRepo(v) => {
                self.cfg.dataset.hf_repo = v;
                self.sync_active_run_record();
            }
            Message::EditHfConfig(v) => {
                self.cfg.dataset.hf_config = v;
                self.sync_active_run_record();
            }
            Message::EditHfSplit(v) => {
                self.cfg.dataset.hf_split = v;
                self.sync_active_run_record();
            }
            Message::EditKaggleSlug(v) => {
                self.cfg.dataset.kaggle_slug = v;
                self.sync_active_run_record();
            }
            Message::EditKaggleFile(v) => {
                self.cfg.dataset.kaggle_file = v;
                self.sync_active_run_record();
            }
            Message::EditCustomUrl(v) => {
                self.cfg.dataset.custom_url = v;
                self.sync_active_run_record();
            }
            Message::EditTextField(v) => {
                self.cfg.dataset.text_field = v;
                self.sync_active_run_record();
            }
            Message::EditPromptField(v) => {
                self.cfg.dataset.prompt_field = v;
                self.sync_active_run_record();
            }
            Message::EditResponseField(v) => {
                self.cfg.dataset.response_field = v;
                self.sync_active_run_record();
            }
            Message::ToggleDeduplicate => {
                self.cfg.dataset.deduplicate = !self.cfg.dataset.deduplicate;
                self.sync_active_run_record();
            }
            Message::ToggleDataAdvanced => self.data_advanced_open = !self.data_advanced_open,
            Message::AdjustTrainSplit(delta) => {
                let next =
                    (i16::from(self.cfg.dataset.train_pct) + i16::from(delta)).clamp(50, 95) as u8;
                self.cfg.dataset.train_pct = next;
                self.cfg.dataset.val_pct = 100 - next;
                self.sync_active_run_record();
            }
            Message::AdjustShuffleSeed(delta) => {
                let next = (self.cfg.dataset.shuffle_seed as i64 + delta).max(0) as u64;
                self.cfg.dataset.shuffle_seed = next;
                self.shuffle_seed_input = next.to_string();
                self.sync_active_run_record();
            }
            Message::EditShuffleSeed(s) => {
                if let Ok(v) = s.trim().parse::<u64>() {
                    self.cfg.dataset.shuffle_seed = v;
                    self.sync_active_run_record();
                }
                self.shuffle_seed_input = s;
            }
            Message::EditMinChars(s) => {
                if let Ok(v) = s.trim().parse::<usize>() {
                    self.cfg.dataset.min_chars = v.min(4096);
                    self.sync_active_run_record();
                }
                self.min_chars_input = s;
            }
            Message::EditMaxChars(s) => {
                if let Ok(v) = s.trim().parse::<usize>() {
                    self.cfg.dataset.max_chars = v.clamp(16, 1_000_000);
                    self.sync_active_run_record();
                }
                self.max_chars_input = s;
            }
            Message::EditMaxRemoteRows(s) => {
                if let Ok(v) = s.trim().parse::<usize>() {
                    self.cfg.dataset.max_remote_rows = v.clamp(10, 5000);
                    self.sync_active_run_record();
                }
                self.max_rows_input = s;
            }
            Message::PrepareDataset => {
                let ds_cfg = self.cfg.dataset.clone();
                if ds_cfg.source.is_builtin() || ds_cfg.source == DatasetSource::LocalPath {
                    match self.rebuild_combined_dataset_and_resize() {
                        Ok(()) => {
                            if let Some(ds) = &self.dataset {
                                let summary = format!(
                                    "Prepared {} ({} · {} train / {} val docs · {} train tokens).",
                                    ds.source_label,
                                    crate::dataset::format_dataset_bytes(ds.total_bytes),
                                    ds.train_docs.len(),
                                    ds.val_docs.len(),
                                    crate::config::format_count(self.corpus_train_tokens)
                                );
                                self.log_event("dataset", &summary);
                                self.banner = Some((true, summary));
                                self.save_current_prepared();
                            }
                        }
                        Err(err) => {
                            self.log_event("dataset-error", &err);
                            self.banner = Some((false, err));
                        }
                    }
                } else {
                    // Add/fetch remote dataset directly into the combiner mix!
                    return self.update(Message::AddDatasetSourceToMix);
                }
            }
            Message::RemoteDatasetLoaded(res) => {
                self.dataset_busy = false;
                self.dataset_handle = None;
                match res {
                    Ok(ds) => {
                        if let Ok(tk) =
                            LabTokenizer::train_or_load(&self.cfg.tokenizer, &ds.train_docs)
                        {
                            self.cfg.model.vocab_size = tk.vocab_size();
                            self.corpus_train_tokens =
                                tk.count_corpus_tokens(&ds.train_docs, self.cfg.tokenizer.add_bos_eos);
                            self.corpus_val_tokens =
                                tk.count_corpus_tokens(&ds.val_docs, self.cfg.tokenizer.add_bos_eos);
                            self.tokenizer = Some(tk);
                        }
                        let msg = format!(
                            "Fetched {}: {} train / {} val rows.",
                            ds.source_label,
                            ds.train_docs.len(),
                            ds.val_docs.len()
                        );
                        self.log_event("dataset", &msg);
                        self.banner = Some((true, msg));
                        self.dataset = Some(Self::with_bundle_hash(ds));
                        if self.cfg.auto_size_from_ratio && self.corpus_train_tokens > 0 {
                            let r = self.cfg.target_tokens_per_param;
                            self.cfg
                                .fit_architecture_to_dataset_tokens(self.corpus_train_tokens, r);
                        }
                        self.sync_text_inputs();
                        self.sync_active_run_record();
                        self.refresh_data_token_preview();
                        self.save_current_prepared();
                    }
                    Err(err) => {
                        self.log_event("dataset-error", &err);
                        self.banner = Some((false, err));
                    }
                }
            }

            // Stage 02: Tokenizer & 4-Way Arena
            Message::SelectTokenizerKind(kind) => {
                self.cfg.tokenizer.kind = kind;
                if kind == TokenizerKind::ByteLevelBpe && self.cfg.tokenizer.vocab_size < 320 {
                    self.cfg.tokenizer.vocab_size = 512;
                    self.vocab_input = "512".into();
                }
                self.sync_active_run_record();
            }
            Message::SelectPreTokenize(m) => {
                self.cfg.tokenizer.pre_tokenize = m;
                self.sync_active_run_record();
            }
            Message::SelectDigitPolicy(dp) => {
                self.cfg.tokenizer.digit_policy = dp;
                self.sync_active_run_record();
            }
            Message::SelectUnicodeNorm(un) => {
                self.cfg.tokenizer.normalization = un;
                self.cfg.tokenizer.lowercase = un == UnicodeNorm::Lowercase;
                self.sync_active_run_record();
            }
            Message::ToggleByteFallback => {
                self.cfg.tokenizer.byte_fallback = !self.cfg.tokenizer.byte_fallback;
                self.sync_active_run_record();
            }
            Message::SelectVocabPadMultiple(mult) => {
                self.cfg.tokenizer.pad_to_multiple = mult;
                self.sync_active_run_record();
            }
            Message::AdjustSubwordDropout(delta) => {
                self.cfg.tokenizer.subword_dropout =
                    (self.cfg.tokenizer.subword_dropout + delta).clamp(0.0, 0.25);
                self.sync_active_run_record();
            }
            Message::EditCustomSpecials(s) => {
                self.cfg.tokenizer.custom_special_tokens = s.chars().take(180).collect();
                self.sync_active_run_record();
            }
            Message::EditPretrainedTokenizerPath(v) => {
                self.cfg.tokenizer.pretrained_path = v;
                self.sync_active_run_record();
            }
            Message::AdjustVocabSize(delta) => {
                let next =
                    (self.cfg.tokenizer.vocab_size as isize + delta).clamp(48, 32_768) as usize;
                self.cfg.tokenizer.vocab_size = next;
                self.vocab_input = next.to_string();
                self.sync_active_run_record();
            }
            Message::EditVocabSize(s) => {
                if let Ok(v) = s.trim().parse::<usize>() {
                    self.cfg.tokenizer.vocab_size = v.clamp(32, 65_536);
                    self.sync_active_run_record();
                }
                self.vocab_input = s;
            }
            Message::ToggleSequencePacking => {
                self.cfg.tokenizer.sequence_packing = !self.cfg.tokenizer.sequence_packing;
                self.sync_active_run_record();
            }
            Message::ToggleBosEos => {
                self.cfg.tokenizer.add_bos_eos = !self.cfg.tokenizer.add_bos_eos;
                self.sync_active_run_record();
            }
            Message::ToggleLowercase => {
                self.cfg.tokenizer.lowercase = !self.cfg.tokenizer.lowercase;
                if self.cfg.tokenizer.lowercase {
                    self.cfg.tokenizer.normalization = UnicodeNorm::Lowercase;
                } else if self.cfg.tokenizer.normalization == UnicodeNorm::Lowercase {
                    self.cfg.tokenizer.normalization = UnicodeNorm::None;
                }
                self.sync_active_run_record();
            }
            Message::ToggleTokenizerAdvanced => {
                self.tokenizer_advanced_open = !self.tokenizer_advanced_open;
            }
            Message::AdjustMinFreq(delta) => {
                let next =
                    (self.cfg.tokenizer.min_frequency as isize + delta).clamp(1, 50) as usize;
                self.cfg.tokenizer.min_frequency = next;
                self.sync_active_run_record();
            }
            Message::BuildTokenizer => {
                if self.dataset.is_none() {
                    if let Ok(ds) = load_local_or_builtin(&self.cfg.dataset) {
                        self.dataset = Some(Self::with_bundle_hash(ds));
                    }
                }
                let docs = self
                    .dataset
                    .as_ref()
                    .map(|d| d.train_docs.as_slice())
                    .unwrap_or(&[]);
                if docs.is_empty() && self.cfg.tokenizer.kind != TokenizerKind::PretrainedFile {
                    self.banner = Some((
                        false,
                        "Prepare a dataset in Stage 01 before training a tokenizer.".into(),
                    ));
                    return Task::none();
                }
                match LabTokenizer::train_or_load(&self.cfg.tokenizer, docs) {
                    Ok(tk) => {
                        self.cfg.model.vocab_size = tk.vocab_size();
                        if let Some(ds) = &self.dataset {
                            self.corpus_train_tokens =
                                tk.count_corpus_tokens(&ds.train_docs, self.cfg.tokenizer.add_bos_eos);
                            self.corpus_val_tokens =
                                tk.count_corpus_tokens(&ds.val_docs, self.cfg.tokenizer.add_bos_eos);
                        }
                        self.tokenizer_preview = tk.preview_text(&self.tokenizer_sample);
                        let summary = format!(
                            "Tokenizer ready: {} · {} train tokens.",
                            tk.summary(),
                            crate::config::format_count(self.corpus_train_tokens)
                        );
                        self.tokenizer = Some(tk);
                        if self.cfg.auto_size_from_ratio && self.corpus_train_tokens > 0 {
                            let r = self.cfg.target_tokens_per_param;
                            self.cfg
                                .fit_architecture_to_dataset_tokens(self.corpus_train_tokens, r);
                        }
                        self.log_event("tokenizer", &summary);
                        self.banner = Some((true, summary));
                        self.sync_text_inputs();
                        self.sync_active_run_record();
                        self.refresh_data_token_preview();
                    }
                    Err(err) => {
                        self.log_event("tokenizer-error", &err);
                        self.banner = Some((false, err));
                    }
                }
            }
            Message::RunTokenizerArena => {
                if self.dataset.is_none() {
                    if let Ok(ds) = load_local_or_builtin(&self.cfg.dataset) {
                        self.dataset = Some(Self::with_bundle_hash(ds));
                    }
                }
                let docs = self
                    .dataset
                    .as_ref()
                    .map(|d| d.train_docs.as_slice())
                    .unwrap_or(&[]);
                if docs.is_empty() {
                    self.banner = Some((
                        false,
                        "Prepare a dataset first to benchmark all 4 scratch tokenizers.".into(),
                    ));
                    return Task::none();
                }
                self.tokenizer_arena = run_tokenizer_arena(
                    &self.cfg.tokenizer,
                    docs,
                    &self.tokenizer_sample,
                    self.cfg.model.seq_len,
                );
                let msg = format!(
                    "Compared all 4 scratch tokenizers ({} rules, {} digits) on active corpus.",
                    self.cfg.tokenizer.pre_tokenize.label(),
                    self.cfg.tokenizer.digit_policy.label()
                );
                self.log_event("tokenizer-arena", &msg);
                self.banner = Some((true, msg));
            }
            Message::EditTokenizerSample(s) => {
                self.tokenizer_sample = s;
                if let Some(tk) = &self.tokenizer {
                    self.tokenizer_preview = tk.preview_text(&self.tokenizer_sample);
                }
            }
            Message::TokenPreviewModeChanged(mode) => {
                self.token_preview_mode = mode;
                self.refresh_data_token_preview();
            }
            Message::NextDataPreviewDoc => {
                let Some(ds) = self.dataset.as_ref() else {
                    return Task::none();
                };
                let len = ds.train_docs.len();
                if len == 0 {
                    return Task::none();
                }
                let cur = self
                    .data_token_preview
                    .as_ref()
                    .map(|p| p.doc_index)
                    .unwrap_or(0)
                    .min(len - 1);
                let next = if cur + 1 < len { cur + 1 } else { 0 };
                self.data_token_preview =
                    Some(DataTokenPreview { doc_index: next, ..DataTokenPreview::default() });
                self.refresh_data_token_preview();
            }
            Message::UsePreparedDataset(sha) => {
                let Some(ds) = self
                    .prepared_datasets
                    .iter()
                    .find(|d| d.bundle_sha256 == sha)
                    .cloned()
                else {
                    return Task::none();
                };
                if let Some(tk) = &self.tokenizer {
                    self.corpus_train_tokens =
                        tk.count_corpus_tokens(&ds.train_docs, self.cfg.tokenizer.add_bos_eos);
                    self.corpus_val_tokens =
                        tk.count_corpus_tokens(&ds.val_docs, self.cfg.tokenizer.add_bos_eos);
                }
                let kept = ds.total_kept();
                let short: String = sha.chars().take(12).collect();
                self.dataset = Some(ds);
                self.banner = Some((true, format!("Loaded saved bundle {short} ({kept} docs).")));
                self.refresh_data_token_preview();
            }
            Message::DeletePreparedDataset(sha) => {
                let slug = self.prepared_slug();
                match delete_prepared_dataset(&slug, &sha) {
                    Ok(()) => {
                        self.prepared_datasets.retain(|d| d.bundle_sha256 != sha);
                        self.banner = Some((true, "Saved bundle deleted.".to_owned()));
                    }
                    Err(e) => self.banner = Some((false, e)),
                }
            }

            // Stage 03: Architecture (Model Category -> Subcategory + Active Ratio Sizing)
            Message::SelectModelCategory(cat) => {
                if cat.is_enabled() {
                    self.cfg.model_category = cat;
                    self.sync_active_run_record();
                } else {
                    self.banner = Some((
                        false,
                        format!(
                            "{} is disabled in this release — Transformer is enabled right now.",
                            cat.label()
                        ),
                    ));
                }
            }
            Message::SelectModelSubcategory(sub) => {
                if sub.is_enabled() {
                    self.cfg.model_subcategory = sub;
                    self.cfg.model.routing = sub.to_routing();
                    if self.cfg.auto_size_from_ratio {
                        let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                        let r = self.cfg.target_tokens_per_param;
                        self.cfg.fit_architecture_to_dataset_tokens(corpus_tok, r);
                    }
                    self.sync_text_inputs();
                    self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                    self.sync_active_run_record();
                } else {
                    self.banner = Some((
                        false,
                        format!(
                            "{} arrives in an upcoming Transformer release — Dense Decoder and Sparse MoE Decoder are enabled now.",
                            sub.label()
                        ),
                    ));
                }
            }
            Message::ToggleAutoSizeFromRatio => {
                self.cfg.auto_size_from_ratio = !self.cfg.auto_size_from_ratio;
                if self.cfg.auto_size_from_ratio {
                    let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                    let r = self.cfg.target_tokens_per_param;
                    self.cfg.fit_architecture_to_dataset_tokens(corpus_tok, r);
                }
                self.sync_text_inputs();
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.sync_active_run_record();
            }
            Message::ApplyEpochSteps(epochs) => {
                let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                let steps = self.cfg.steps_for_epochs(corpus_tok, epochs);
                self.cfg.hyper.total_steps = steps;
                self.cfg.hyper.warmup_steps = (steps / 10).clamp(5, 250);
                self.steps_input = steps.to_string();
                self.sync_active_run_record();
            }
            Message::SelectModality(m) => {
                if m.is_live_in_slice() {
                    self.cfg.modality = m;
                    self.sync_active_run_record();
                } else {
                    self.banner = Some((
                        false,
                        format!(
                            "{} arrives in upcoming engines (see Roadmap.md). Engine #1 focuses on Text · Transformer.",
                            m.label()
                        ),
                    ));
                }
            }
            Message::SelectMechanism(mech) => {
                if mech.is_live_in_slice() {
                    self.cfg.mechanism = mech;
                    self.sync_active_run_record();
                } else {
                    self.banner = Some((
                        false,
                        format!(
                            "{} arrives in upcoming engines (see Roadmap.md). Engine #1 focuses on Autoregressive Transformer.",
                            mech.label()
                        ),
                    ));
                }
            }
            Message::SelectBackbone(bb) => {
                if bb.is_live_in_slice() {
                    self.cfg.backbone = bb;
                    self.sync_active_run_record();
                } else {
                    self.banner = Some((
                        false,
                        format!(
                            "{} arrives in upcoming engines (see Roadmap.md). Engine #1 is the Transformer Engine (Dense & MoE).",
                            bb.label()
                        ),
                    ));
                }
            }
            Message::SelectRouting(r) => {
                self.cfg.model.routing = r;
                self.cfg.model_subcategory = ModelSubcategory::from_routing(r);
                if self.cfg.auto_size_from_ratio {
                    let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                    let ratio = self.cfg.target_tokens_per_param;
                    self.cfg
                        .fit_architecture_to_dataset_tokens(corpus_tok, ratio);
                }
                self.sync_active_run_record();
            }
            Message::SelectPreset(preset) => {
                self.cfg.auto_size_from_ratio = false;
                self.cfg.preset = preset;
                if preset != Preset::Custom {
                    let keep_vocab = self.cfg.model.vocab_size;
                    let keep_routing = self.cfg.model.routing;
                    let keep_moe = self.cfg.model.moe.clone();
                    let keep_algo = self.cfg.model.prng_algorithm;
                    let mut next_model =
                        crate::config::TransformerConfig::from_preset(preset, keep_routing);
                    next_model.vocab_size = keep_vocab;
                    next_model.moe = keep_moe;
                    next_model.prng_algorithm = keep_algo;
                    self.cfg.model = next_model;
                    self.sync_text_inputs();
                }
                self.sync_active_run_record();
            }
            Message::AdjustLayers(delta) => {
                self.cfg.auto_size_from_ratio = false;
                self.cfg.preset = Preset::Custom;
                self.cfg.model.n_layers =
                    (self.cfg.model.n_layers as isize + delta).clamp(1, 32) as usize;
                if self.inspected_layer >= self.cfg.model.n_layers {
                    self.inspected_layer = self.cfg.model.n_layers - 1;
                }
                self.sync_active_run_record();
            }
            Message::AdjustDModel(delta) => {
                self.cfg.auto_size_from_ratio = false;
                self.cfg.preset = Preset::Custom;
                let step = (self.cfg.model.n_heads * 2).max(8) as isize;
                self.cfg.model.d_model =
                    (self.cfg.model.d_model as isize + delta * step).clamp(32, 2048) as usize;
                self.cfg.model = self.cfg.model.sanitized();
                self.sync_active_run_record();
            }
            Message::AdjustHeads(delta) => {
                self.cfg.auto_size_from_ratio = false;
                self.cfg.preset = Preset::Custom;
                self.cfg.model.n_heads =
                    (self.cfg.model.n_heads as isize + delta).clamp(1, 32) as usize;
                self.cfg.model = self.cfg.model.sanitized();
                self.sync_active_run_record();
            }
            Message::AdjustKvHeads(delta) => {
                self.cfg.auto_size_from_ratio = false;
                self.cfg.preset = Preset::Custom;
                let cur = self.cfg.model.n_kv_heads as isize;
                let mut cand = (cur + delta).clamp(1, self.cfg.model.n_heads as isize) as usize;
                while self.cfg.model.n_heads % cand != 0 && cand > 1 && cand < self.cfg.model.n_heads
                {
                    if delta >= 0 {
                        cand += 1;
                    } else {
                        cand -= 1;
                    }
                }
                self.cfg.model.n_kv_heads = cand.clamp(1, self.cfg.model.n_heads);
                self.sync_active_run_record();
            }
            Message::AdjustDff(delta) => {
                self.cfg.auto_size_from_ratio = false;
                self.cfg.preset = Preset::Custom;
                self.cfg.model.d_ff =
                    (self.cfg.model.d_ff as isize + delta).clamp(64, 8192) as usize;
                self.sync_active_run_record();
            }
            Message::AdjustSeqLen(delta) => {
                self.cfg.preset = Preset::Custom;
                self.cfg.model.seq_len =
                    (self.cfg.model.seq_len as isize + delta).clamp(16, 2048) as usize;
                self.sync_active_run_record();
            }
            Message::AdjustExperts(delta) => {
                self.cfg.model.moe.n_experts =
                    (self.cfg.model.moe.n_experts as isize + delta).clamp(2, 16) as usize;
                self.cfg.model.moe.top_k = self.cfg.model.moe.top_k.min(self.cfg.model.moe.n_experts);
                self.sync_active_run_record();
            }
            Message::AdjustTopK(delta) => {
                self.cfg.model.moe.top_k = (self.cfg.model.moe.top_k as isize + delta)
                    .clamp(1, self.cfg.model.moe.n_experts as isize)
                    as usize;
                self.sync_active_run_record();
            }
            Message::AdjustSharedExperts(delta) => {
                self.cfg.model.moe.n_shared_experts =
                    (self.cfg.model.moe.n_shared_experts as isize + delta).clamp(0, 4) as usize;
                self.sync_active_run_record();
            }
            Message::EditMasterSeed(s) => {
                if let Ok(v) = s.trim().parse::<u64>() {
                    self.cfg.hyper.master_seed = v;
                    self.cfg.seeds.master_seed = v;
                    self.cfg.seeds.sync_from_master();
                    self.cfg.model.init_seed = self.cfg.seeds.effective_weight_seed();
                    self.weight_seed_input = self.cfg.seeds.effective_weight_seed().to_string();
                    self.data_seed_input = self.cfg.seeds.effective_data_seed().to_string();
                    self.stochastic_seed_input =
                        self.cfg.seeds.effective_stochastic_seed().to_string();
                    self.sync_active_run_record();
                }
                self.seed_input = s;
            }
            Message::RandomizeSeed => {
                let next = roll_os_entropy_seed();
                self.cfg.hyper.master_seed = next;
                self.cfg.seeds.master_seed = next;
                self.cfg.seeds.sync_from_master();
                self.cfg.model.init_seed = self.cfg.seeds.effective_weight_seed();
                self.sync_text_inputs();
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.sync_active_run_record();
            }
            Message::SelectOptimizer(opt) => {
                self.cfg.hyper.optimizer = opt;
                self.sync_active_run_record();
            }
            Message::SelectLrSchedule(sched) => {
                self.cfg.hyper.lr_schedule = sched;
                self.sync_active_run_record();
            }
            Message::EditLearningRate(s) => {
                if let Ok(v) = s.trim().parse::<f64>() {
                    if v > 0.0 && v <= 1.0 {
                        self.cfg.hyper.lr = v;
                        self.sync_active_run_record();
                    }
                }
                self.lr_input = s;
            }
            Message::AdjustBatchSize(delta) => {
                self.cfg.hyper.batch_size =
                    (self.cfg.hyper.batch_size as isize + delta).clamp(1, 64) as usize;
                self.sync_active_run_record();
            }
            Message::AdjustGradAccum(delta) => {
                self.cfg.hyper.grad_accum_steps =
                    (self.cfg.hyper.grad_accum_steps as isize + delta).clamp(1, 32) as usize;
                self.sync_active_run_record();
            }
            Message::AdjustTotalSteps(delta) => {
                let next = (self.cfg.hyper.total_steps as isize + delta).clamp(10, 50_000) as usize;
                self.cfg.hyper.total_steps = next;
                self.steps_input = next.to_string();
                self.sync_active_run_record();
            }
            Message::EditTotalSteps(s) => {
                if let Ok(v) = s.trim().parse::<usize>() {
                    self.cfg.hyper.total_steps = v.clamp(5, 100_000);
                    self.sync_active_run_record();
                }
                self.steps_input = s;
            }
            Message::ToggleExpertAttnDrawer => self.expert_attn_open = !self.expert_attn_open,
            Message::ToggleExpertInitDrawer => self.expert_init_open = !self.expert_init_open,
            Message::ToggleExpertStabilityDrawer => {
                self.expert_stability_open = !self.expert_stability_open;
            }
            Message::SelectNorm(n) => {
                self.cfg.model.norm = n;
                self.sync_active_run_record();
            }
            Message::SelectNormPlacement(np) => {
                self.cfg.model.norm_placement = np;
                self.sync_active_run_record();
            }
            Message::SelectActivation(act) => {
                self.cfg.model.activation = act;
                self.sync_active_run_record();
            }
            Message::SelectPosEncoding(pe) => {
                self.cfg.model.pos_encoding = pe;
                self.sync_active_run_record();
            }
            Message::SelectRopeScaling(rs) => {
                self.cfg.model.rope_scaling = rs;
                self.sync_active_run_record();
            }
            Message::SelectEmbedScale(es) => {
                self.cfg.model.embed_scale = es;
                self.sync_active_run_record();
            }
            Message::SelectResidualScaleMode(rsm) => {
                self.cfg.model.residual_scale = rsm != ResidualScaleMode::Standard;
                self.cfg.model.residual_scale_mode = rsm;
                self.sync_active_run_record();
            }
            Message::EditRopeTheta(s) => {
                if let Ok(v) = s.trim().parse::<f32>() {
                    if (100.0..=5_000_000.0).contains(&v) {
                        self.cfg.model.rope_theta = v;
                        self.sync_active_run_record();
                    }
                }
                self.rope_theta_input = s;
            }
            Message::ToggleQkNorm => {
                self.cfg.model.qk_norm = !self.cfg.model.qk_norm;
                self.sync_active_run_record();
            }
            Message::ToggleTieEmbeddings => {
                self.cfg.model.tie_embeddings = !self.cfg.model.tie_embeddings;
                self.sync_active_run_record();
            }
            Message::ToggleUseBias => {
                self.cfg.model.use_bias = !self.cfg.model.use_bias;
                self.sync_active_run_record();
            }
            Message::AdjustSlidingWindow(delta) => {
                let next = (self.cfg.model.sliding_window as isize + delta).clamp(0, 2048) as usize;
                self.cfg.model.sliding_window = next;
                self.sync_active_run_record();
            }
            Message::AdjustAttnSoftcap(delta) => {
                let next = (self.cfg.model.attn_logit_softcap + delta).clamp(0.0, 100.0);
                self.cfg.model.attn_logit_softcap = if next < 2.0 { 0.0 } else { next };
                self.sync_active_run_record();
            }
            Message::AdjustFinalSoftcap(delta) => {
                let next = (self.cfg.model.final_logit_softcap + delta).clamp(0.0, 100.0);
                self.cfg.model.final_logit_softcap = if next < 2.0 { 0.0 } else { next };
                self.sync_active_run_record();
            }
            Message::SelectInitDist(d) => {
                self.cfg.model.init_dist = d;
                self.sync_active_run_record();
            }
            Message::EditInitStd(s) => {
                if let Ok(v) = s.trim().parse::<f32>() {
                    if (0.001..=0.25).contains(&v) {
                        self.cfg.model.init_std = v;
                        self.sync_active_run_record();
                    }
                }
                self.init_std_input = s;
            }
            Message::AdjustTruncSigma(delta) => {
                self.cfg.model.truncated_sigma =
                    (self.cfg.model.truncated_sigma + delta).clamp(1.0, 4.5);
                self.sync_active_run_record();
            }
            Message::ToggleResidualScale => {
                self.cfg.model.residual_scale = !self.cfg.model.residual_scale;
                self.sync_active_run_record();
            }
            Message::EditAuxLossWeight(s) => {
                if let Ok(v) = s.trim().parse::<f32>() {
                    if (0.0..=1.0).contains(&v) {
                        self.cfg.model.moe.aux_loss_weight = v;
                        self.sync_active_run_record();
                    }
                }
                self.aux_loss_input = s;
            }
            Message::EditZLossWeight(s) => {
                if let Ok(v) = s.trim().parse::<f32>() {
                    if (0.0..=0.5).contains(&v) {
                        self.cfg.model.moe.z_loss_weight = v;
                        self.sync_active_run_record();
                    }
                }
                self.z_loss_input = s;
            }
            Message::EditRouterJitter(s) => {
                if let Ok(v) = s.trim().parse::<f32>() {
                    if (0.0..=0.25).contains(&v) {
                        self.cfg.model.moe.router_jitter = v;
                        self.sync_active_run_record();
                    }
                }
                self.jitter_input = s;
            }
            Message::EditGradClip(s) => {
                if let Ok(v) = s.trim().parse::<f32>() {
                    if (0.0..=50.0).contains(&v) {
                        self.cfg.hyper.grad_clip_norm = v;
                        self.sync_active_run_record();
                    }
                }
                self.grad_clip_input = s;
            }
            Message::EditWeightDecay(s) => {
                if let Ok(v) = s.trim().parse::<f64>() {
                    if (0.0..=1.0).contains(&v) {
                        self.cfg.hyper.weight_decay = v;
                        self.sync_active_run_record();
                    }
                }
                self.weight_decay_input = s;
            }
            Message::EditLabelSmoothing(s) => {
                if let Ok(v) = s.trim().parse::<f32>() {
                    if (0.0..=0.25).contains(&v) {
                        self.cfg.hyper.label_smoothing = v;
                        self.sync_active_run_record();
                    }
                }
                self.label_smooth_input = s;
            }
            Message::ToggleNanRollback => {
                self.cfg.hyper.nan_rollback = !self.cfg.hyper.nan_rollback;
                self.sync_active_run_record();
            }
            Message::AdjustWarmupSteps(delta) => {
                self.cfg.hyper.warmup_steps =
                    (self.cfg.hyper.warmup_steps as isize + delta).clamp(0, 10_000) as usize;
                self.sync_active_run_record();
            }
            Message::AdjustEvalEvery(delta) => {
                self.cfg.hyper.eval_every =
                    (self.cfg.hyper.eval_every as isize + delta).clamp(5, 1000) as usize;
                self.sync_active_run_record();
            }
            Message::AdjustCheckpointEvery(delta) => {
                self.cfg.hyper.checkpoint_every =
                    (self.cfg.hyper.checkpoint_every as isize + delta).clamp(5, 2000) as usize;
                self.sync_active_run_record();
            }
            Message::ApplyTokensPerParamRatio(target) => {
                let clamped = target.clamp(1.0, 200.0);
                self.cfg.auto_size_from_ratio = true;
                let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                self.cfg
                    .fit_architecture_to_dataset_tokens(corpus_tok, clamped);
                self.sync_text_inputs();
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.sync_active_run_record();
                let sz = self.cfg.predict_sizes();
                self.banner = Some((
                    true,
                    format!(
                        "Resized model for {:.0}× ratio on {} dataset tokens -> {} params ({}) · {}L × {}d. Steps stay user-controlled ({}).",
                        clamped,
                        crate::config::format_count(corpus_tok),
                        crate::config::format_count(sz.total_params),
                        crate::config::format_size_mb(sz.fp32_safetensors_mb),
                        self.cfg.model.n_layers,
                        self.cfg.model.d_model,
                        self.cfg.hyper.total_steps
                    ),
                ));
            }
            Message::AdjustTokensPerParamRatio(delta) => {
                let next = (self.cfg.target_tokens_per_param + delta).clamp(1.0, 200.0);
                self.cfg.auto_size_from_ratio = true;
                let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                self.cfg.fit_architecture_to_dataset_tokens(corpus_tok, next);
                self.sync_text_inputs();
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.sync_active_run_record();
            }
            Message::EditTokensPerParamRatio(s) => {
                if let Ok(v) = s.trim().parse::<f64>() {
                    if (0.5..=200.0).contains(&v) {
                        self.cfg.auto_size_from_ratio = true;
                        let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                        self.cfg.fit_architecture_to_dataset_tokens(corpus_tok, v);
                        self.genesis_report =
                            build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                        self.sync_active_run_record();
                    }
                }
                self.target_ratio_input = s;
            }
            Message::AutoSizeModelToDataset => {
                let corpus_tok = self.estimated_corpus_tokens().unwrap_or(20_000);
                self.cfg.auto_size_from_ratio = true;
                let r = self.cfg.target_tokens_per_param;
                self.cfg.fit_architecture_to_dataset_tokens(corpus_tok, r);
                self.sync_text_inputs();
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.sync_active_run_record();
                let sz = self.cfg.predict_sizes();
                self.banner = Some((
                    true,
                    format!(
                        "Sized model to combined dataset ({} tokens at {:.0}× ratio): {} params ({}) · {}L × {}d.",
                        crate::config::format_count(corpus_tok),
                        r,
                        crate::config::format_count(sz.total_params),
                        crate::config::format_size_mb(sz.fp32_safetensors_mb),
                        self.cfg.model.n_layers,
                        self.cfg.model.d_model
                    ),
                ));
            }

            // Stage 04: Hardware, Real-GPU Guard & 3 Workload Setups
            Message::RescanHardware => {
                self.live_hardware = HardwareProfile::probe();
                self.hw_preset = ReferenceHardwarePreset::MyDetectedPc;
                self.hardware = self.live_hardware.clone();
                if !self.hardware.has_real_gpu()
                    && self.cfg.hardware_exec.target == ComputeTarget::Gpu
                {
                    self.cfg.hardware_exec.target = ComputeTarget::Cpu;
                }
                let wm = self.cfg.hardware_exec.workload_mode;
                if wm != WorkloadMode::Custom {
                    apply_workload_mode(
                        &self.live_hardware,
                        &mut self.cfg,
                        self.compute_benchmark.as_ref(),
                        wm,
                    );
                }
                self.recompute_plan();
                let hw_gpus = self.hardware.hardware_gpus().len();
                let gpu_summary = if hw_gpus > 0 {
                    format!("{hw_gpus} hardware GPU(s)")
                } else {
                    "CPU-only host".to_owned()
                };
                let msg = format!(
                    "Detected {} ({} cores, {}), {:.1} GB RAM · {gpu_summary}.",
                    self.hardware.cpu.brand,
                    self.hardware.cpu.logical_cores,
                    self.hardware.cpu.simd_tier(),
                    self.hardware.memory.total_ram_mb as f64 / 1024.0
                );
                self.log_event("hardware", &msg);
                self.banner = Some((true, msg));
            }
            Message::SelectWorkloadMode(mode) => {
                apply_workload_mode(
                    &self.live_hardware,
                    &mut self.cfg,
                    self.compute_benchmark.as_ref(),
                    mode,
                );
                if let Some(ctrl) = &self.train_control {
                    ctrl.set_workload_pacing(mode);
                }
                self.sync_active_run_record();
            }
            Message::SelectResourceProfile(profile) => {
                let cores = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4);
                let threads = profile.threads_for(cores);
                self.cfg.hardware_exec.resource_profile = Some(profile);
                self.cfg.hyper.compute_threads = threads;
                self.persist_settings();
                self.sync_active_run_record();
                self.banner = Some((
                    true,
                    format!(
                        "CPU resources: {} \u{2014} {} thread(s) for tokenizing, benchmarking and training.",
                        profile.label(),
                        threads
                    ),
                ));
            }
            Message::SelectCheckpointPolicy(policy) => {
                self.cfg.checkpoint_policy = policy;
                if let Some(run) = self.runs.iter_mut().find(|r| r.id == self.active_run_id) {
                    run.config.checkpoint_policy = policy;
                }
                self.persist_settings();
                self.sync_active_run_record();
            }
            Message::SelectEstimateScale(scale) => {
                self.estimate_scale = scale.clamp(0.5, 4.0);
            }
            Message::SelectEstimateTokens(tokens) => {
                self.estimate_tokens = tokens.clamp(1_000_000, 10_000_000_000);
            }
            Message::SelectNeuralView(view) => {
                self.neural_view = view;
            }
            Message::TogglePlaygroundModels => {
                self.playground_models_open = !self.playground_models_open;
            }
            Message::OpenRunFolder(id) => {
                let dir = self
                    .runs
                    .iter()
                    .find(|r| r.id == id)
                    .map(|r| {
                        storage::app_dir(APP_ID)
                            .unwrap_or_else(|| {
                                std::env::temp_dir().join("archx-training")
                            })
                            .join("checkpoints")
                            .join(&r.slug)
                    });
                match dir {
                    Some(d) if d.exists() => {
                        let opened = {
                            #[cfg(target_os = "windows")]
                            {
                                std::process::Command::new("cmd")
                                    .args(["/c", "start", "", d.to_str().unwrap_or_default()])
                                    .spawn()
                                    .is_ok()
                            }
                            #[cfg(target_os = "macos")]
                            {
                                std::process::Command::new("open")
                                    .arg(&d)
                                    .spawn()
                                    .is_ok()
                            }
                            #[cfg(target_os = "linux")]
                            {
                                std::process::Command::new("xdg-open")
                                    .arg(&d)
                                    .spawn()
                                    .is_ok()
                            }
                            #[cfg(not(any(
                                target_os = "windows",
                                target_os = "macos",
                                target_os = "linux"
                            )))]
                            false
                        };
                        if opened {
                            self.banner =
                                Some((true, format!("Opened {}", d.display())));
                        } else {
                            self.banner = Some((
                                false,
                                format!(
                                    "Could not launch the file manager; folder is {}",
                                    d.display()
                                ),
                            ));
                        }
                    }
                    _ => {
                        self.banner = Some((
                            false,
                            "No checkpoint folder exists for that model yet."
                                .to_owned(),
                        ));
                    }
                }
            }
            Message::SelectSeqLen(len) => {
                let len = len.clamp(32, 4096);
                self.cfg.model.seq_len = len;
                if let Some(run) = self.runs.iter_mut().find(|r| r.id == self.active_run_id) {
                    run.config.model.seq_len = len;
                }
                self.persist_settings();
                self.sync_active_run_record();
            }
            Message::SelectReferenceHardwarePreset(_preset) => {
                // Real hardware only — never simulate fake GPUs in user UI.
                self.hw_preset = ReferenceHardwarePreset::MyDetectedPc;
                self.hardware = self.live_hardware.clone();
                self.recompute_plan();
            }
            Message::SelectComputeTarget(target) => {
                if target == ComputeTarget::Gpu && !self.live_hardware.has_real_gpu() {
                    self.cfg.hardware_exec.target = ComputeTarget::Cpu;
                } else {
                    self.cfg.hardware_exec.target = target;
                    self.cfg.hardware_exec.workload_mode = WorkloadMode::Custom;
                }
                self.sync_active_run_record();
            }
            Message::SelectPreferredGpu(idx) => {
                self.cfg.hardware_exec.preferred_gpu_index = idx;
                self.cfg.hardware_exec.target = ComputeTarget::Gpu;
                self.sync_active_run_record();
            }
            Message::SelectPrecisionMode(pm) => {
                self.cfg.hardware_exec.precision = pm;
                self.sync_active_run_record();
            }
            Message::ToggleActivationCheckpointing => {
                self.cfg.hardware_exec.activation_checkpointing =
                    !self.cfg.hardware_exec.activation_checkpointing;
                self.sync_active_run_record();
            }
            Message::ToggleHardwareVocabPad => {
                self.cfg.hardware_exec.pad_vocab_for_hardware =
                    !self.cfg.hardware_exec.pad_vocab_for_hardware;
                self.sync_active_run_record();
            }
            Message::ApplyHardwareOptimizationPlan => {
                let s = self.optimization_plan.summary.clone();
                self.cfg.hyper.compute_threads = s.recommended_threads;
                self.cfg.hyper.batch_size = s.recommended_batch_size;
                self.cfg.hyper.grad_accum_steps = s.recommended_grad_accum;
                self.cfg.hardware_exec.precision = s.recommended_precision;
                self.cfg.hardware_exec.activation_checkpointing =
                    s.recommended_activation_checkpointing;
                self.cfg.hardware_exec.fused_ce_chunk_tokens = s.recommended_fused_ce_chunk;
                self.cfg.tokenizer.pad_to_multiple = if s.resolved_target == ComputeTarget::Gpu {
                    128
                } else {
                    64
                };
                self.cfg.tokenizer.vocab_size = s.recommended_vocab_size;
                self.vocab_input = s.recommended_vocab_size.to_string();
                self.sync_active_run_record();
                let msg = format!(
                    "Applied custom plan: {} · micro-batch={} × accum={} ({} tok/step), threads={}, vocab={}.",
                    s.resolved_device_label,
                    s.recommended_batch_size,
                    s.recommended_grad_accum,
                    s.effective_tokens_per_step,
                    s.recommended_threads,
                    s.recommended_vocab_size
                );
                self.log_event("opt-plan", &msg);
                self.banner = Some((true, msg));
            }
            Message::ExportOptimizationScript => {
                let run_dir = self.active_run_dir();
                let _ = std::fs::create_dir_all(&run_dir);
                let out_path = run_dir.join("optimization_plan.toml");
                match std::fs::write(&out_path, &self.optimization_plan.custom_script_toml) {
                    Ok(()) => {
                        let msg = format!(
                            "Exported custom hardware optimization script -> {}",
                            out_path.display()
                        );
                        self.log_event("export-plan", &msg);
                        self.banner = Some((true, msg));
                    }
                    Err(e) => {
                        self.banner = Some((false, format!("Could not write plan file: {e}")));
                    }
                }
            }
            Message::RunComputeBenchmark => {
                let rep = run_live_compute_benchmark(
                    &self.live_hardware,
                    self.cfg.hardware_exec.preferred_gpu_index,
                    self.cfg.hyper.compute_threads,
                    256,
                );
                let msg = format!(
                    "Benchmark complete — {} · 3 workload setups calibrated (Idle / Light Work / Heavy Work).",
                    rep.recommended_winner
                );
                self.compute_benchmark = Some(rep);
                let active_mode = if self.cfg.hardware_exec.workload_mode == WorkloadMode::Custom {
                    WorkloadMode::LightWork
                } else {
                    self.cfg.hardware_exec.workload_mode
                };
                apply_workload_mode(
                    &self.live_hardware,
                    &mut self.cfg,
                    self.compute_benchmark.as_ref(),
                    active_mode,
                );
                self.sync_active_run_record();
                self.log_event("benchmark", &msg);
                self.banner = Some((true, msg));
            }

            // Stage 05: Seed Hierarchy, Provenance & Genesis Random State Lab
            Message::RunOptimizationSelfTest => {
                let report =
                    run_optimization_self_test(&self.live_hardware, &self.cfg, self.compute_benchmark.as_ref());
                let bad = report.checks.iter().filter(|c| !c.ok).count();
                self.self_test_report = Some(report);
                self.banner = Some((
                    bad == 0,
                    if bad == 0 {
                        "Self-test passed — the active settings fit this machine.".to_owned()
                    } else {
                        format!("Self-test: {bad} check(s) need attention (see the card).")
                    },
                ));
            }
            Message::UseBestBenchmarkedWorkload => {
                let (best, best_gflops) = match self.compute_benchmark.as_ref() {
                    Some(rep) => (rep.best_workload_mode(), rep.best_gflops()),
                    None => return Task::none(),
                };
                self.cfg.hardware_exec.workload_mode = best;
                apply_workload_mode(
                    &self.live_hardware,
                    &mut self.cfg,
                    self.compute_benchmark.as_ref(),
                    best,
                );
                self.sync_active_run_record();
                self.banner = Some((
                    true,
                    format!(
                        "Best benchmarked workload saved — {} ({:.1} GF/s) is now active.",
                        best.label(),
                        best_gflops
                    ),
                ));
            }

            Message::SelectPrngAlgorithm(algo) => {
                self.cfg.seeds.algorithm = algo;
                self.cfg.model.prng_algorithm = algo;
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.sync_active_run_record();
            }
            Message::ToggleLockSubsystemsToMaster => {
                self.cfg.seeds.lock_subsystems_to_master =
                    !self.cfg.seeds.lock_subsystems_to_master;
                if self.cfg.seeds.lock_subsystems_to_master {
                    self.cfg.seeds.master_seed = self.cfg.hyper.master_seed;
                    self.cfg.seeds.sync_from_master();
                }
                self.cfg.model.init_seed = self.cfg.seeds.effective_weight_seed();
                self.sync_text_inputs();
                self.genesis_report = build_and_inspect_genesis(&self.cfg).ok().map(|(_, r)| r);
                self.sync_active_run_record();
            }
            Message::EditWeightSeed(s) => {
                if let Ok(v) = s.trim().parse::<u64>() {
                    self.cfg.seeds.lock_subsystems_to_master = false;
                    self.cfg.seeds.weight_init_seed = v;
                    self.cfg.model.init_seed = v;
                    self.sync_active_run_record();
                }
                self.weight_seed_input = s;
            }
            Message::EditDataSeed(s) => {
                if let Ok(v) = s.trim().parse::<u64>() {
                    self.cfg.seeds.lock_subsystems_to_master = false;
                    self.cfg.seeds.data_order_seed = v;
                    self.sync_active_run_record();
                }
                self.data_seed_input = s;
            }
            Message::EditStochasticSeed(s) => {
                if let Ok(v) = s.trim().parse::<u64>() {
                    self.cfg.seeds.lock_subsystems_to_master = false;
                    self.cfg.seeds.stochastic_seed = v;
                    self.sync_active_run_record();
                }
                self.stochastic_seed_input = s;
            }
            Message::ToggleAutoExportGenesis => {
                self.cfg.seeds.auto_export_genesis_init =
                    !self.cfg.seeds.auto_export_genesis_init;
                self.sync_active_run_record();
            }
            Message::EditGenesisReloadPath(v) => {
                self.cfg.seeds.genesis_reload_path = v;
                self.sync_active_run_record();
            }
            Message::InspectGenesisNow => match build_and_inspect_genesis(&self.cfg) {
                Ok((_, rep)) => {
                    let msg = format!(
                        "Inspected step-0 initial state: SHA-256 {}… ({} tensors, std={:.4}).",
                        &rep.sha256_hex[..16],
                        rep.total_tensors,
                        rep.global_std
                    );
                    self.genesis_report = Some(rep);
                    self.log_event("genesis", &msg);
                    self.banner = Some((true, msg));
                }
                Err(err) => {
                    self.banner = Some((false, err));
                }
            },
            Message::ExportProvenanceBundle {
                include_genesis_weights,
            } => {
                let out_dir = self.active_run_dir().join("exports");
                let train_docs = self
                    .dataset
                    .as_ref()
                    .map(|d| d.train_docs.len())
                    .unwrap_or(0);
                let val_docs = self.dataset.as_ref().map(|d| d.val_docs.len()).unwrap_or(0);
                let completed = self.active_run().map(|r| r.completed_steps).unwrap_or(0);
                let best = self.active_run().and_then(|r| r.best_loss);

                match export_provenance_and_genesis(
                    &self.cfg,
                    &self.hardware,
                    &self.optimization_plan,
                    self.tokenizer.as_ref(),
                    train_docs,
                    val_docs,
                    completed,
                    best,
                    &out_dir,
                    include_genesis_weights,
                ) {
                    Ok(rep) => {
                        let msg = if include_genesis_weights {
                            format!(
                                "Exported settings + hardware provenance + initial random state `genesis_step0.safetensors` -> {}",
                                out_dir.display()
                            )
                        } else {
                            format!(
                                "Exported settings + hardware provenance (`run_provenance.json` + `optimization_plan.toml`) -> {}",
                                out_dir.display()
                            )
                        };
                        self.genesis_report = Some(rep);
                        self.log_event("export-repro", &msg);
                        self.banner = Some((true, msg));
                    }
                    Err(err) => {
                        self.banner = Some((false, err));
                    }
                }
            }

            // Stage 06: Training execution, Pause-Tonight & Resume-Tomorrow
            Message::StartTraining => {
                let can_resume = self
                    .active_run()
                    .and_then(|r| r.resumable_step)
                    .is_some();
                return self.launch_training_task(can_resume);
            }
            Message::ResumeTraining => {
                return self.launch_training_task(true);
            }
            Message::RestartTrainingFromZero => {
                return self.launch_training_task(false);
            }
            Message::TogglePauseTraining => {
                if let Some(ctrl) = &self.train_control {
                    self.training_paused = !self.training_paused;
                    if self.training_paused {
                        ctrl.save_resume_on_pause.store(true, Ordering::Relaxed);
                    }
                    ctrl.paused.store(self.training_paused, Ordering::Relaxed);
                    let status = if self.training_paused {
                        "Paused training — saving exact resume state so you can continue now or tomorrow."
                    } else {
                        "Resumed training run."
                    };
                    self.log_event("train", status);
                }
            }
            Message::RequestCheckpointSave => {
                if let Some(ctrl) = &self.train_control {
                    ctrl.save_now.store(true, Ordering::Relaxed);
                    self.banner = Some((
                        true,
                        "Queued checkpoint + resume snapshot at the end of the current step.".into(),
                    ));
                }
            }
            Message::StopTraining => {
                if let Some(ctrl) = &self.train_control {
                    ctrl.stop.store(true, Ordering::Relaxed);
                    ctrl.paused.store(false, Ordering::Relaxed);
                }
            }
            Message::ToggleLossLogScale => {
                self.log_loss_chart = !self.log_loss_chart;
                self.persist_settings();
            }
            Message::TrainProgress(ev) => match ev {
                TrainEvent::Started {
                    vocab_size,
                    train_windows,
                    val_windows,
                    ..
                } => {
                    self.banner = Some((
                        true,
                        format!(
                            "Training running · vocab {vocab_size}, {train_windows} train / {val_windows} val windows."
                        ),
                    ));
                }
                TrainEvent::Step { point, neural } => {
                    self.history.push(point);
                    if let Some(snap) = neural {
                        self.latest_neural = Some(snap);
                    }
                    if let Some(run) = self.runs.iter_mut().find(|r| r.id == self.active_run_id) {
                        run.completed_steps = point.step;
                        let candidate = point.val_loss.unwrap_or(point.train_loss);
                        if candidate.is_finite() && run.best_loss.is_none_or(|b| candidate < b) {
                            run.best_loss = Some(candidate);
                        }
                    }
                }
                TrainEvent::Checkpoint {
                    tag,
                    step,
                    loss,
                    path,
                } => {
                    self.refresh_checkpoint_flags();
                    self.log_event(
                        "checkpoint",
                        format!(
                            "Saved `{tag}` state at step {step} (loss {loss:.4}) -> {}",
                            path.display()
                        ),
                    );
                }
                TrainEvent::ResumeSaved {
                    step,
                    total_steps,
                    path,
                } => {
                    self.refresh_checkpoint_flags();
                    self.persist_runs();
                    let note = format!(
                        "Saved resume state at step {step} / {total_steps} — safe to close and continue tomorrow."
                    );
                    self.log_event("resume-save", format!("{note} ({})", path.display()));
                    if self.training_paused {
                        self.banner = Some((true, note));
                    }
                }
                TrainEvent::Journal(note) => {
                    self.log_event("runtime", note);
                }
                TrainEvent::Finished {
                    final_step,
                    best_loss,
                    stopped_early,
                    run_dir,
                } => {
                    self.refresh_checkpoint_flags();
                    self.persist_runs();
                    let hardware_line = {
                        let gpu = self
                            .hardware
                            .gpus
                            .first()
                            .map(|g| g.name.clone())
                            .unwrap_or_else(|| "CPU only".to_owned());
                        format!(
                            "{} · {} threads · {} GB RAM · {}",
                            self.hardware.cpu.brand,
                            self.hardware.cpu.recommended_threads,
                            self.hardware.memory.total_ram_mb / 1024,
                            gpu
                        )
                    };
                    let dataset_label = self
                        .dataset
                        .as_ref()
                        .map(|d| d.source_label.clone())
                        .unwrap_or_else(|| "—".to_owned());
                    let dataset_sha = self
                        .dataset
                        .as_ref()
                        .map(|d| d.bundle_sha256.clone())
                        .unwrap_or_default();
                    let report = crate::engine::report::build_report(
                        &self.cfg,
                        &dataset_label,
                        &dataset_sha,
                        self.corpus_train_tokens,
                        &hardware_line,
                        &self.history,
                        Some(best_loss),
                        stopped_early,
                    );
                    let label = if stopped_early { "Stopped" } else { "Completed" };
                    match crate::engine::report::save_report(&run_dir, &report) {
                        Ok((_, md)) => {
                            let msg = format!(
                                "{label} at step {final_step} · best loss {:.4}. Report saved ({}); open Playground to chat.",
                                best_loss,
                                md.file_name()
                                    .map(|f| f.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "report.md".to_owned())
                            );
                            self.log_event("report", md.display().to_string());
                            self.banner = Some((true, msg));
                        }
                        Err(e) => {
                            let msg = format!(
                                "{label} at step {final_step} · best loss {:.4}. Report save failed: {e}",
                                best_loss
                            );
                            self.log_event("report-error", &e);
                            self.banner = Some((false, msg));
                        }
                    }
                }
            },
            Message::TrainDone(res) => {
                self.training_busy = false;
                self.training_paused = false;
                self.train_control = None;
                self.train_handle = None;
                self.refresh_checkpoint_flags();
                self.persist_runs();
                if let Err(err) = res {
                    self.log_event("train-error", &err);
                    self.banner = Some((false, err));
                }
            }

            // Benchmark — speed test on the user's own machine
            Message::StartBenchmark => {
                return self.launch_benchmark_task();
            }
            Message::StopBenchmark => {
                self.bench_stop.store(true, Ordering::Relaxed);
                self.banner = Some((true, "Stopping the benchmark after this step…".into()));
            }
            Message::SelectBenchSeqLen(v) => {
                self.bench_seq_len = v;
            }
            Message::SelectBenchBatch(v) => {
                self.bench_batch = v;
            }
            Message::SelectBenchSteps(v) => {
                self.bench_steps = v;
            }
            Message::BenchProgress(ev) => match ev {
                BenchEvent::LevelStarted {
                    preset,
                    params,
                    total_steps,
                } => {
                    self.bench_live = Some(BenchLive {
                        preset: Some(preset),
                        step: 0,
                        total_steps,
                        last_ms: 0.0,
                    });
                    self.banner = Some((true, format!(
                        "Benchmark running — {label} ({p} params), step 0 / {t}…",
                        label = preset.label(),
                        p = crate::config::format_count(params),
                        t = total_steps
                    )));
                }
                BenchEvent::StepDone { preset, step, step_ms } => {
                    let total = match &self.bench_live {
                        Some(l) if l.preset == Some(preset) => l.total_steps,
                        _ => 0,
                    };
                    self.bench_live = Some(BenchLive {
                        preset: Some(preset),
                        step,
                        total_steps: total,
                        last_ms: step_ms,
                    });
                }
                BenchEvent::LevelDone { preset, row } => {
                    self.bench_rows.retain(|r| r.preset != preset);
                    self.bench_rows.push(row);
                    self.bench_rows.sort_by_key(|r| {
                        crate::config::Preset::ALL
                            .iter()
                            .position(|p| *p == r.preset)
                            .unwrap_or(0)
                    });
                }
                BenchEvent::Finished { rows } => {
                    if !rows.is_empty() {
                        self.bench_rows = rows;
                        if let Some(r) = self
                            .bench_rows
                            .iter()
                            .find(|r| r.preset == crate::config::Preset::Small)
                        {
                            let secs = r.estimate_secs(100_000);
                            self.log_event(
                                "bench",
                                format!(
                                    "Benchmark: Small model ({p} params) ≈ {est} for 100K steps on this machine.",
                                    p = crate::config::format_count(r.total_params),
                                    est = crate::bench::format_bench_secs(secs)
                                ),
                            );
                        }
                        self.banner = Some((true, "Benchmark finished — results in the Hardware tab.".into()));
                    }
                }
            }
            Message::BenchDone(res) => {
                if self.bench_busy {
                    self.bench_busy = false;
                    self.bench_live = None;
                }
                if let Err(err) = res {
                    self.log_event("bench-error", &err);
                    self.banner = Some((false, err));
                }
            }

            // Neural Live View
            Message::SelectTelemetryMode(mode) => {
                self.telemetry_mode = mode;
                if let Some(ctrl) = &self.train_control {
                    ctrl.telemetry_mode.store(mode as u8, Ordering::Relaxed);
                }
            }
            Message::SelectInspectedLayer(layer) => {
                self.inspected_layer = layer.min(self.cfg.model.n_layers.saturating_sub(1));
                if let Some(ctrl) = &self.train_control {
                    ctrl.inspected_layer
                        .store(self.inspected_layer, Ordering::Relaxed);
                    ctrl.snapshot_now.store(true, Ordering::Relaxed);
                }
            }
            Message::CaptureNeuralSnapshotNow => {
                if let Some(ctrl) = &self.train_control {
                    ctrl.snapshot_now.store(true, Ordering::Relaxed);
                    self.banner = Some((true, "Requested live neural snapshot on next step.".into()));
                } else {
                    let ckpt_dir = self.active_run_dir().join(self.playground_ckpt.folder());
                    let fallback_dir = self.active_run_dir().join("best");
                    let target = if ckpt_dir.join("model.safetensors").is_file() {
                        ckpt_dir
                    } else {
                        fallback_dir
                    };
                    if let Ok(model) = crate::transformer::TransformerModel::load_checkpoint(
                        &target,
                        candle_core::Device::Cpu,
                    ) {
                        let snap = crate::telemetry::capture_neural_snapshot(
                            &model.varmap,
                            None,
                            model.cfg.n_layers,
                            self.inspected_layer,
                            &[],
                            self.active_run().map(|r| r.completed_steps).unwrap_or(0),
                        );
                        self.latest_neural = Some(snap);
                        self.banner = Some((
                            true,
                            "Loaded neural weight snapshot from saved `.safetensors` checkpoint."
                                .into(),
                        ));
                    } else {
                        self.banner = Some((
                            false,
                            "Start training or save a checkpoint first to inspect weights.".into(),
                        ));
                    }
                }
            }

            // Playground
            Message::SelectPlaygroundCheckpoint(choice) => self.playground_ckpt = choice,
            Message::ToggleAbCompare => {
                self.cfg.sampling.ab_compare = !self.cfg.sampling.ab_compare;
                self.sync_active_run_record();
            }
            Message::EditPlaygroundPrompt(v) => self.playground_input = v,
            Message::ClearPlaygroundChat => {
                self.playground_turns.clear();
                self.streaming_primary.clear();
                self.streaming_secondary.clear();
            }
            Message::AdjustTemperature(delta) => {
                self.cfg.sampling.temperature =
                    (self.cfg.sampling.temperature + delta).clamp(0.0, 2.0);
                self.sync_active_run_record();
            }
            Message::AdjustTopP(delta) => {
                self.cfg.sampling.top_p = (self.cfg.sampling.top_p + delta).clamp(0.1, 1.0);
                self.sync_active_run_record();
            }
            Message::AdjustSampleTopK(delta) => {
                self.cfg.sampling.top_k =
                    (self.cfg.sampling.top_k as isize + delta).clamp(0, 200) as usize;
                self.sync_active_run_record();
            }
            Message::AdjustRepPenalty(delta) => {
                self.cfg.sampling.repetition_penalty =
                    (self.cfg.sampling.repetition_penalty + delta).clamp(1.0, 1.5);
                self.sync_active_run_record();
            }
            Message::AdjustMaxNewTokens(delta) => {
                self.cfg.sampling.max_new_tokens =
                    (self.cfg.sampling.max_new_tokens as isize + delta).clamp(8, 512) as usize;
                self.sync_active_run_record();
            }
            Message::EditSampleSeed(s) => {
                if let Ok(v) = s.trim().parse::<u64>() {
                    self.cfg.sampling.seed = v;
                    self.sync_active_run_record();
                }
                self.sample_seed_input = s;
            }
            Message::SendPlaygroundPrompt => {
                let prompt = self.playground_input.trim().to_owned();
                if prompt.is_empty() || self.generating {
                    return Task::none();
                }
                let run_dir = self.active_run_dir();
                let primary_dir = if self.cfg.sampling.ab_compare {
                    run_dir.join("best")
                } else {
                    let wanted = run_dir.join(self.playground_ckpt.folder());
                    if wanted.join("model.safetensors").is_file() {
                        wanted
                    } else {
                        run_dir.join("best")
                    }
                };
                if !primary_dir.join("model.safetensors").is_file() {
                    self.banner = Some((
                        false,
                        "No trained `.safetensors` checkpoint found for this run yet—train for a few steps first.".into(),
                    ));
                    return Task::none();
                }
                let secondary_dir = if self.cfg.sampling.ab_compare
                    && run_dir.join("latest/model.safetensors").is_file()
                {
                    Some(run_dir.join("latest"))
                } else {
                    None
                };

                let prior_turns: Vec<(String, String)> = self
                    .playground_turns
                    .iter()
                    .flat_map(|t| {
                        vec![
                            ("user".to_owned(), t.user.clone()),
                            ("assistant".to_owned(), t.reply_primary.clone()),
                        ]
                    })
                    .collect();

                self.playground_turns.push(PlaygroundTurn {
                    user: prompt.clone(),
                    reply_primary: String::new(),
                    reply_secondary: secondary_dir.as_ref().map(|_| String::new()),
                });
                self.playground_input.clear();
                self.streaming_primary.clear();
                self.streaming_secondary.clear();
                self.generating = true;
                self.gen_stop = Arc::new(AtomicBool::new(false));
                let stop_flag = self.gen_stop.clone();
                let sampling = self.cfg.sampling.clone();

                let task = Task::sip(
                    sipper(async move |mut sender| {
                        let (tx, mut rx) =
                            tokio::sync::mpsc::unbounded_channel::<GenerationEvent>();
                        let worker = tokio::task::spawn_blocking(move || -> Result<(), String> {
                            let tx1 = tx.clone();
                            let _ = generate_from_checkpoint(
                                &primary_dir,
                                &prior_turns,
                                &prompt,
                                &sampling,
                                0,
                                &stop_flag,
                                move |ev| {
                                    let _ = tx1.send(ev);
                                },
                            )?;
                            if let Some(sec_dir) = secondary_dir {
                                if !stop_flag.load(Ordering::Relaxed) {
                                    let _ = generate_from_checkpoint(
                                        &sec_dir,
                                        &prior_turns,
                                        &prompt,
                                        &sampling,
                                        1,
                                        &stop_flag,
                                        move |ev| {
                                            let _ = tx.send(ev);
                                        },
                                    )?;
                                }
                            }
                            Ok(())
                        });
                        while let Some(ev) = rx.recv().await {
                            sender.send(ev).await;
                        }
                        match worker.await {
                            Ok(res) => res,
                            Err(e) => Err(format!("Inference worker panicked: {e}")),
                        }
                    }),
                    Message::GenerationProgress,
                    Message::GenerationDone,
                );
                let (task, handle) = task.abortable();
                self.gen_handle = Some(handle);
                return task;
            }
            Message::StopGeneration => {
                self.gen_stop.store(true, Ordering::Relaxed);
            }
            Message::GenerationProgress(ev) => match ev {
                GenerationEvent::Token {
                    slot, text_so_far, ..
                } => {
                    if let Some(last) = self.playground_turns.last_mut() {
                        if slot == 0 {
                            last.reply_primary = text_so_far;
                        } else {
                            last.reply_secondary = Some(text_so_far);
                        }
                    }
                }
                GenerationEvent::Done {
                    slot,
                    full_text,
                    tok_per_sec,
                    ..
                } => {
                    self.last_gen_tps = Some(tok_per_sec);
                    if let Some(last) = self.playground_turns.last_mut() {
                        let shown = if full_text.is_empty() {
                            "[end of sequence]".to_owned()
                        } else {
                            full_text
                        };
                        if slot == 0 {
                            last.reply_primary = shown;
                        } else {
                            last.reply_secondary = Some(shown);
                        }
                    }
                }
            },
            Message::GenerationDone(res) => {
                self.generating = false;
                self.gen_handle = None;
                if let Err(err) = res {
                    self.banner = Some((false, err));
                }
            }

            Message::PreviewSource => {
                let entry = self
                    .cfg
                    .dataset
                    .entries
                    .iter()
                    .find(|e| e.id == self.cfg.dataset.focused_entry_id)
                    .cloned();
                let entry = match entry {
                    Some(e) if !e.source.is_builtin() => e,
                    _ => {
                        self.banner = Some((
                            false,
                            "Focus a remote source (Hugging Face, Kaggle or URL) to preview it."
                                .to_owned(),
                        ));
                        return Task::none();
                    }
                };
                if let Some(h) = self.dataset_handle.take() {
                    h.abort();
                }
                self.dataset_busy = true;
                self.source_preview = None;
                let mut ds_cfg = self.cfg.dataset.clone();
                ds_cfg.source = entry.source;
                ds_cfg.hf_repo = entry.hf_repo.clone();
                ds_cfg.hf_split = entry.hf_split.clone();
                ds_cfg.hf_config = entry.hf_config.clone();
                ds_cfg.kaggle_slug = entry.kaggle_slug.clone();
                ds_cfg.kaggle_file = entry.kaggle_file.clone();
                ds_cfg.custom_url = entry.custom_url.clone();
                let secret = match entry.source {
                    DatasetSource::HuggingFaceHub | DatasetSource::CustomUrl => {
                        Self::read_vault_slot(self.hf_vault_slot)
                    }
                    DatasetSource::KaggleDataset => {
                        Self::read_vault_slot(self.kaggle_vault_slot)
                    }
                    _ => None,
                };
                let task = Task::perform(
                    async move { fetch_source_preview(&ds_cfg, secret).await },
                    Message::PreviewSourceDone,
                );
                let (task, handle) = task.abortable();
                self.dataset_handle = Some(handle);
                return task;
            }
            Message::PreviewSourceDone(res) => {
                self.dataset_busy = false;
                self.dataset_handle = None;
                match res {
                    Ok(preview) => {
                        let splits = preview
                            .splits
                            .iter()
                            .map(|(s, n)| format!("{s} \u{00b7} {n}"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        self.banner = Some((
                            true,
                            format!(
                                "Preview ready{}.",
                                if splits.is_empty() {
                                    String::new()
                                } else {
                                    format!(" (splits: {splits})")
                                }
                            ),
                        ));
                        self.source_preview = Some(preview);
                    }
                    Err(err) => {
                        self.banner = Some((false, err));
                        self.source_preview = None;
                    }
                }
            }

            // Settings & OS Vault
            Message::AdjustComputeThreads(delta) => {
                let next = (self.cfg.hyper.compute_threads as isize + delta).clamp(1, 32) as usize;
                self.cfg.hyper.compute_threads = next;
                // Manual adjustment takes over from the shared profile.
                self.cfg.hardware_exec.resource_profile = None;
                self.persist_settings();
                self.sync_active_run_record();
            }
            Message::EditHfSecretInput(v) => self.hf_secret_draft = v,
            Message::SaveHfSecretToVault => {
                let secret = Zeroizing::new(self.hf_secret_draft.0.trim().to_owned());
                self.hf_secret_draft = RedactedInput::default();
                match Vault::os().add(Provider::Custom, secret) {
                    Ok(slot_id) => {
                        if let Some(old) = self.hf_vault_slot.replace(slot_id) {
                            let _ = Vault::os().remove(Provider::Custom, old);
                        }
                        self.persist_settings();
                        self.log_event(
                            "vault",
                            format!("Stored Hugging Face credential in OS vault (slot #{slot_id})."),
                        );
                        self.banner = Some((
                            true,
                            format!("Saved Hugging Face credential in OS vault (slot #{slot_id})."),
                        ));
                    }
                    Err(err) => {
                        self.banner = Some((false, err.message().to_owned()));
                    }
                }
            }
            Message::ClearHfSecretFromVault => {
                if let Some(slot_id) = self.hf_vault_slot.take() {
                    let _ = Vault::os().remove(Provider::Custom, slot_id);
                    self.persist_settings();
                    self.banner = Some((true, "Removed Hugging Face credential reference.".into()));
                }
            }
            Message::EditKaggleSecretInput(v) => self.kaggle_secret_draft = v,
            Message::SaveKaggleSecretToVault => {
                let secret = Zeroizing::new(self.kaggle_secret_draft.0.trim().to_owned());
                self.kaggle_secret_draft = RedactedInput::default();
                match Vault::os().add(Provider::Custom, secret) {
                    Ok(slot_id) => {
                        if let Some(old) = self.kaggle_vault_slot.replace(slot_id) {
                            let _ = Vault::os().remove(Provider::Custom, old);
                        }
                        self.persist_settings();
                        self.log_event(
                            "vault",
                            format!("Stored Kaggle credential in OS vault (slot #{slot_id})."),
                        );
                        self.banner = Some((
                            true,
                            format!("Saved Kaggle credential in OS vault (slot #{slot_id})."),
                        ));
                    }
                    Err(err) => {
                        self.banner = Some((false, err.message().to_owned()));
                    }
                }
            }
            Message::ClearKaggleSecretFromVault => {
                if let Some(slot_id) = self.kaggle_vault_slot.take() {
                    let _ = Vault::os().remove(Provider::Custom, slot_id);
                    self.persist_settings();
                    self.banner = Some((true, "Removed Kaggle credential reference.".into()));
                }
            }
            Message::WipeArea(area) => {
                if self.training_busy {
                    self.banner = Some((
                        false,
                        "Stop active training before wiping local Training storage.".into(),
                    ));
                    return Task::none();
                }
                match area {
                    AREA_RUNS => {
                        let _ = storage::wipe_app(APP_ID, AREA_RUNS);
                        if let Some(app_root) = storage::app_dir(APP_ID) {
                            let _ = std::fs::remove_dir_all(app_root.join("checkpoints"));
                        }
                        self.runs.clear();
                        let fresh = RunConfig::default();
                        self.runs.push(SavedRun {
                            id: 1,
                            slug: "run-01-tiny-transformer".to_owned(),
                            config: fresh.clone(),
                            completed_steps: 0,
                            best_loss: None,
                            has_best_ckpt: false,
                            has_latest_ckpt: false,
                            resumable_step: None,
                            updated_secs: storage::now_secs(),
                        });
                        self.active_run_id = 1;
                        self.next_run_id = 2;
                        self.cfg = fresh;
                        self.history.clear();
                        self.latest_neural = None;
                        self.playground_turns.clear();
                        self.sync_text_inputs();
                        self.recompute_plan();
                        self.banner = Some((
                            true,
                            "Wiped Model Training runs and `.safetensors` checkpoints. OS vault keys and Archx Agent data were left untouched.".into(),
                        ));
                    }
                    AREA_SETTINGS => {
                        let _ = storage::wipe_app(APP_ID, AREA_SETTINGS);
                        self.log_loss_chart = false;
                        self.banner = Some((
                            true,
                            "Wiped Model Training preferences. OS vault keys, saved runs, and Archx Agent data were left untouched.".into(),
                        ));
                    }
                    AREA_JOURNAL => {
                        let _ = storage::wipe_app(APP_ID, AREA_JOURNAL);
                        self.journal.clear();
                        self.banner = Some((
                            true,
                            "Wiped Model Training run journal. OS vault keys, checkpoints, and Archx Agent data were left untouched.".into(),
                        ));
                    }
                    _ => {}
                }
            }
        }
        Task::none()
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        crate::home::view(self)
    }

    pub fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Routing;
    use crate::rng::PrngAlgorithm;

    #[test]
    fn bundle_hash_is_deterministic_64_hex() {
        use crate::data::PreparedDataset;
        fn mk() -> PreparedDataset {
            let mut ds = PreparedDataset::default();
            ds.train_docs.push("a".to_owned());
            ds.val_docs.push("b".to_owned());
            ds
        }
        let h1 = App::with_bundle_hash(mk()).bundle_sha256;
        let h2 = App::with_bundle_hash(mk()).bundle_sha256;
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
        assert!(h1.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn persisted_documents_pass_credential_guard_and_never_touch_agent_files() {
        let dir = std::env::temp_dir().join(format!("archx-training-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        storage::set_thread_directory(Some(dir.clone()));

        storage::save(storage::Area::Settings, json!({"agent_marker": true})).expect("agent save");

        let mut app = App::new(None);
        app.snapshot_mode = false;
        let _ = app.update(Message::EditRunName("moe-experiment".into()));
        let _ = app.update(Message::SelectRouting(Routing::MoE));
        let _ = app.update(Message::SelectComputeTarget(ComputeTarget::Cpu));
        let _ = app.update(Message::SelectPrngAlgorithm(PrngAlgorithm::Pcg64Dxsm));
        let _ = app.update(Message::ApplyHardwareOptimizationPlan);
        let _ = app.update(Message::RunTokenizerArena);
        let _ = app.update(Message::ExportProvenanceBundle {
            include_genesis_weights: true,
        });
        let _ = app.update(Message::ToggleLossLogScale);
        app.log_event("test", "verified app-scoped storage");

        assert!(storage::load_app_body(APP_ID, AREA_RUNS).is_some());
        assert!(storage::load_app_body(APP_ID, AREA_SETTINGS).is_some());
        assert!(storage::load_app_body(APP_ID, AREA_JOURNAL).is_some());
        assert_eq!(
            storage::load_body(storage::Area::Settings),
            Some(json!({"agent_marker": true})),
            "Agent settings must remain untouched"
        );
        assert_eq!(app.tokenizer_arena.len(), 4);
        assert!(app.genesis_report.is_some());

        let reloaded = App::new(None);
        assert_eq!(reloaded.cfg.name, "moe-experiment");
        assert_eq!(reloaded.cfg.model.routing, Routing::MoE);
        assert_eq!(reloaded.cfg.seeds.algorithm, PrngAlgorithm::Pcg64Dxsm);
        assert!(reloaded.log_loss_chart);

        let mut reloaded = reloaded;
        let _ = reloaded.update(Message::WipeArea(AREA_RUNS));
        assert_eq!(
            storage::load_body(storage::Area::Settings),
            Some(json!({"agent_marker": true}))
        );

        storage::set_thread_directory(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn use_best_benchmark_message_applies_measured_tier_and_persists_it() {
        use crate::compute::compute_workload_tiers;
        let dir = std::env::temp_dir().join(format!("archx-training-best-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        storage::set_thread_directory(Some(dir.clone()));
        let mut app = App::new(None);
        app.snapshot_mode = false;
        app.live_hardware = HardwareProfile::snapshot_cpu_only_fixture();
        app.hardware = app.live_hardware.clone();
        app.cfg.hardware_exec.target = ComputeTarget::Cpu;
        let benchmark = ComputeBenchmarkReport {
            matrix_dim: 64,
            cpu_threads: 4,
            cpu_ms: 1.0,
            cpu_gflops: 1.0,
            idle_threads: 14,
            light_threads: 8,
            heavy_threads: 4,
            idle_gflops: 12.0,
            light_gflops: 50.0,
            heavy_gflops: 7.0,
            gpu_adapter_name: None,
            gpu_backend: None,
            gpu_ms: None,
            gpu_gflops: None,
            max_abs_diff: None,
            recommended_winner: "CPU".to_owned(),
            note: "test fixture".to_owned(),
        };
        let mode = benchmark.best_workload_mode();
        let expected = compute_workload_tiers(&app.live_hardware, &app.cfg, Some(&benchmark))
            .into_iter().find(|tier| tier.mode == mode).unwrap();
        app.compute_benchmark = Some(benchmark);

        let _ = app.update(Message::UseBestBenchmarkedWorkload);

        assert_eq!(app.cfg.hardware_exec.workload_mode, mode);
        assert_eq!(app.cfg.hyper.compute_threads, expected.threads);
        assert_eq!(app.cfg.hyper.batch_size, expected.batch_size);
        assert_eq!(app.cfg.hyper.grad_accum_steps, expected.grad_accum);
        assert!(app.banner.as_ref().is_some_and(|(_, msg)| msg.contains("Light Work")));
        assert_eq!(app.active_run().unwrap().config.hardware_exec.workload_mode, mode);

        storage::set_thread_directory(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn host_contract_hooks_map_surfaces_and_back_to_launcher() {
        let dir = std::env::temp_dir().join(format!("archx-training-host-{}", std::process::id()));
        storage::set_thread_directory(Some(dir.clone()));

        let mut app = App::new(None);
        app.snapshot_mode = false;
        app.enter_surface("settings");
        assert_eq!(app.surface, Surface::Settings);
        app.enter_surface("debug");
        assert_eq!(app.surface, Surface::Journal);
        app.enter_surface("hardware");
        assert_eq!(app.stage, PipelineStage::Hardware);
        app.enter_surface("repro");
        assert_eq!(app.stage, PipelineStage::Repro);
        app.enter_surface("home");
        assert_eq!(app.surface, Surface::Pipeline);

        let _ = app.update(Message::BackToLauncher);
        assert!(app.left_for_launcher);

        app.prepare_snapshot("home");
        assert_eq!(app.history.len(), 4);

        storage::set_thread_directory(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn manifest_satisfies_archx_shared_ready_and_file_contract() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let app = archx_shared::apps::find_any(APP_ID).expect("training manifest discovered");
        assert!(app.ready);
        assert!(app.is_live());
        assert!(app.has_code());
        assert!(
            app.contract_problems().is_empty(),
            "contract problems: {:?}",
            app.contract_problems()
        );
        assert!(
            app.verify_files(&manifest_dir).is_empty(),
            "file verification problems: {:?}",
            app.verify_files(&manifest_dir)
        );
    }
}
