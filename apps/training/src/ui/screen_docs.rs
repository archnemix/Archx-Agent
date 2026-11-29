//! Purpose: Clean, step-by-step Apple HIG in-app `Docs` guide — explains every configuration, how settings interact ("What Affects What"), and links directly to each `Setup` and `Train` surface.

use iced::widget::{column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill};

use archx_shared::style;

use crate::app::{App, DocsTopic, Message, PipelineStage};
use crate::views::{group_title, grouped_card, nav_row, segmented_bar};

pub fn view(app: &App) -> Element<'_, Message> {
    let topic = app.docs_topic;

    let tabs = segmented_bar(
        DocsTopic::ALL
            .into_iter()
            .map(|t| (t.label(), topic == t, Message::OpenDocsTopic(t)))
            .collect(),
    );

    let body: Element<'_, Message> = match topic {
        DocsTopic::QuickStart => quick_start_chapter(),
        DocsTopic::Datasets => datasets_chapter(),
        DocsTopic::ModelScaling => model_scaling_chapter(),
        DocsTopic::Tokenizers => tokenizers_chapter(),
        DocsTopic::HardwareModes => hardware_chapter(),
        DocsTopic::PauseResume => pause_resume_chapter(),
        DocsTopic::Troubleshooting => fixes_chapter(),
    };

    let content = column![body, space().height(40)]
        .spacing(18)
        .max_width(640)
        .padding([8, 24]);

    column![
        container(tabs)
            .width(Fill)
            .center_x(Fill)
            .padding([16, 20]),
        scrollable(container(content).width(Fill).center_x(Fill))
            .width(Fill)
            .height(Fill)
            .style(style::quiet_scroll),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

/// Numbered step row (`01` badge + bold title + crisp 1–2 sentence explanation).
fn step_item(
    num: &'static str,
    title: &'static str,
    detail: &'static str,
) -> Element<'static, Message> {
    container(
        row![
            container(
                text(num)
                    .size(11.5)
                    .font(style::STRONG)
                    .color(style::GREY),
            )
            .width(28),
            column![
                text(title)
                    .size(13.5)
                    .font(style::STRONG)
                    .color(style::WHITE),
                text(detail).size(12.5).color(style::GREY),
            ]
            .spacing(3)
            .width(Fill),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Start),
    )
    .width(Fill)
    .padding([11, 16])
    .into()
}

/// Cause-and-effect row (`Setting` on left -> `What It Affects` on right).
fn effect_item(
    setting: &'static str,
    impact: &'static str,
    detail: &'static str,
) -> Element<'static, Message> {
    container(
        column![
            row![
                text(setting)
                    .size(13.5)
                    .font(style::STRONG)
                    .color(style::WHITE)
                    .width(Fill),
                text(impact)
                    .size(12)
                    .font(style::LABEL)
                    .color(style::TEXT_2),
            ]
            .spacing(10)
            .align_y(Center),
            text(detail).size(12).color(style::GREY),
        ]
        .spacing(3),
    )
    .width(Fill)
    .padding([10, 16])
    .into()
}

// ── CHAPTER 1: QUICK START ───────────────────────────────────────────────────

fn quick_start_chapter() -> Element<'static, Message> {
    column![
        column![
            text("Step-by-Step Training Workflow")
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE),
            text("Follow these five steps in order for a clean, well-sized model run.")
                .size(13)
                .color(style::GREY),
        ]
        .spacing(4),
        column![
            group_title("5 Steps to Train"),
            grouped_card(vec![
                step_item(
                    "01",
                    "Combine Your Datasets (Setup › Data)",
                    "Check one or more built-in corpora or add Local, Hugging Face, Kaggle, or URL files. Watch Current Size (selected source) and Final Size (combined mix) update live.",
                ),
                step_item(
                    "02",
                    "Check Vocabulary & Token Count (Setup › Vocab)",
                    "Byte-Level BPE is pre-configured. Rebuild vocabulary after changing datasets so your exact corpus token count is measured.",
                ),
                step_item(
                    "03",
                    "Pick Model Category & Token Ratio (Setup › Model)",
                    "Select Transformer › Dense Decoder or Sparse MoE Decoder. Choose a Tokens / Param ratio (20× recommended) to automatically size the model to your combined dataset, then set your Steps.",
                ),
                step_item(
                    "04",
                    "Benchmark & Pick Workload Mode (Setup › Hardware)",
                    "Click Run Benchmark, then pick Idle PC (maximum speed), Light Work (everyday desktop balance), or Heavy Work (lowest CPU & RAM footprint).",
                ),
                step_item(
                    "05",
                    "Train Now — Pause & Resume Tomorrow (Train)",
                    "Start training on the Train page. Click Pause & Save anytime to write weights, optimizer momentum, and step progress to disk so you can close the app and resume tomorrow.",
                ),
            ]),
        ]
        .spacing(6),
        column![
            group_title("Jump To"),
            grouped_card(vec![
                nav_row(
                    "Step 1 · Combine Datasets",
                    "Setup › Data",
                    Message::SelectStage(PipelineStage::Data),
                ),
                nav_row(
                    "Step 3 · Model & Ratio Sizing",
                    "Setup › Model",
                    Message::SelectStage(PipelineStage::Architecture),
                ),
                nav_row(
                    "Step 4 · Benchmark & Workload Modes",
                    "Setup › Hardware",
                    Message::SelectStage(PipelineStage::Hardware),
                ),
                nav_row(
                    "Step 5 · Start or Resume Training",
                    "Train",
                    Message::SelectStage(PipelineStage::Train),
                ),
            ]),
        ]
        .spacing(6),
    ]
    .spacing(16)
    .into()
}

// ── CHAPTER 2: DATASETS ──────────────────────────────────────────────────────

fn datasets_chapter() -> Element<'static, Message> {
    column![
        column![
            text("Combining Multiple Datasets")
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE),
            text("Mix built-in corpora, local files, and remote datasets while tracking individual and combined sizes.")
                .size(13)
                .color(style::GREY),
        ]
        .spacing(4),
        column![
            group_title("How Dataset Mixing Works"),
            grouped_card(vec![
                step_item(
                    "01",
                    "Toggle Any Combination On or Off",
                    "Click ✓ beside any entry in Dataset Mix to include or exclude it. Clicking a dataset's name focuses it so Current Size and Current Docs inspect that single dataset.",
                ),
                step_item(
                    "02",
                    "Current Size vs Final Size",
                    "Current Size shows the exact byte size of the single dataset you clicked. Final Size and Final Tokens show the deduplicated, combined total across all enabled datasets.",
                ),
                step_item(
                    "03",
                    "Adjust Repeat Weights (1× to 5×)",
                    "Use − / + on any dataset row to oversample high-value data (for example 2× on Rust Code and 1× on Dialogues) without duplicating files on disk.",
                ),
                step_item(
                    "04",
                    "Add Local, Hugging Face, Kaggle, or URL Data",
                    "Choose External Type under Add External Source, enter the path or repo slug, and click Add to Mix. Private HF/Kaggle tokens are read securely from Setup › Vault.",
                ),
            ]),
        ]
        .spacing(6),
        column![
            group_title("What Affects What"),
            grouped_card(vec![
                effect_item(
                    "Final Tokens",
                    "Drives Auto Model Size",
                    "Adding more datasets increases Final Tokens, allowing a larger Transformer at the same 20× Tokens/Param ratio.",
                ),
                effect_item(
                    "Train Split %",
                    "Train vs Validation Accuracy",
                    "90% uses 90% of combined documents for weight updates and holds back 10% to measure true generalization.",
                ),
                effect_item(
                    "Deduplicate Across Mix",
                    "Prevents Memorization",
                    "Removes identical documents shared across multiple combined sources before splitting.",
                ),
                effect_item(
                    "Min / Max Length",
                    "Filters Noise & RAM Spikes",
                    "Drops empty fragments below Min Length and trims extreme outliers above Max Length.",
                ),
            ]),
        ]
        .spacing(6),
        grouped_card(vec![nav_row(
            "Open Dataset Combiner",
            "Setup › Data",
            Message::SelectStage(PipelineStage::Data),
        )]),
    ]
    .spacing(16)
    .into()
}

// ── CHAPTER 3: MODEL, RATIO & STEPS ──────────────────────────────────────────

fn model_scaling_chapter() -> Element<'static, Message> {
    column![
        column![
            text("Model Categories, Ratio Sizing & Steps")
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE),
            text("How Category -> Subcategory selection, Token-to-Parameter Ratio, and user-controlled Steps work together.")
                .size(13)
                .color(style::GREY),
        ]
        .spacing(4),
        column![
            group_title("Step-by-Step Sizing"),
            grouped_card(vec![
                step_item(
                    "01",
                    "Category -> Subcategory Hierarchy",
                    "Models are organized by Category first (Transformer enabled now; State Space, Diffusion, Vision, Audio, and Graph upcoming), then Subcategory (Dense Decoder vs Sparse MoE Decoder).",
                ),
                step_item(
                    "02",
                    "Active Ratio Resizing (Tokens ÷ Ratio = Model Size)",
                    "When Auto-Size Model from Ratio is on, picking 20× actively resizes Layers and Width so Parameters ≈ Final Train Tokens ÷ 20. If your dataset has fewer tokens, 20× makes the model smaller so it does not overfit.",
                ),
                step_item(
                    "03",
                    "Steps Stay Under Your Control",
                    "Changing the Ratio resizes the model architecture — it never overwrites your Steps. Use the Steps box directly or click 1 Pass / 3 Passes / 5 Passes to set how many times training cycles through your dataset.",
                ),
            ]),
        ]
        .spacing(6),
        column![
            group_title("What Every Model Setting Affects"),
            grouped_card(vec![
                effect_item(
                    "Tokens / Param Ratio",
                    "Model Parameter Count",
                    "5× builds a larger capacity-heavy model; 20× (Chinchilla sweet spot) balances size to dataset tokens; 40×–80× builds a compact, fast inference model.",
                ),
                effect_item(
                    "Dense vs Sparse MoE",
                    "Capacity per FLOP",
                    "Dense activates 100% of weights per token. Sparse MoE splits FFN layers into N experts and routes each token to Top-k, increasing knowledge capacity at lower compute cost.",
                ),
                effect_item(
                    "Layers & Width (d_model)",
                    "Reasoning Depth & RAM",
                    "Layers add compositional depth (linear RAM/compute cost). Width increases representation dimensions (quadratic parameter & compute growth).",
                ),
                effect_item(
                    "Heads & KV Heads (GQA)",
                    "Attention Expressiveness & KV Cache",
                    "Fewer KV Heads than Query Heads enables Grouped-Query Attention, shrinking Playground inference memory and speeding up decoding.",
                ),
                effect_item(
                    "Context (seq_len)",
                    "Prompt Window & Activation RAM",
                    "Longer context lets the model attend across larger passages, increasing per-step activation memory and tokens processed per step.",
                ),
                effect_item(
                    "Steps & Learning Rate",
                    "Convergence Quality",
                    "Steps control total gradient updates. Smaller models tolerate higher LR (0.002–0.003); wider/deeper models need gentler LR (0.0003–0.001) with Cosine decay.",
                ),
            ]),
        ]
        .spacing(6),
        grouped_card(vec![nav_row(
            "Open Model & Ratio Setup",
            "Setup › Model",
            Message::SelectStage(PipelineStage::Architecture),
        )]),
    ]
    .spacing(16)
    .into()
}

// ── CHAPTER 4: TOKENIZERS ────────────────────────────────────────────────────

fn tokenizers_chapter() -> Element<'static, Message> {
    column![
        column![
            text("Tokenizer & Vocabulary Guide")
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE),
            text("How text becomes token IDs — and how vocabulary choices change embedding RAM and sequence speed.")
                .size(13)
                .color(style::GREY),
        ]
        .spacing(4),
        column![
            group_title("What Affects What"),
            grouped_card(vec![
                effect_item(
                    "Algorithm (BPE / WordPiece / Unigram / Char)",
                    "Compression (chars/token)",
                    "Byte-Level BPE handles any UTF-8 text and code with zero <unk> tokens. Char-Level uses tiny vocabularies (~96) ideal for micro datasets.",
                ),
                effect_item(
                    "Vocab Size",
                    "Embedding Table Parameters",
                    "Embedding parameters equal Vocab Size × Width (d_model). On small datasets (<100K tokens), keep Vocab Size compact (256–1,024) so every token ID gets trained.",
                ),
                effect_item(
                    "Sequence Packing",
                    "Zero Wasted Padding",
                    "Concatenates documents with BOS/EOS separators so 100% of every seq_len window trains real tokens instead of <pad>.",
                ),
                effect_item(
                    "Digit Policy (Single / 3-Digit / Whole)",
                    "Arithmetic Accuracy",
                    "Splitting digits individually (1-9-8-4) makes addition and multiplication dramatically easier for small Transformers to learn.",
                ),
            ]),
        ]
        .spacing(6),
        grouped_card(vec![nav_row(
            "Open Tokenizer Setup",
            "Setup › Vocab",
            Message::SelectStage(PipelineStage::Tokenizer),
        )]),
    ]
    .spacing(16)
    .into()
}

// ── CHAPTER 5: HARDWARE & 3 WORKLOAD MODES ───────────────────────────────────

fn hardware_chapter() -> Element<'static, Message> {
    column![
        column![
            text("Hardware Benchmark & 3 Workload Setups")
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE),
            text("Calibrate your real CPU (and real GPU when physically present) into three instant resource profiles.")
                .size(13)
                .color(style::GREY),
        ]
        .spacing(4),
        column![
            group_title("The 3 Workload Setups"),
            grouped_card(vec![
                step_item(
                    "01",
                    "Idle PC — Maximum Throughput",
                    "Uses ~90% of logical CPU threads (or hardware GPU when present), larger micro-batches, and zero pacing pauses. Best when stepping away from your PC.",
                ),
                step_item(
                    "02",
                    "Light Work — Everyday Desktop Balance",
                    "Uses ~50% of CPU threads and balanced micro-batches with 2× gradient accumulation so browsing, coding, and office apps stay snappy.",
                ),
                step_item(
                    "03",
                    "Heavy Work — Minimal Resource Footprint, Solid Speed",
                    "Uses ~25% of CPU threads, compact micro-batches with 4× gradient accumulation, activation memory slicing, and brief inter-step yields so heavy background builds, IDEs, or renders never stutter — while keeping the exact same effective batch math!",
                ),
            ]),
        ]
        .spacing(6),
        column![
            group_title("Hardware Controls Explained"),
            grouped_card(vec![
                effect_item(
                    "Real-GPU-Only Rule",
                    "Zero Fake Simulators",
                    "GPU targets and GPU metrics appear if and only if a physical discrete or integrated GPU adapter is detected on your machine.",
                ),
                effect_item(
                    "Micro-Batch × Grad Accumulation",
                    "Same Math, Less RAM",
                    "Batch 4 × Accum 4 computes the exact same 16-sequence gradient update as Batch 16 × Accum 1 while cutting activation memory by ~75%.",
                ),
                effect_item(
                    "Activation Memory Slicing",
                    "Lower Peak RAM",
                    "Slices vocabulary projection chunks and reduces peak memory buffers with minimal throughput overhead.",
                ),
            ]),
        ]
        .spacing(6),
        grouped_card(vec![nav_row(
            "Open Hardware & Benchmark",
            "Setup › Hardware",
            Message::SelectStage(PipelineStage::Hardware),
        )]),
    ]
    .spacing(16)
    .into()
}

// ── CHAPTER 6: PAUSE TONIGHT & RESUME TOMORROW ───────────────────────────────

fn pause_resume_chapter() -> Element<'static, Message> {
    column![
        column![
            text("Pause Tonight & Resume Tomorrow")
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE),
            text("Close Archx Training anytime after pausing and continue from the exact step tomorrow.")
                .size(13)
                .color(style::GREY),
        ]
        .spacing(4),
        column![
            group_title("Step-by-Step"),
            grouped_card(vec![
                step_item(
                    "01",
                    "Click Pause & Save During Training",
                    "At the end of the current step, Archx writes your model weights, AdamW/Lion optimizer momentum buffers, learning-rate schedule step, shuffled batch cursor, and loss curve to your run's resume/ folder.",
                ),
                step_item(
                    "02",
                    "Close the App Safely",
                    "Once the banner confirms your resume state is saved, you can quit Archx Training or shut down your PC.",
                ),
                step_item(
                    "03",
                    "Click Resume Training Tomorrow",
                    "Reopen Archx Training — your run displays Resume Training · Step X / Y on the Train page and restores your previous loss curve seamlessly. Clicking Start Over clears the saved state if you want a fresh run.",
                ),
            ]),
        ]
        .spacing(6),
        grouped_card(vec![nav_row(
            "Go to Train Page",
            "Train",
            Message::SelectStage(PipelineStage::Train),
        )]),
    ]
    .spacing(16)
    .into()
}

// ── CHAPTER 7: FIXES ─────────────────────────────────────────────────────────

fn fixes_chapter() -> Element<'static, Message> {
    column![
        column![
            text("Common Fixes")
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE),
            text("Quick adjustments when loss, memory, or desktop responsiveness need tuning.")
                .size(13)
                .color(style::GREY),
        ]
        .spacing(4),
        grouped_card(vec![
            effect_item(
                "Validation loss rises while train loss drops",
                "Overfitting",
                "Increase Tokens / Param ratio from 5× to 20×–40× (makes model smaller), add another dataset in Setup › Data, or enable Deduplicate.",
            ),
            effect_item(
                "Loss spikes or hits NaN",
                "Step Too Aggressive",
                "Keep NaN Rollback enabled, enable QK-Norm in Setup › Model › Advanced, or lower Learning Rate from 0.0030 to 0.0010.",
            ),
            effect_item(
                "PC feels busy during background tasks",
                "High Thread Contention",
                "Switch the top-right pill on Train (or Setup › Hardware) to Heavy Work — drops CPU threads to ~25% and slices peak RAM immediately.",
            ),
            effect_item(
                "Playground replies repeat words",
                "Under-trained or Greedy Decode",
                "Train for 3 Passes over your dataset mix, or raise Repetition Penalty and Temperature slightly in Playground.",
            ),
        ]),
    ]
    .spacing(16)
    .into()
}
