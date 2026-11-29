<!-- Purpose: The complete UI/UX design specification for the Training Studio ground-up redesign (2026-11), derived from apps/training/docs/Research.json findings and the Archx Agent chrome contract. -->
# Training Studio — Design Specification (2026-11 redesign)

This document is the binding design spec for the redesigned `apps/training/` UI. It
replaces the old tab-based Setup (Data / Vocab / Model / Hardware / Seeds / Vault)
and the isolated Train / Monitor screens. Every screen below is one file in
`src/ui/screens/`.

## 1. The two areas, and what the rail says

The studio is organized around what the user is actually doing, in two areas plus
reference surfaces:

| Rail item | Area | What the user is doing here |
| --- | --- | --- |
| **Data** | ① Data Studio | Generating & merging datasets **for a chosen model family**: pick sources, mix & curate, tokenize/encode, validate. |
| **Train** | ② Training Studio | Opening a **Model Lab** (Language & Reasoning, Code & Agentic, Encoder, SSM, Vision & Diffusion, Speech/Audio & RL) and working its **pipeline**: Architecture & Ratio Sizing → Compute & Benchmark → Train & Telemetry → Evaluate & Playground → Export. |
| **Playground** | quick surface | Chat with any trained checkpoint (A/B compare), no pipeline context needed. |
| **Docs** | reference | The existing interactive step-by-step guides — **content preserved as-is**; it tells the whole story. |
| **Settings** | reference | Hardware profile management (rescan, calibration benchmark, workload tiers), OS-vault dataset keys, storage wipes, compute threads. |

The old global `UiComplexity` (Simple/Normal) tier is **removed**. Progressive
disclosure is per-screen: every screen shows a calm, friendly layer first, and an
`Advanced` disclosure (HIG: disclosure over cramming) reveals the expert controls.
Technical users get everything; non-technical users never see it unless they ask.

## 2. Chrome: exact match to Archx Agent

The rail and topbar are rebuilt from the Agent's own components, using the same
`archx_shared::style` tokens, so the app reads as the same product:

- **Rail (260 px, `style::rail`)** — identical construction to
  `apps/archx-agent/src/agent.rs::rail`:
  - Brand row: `archnemix-sidebar.png` (26×26) + "Model Training" (15 px,
    `style::STRONG`, `style::WHITE`), same 9 px spacing.
  - Nav rows via the same `nav_row` pattern (15 px glyph, 13.5 px `style::LABEL`,
    `style::side_nav` selected state, `[8,10]` padding, 4 px gaps): **Data**,
    **Train**, **Playground**, **Docs**, **Settings**.
  - Primary button (`style::primary_button`, plus glyph, black label):
    **New run** — the one big action, same as the Agent's "New chat".
  - Section header `RUNS · saved` (11 px `style::DIM`), run list rows using
    `style::list_row` + ghost `×` delete, numbered `01  run-name`, status dot for
    the active/running run (green = resumable, pulsing state while training).
  - Footer: `style::rail_divider`, then a status badge row
    (`style::endpoint_badge`) reading e.g. `Causal Dense · 17.6K · Light Work`
    (the equivalent of the Agent's provider/model badge), then the lock line
    `OS vault keys` + `v{version}` (10 px `style::DIM`).
- **Topbar (`style::settings_header`, `[12,20]` padding)** — a
  `style::topbar_pill` naming the current context (lab + stage in Train; lab +
  dataset state in Data; checkpoint in Playground), a trailing status dot +
  state label, and at most one ghost action per screen. Same geometry as the
  Agent's model pill + mode menu.
- **Canvas** — `style::canvas` background, `style::surface`/`chat_panel` panel
  family, 12-column mental grid, `style::SPACE_*` ladder (8/16/24/36), Manrope
  body (14/15 px), SpaceGrotesk for display numerals (the Agent's DISPLAY font).
- **Semantic colors only** — `style::OK` (ready/valid/running), `style::WARN`
  (caution, e.g. estimate over budget), `style::DANGER` (invalid/blocked),
  white as the single active accent (the Agent's rule). No new brand hues.
- **Icons** — the same compiled SVG set from `shared/assets/icons` (read-only
  use), 15 px in the rail, 12–13 px inline.

## 3. Data Studio (Area ①)

One lab context per session ("prepare data **for** this model family"), chosen by
the topbar pill; the same prepared dataset can feed any compatible lab.

Stage screens (left → right progression, each with its own validation state):

1. **Sources** — two clean groups:
   - *Built-in corpora*: the offline libraries, listed with size + doc count;
     lab-relevant corpora first (e.g. code corpora lead in the Code lab).
   - *External*: Local file/folder, Hugging Face Hub, Kaggle, Direct URL — a
     single "Add external source" card with a type picker (the Agent's model-pill
     pattern), path/repo fields, and *Add to mix*.
   - Each source row: checkbox, name, live size (selected source), weight stepper
     (×1…×8), remove. **Live Current Size / Final Size / Final Tokens** strip
     (the four stat blocks, SpaceGrotesk numerals) updates on every change.
2. **Mix & Curate** — the active mix (rows with weights + per-source contribution
   %), dedup toggle, min/max length filters, train/val split, shuffle seed, and a
   *Combined sample* preview card. `Advanced` disclosure: split %, max remote
   rows, dedup window, field mapping (prompt/response) for structured data.
3. **Tokenizer / Codec** — tokenizer kind (Byte-BPE default, WordPiece,
   Unigram, Char), vocab size with pad-multiple, packing, specials; a live
   *token arena* (sample text → colored token tiles) and a vocab inspector
   (top tokens, coverage %). `Advanced`: dropout, min-freq, digit/unicode policy,
   pre-tokenization, `tokenizer.json` import/export.
   - For non-text labs this slot becomes the lab's preprocessor (image patchifier,
     audio codec) — same screen shape, lab-specific controls.
4. **Data ready** — validation card: final tokens, doc count, split, seed,
   sha256 of the packed bundle, *Prepare dataset* → *Re-prepare*; the prepared
   bundle is cached to disk (warm-up input) and shown as a stage-complete chip
   that the Train pipeline reads.

Validation rules: downstream stages are **blocked** (greyed + reason) until the
upstream stage validates — the Houdini/Blender propagation rule.

## 4. Training Studio (Area ②)

### 4.1 Lab home (first screen inside Train)

A template gallery (Create ML pattern) of the six **Model Labs**, each card:
glyph, name, one-line "trains …", engine status chip — `Live engine`
(Language & Reasoning: causal dense + MoE; Code: same engine, code-tuned presets)
or `Blueprint — engine lands in Slice N` (Encoder, SSM, Vision & Diffusion,
Speech/Audio & RL) — and *Open lab*. The gallery is the answer to "which model
am I building?"; it replaces model-category dropdowns.

### 4.2 The pipeline canvas (inside a lab)

A horizontal ribbon of stage nodes (Houdini SOP pattern) pinned under the topbar:

```
01 Data ▸ 02 Architecture ▸ 03 Compute ▸ 04 Train ▸ 05 Evaluate ▸ 06 Export
   ✓           ✓              ○            ● running        ○           ○
```

Each node: number, name, state dot (`OK` complete / white pulsing running /
`DIM` ready / `DANGER` blocked + one-line reason), and a chevron. Clicking a node
opens that stage's screen; the ribbon stays visible so upstream/downstream state
is always in sight. The active run's name + step cursor sit at the ribbon's right
edge.

Stage screens (canvas + right inspector, HIG canvas/inspector separation):

- **02 Architecture & Ratio Sizing** — lab-specific architecture controls
  (layers/d-model/heads/kv-heads/FFN/seq-len, attention kind, norm, activation,
  positions, MoE experts/top-k/shared + router losses; the Encoder lab shows
  encoder depth + pooling + head; blueprint labs show their parameterized
  architecture card with `upcoming` fields). **Tokens-per-parameter auto-sizer**
  (5×/10×/20×/40×/80×/custom) resizes non-embedding params against the combined
  dataset tokens, with a live *exact* param/RAM/FLOPs readout; Steps stay
  user-controlled. Right inspector: Live Spec Card (model · params · active
  params · VRAM/RAM estimate · seq len · seed).
- **03 Compute & Benchmark** — real-hardware panel (the strict real-GPU rule
  holds: GPU controls appear only when a physical GPU is probed):
  - Profile summary (CPU model + optimization tier *Modern*/*Classic*, cores,
    RAM, disk, GPU or "CPU only"), workload tier picker — *Idle PC* / *Light
    Work* / *Heavy Work* — with a one-line plain-language description of what
    each does (max speed / balanced / minimal footprint via micro-batching +
    grad-accum + activation slicing).
  - **Calibrate this machine** (the one-time benchmark): runs the lab's engine
    (or a queue of engines the user selected) across rising model/context sizes,
    each micro-job stepping up until just below the measured memory ceiling
    (abort-before-crash guard), recording tokens/s, peak RAM and best-effort
    thermal readings; progress is live (engine i/n · context · tokens/s).
  - Outputs: **custom hardware profile** (saved, re-runnable) →
    **recommended max model size** for this machine, recommended batch/context
    per workload tier, and a **training-time estimator** card: for any
    (params × ratio × steps) it shows estimated wall time at each tier
    (e.g. "17.6K @ 20× · 120 steps ≈ 9 s (Idle) / 14 s (Heavy) on this machine").
  - Optimization plan card (the Agent's "reasoning" disclosure pattern): what the
    plan will do (thread count, SIMD tier used, micro-batch, grad-accum,
    activation slicing, RoPE-table & buffer preallocation) + *Apply* + *Export*.
- **04 Train & Telemetry** — the flagship screen:
  - **Neural activity toggle** (top-right ghost button, hidden by default):
    one click reveals the live *neural activity* strip above the curves —
    animated per-layer weight-drift tiles, activation heatmaps, gradient-norm
    sparkline and MoE expert-load bars, fed by the atomic-gated telemetry
    (0% hot-path cost while off). A deeper *Neural* sub-view (layer picker,
    16×16 heatmaps, router utilization) stays one more click away.
  - Headline numerals (SpaceGrotesk): Step x/total · Loss · Validation ·
    tokens/s · ETA. Controls: Start / Pause / Resume / Stop / Save now.
  - Loss & validation chart (EMA-smoothed per W&B practice; Linear toggle),
    LR + grad-norm sparklines below (primary metrics top, diagnostics below).
  - **Crash-safety line** (always visible, small): last checkpoint at step N ·
    bundle verified (sha256) · "close the app anytime — resume picks up here".
- **05 Evaluate & Playground** — streaming chat against the run's checkpoints
  (A/B compare two), temperature/top-p/top-k/rep-penalty/max-tokens + seed in
  the `Advanced` disclosure, and an *Export report* card.
- **06 Export** — artifacts card: `model.safetensors`, `optimizer.safetensors`
  (resume bundle), `resume_state.json`, `report.json` (full step-level record),
  `report.md` (human-readable: config, data provenance, hardware profile,
  curves summary, timings, seeds), `tokenizer.json`, provenance bundle
  (genesis/manifest). Copy paths + open folder buttons.

### 4.3 Runs

The rail's `RUNS · saved` list is the run manager: select, rename, delete,
resume. Selecting a run restores its full context (lab, stages, config,
history) — the topbar pill updates to name it. A run is a folder under
`archx_shared::storage::save_app("training", "run-<id>", …)` plus the
checkpoint files; every persisted byte goes through the app-scoped storage API.

## 5. Playground (top-level)

Checkpoint picker (any run's checkpoints), streaming chat, A/B compare,
sampling controls in disclosure, generation speed readout (tok/s). Same panel
language; no pipeline chrome.

## 6. Docs

Preserved as-is (topics, step-by-step content, code blocks). The rail entry and
its chrome match the new shell; only the container changes.

## 7. Settings

Sections (Agent settings-page pattern): **Hardware** (rescan, calibration
benchmark state, workload tier, optimization plan, GPU section only when a real
GPU exists), **Keys** (Hugging Face / Kaggle → OS vault, redacted, clear),
**Storage** (per-area wipes with explicit "left alone" statements),
**Compute** (Rayon thread count, auto from profile by default).

## 8. Motion & state

- Stage transitions: content swaps in place (no page teleport); the ribbon is
  the persistent orientation (HIG: every screen provides orientation).
- Running states: pulsing white dot on the ribbon node + rail run row; ETA
  counts down; pause flips the dot to `WARN` amber.
- Empty states follow the Agent's pattern (glyph, heading, one-line body, one
  primary action) — e.g. Train with no prepared data: "No dataset prepared ·
  Open Data to mix your first corpus · [Go to Data]".
- Errors are never silent: every blocked stage shows its reason inline; failed
  fetches/benchmarks show the stage, cause, and retry.
