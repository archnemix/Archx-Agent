<!-- Purpose: Defines the module map, data flow, pipeline architecture and lab model of the redesigned Model Training app (2026-11). -->
# Model Training — Architecture (2026-11 redesign)

## 1. Product Boundary

**`Model Training` (`apps/training/`)** creates and trains brand-new models from
scratch in native Rust — dataset generation & merging, tokenization/encoding,
architecture & ratio sizing, hardware calibration, autograd training with live
telemetry & neural activity, crash-safe `.safetensors` checkpoints, evaluation
playground, and export — with zero external Python or C++ runtime. Sibling app
*Model Surgery* handles modifying existing checkpoints.

## 2. The two areas + labs

- **Area ① Data Studio** — dataset generation & merging **per model family**:
  built-in corpora, local / Hugging Face / Kaggle / URL connectors, weighted mix
  & curation, tokenizer/codec construction, validation, disk-cached prepared
  bundle. (`src/data/`, `src/tokenization/`)
- **Area ② Training Studio** — six dedicated **Model Labs**, each a template
  card on the lab home and a focused workspace with its own pipeline canvas
  (Data → Architecture → Compute → Train → Evaluate → Export), canvas+inspector
  screens, and lab-specific controls & metrics. (`src/labs/`, `src/pipeline/`)
  - *Language & Reasoning* — causal dense & MoE Transformers (**live engine**)
  - *Code & Agentic* — code corpora, code BPE, long context, syntax eval
    (**live engine**, code-tuned presets of the causal engine)
  - *Encoder & Representation* — bidirectional encoder + pooling + heads
    (engine: next slice)
  - *State-Space / Linear-Time* — Mamba / linear recurrence (engine: next slice)
  - *Vision & Generative Diffusion* — patch pipelines, DiT/UNet, flow matching
    (engine: next slice)
  - *Speech / Audio & RL Policy* — blueprint (engine: later slices)

A lab is a **data descriptor**, not code duplication: `labs/` holds per-lab
spec (data pipeline defaults, architecture parameter set, metric definitions,
presets, playground setup, docs links) consumed by the shared `pipeline/` and
`engine/` layers. Adding a lab = adding one descriptor + (when ready) one engine.

## 3. Module Map (`apps/training/src/`)

GUI-free by construction: `labs/`, `pipeline/`, `config/`, `data/`,
`tokenization/`, `models/`, `engine/`, `compute/`, `telemetry/` never import
`iced` — they will power the GUI today and the headless `archx` CLI / cloud
runner tomorrow.

**R0 status (complete — CI green: 181 workspace tests, 0 failed, standalone build published).** The map is the end state of
the zero-behavior-change refactor. R0 landed in three refactor pushes plus two
CI-fix rounds: (1) `config/`, `data/` (+`connectors/`), `tokenization/`,
`compute/`, `telemetry/`, `engine/{rng,optim,repro}` and `ui/charts` in place,
with `lib.rs` compatibility aliases (`dataset`→`data`, `hardware`→`compute`,
`tokenizer`→`tokenization`, `rng/optim/repro`→`engine::…`, `charts`→`ui::charts`)
keeping every pre-refactor path compiling; (2) `transformer.rs` → `models/`
(`mod`, `block`, `attention`, `moe`, `rope`, `kv_cache`; `encoder`/`ssm` arrive
with their slices) and `trainer.rs` → `engine/` (`mod`, `trainer`,
`checkpoint`, `inference`; `resume`/`report`/`warmup` land with the R-slice
that owns them), with aliases `transformer`→`models`, `trainer`→`engine`;
(3) flat views → `ui/` (`chrome` = rail/topbar/cards/rows, re-exported as
`crate::views`, plus one `screen_{setup,train,monitor,playground,docs}.rs` per
screen), the `Message` enum → `message.rs`, and the GUI-free `labs/` (`LabId`
registry; per-lab descriptor files land in R1) + `pipeline/` (`Stage` /
`StageState` / `PipelineState` validation gates; `stages`/`canvas`/`runner`
land in R1) skeletons. Every split was verified lossless by line-diff (0/0 or
visibility-only) before push; the two fix rounds closed import/visibility gaps
the splitter can't know (cross-file `pub(crate)` methods, mod.rs imports,
always-on trait imports). Where R0 keeps a file whole
(e.g. `engine/optim.rs`, `tokenization/engine.rs`, `ui/chrome.rs`), the
single-responsibility split for that file is deferred to the R-slice that
touches it, so no refactor-only churn lands in the hot engine paths.

**R1 status (Data Studio — complete).** Area ① now runs as the four-step Data
Studio flow under the pipeline ribbon, with the Model Lab as the session
context:

- `ui/screen_lab_home.rs` — the Lab home gallery (six lab cards: glyph,
  name, one-liner, engine-status chip, data kind, *Open lab*) is the first
  screen inside the Training Studio; `OpenLab` sets the context (applying the
  lab's tokenizer/preset defaults) and reveals the pipeline.
- `ui/pipeline_canvas.rs` — the six-stage ribbon (status dots, block reasons,
  run label + step cursor) is rendered by `root_view`; state is derived
  evidence-based from `App` (`derive_pipeline_state` / `derive_data_studio`).
- **Sources** — built-in corpora group ordered by the active lab's
  `builtin_priority` (live sizes from a one-time `App::measure_builtins()`),
  external-sources group, add-external card; **Mix & Curate** — split,
  dedup, length filters, shuffle seed + combined sample + field-mapping
  disclosure; **Tokenizer / Codec** — the preserved arena screen; **Data
  ready** — validation card (final tokens/docs/split/seed + bundle sha256)
  with Prepare / Re-prepare.
- `PreparedDataset.bundle_sha256` is stamped by `App::with_bundle_hash` at
  install and feeds the report's data provenance.
- `pipeline/stages.rs` holds the GUI-free four-step contracts + verdicts;
  `labs/` holds the per-lab descriptors (corpus priority, defaults, metrics).

**R2 status (Training Studio — complete).**
- ✅ **Saveable run report** (user-requested): `engine/report.rs` builds a
  `RunReport` (meta: preset/architecture/routing/batch/steps/optimizer/LR/
  seed/data label+sha256+tokens/hardware line/workload; steps: every
  `StepPoint`) and auto-saves `report.json` + `report.md` (human: config
  table, data & hardware provenance, outcome, sampled step table) into the
  run directory on `TrainEvent::Finished`; the completion banner points at
  the saved report.
- ✅ **One-click live neural activity on Train** (user-requested): an
  opt-in "Neural activity" toggle on the active Train screen lifts
  `TelemetryMode` from `Off` (back to `Off` on untoggle) and reveals the
  latest `NeuralSnapshot` — 16×16 weight & gradient heatmaps with peaks
  plus the MoE expert-load strip — so the parameters are visibly changing
  while the model learns.
- ✅ **Stage 02 Architecture — Live Spec inspector**: a read-only card at
  the top of the Model tab renders the selected architecture as one human
  line (`{L}L × {d}d × {H}H ({head_dim}) · seq · activation · pos-encoding ·
  norm placement · FFN · tie-embeddings`) plus Routing / Context / KV-heads /
  Parameters / Per-layer / Safetensors rows — re-derived from `RunConfig` on
  every render, so every knob update resizes the readout live.
- ✅ **Deep end-to-end proof (CI, every push)**: `tests/deep_e2e.rs`
  prepares three local corpora (479 KB / 1.2 MB / 3 MB, injected duplicate
  docs proving dedupe, 85/15 splits, `App::with_bundle_hash` sha256),
  trains char-level + byte-level BPE (lossless round-trip) tokenizers, then
  trains on real CI hardware: ~1.4M params × 40 steps with a forced stop at
  step 12 and a RESUME FROM DISK (exact optimizer momentum) to completion,
  ~4.3M params × 20 steps followed by token generation from the final
  checkpoint, and ~5.4M params × 16 steps with neural telemetry +
  `report.json`/`report.md` save/verify. Asserts loss reduction on every
  run (4.91→2.48 / 4.84→2.92 / 4.90→2.93 in the latest run). The full
  evidence summary is committed each run to
  `Test_Results/non_visual/deep-e2e-summary.txt`; last run: 1351 s on Linux,
  1615 s on Windows — both green, standalone exe republished.

- ✅ **Stage 03 Compute — Capacity & Time Estimator**: card on the Hardware
  tab surfacing the trainable-max parameter count for the probed host
  (≈60% of available RAM ÷ 16 B/param fp32+grads+Adam working set), current
  model size, headroom ratio (with a "consider a smaller model" cue when
  over limit), and the active workload setup's ETA + planned tokens @
  tokens/s — complementing the existing one-time calibration (Run
  Benchmark) and per-tier detail lines.

```
src/
├── lib.rs                     # crate root: module tree + public boundary
├── home.rs                    # launcher contract: pub fn view(app: &App) -> Element<Message>
├── app.rs                     # slim coordinator: App struct + host lifecycle
│                              #   (new/update/enter_surface/leave_app/prepare_snapshot,
│                              #    left_for_launcher) + async task orchestration
├── message.rs                 # the app's Message enum (single responsibility: vocabulary)
├── bin/archx-training.rs      # standalone desktop binary (windows_subsystem="windows")
├── labs/
│   ├── mod.rs                 # LabId, Lab descriptor, gallery data
│   ├── language.rs            # Language & Reasoning lab (live engine)
│   ├── code.rs                # Code & Agentic lab (live engine)
│   ├── encoder.rs             # Encoder & Representation lab (blueprint → slice)
│   ├── ssm.rs                 # SSM / linear-time lab (blueprint → slice)
│   ├── vision.rs              # Vision & Diffusion lab (blueprint → slice)
│   └── speech.rs              # Speech/Audio & RL lab (blueprint)
├── pipeline/
│   ├── mod.rs                 # Stage enum, StageState, PipelineState, validation gates
│   ├── stages.rs              # per-stage input/output contracts + upstream rules
│   ├── canvas.rs              # ribbon state (statuses, reasons) — data only, no iced
│   └── runner.rs              # headless stage runner (drives data→export without UI)
├── config/
│   ├── mod.rs                 # RunConfig (composition root) + re-exports
│   ├── taxonomy.rs            # category/subcategory + modality/mechanism/backbone/routing axes
│   ├── presets.rs             # Nano…Base presets + lab-tuned presets
│   ├── dataset.rs             # DatasetSource/DatasetEntry/DatasetConfig (mix model)
│   ├── tokenizer.rs           # tokenizer kind/pretokenize/digit/unicode + TokenizerConfig
│   ├── architecture.rs        # norm/activation/position/init kinds, MoEConfig, TransformerConfig
│   ├── hardware.rs            # ComputeTarget/PrecisionMode/WorkloadMode/HardwareExecConfig
│   ├── hyperparams.rs         # optimizer/LR/batch/accum/steps/warmup/eval/checkpoint + sampling
│   └── ratio_sizer.rs         # ModelSpecEstimate, SizePrediction, TokenParamRatioSummary
├── data/
│   ├── mod.rs                 # DatasetSource, PreparedDataset, mix model, re-exports
│   ├── builtin.rs             # offline corpora (per-lab relevance tags)
│   ├── combiner.rs            # weighted mixing, Current/Final size & token math
│   ├── inspector.rs           # dedup, length filters, seeded splits, sample preview
│   ├── cache.rs               # prepared-bundle disk cache (warm-up input)
│   └── connectors/
│       ├── mod.rs             # shared fetch plumbing (reqwest, vault tokens)
│       ├── local.rs           # TXT/JSONL/CSV/file-or-folder
│       ├── hf.rs              # Hugging Face Hub datasets
│       ├── kaggle.rs          # Kaggle datasets
│       └── url.rs             # direct HTTPS
├── tokenization/
│   ├── mod.rs                 # special-token ids, LabTokenizer type + TokenPreview, guide cards
│   ├── engine.rs              # native trainer/encoder/decoder core (Byte-BPE, WordPiece,
│   │                          #   Unigram, Char-Level), pre-tokenization, tokenizer.json I/O
│   └── arena.rs               # side-by-side tokenizer arena comparison
├── models/
│   ├── mod.rs                 # ModelBuilder: axes → VarMap + forward (engine-neutral)
│   ├── attention.rs           # MHA/GQA/MQA, QK-norm, softcaps, sliding window
│   ├── moe.rs                 # Top-k SparseMoE, shared experts, aux/z-loss, jitter
│   ├── rope.rs                # RoPE tables (incl. scaling modes)
│   ├── kv_cache.rs            # generation KV cache
│   ├── block.rs               # causal Transformer block graph: SeededBuilder,
│   │                          #   FeedForward (SwiGLU & friends), BlockFfn, TransformerBlock
│   ├── encoder.rs             # bidirectional encoder + pooling + heads (next slice)
│   └── ssm.rs                 # selective SSM blocks (next slice)
├── engine/
│   ├── mod.rs                 # TrainEvent/TrainControl, sip worker bridge, re-exports
│   ├── trainer.rs             # step loop: batch → forward/backward → optim → eval
│   ├── inference.rs           # KV-cached streaming generation, sampling
│   ├── checkpoint.rs          # model/optimizer/resume_state (de)serialization, sha256
│   ├── resume.rs              # crash-safe bundle verification + mid-run resume
│   ├── report.rs              # step-level run report (report.json / report.md)
│   ├── warmup.rs              # one-time prepare: pack+cache data, preallocate, RoPE
│   │                          #   tables, thread-pool warm run → fast cold starts
│   ├── rng.rs                 # SplitMix64/PCG/Xoroshiro/ChaCha8, seed hierarchy,
│   │                          #   initializers, token sampling
│   ├── optim.rs               # AdamW/Muon/Lion/SGD+Nesterov dispatch, grad clipping,
│   │                          #   LR schedules (per-optimizer split when R-slice touches it)
│   └── repro.rs               # genesis inspection + provenance bundle export (sha256)
├── compute/
│   ├── mod.rs                 # HardwareProfile, WorkloadMode (Idle/Light/Heavy), re-exports
│   ├── probe.rs               # REAL hardware detection (strict: no fake GPUs), CPU
│   │                          #   microarch tier + SIMD feature detection
│   ├── benchmark.rs           # one-time calibration: sequential engine/context
│   │                          #   micro-jobs, step-up-to-memory-ceiling with
│   │                          #   abort-before-crash guard, thermal best-effort
│   ├── profiles.rs            # calibrated profile → workload plans (threads,
│   │                          #   micro-batch, grad-accum, activation slicing)
│   └── estimate.rs            # model-size recommendation + training-time estimator
├── telemetry/
│   ├── mod.rs                 # TelemetryMode, HealthState, LayerHealth, StepPoint,
│   │                          #   NeuralSnapshot, re-exports
│   └── capture.rs             # neural snapshot capture (weight/grad norms, dead units,
│                              #   16x16 activation tiles, MoE router load)
└── ui/
    ├── mod.rs                 # surface router (Data/Train/Playground/Docs/Settings)
    ├── theme.rs               # local tokens extending archx_shared::style
    ├── components/
    │   ├── mod.rs
    │   ├── rail.rs            # Agent-exact rail (brand, nav, New run, RUNS, footer)
    │   ├── topbar.rs          # context pill + status + one ghost action
    │   ├── stat.rs            # stat blocks (SpaceGrotesk numerals)
    │   ├── stage_card.rs      # sectioned canvas cards + validation chips
    │   ├── disclosure.rs      # Advanced progressive-disclosure wrapper
    │   └── chart.rs           # iced wrappers around svg plot data
    ├── pipeline_canvas.rs     # the stage ribbon (visual only; state from pipeline/)
    ├── neural_viz.rs          # live neural-activity strip + deep Neural sub-view
    └── screens/
        ├── mod.rs             # screen registry + empty/error states
        ├── lab_home.rs        # template gallery
        ├── data_sources.rs    # ①-1
        ├── data_mix.rs        # ①-2
        ├── data_tokenizer.rs  # ①-3
        ├── stage_arch.rs      # ②-2 Architecture & Ratio Sizing
        ├── stage_compute.rs   # ②-3 Compute & Benchmark
        ├── stage_train.rs     # ②-4 Train & Telemetry (+ neural activity toggle)
        ├── stage_eval.rs      # ②-5 Evaluate & Playground
        ├── stage_export.rs    # ②-6 Export
        ├── playground.rs      # top-level Playground
        ├── runs.rs            # run manager (list/rename/delete/resume)
        ├── docs.rs            # preserved interactive guides
        └── settings.rs        # Hardware/Keys/Storage/Compute
```

**R3 status (Encoder & Representation lab — engine live).**
- ✅ **Bidirectional encoder engine** (`TransformerConfig.bidirectional`): full-attention
  (zero mask) through the existing blocks — no causal or sliding-window restriction.
- ✅ **Masked-token prediction objective**: the trainer reserves one extra vocab row as
  the mask id (the tokenizer never emits it), randomly masks ~15% of tokens per
  micro-batch, and scores cross-entropy ONLY on masked positions
  (`masked_token_cross_entropy`); validation uses a deterministic every-7th-token mask.
- ✅ **Wired live**: `ModelSubcategory::EncoderOnly` ("Bidirectional Encoder") is enabled
  in the Model Family picker; the Encoder & Representation lab now reports a Live engine
  and opens on the encoder subcategory (`Lab::default_subcategory` is applied by
  SelectLab/OpenLab, routing kept in sync).
- ✅ **Proven**: `encoder_only_pipeline_learns_masked_token_prediction` (40-step pipeline
  test) and the deep E2E encoder phase — latest run: masked-token loss 4.9438 → 2.9560
  in 20 steps / 91 s on CI hardware; 196 workspace tests green.
- ⏳ Remaining R3: classification/embedding head + Evaluate metrics for the encoder
  (cosine sim), SSM lab engine slice.

## 4. Data Flow

```
Data Studio                          Training Studio (a lab)
Sources ─▶ Mix & Curate ─▶ Tokenizer ─▶ Prepared bundle (disk cache)
                                          │ validates
        Lab home (gallery)                ▼
Architecture ◀──────────────────── stage 01 Data (read-only summary)
  (axes, ratio sizer)                ▼
Compute: profile ◀── probe + calibration benchmark
  (recommend size, estimate time)    ▼
Train: warmup → step loop ──▶ checkpoints (atomic, sha256) + step journal
  (telemetry rings, neural activity)     │ crash-safe resume bundle
                                          ▼
Evaluate (chat, A/B) ─▶ Export (safetensors, report.json/md, provenance)
```

- Stage validation gates: a stage is *ready* only when every upstream stage
  validates; *running* stages pulse; *blocked* stages show the reason.
  `pipeline/` computes these states; `ui/pipeline_canvas.rs` only draws them.
- Async model (unchanged from the host contract): all long work runs through
  `iced::task::sip` handles owned by `App`; `leave_app()` aborts them. No
  launcher clock is needed.

## 5. Hardware & Optimization Model (strict real-hardware rule)

- `compute::probe` reports only physically detected devices (no simulated GPUs);
  GPU sections render only when a real GPU exists. It also detects the CPU
  microarchitecture tier (*Modern* vs *Classic*) and SIMD features (FMA/AVX2/
  AVX-512/AMX where exposed) → the **optimization tier**: modern paths when
  available, classic fallback otherwise.
- `compute::benchmark` (one-time, re-runnable) runs the lab engine — or a user
  chosen queue of engines — sequentially across rising contexts/model sizes;
  each micro-job steps up until just under the measured memory ceiling (an
  abort-before-crash guard ends the job before the OS kills it) and records
  tokens/s, peak RAM, best-effort thermal data.
- `compute::profiles` turns the profile into the three workload plans
  (Idle PC = max speed, Light Work = balanced, Heavy Work = minimal footprint:
  micro-batching + gradient accumulation + activation slicing) with thread
  counts chosen for the detected tier.
- `compute::estimate` answers "how big can I build, and how long will it take":
  recommended max params for this machine + dataset, and estimated wall time
  for any (params × ratio × steps) at each workload tier.
- `engine::warmup` is the one-time "compiled" pass: packed data cache,
  preallocated buffers, precomputed RoPE tables, a short warm run that settles
  the thread pool — persisted so every later run starts fast.

## 6. Crash Safety & Reporting

- Checkpoint bundles (`model.safetensors` + `optimizer.safetensors` +
  `resume_state.json`: step cursor, RNG state, loss history) are written
  atomically (temp file + rename) and hashed (sha256); `engine::resume`
  verifies integrity before any resume, so a power loss at any moment leaves a
  loadable bundle.
- A step-level journal (append, fsync every N steps) + `engine::report` produce
  `report.json` (machine) and `report.md` (human: config, data & hardware
  provenance, curve summaries, timings, seeds) — the saved run report the user
  can open later.

## 7. Optimizations Preserved From Slice 1

Pure-Rust `candle-core`/`candle-nn` 0.11.1 (no C/Python), pure-Rust
`tokenizers` (fancy-regex), explicit `SplitMix64` seeding (CPU `set_seed`
errors by design), atomic-gated zero-overhead telemetry, font-free inline SVG
vector plots, `Task::sip` streaming, rayon thread capping, `.safetensors`
I/O, deterministic everything.
