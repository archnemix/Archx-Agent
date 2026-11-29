<!-- Purpose: Ordered slice plan for the 2026-11 Training Studio redesign, each slice shipped end-to-end and CI-green. -->
# Model Training — Roadmap (2026-11 redesign)

Each slice ships end-to-end (code, docs, CI tests, screenshots) before the next
starts. "CI-green" = `training-preview.yml` passing on Linux + Windows with the
updated snapshot specs.

## Slice R0 — Structural refactor, zero behavior change *(current)*

- Split the flat `src/` into `labs/ pipeline/ config/ data/ tokenization/ models/
  engine/ compute/ telemetry/ ui/` per `Architecture.md` §3, every file
  single-responsibility with a line-1 purpose comment.
- Re-exports keep all public paths stable; `cargo test --workspace` stays green;
  no UI change yet.

## Slice R1 — New shell + Data Studio

- Agent-exact rail & topbar chrome (`ui/components/rail.rs`, `topbar.rs`).
- Area ① Data Studio: Sources → Mix & Curate → Tokenizer/Codec → Data ready
  (validation chips, live Current/Final size & tokens, prepared-bundle cache).
- Per-screen `Advanced` disclosure replaces the global Simple/Normal tier.
- Lab home gallery (six Model Labs, engine-status chips).

## Slice R2 — Pipeline canvas + Training stages

- `pipeline/` state machine + validation gates; stage ribbon in `ui/`.
- Stage screens: Architecture & Ratio Sizing (exact param/RAM/FLOPs readout,
  5×–80×/custom sizer), Compute & Benchmark, Train & Telemetry, Evaluate,
  Export.
- Preserved features wired in: multi-dataset combiner, tokens-per-parameter
  sizer, strict real-GPU rule, Idle/Light/Heavy workload tiers, pause/resume,
  playground A/B, interactive docs.

## Slice R3 — Hardware calibration, estimator, warm-up, reports

- `compute::benchmark`: one-time sequential engine/context calibration with
  abort-before-crash memory guard + thermal best-effort → saved custom profile.
- `compute::estimate`: recommended max model size + wall-time estimator per
  workload tier (modern vs classic CPU optimization tier).
- `engine::warmup`: one-time compiled-style prepare pass (packed data cache,
  preallocation, RoPE tables, warm run) persisted for fast starts.
- Crash-safe reports: step journal + `report.json`/`report.md`, atomic
  checkpoint verification, resume-mid-run after power loss.
- Neural-activity strip (one-click, hidden by default) + deep Neural sub-view.

## Slice R4 — Encoder & Representation lab (live engine)

- Bidirectional encoder + pooling + classification/contrastive heads,
  pair/classification data pipeline in `data/`, lab metrics + playground eval.

## Slice R5 — State-Space / Linear-Time lab (live engine)

- Selective SSM (Mamba) blocks, `Jamba` interleaved patterns, linear-recurrence
  telemetry; SSM presets & ratio sizing.

## Slice R6 — Vision & Generative Diffusion lab (live engine)

- Image+caption data pipeline, 2D patchifier, DiT/UNet backbones,
  DDPM/DDIM + rectified-flow objectives, denoising-strip preview.

## Slice R7 — Speech/Audio & RL lab (live engine)

- Audio mel-frame codec, ASR/policy pipelines, reward/RL training loop.

## After the slices

- Headless `archx` CLI + cloud runner consume the GUI-free layers
  (`pipeline/`, `engine/`, `compute/`) directly; fail-safe auto-resume on
  preempted cloud sessions reuses `engine::resume`.
