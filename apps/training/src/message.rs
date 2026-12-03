//! Purpose: The app's Message enum — the complete vocabulary of user, async and snapshot events that drive the Training Studio state machine.

use crate::app::{CheckpointChoice, DocsTopic, OpenPicker, PipelineStage, RedactedInput, Surface};
use crate::config::{
    ActivationKind, Backbone, ComputeTarget, DatasetSource, DigitPolicy, EmbedScaleMode, InitDist,
    LrSchedule, Mechanism, Modality, ModelCategory, ModelSubcategory, NormKind, NormPlacement,
    OptimizerKind,
    PosEncoding, PrecisionMode, PreTokenizeMode, Preset, ResidualScaleMode, RopeScalingMode, Routing,
    CheckpointPolicy, ResourceProfile, TokenizerKind, UnicodeNorm, UiComplexity, WorkloadMode,
};
use crate::bench::BenchEvent;
use crate::compute::ReferenceHardwarePreset;
use crate::data::PreparedDataset;
use crate::engine::{GenerationEvent, TrainEvent};
use crate::engine::rng::PrngAlgorithm;
use crate::labs::LabId;
use crate::pipeline::stages::DataStep;
use crate::telemetry::TelemetryMode;
use crate::tokenizer::TokenPreviewMode;

#[derive(Debug, Clone)]
pub enum Message {
    // Navigation, UI Experience Tier & host
    OpenSurface(Surface),
    OpenDocsTopic(DocsTopic),
    SelectStage(PipelineStage),
    /// Data Studio: switch the active step (Sources / Mix / Tokenize / Ready).
    SelectDataStep(DataStep),
    /// Tokenizer sample card: switch its source (typed text vs. a mix document).
    TokenPreviewModeChanged(TokenPreviewMode),
    /// Tokenizer sample card: cycle to the next document in the prepared mix.
    NextDataPreviewDoc,
    /// Switch the active Model Lab context (drives corpus priority, defaults, metrics).
    SelectLab(LabId),
    /// Lab home: open a lab — sets the context (with its defaults) and reveals the pipeline.
    OpenLab(LabId),
    SelectUiComplexity(UiComplexity),
    TogglePicker(Option<OpenPicker>),
    ToggleAdvancedOptions,
    BackToLauncher,
    DismissBanner,

    // Runs management
    NewRun,
    SelectRun(u32),
    DeleteRun(u32),
    EditRunName(String),

    // Stage 01: Multi-Dataset Combiner & Sources
    SelectDatasetSource(DatasetSource),
    ToggleDatasetEntry(u32),
    FocusDatasetEntry(u32),
    AdjustDatasetEntryWeight(u32, i8),
    RemoveDatasetEntry(u32),
    AddDatasetSourceToMix,
    RemoteEntryFetched(Result<(u32, String, Vec<String>), String>),
    EditLocalPath(String),
    EditHfRepo(String),
    EditHfConfig(String),
    EditHfSplit(String),
    EditKaggleSlug(String),
    EditKaggleFile(String),
    EditCustomUrl(String),
    EditTextField(String),
    EditPromptField(String),
    EditResponseField(String),
    ToggleDeduplicate,
    ToggleDataAdvanced,
    AdjustTrainSplit(i8),
    AdjustShuffleSeed(i64),
    EditShuffleSeed(String),
    EditMinChars(String),
    EditMaxChars(String),
    EditMaxRemoteRows(String),
    PrepareDataset,
    /// Ready step: load a previously saved prepared bundle for this model.
    UsePreparedDataset(String),
    /// Ready step: delete a saved prepared bundle for this model.
    DeletePreparedDataset(String),
    RemoteDatasetLoaded(Result<PreparedDataset, String>),

    // Stage 02: Tokenizer & Side-by-Side Arena
    SelectTokenizerKind(TokenizerKind),
    SelectPreTokenize(PreTokenizeMode),
    SelectDigitPolicy(DigitPolicy),
    SelectUnicodeNorm(UnicodeNorm),
    ToggleByteFallback,
    SelectVocabPadMultiple(usize),
    AdjustSubwordDropout(f32),
    EditCustomSpecials(String),
    EditPretrainedTokenizerPath(String),
    AdjustVocabSize(isize),
    EditVocabSize(String),
    ToggleSequencePacking,
    ToggleBosEos,
    ToggleLowercase,
    ToggleTokenizerAdvanced,
    AdjustMinFreq(isize),
    BuildTokenizer,
    RunTokenizerArena,
    EditTokenizerSample(String),

    // Stage 03: Architecture (Model Category -> Subcategory + Active Ratio Sizing)
    SelectModelCategory(ModelCategory),
    SelectModelSubcategory(ModelSubcategory),
    ToggleAutoSizeFromRatio,
    ApplyEpochSteps(f64),
    SelectModality(Modality),
    SelectMechanism(Mechanism),
    SelectBackbone(Backbone),
    SelectRouting(Routing),
    SelectPreset(Preset),
    AdjustLayers(isize),
    AdjustDModel(isize),
    AdjustHeads(isize),
    AdjustKvHeads(isize),
    AdjustDff(isize),
    AdjustSeqLen(isize),
    AdjustExperts(isize),
    AdjustTopK(isize),
    AdjustSharedExperts(isize),
    EditMasterSeed(String),
    RandomizeSeed,
    SelectOptimizer(OptimizerKind),
    SelectLrSchedule(LrSchedule),
    EditLearningRate(String),
    AdjustBatchSize(isize),
    AdjustGradAccum(isize),
    AdjustTotalSteps(isize),
    EditTotalSteps(String),
    ToggleExpertAttnDrawer,
    ToggleExpertInitDrawer,
    ToggleExpertStabilityDrawer,
    SelectNorm(NormKind),
    SelectNormPlacement(NormPlacement),
    SelectActivation(ActivationKind),
    SelectPosEncoding(PosEncoding),
    SelectRopeScaling(RopeScalingMode),
    SelectEmbedScale(EmbedScaleMode),
    SelectResidualScaleMode(ResidualScaleMode),
    EditRopeTheta(String),
    ToggleQkNorm,
    ToggleTieEmbeddings,
    ToggleUseBias,
    AdjustSlidingWindow(isize),
    AdjustAttnSoftcap(f32),
    AdjustFinalSoftcap(f32),
    SelectInitDist(InitDist),
    EditInitStd(String),
    AdjustTruncSigma(f32),
    ToggleResidualScale,
    EditAuxLossWeight(String),
    EditZLossWeight(String),
    EditRouterJitter(String),
    EditGradClip(String),
    EditWeightDecay(String),
    EditLabelSmoothing(String),
    ToggleNanRollback,
    AdjustWarmupSteps(isize),
    AdjustEvalEvery(isize),
    AdjustCheckpointEvery(isize),
    ApplyTokensPerParamRatio(f64),
    AdjustTokensPerParamRatio(f64),
    EditTokensPerParamRatio(String),
    AutoSizeModelToDataset,

    // Stage 04: Hardware Inspector, Real-GPU Detection, Benchmark & 3 Workload Modes
    RescanHardware,
    SelectWorkloadMode(WorkloadMode),
    /// Set the shared CPU budget (Low/Medium/High/Max) for every process.
    SelectResourceProfile(ResourceProfile),
    /// Choose how checkpoint history is retained (keep all / keep last 3).
    SelectCheckpointPolicy(CheckpointPolicy),
    /// Scenario estimator: model size multiplier (0.5/1/2/4 of current params).
    SelectEstimateScale(f64),
    /// Scenario estimator: how many training tokens to project.
    SelectEstimateTokens(usize),
    /// Change the model's sequence length (context window) directly.
    SelectSeqLen(usize),
    /// Switch the live neural panel between colour heat and exact numbers + graph.
    SelectNeuralView(crate::app::NeuralView),
    /// Open a run's checkpoint folder in the OS file manager.
    OpenRunFolder(u32),
    /// Toggle the Playground's saved-models list.
    TogglePlaygroundModels,
    /// Inspect the focused remote source (splits/fields/sample) before downloading.
    PreviewSource,
    /// Result of a source preview fetch.
    PreviewSourceDone(Result<crate::data::SourcePreview, String>),
    SelectReferenceHardwarePreset(ReferenceHardwarePreset),
    SelectComputeTarget(ComputeTarget),
    SelectPreferredGpu(usize),
    SelectPrecisionMode(PrecisionMode),
    ToggleActivationCheckpointing,
    ToggleHardwareVocabPad,
    ApplyHardwareOptimizationPlan,
    ExportOptimizationScript,
    RunComputeBenchmark,
    /// Hardware tab: check that the active threads/batch/memory fit this machine.
    RunOptimizationSelfTest,
    /// Hardware tab: switch the workload to the best benchmarked tier.
    UseBestBenchmarkedWorkload,

    // Stage 05: Seed Hierarchy, Hardware Provenance & Initial Random State (Genesis) Lab
    SelectPrngAlgorithm(PrngAlgorithm),
    ToggleLockSubsystemsToMaster,
    EditWeightSeed(String),
    EditDataSeed(String),
    EditStochasticSeed(String),
    ToggleAutoExportGenesis,
    EditGenesisReloadPath(String),
    InspectGenesisNow,
    ExportProvenanceBundle { include_genesis_weights: bool },

    // Stage 06: Train, Pause-and-Save, Resume Tomorrow & Telemetry
    StartTraining,
    ResumeTraining,
    RestartTrainingFromZero,
    TogglePauseTraining,
    RequestCheckpointSave,
    StopTraining,
    ToggleLossLogScale,
    TrainProgress(TrainEvent),
    TrainDone(Result<(), String>),

    // Benchmark — small real speed test on the user's own machine
    StartBenchmark,
    StopBenchmark,
    SelectBenchSeqLen(usize),
    SelectBenchBatch(usize),
    SelectBenchSteps(usize),
    BenchProgress(BenchEvent),
    BenchDone(Result<Vec<crate::bench::BenchRow>, String>),

    // Neural Live View
    SelectTelemetryMode(TelemetryMode),
    SelectInspectedLayer(usize),
    CaptureNeuralSnapshotNow,

    // Playground (Live Chat)
    SelectPlaygroundCheckpoint(CheckpointChoice),
    ToggleAbCompare,
    EditPlaygroundPrompt(String),
    SendPlaygroundPrompt,
    StopGeneration,
    ClearPlaygroundChat,
    AdjustTemperature(f32),
    AdjustTopP(f32),
    AdjustSampleTopK(isize),
    AdjustRepPenalty(f32),
    AdjustMaxNewTokens(isize),
    EditSampleSeed(String),
    GenerationProgress(GenerationEvent),
    GenerationDone(Result<(), String>),

    // Settings & Wipes
    AdjustComputeThreads(isize),
    EditHfSecretInput(RedactedInput),
    SaveHfSecretToVault,
    ClearHfSecretFromVault,
    EditKaggleSecretInput(RedactedInput),
    SaveKaggleSecretToVault,
    ClearKaggleSecretFromVault,
    WipeArea(&'static str),
}
