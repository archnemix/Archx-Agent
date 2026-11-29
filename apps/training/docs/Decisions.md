<!-- Purpose: Records key engineering decisions, trade-offs, and verified library behaviors for Model Training. -->
# Model Training — Engineering Decisions

## 1. Pure-Rust Engine (`candle` 0.11.1 + Pure-Rust `tokenizers` 0.23.1)

- **Decision:** Build the in-app training engine on `candle-core = "0.11.1"`, `candle-nn = "0.11.1"`, `safetensors = "0.8"`, and `tokenizers = { version = "0.23.1", default-features = false, features = ["fancy-regex"] }`.
- **Rationale:** Avoids Python, `libtorch`, and C/C++ native build dependencies (`candle` 0.11.1 switched `tokenizers` away from C `onig`, and disabling `tokenizers` default features omits `esaxx-rs/cpp`), ensuring clean single-binary builds on Linux, Windows, and macOS runners.

## 2. Explicit Deterministic PRNG (`SplitMix64`) Over `Device::Cpu.set_seed`

- **Finding:** Inspecting `candle-core/src/cpu_backend/mod.rs` showed `CpuDevice::set_seed` explicitly returns an error (`"cannot seed the CPU rng with set_seed"`).
- **Decision:** Implement `src/rng.rs` (`SplitMix64` + Box-Muller normal / Xavier / Kaiming / $1/\sqrt{2L}$ residual scaling) to populate `candle_nn::VarMap` tensors, batch shuffles, MoE router jitter, and generation sampling deterministically across all three OSes.

## 3. Zero-Overhead Neural Live View Sampling

- **Decision:** Gate neural tensor extraction behind an `AtomicU8` (`TelemetryMode::Off` by default).
- **Rationale:** Reading full weight and gradient tensors every step would copy megabytes off the hot path. With `Off` as default, training pays zero telemetry cost; when switched to `Every25` or `Every10`, only compact summary scalars and downsampled $16\times16$ tiles are sent to the UI.

## 4. `Task::sip` Streaming Without Launcher Clock Coupling

- **Decision:** Drive both training step updates and Playground token streaming through `iced::task::sipper` (`Task::sip(...).abortable()`), aborting active handles in `App::leave_app()`.
- **Rationale:** Matches `Archx Agent`'s async model without requiring a repeating timer subscription from the shared launcher.

## 5. Font-Free Inline SVG Vector Plots

- **Decision:** Render loss curves, LR schedules, $16\times16$ heatmaps, and MoE histograms as pure geometric SVG primitives (`<rect>`, `<line>`, `<polyline>`) via `svg::Handle::from_memory`, keeping all axis and legend text as native Iced `text(...)` widgets.
- **Rationale:** Gives crisp vector graphics using the workspace's existing `svg` feature while avoiding headless runner font-lookup differences inside `resvg` `<text>` nodes and respecting the macOS Manrope Normal-weight rule in `archx_shared::style`.

## 6. Two-Area IA: Data Studio + Training Studio with Model Labs (2026-11)

- **Decision:** The studio is organized as two work areas — ① Data Studio
  (dataset generation & merging per model family) and ② Training Studio
  (six dedicated Model Labs, each with its own pipeline canvas) — plus
  Playground, Docs (preserved as-is) and Settings on the rail. The old
  tab-based Setup (Data/Vocab/Model/Hardware/Seeds/Vault) and the separate
  Monitor screen are retired; Monitor becomes the one-click neural-activity
  strip + deep Neural sub-view inside the Train stage.
- **Rationale:** User mandate (2026-11): dataset preparation is a distinct
  activity from training; different model families need different pipelines
  and customization; docs tell the whole story and stay; the sidebar must
  match Archx Agent exactly since the Agent is the main app. Research
  (`Research.json`, `ui_design_research_2026_11`): Create ML template
  galleries, Houdini-style stage propagation, HIG canvas+inspector and
  progressive disclosure, W&B metric hierarchy.

## 7. Agent-Exact Chrome (2026-11)

- **Decision:** Rail, topbar, buttons, panels, typography and semantic colors
  are built from the same `archx_shared::style` tokens and the same component
  construction as `apps/archx-agent/src/agent.rs` (260 px rail, brand row,
  `side_nav` rows, `primary_button` "New run", `list_row` run list,
  `endpoint_badge` footer, `settings_header` topbar with `topbar_pill`).
- **Rationale:** One product, two apps; a visitor must not notice the app
  changed. No new brand hues; white is the single active accent.

## 8. One-Time Hardware Calibration Benchmark (2026-11)

- **Decision:** `compute::benchmark` runs a one-time (re-runnable) calibration:
  sequential micro-training jobs — the lab's engine or a user-chosen engine
  queue — across rising model/context sizes, each stepping up until just below
  the measured memory ceiling (abort-before-crash guard), recording tokens/s,
  peak RAM and best-effort thermal readings. Outputs a saved **custom
  hardware profile** driving the three workload tiers, a recommended max model
  size, and a wall-time estimator per tier. CPU microarchitecture detection
  (Modern vs Classic) selects the optimization tier: modern SIMD paths when
  available, classic fallback otherwise.
- **Rationale:** User mandate: "run a one-time benchmark that runs the training
  info different model one after another or the chosen models one after another
  on different contexts stopping before memory crash, then measure thermal etc.
  and generate custom profiles based on the hardware (CPU only / iGPU / dGPU,
  RAM, disk) to generate a config and recommended size and an estimator of how
  long an AI of that size with this configuration would take."

## 9. One-Time Warm-Up ("Compiled") Pass (2026-11)

- **Decision:** `engine::warmup` performs a one-time prepare pass per
  (dataset, architecture): pack + cache the token stream to disk,
  preallocate all buffers, precompute RoPE tables, and run a short warm
  training run that settles the rayon thread pool; the prepared bundle is
  persisted so subsequent starts skip all of it.
- **Rationale:** User mandate: allow one-time doing of "compile or kernel
  fusion" style work so training "always remains fast for their hardware" —
  the pure-Rust analogue of an eager→compiled transition.

## 10. Neural Activity One-Click Reveal (2026-11)

- **Decision:** During training, a top-strip "Neural activity" visualization
  (live per-layer weight-drift tiles, activation heatmaps, grad-norm
  sparkline, MoE expert load) is **hidden by default** and revealed with one
  button; the existing atomic-gated telemetry feeds it at 0% hot-path cost
  while hidden.
- **Rationale:** User mandate: show "a visual graph of the parameters neurons
  of the AI and their changing state… that would look so cool, it's off by
  default but the user can see it with one click."

## 11. Saved Run Reports + Crash-Safe Resume (2026-11)

- **Decision:** Every run keeps a step-level journal (append + periodic
  fsync) and exports `report.json` (machine-readable full step record) and
  `report.md` (human-readable: config, data & hardware provenance, curve
  summaries, timings, seeds). Checkpoint bundles (model + optimizer moments +
  resume_state.json with step cursor/RNG/loss history) are written atomically
  (temp + rename) and sha256-verified on load; resume works after power loss
  or a crash at any point.
- **Rationale:** User mandate: users can "save report log report of training
  with how much steps recording so they can see the report later; it is meant
  to be crash safe so that if light goes midway or anything happens they can
  just resume in the middle."
