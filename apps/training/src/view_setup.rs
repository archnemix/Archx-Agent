//! Purpose: Apple macOS `FormStyle.grouped` Setup surface — centered segmented tabs, single-line right-aligned form rows, zero redundant prose, and progressive `Advanced` disclosure.

use iced::widget::{button, column, container, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use zeroize::Zeroizing;

use archx_shared::{storage, style};

use crate::app::{
    APP_ID, AREA_JOURNAL, AREA_RUNS, AREA_SETTINGS, App, Message, OpenPicker, PipelineStage,
    RedactedInput, Surface,
};
use crate::config::{
    ActivationKind, ComputeTarget, DatasetSource, DigitPolicy, EmbedScaleMode, InitDist,
    LrSchedule, NormKind, NormPlacement, OptimizerKind, PosEncoding, PreTokenizeMode,
    PrecisionMode, Preset, ResidualScaleMode, RopeScalingMode, Routing, TokenizerKind, UnicodeNorm,
    format_count, format_size_mb,
};
use crate::hardware::ReferenceHardwarePreset;
use crate::rng::PrngAlgorithm;
use crate::views::{
    banner_notice, disclosure_row, group_footer, group_title, grouped_card, metric_strip,
    picker_row, pill_choice_row, segmented_bar, stat_row, stepper_row, surface_card, toggle_row,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Data,
    Vocab,
    Model,
    Hardware,
    Seeds,
    Vault,
}

impl Tab {
    fn from_app(app: &App) -> Self {
        if app.surface == Surface::Settings {
            return Self::Vault;
        }
        match app.stage {
            PipelineStage::Data => Self::Data,
            PipelineStage::Tokenizer => Self::Vocab,
            PipelineStage::Architecture | PipelineStage::Train => Self::Model,
            PipelineStage::Hardware => Self::Hardware,
            PipelineStage::Repro => Self::Seeds,
        }
    }
}

pub fn view(app: &App) -> Element<'_, Message> {
    let tab = Tab::from_app(app);

    let tabs = segmented_bar(vec![
        (
            "Data",
            tab == Tab::Data,
            Message::SelectStage(PipelineStage::Data),
        ),
        (
            "Vocab",
            tab == Tab::Vocab,
            Message::SelectStage(PipelineStage::Tokenizer),
        ),
        (
            "Model",
            tab == Tab::Model,
            Message::SelectStage(PipelineStage::Architecture),
        ),
        (
            "Hardware",
            tab == Tab::Hardware,
            Message::SelectStage(PipelineStage::Hardware),
        ),
        (
            "Seeds",
            tab == Tab::Seeds,
            Message::SelectStage(PipelineStage::Repro),
        ),
        (
            "Vault",
            tab == Tab::Vault,
            Message::OpenSurface(Surface::Settings),
        ),
    ]);

    let section: Element<'_, Message> = match tab {
        Tab::Data => data_tab(app),
        Tab::Vocab => vocab_tab(app),
        Tab::Model => model_tab(app),
        Tab::Hardware => hardware_tab(app),
        Tab::Seeds => seeds_tab(app),
        Tab::Vault => vault_tab(app),
    };

    let form = column![banner_notice(app), section]
        .spacing(16)
        .max_width(580)
        .width(Fill)
        .padding([8, 24]);

    column![
        container(tabs).width(Fill).center_x(Fill).padding([16, 20]),
        scrollable(
            container( column![form, space().height(36)] )
                .width(Fill)
                .center_x(Fill),
        )
        .width(Fill)
        .height(Fill)
        .style(style::quiet_scroll),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn input_row<'a>(
    label: &'static str,
    placeholder: &'static str,
    val: &'a str,
    width: u32,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    container(
        row![
            text(label).size(13.5).color(style::WHITE).width(Fill),
            text_input(placeholder, val)
                .on_input(on_input)
                .padding([6, 10])
                .size(13)
                .width(width)
                .style(style::composer_input),
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([7, 16])
    .into()
}

fn action_row(
    label: &'static str,
    sub: String,
    btn_label: &'static str,
    msg: Option<Message>,
) -> Element<'static, Message> {
    container(
        row![
            text(label).size(13.5).color(style::WHITE),
            text(sub).size(12.5).color(style::GREY).width(Fill),
            button(text(btn_label).size(12.5).font(style::LABEL))
                .padding([5, 12])
                .on_press_maybe(msg)
                .style(style::control_button),
        ]
        .spacing(10)
        .align_y(Center),
    )
    .width(Fill)
    .padding([8, 16])
    .into()
}

// ── 1. DATA ──────────────────────────────────────────────────────────────────

fn data_tab(app: &App) -> Element<'_, Message> {
    let ds_cfg = &app.cfg.dataset;
    let options = DatasetSource::ALL
        .into_iter()
        .map(|s| {
            (
                s.label().to_owned(),
                String::new(),
                ds_cfg.source == s,
                Message::SelectDatasetSource(s),
            )
        })
        .collect();

    let mut rows: Vec<Element<'_, Message>> = vec![picker_row(
        "Source",
        OpenPicker::DatasetSource,
        app.open_picker,
        ds_cfg.source.label(),
        options,
    )];

    match ds_cfg.source {
        DatasetSource::LocalPath => rows.push(input_row(
            "Path",
            "/path/to/corpus.jsonl",
            &ds_cfg.local_path,
            280,
            Message::EditLocalPath,
        )),
        DatasetSource::HuggingFaceHub => {
            rows.push(input_row(
                "Repository",
                "owner/dataset",
                &ds_cfg.hf_repo,
                240,
                Message::EditHfRepo,
            ));
            rows.push(input_row(
                "Split",
                "train",
                &ds_cfg.hf_split,
                140,
                Message::EditHfSplit,
            ));
        }
        DatasetSource::KaggleDataset => {
            rows.push(input_row(
                "Dataset",
                "owner/slug",
                &ds_cfg.kaggle_slug,
                240,
                Message::EditKaggleSlug,
            ));
            rows.push(input_row(
                "File",
                "train.jsonl",
                &ds_cfg.kaggle_file,
                180,
                Message::EditKaggleFile,
            ));
        }
        DatasetSource::CustomUrl => rows.push(input_row(
            "URL",
            "https://…",
            &ds_cfg.custom_url,
            280,
            Message::EditCustomUrl,
        )),
        _ => {}
    }

    let status = match &app.dataset {
        Some(ds) => format!(
            "{} train · {} val · ~{} tok",
            ds.train_docs.len(),
            ds.val_docs.len(),
            format_count(app.estimated_corpus_tokens().unwrap_or(0))
        ),
        None => "Unloaded".to_owned(),
    };

    rows.push(action_row(
        "Corpus",
        status,
        if app.dataset_busy { "Loading…" } else { "Reload" },
        (!app.dataset_busy).then_some(Message::PrepareDataset),
    ));

    let sample: Element<'_, Message> = if let Some(first) =
        app.dataset.as_ref().and_then(|d| d.train_docs.first())
    {
        column![
            group_title("Preview"),
            surface_card(text(first.clone()).size(12.5).color(style::GREY)),
        ]
        .spacing(6)
        .into()
    } else {
        space().height(0).into()
    };

    let adv: Element<'_, Message> = if app.advanced_open {
        grouped_card(vec![
            stepper_row(
                "Train Split",
                format!("{}%", ds_cfg.train_pct),
                Message::AdjustTrainSplit(-5),
                Message::AdjustTrainSplit(5),
            ),
            toggle_row("Deduplicate", ds_cfg.deduplicate, Message::ToggleDeduplicate),
            input_row("Min Length", "8", &app.min_chars_input, 110, Message::EditMinChars),
            input_row("Max Length", "8000", &app.max_chars_input, 110, Message::EditMaxChars),
            input_row("Shuffle Seed", "42", &app.shuffle_seed_input, 110, Message::EditShuffleSeed),
            input_row("Text Column", "text", &ds_cfg.text_field, 150, Message::EditTextField),
            input_row("Prompt Column", "prompt", &ds_cfg.prompt_field, 150, Message::EditPromptField),
            input_row("Reply Column", "response", &ds_cfg.response_field, 150, Message::EditResponseField),
        ])
    } else {
        space().height(0).into()
    };

    column![
        column![group_title("Dataset"), grouped_card(rows)].spacing(6),
        sample,
        disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
        adv,
    ]
    .spacing(16)
    .into()
}

// ── 2. VOCAB ─────────────────────────────────────────────────────────────────

fn vocab_tab(app: &App) -> Element<'_, Message> {
    let tk_cfg = &app.cfg.tokenizer;
    let options = TokenizerKind::ALL
        .into_iter()
        .map(|k| {
            (
                k.label().to_owned(),
                k.family_badge().to_owned(),
                tk_cfg.kind == k,
                Message::SelectTokenizerKind(k),
            )
        })
        .collect();

    let size_or_path: Element<'_, Message> = if tk_cfg.kind == TokenizerKind::PretrainedFile {
        input_row(
            "File",
            "/path/to/tokenizer.json",
            &tk_cfg.pretrained_path,
            260,
            Message::EditPretrainedTokenizerPath,
        )
    } else {
        stepper_row(
            "Vocab Size",
            tk_cfg.vocab_size.to_string(),
            Message::AdjustVocabSize(-64),
            Message::AdjustVocabSize(64),
        )
    };

    let built_str = app
        .tokenizer
        .as_ref()
        .map(|_| format!("{} tokens · {:.2} ch/tok", app.tokenizer_preview.tokens.len(), app.tokenizer_preview.chars_per_token))
        .unwrap_or_else(|| "Not built".to_owned());

    let tokens_str: String = app
        .tokenizer_preview
        .tokens
        .iter()
        .take(24)
        .map(|(_, tok)| format!("[{tok}]"))
        .collect::<Vec<_>>()
        .join(" ");

    let adv: Element<'_, Message> = if app.advanced_open {
        let mut arena_rows: Vec<Element<'_, Message>> = Vec::new();
        for r in &app.tokenizer_arena {
            arena_rows.push(action_row(
                r.kind.family_badge(),
                format!("{} vocab · {:.2} ch/tok", r.actual_vocab_size, r.chars_per_token),
                "Select",
                Some(Message::SelectTokenizerKind(r.kind)),
            ));
        }

        column![
            grouped_card(vec![
                pill_choice_row(
                    "Boundaries",
                    vec![
                        ("GPT-4", tk_cfg.pre_tokenize == PreTokenizeMode::Gpt4Regex, Message::SelectPreTokenize(PreTokenizeMode::Gpt4Regex)),
                        ("Words", tk_cfg.pre_tokenize == PreTokenizeMode::WhitespacePunct, Message::SelectPreTokenize(PreTokenizeMode::WhitespacePunct)),
                        ("Code", tk_cfg.pre_tokenize == PreTokenizeMode::CodeIndentAware, Message::SelectPreTokenize(PreTokenizeMode::CodeIndentAware)),
                        ("Raw", tk_cfg.pre_tokenize == PreTokenizeMode::RawStream, Message::SelectPreTokenize(PreTokenizeMode::RawStream)),
                    ],
                ),
                pill_choice_row(
                    "Digits",
                    vec![
                        ("Single", tk_cfg.digit_policy == DigitPolicy::IndividualDigits, Message::SelectDigitPolicy(DigitPolicy::IndividualDigits)),
                        ("3-Digit", tk_cfg.digit_policy == DigitPolicy::ChunksOf3, Message::SelectDigitPolicy(DigitPolicy::ChunksOf3)),
                        ("Whole", tk_cfg.digit_policy == DigitPolicy::WholeNumbers, Message::SelectDigitPolicy(DigitPolicy::WholeNumbers)),
                    ],
                ),
                pill_choice_row(
                    "Unicode",
                    vec![
                        ("Lossless", tk_cfg.normalization == UnicodeNorm::None, Message::SelectUnicodeNorm(UnicodeNorm::None)),
                        ("Clean", tk_cfg.normalization == UnicodeNorm::CleanWhitespace, Message::SelectUnicodeNorm(UnicodeNorm::CleanWhitespace)),
                        ("Lower", tk_cfg.normalization == UnicodeNorm::Lowercase, Message::SelectUnicodeNorm(UnicodeNorm::Lowercase)),
                    ],
                ),
                stepper_row(
                    "Subword Dropout",
                    format!("{:.2}", tk_cfg.subword_dropout),
                    Message::AdjustSubwordDropout(-0.02),
                    Message::AdjustSubwordDropout(0.02),
                ),
                toggle_row("Byte Fallback", tk_cfg.byte_fallback, Message::ToggleByteFallback),
                input_row(
                    "Special Tokens",
                    "<think>,</think>",
                    &tk_cfg.custom_special_tokens,
                    220,
                    Message::EditCustomSpecials,
                ),
            ]),
            column![group_title("Comparison"), grouped_card(arena_rows)].spacing(6),
        ]
        .spacing(16)
        .into()
    } else {
        space().height(0).into()
    };

    column![
        column![
            group_title("Tokenizer"),
            grouped_card(vec![
                picker_row(
                    "Algorithm",
                    OpenPicker::TokenizerKind,
                    app.open_picker,
                    tk_cfg.kind.label(),
                    options,
                ),
                size_or_path,
                toggle_row(
                    "Sequence Packing",
                    tk_cfg.sequence_packing,
                    Message::ToggleSequencePacking,
                ),
                action_row("Vocabulary", built_str, "Rebuild", Some(Message::BuildTokenizer)),
            ]),
        ]
        .spacing(6),
        column![
            group_title("Sample"),
            surface_card(
                column![
                    text_input("Sample text…", &app.tokenizer_sample)
                        .on_input(Message::EditTokenizerSample)
                        .padding([7, 10])
                        .size(13)
                        .style(style::composer_input),
                    text(tokens_str).size(12).color(style::GREY),
                ]
                .spacing(10),
            ),
        ]
        .spacing(6),
        disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
        adv,
    ]
    .spacing(16)
    .into()
}

// ── 3. MODEL ─────────────────────────────────────────────────────────────────

fn model_tab(app: &App) -> Element<'_, Message> {
    let m = &app.cfg.model;
    let h = &app.cfg.hyper;
    let sz = app.cfg.predict_sizes();
    let ratio = app.cfg.token_param_ratio(app.estimated_corpus_tokens());

    let preset_opts = Preset::ALL
        .into_iter()
        .map(|p| {
            (
                p.label().to_owned(),
                String::new(),
                app.cfg.preset == p,
                Message::SelectPreset(p),
            )
        })
        .collect();

    let opt_opts = OptimizerKind::ALL
        .into_iter()
        .map(|o| {
            (
                o.label().to_owned(),
                String::new(),
                h.optimizer == o,
                Message::SelectOptimizer(o),
            )
        })
        .collect();

    let sched_opts = LrSchedule::ALL
        .into_iter()
        .map(|s| {
            (
                s.label().to_owned(),
                String::new(),
                h.lr_schedule == s,
                Message::SelectLrSchedule(s),
            )
        })
        .collect();

    let mut arch_rows: Vec<Element<'_, Message>> = vec![
        picker_row(
            "Preset",
            OpenPicker::ModelPreset,
            app.open_picker,
            app.cfg.preset.label(),
            preset_opts,
        ),
        toggle_row(
            "Mixture of Experts",
            m.routing == Routing::MoE,
            Message::SelectRouting(if m.routing == Routing::MoE {
                Routing::Dense
            } else {
                Routing::MoE
            }),
        ),
        stepper_row(
            "Layers",
            m.n_layers.to_string(),
            Message::AdjustLayers(-1),
            Message::AdjustLayers(1),
        ),
        stepper_row(
            "Width",
            m.d_model.to_string(),
            Message::AdjustDModel(-1),
            Message::AdjustDModel(1),
        ),
        stepper_row(
            "Heads",
            m.n_heads.to_string(),
            Message::AdjustHeads(-1),
            Message::AdjustHeads(1),
        ),
        stepper_row(
            "Context",
            m.seq_len.to_string(),
            Message::AdjustSeqLen(-32),
            Message::AdjustSeqLen(32),
        ),
    ];

    if m.routing == Routing::MoE {
        arch_rows.push(stepper_row(
            "Experts",
            m.moe.n_experts.to_string(),
            Message::AdjustExperts(-1),
            Message::AdjustExperts(1),
        ));
        arch_rows.push(stepper_row(
            "Top-k",
            m.moe.top_k.to_string(),
            Message::AdjustTopK(-1),
            Message::AdjustTopK(1),
        ));
    }

    let mut ratio_choices: Vec<(&'static str, bool, Message)> = [
        (2.0, "2×"),
        (10.0, "10×"),
        (20.0, "20×"),
        (40.0, "40×"),
    ]
    .into_iter()
    .map(|(v, lbl)| {
        let on = (ratio.tokens_per_param - v).abs() < (v * 0.18).max(0.8);
        (lbl, on, Message::ApplyTokensPerParamRatio(v))
    })
    .collect();
    ratio_choices.push(("Auto", false, Message::AutoSizeModelToDataset));

    let adv: Element<'_, Message> = if app.advanced_open {
        grouped_card(vec![
            stepper_row(
                "KV Heads",
                m.n_kv_heads.to_string(),
                Message::AdjustKvHeads(-1),
                Message::AdjustKvHeads(1),
            ),
            stepper_row(
                "FFN Width",
                m.d_ff.to_string(),
                Message::AdjustDff(-64),
                Message::AdjustDff(64),
            ),
            pill_choice_row(
                "Norm",
                NormKind::ALL
                    .into_iter()
                    .map(|n| (n.label(), m.norm == n, Message::SelectNorm(n)))
                    .collect(),
            ),
            pill_choice_row(
                "Placement",
                vec![
                    ("Pre", m.norm_placement == NormPlacement::PreNorm, Message::SelectNormPlacement(NormPlacement::PreNorm)),
                    ("Post", m.norm_placement == NormPlacement::PostNorm, Message::SelectNormPlacement(NormPlacement::PostNorm)),
                    ("Sandwich", m.norm_placement == NormPlacement::SandwichNorm, Message::SelectNormPlacement(NormPlacement::SandwichNorm)),
                ],
            ),
            pill_choice_row(
                "Activation",
                ActivationKind::ALL
                    .into_iter()
                    .map(|a| (a.label(), m.activation == a, Message::SelectActivation(a)))
                    .collect(),
            ),
            pill_choice_row(
                "Position",
                vec![
                    ("RoPE", m.pos_encoding == PosEncoding::RoPE, Message::SelectPosEncoding(PosEncoding::RoPE)),
                    ("Sine", m.pos_encoding == PosEncoding::Sinusoidal, Message::SelectPosEncoding(PosEncoding::Sinusoidal)),
                    ("Learned", m.pos_encoding == PosEncoding::Learned, Message::SelectPosEncoding(PosEncoding::Learned)),
                    ("None", m.pos_encoding == PosEncoding::None, Message::SelectPosEncoding(PosEncoding::None)),
                ],
            ),
            pill_choice_row(
                "RoPE Scale",
                vec![
                    ("1×", m.rope_scaling == RopeScalingMode::None, Message::SelectRopeScaling(RopeScalingMode::None)),
                    ("2×", m.rope_scaling == RopeScalingMode::Linear2x, Message::SelectRopeScaling(RopeScalingMode::Linear2x)),
                    ("4×", m.rope_scaling == RopeScalingMode::Linear4x, Message::SelectRopeScaling(RopeScalingMode::Linear4x)),
                    ("NTK", m.rope_scaling == RopeScalingMode::NtkDynamic, Message::SelectRopeScaling(RopeScalingMode::NtkDynamic)),
                ],
            ),
            pill_choice_row(
                "Init",
                vec![
                    ("Normal", m.init_dist == InitDist::Normal, Message::SelectInitDist(InitDist::Normal)),
                    ("Trunc", m.init_dist == InitDist::TruncatedNormal, Message::SelectInitDist(InitDist::TruncatedNormal)),
                    ("Xavier", m.init_dist == InitDist::XavierUniform, Message::SelectInitDist(InitDist::XavierUniform)),
                    ("Kaiming", m.init_dist == InitDist::KaimingNormal, Message::SelectInitDist(InitDist::KaimingNormal)),
                ],
            ),
            pill_choice_row(
                "Embed Scale",
                vec![
                    ("1×", m.embed_scale == EmbedScaleMode::One, Message::SelectEmbedScale(EmbedScaleMode::One)),
                    ("√d", m.embed_scale == EmbedScaleMode::SqrtDModel, Message::SelectEmbedScale(EmbedScaleMode::SqrtDModel)),
                ],
            ),
            pill_choice_row(
                "Residual Scale",
                vec![
                    ("1×", m.residual_scale_mode == ResidualScaleMode::Standard, Message::SelectResidualScaleMode(ResidualScaleMode::Standard)),
                    ("1/√2L", m.residual_scale_mode == ResidualScaleMode::Gpt2DepthScaled, Message::SelectResidualScaleMode(ResidualScaleMode::Gpt2DepthScaled)),
                    ("μP", m.residual_scale_mode == ResidualScaleMode::MuPWidthScaled, Message::SelectResidualScaleMode(ResidualScaleMode::MuPWidthScaled)),
                ],
            ),
            toggle_row("Tie Embeddings", m.tie_embeddings, Message::ToggleTieEmbeddings),
            toggle_row("QK-Norm", m.qk_norm, Message::ToggleQkNorm),
            toggle_row("NaN Rollback", h.nan_rollback, Message::ToggleNanRollback),
            input_row("Learning Rate", "0.0030", &app.lr_input, 110, Message::EditLearningRate),
            input_row("Weight Decay", "0.010", &app.weight_decay_input, 110, Message::EditWeightDecay),
            input_row("Grad Clip", "1.00", &app.grad_clip_input, 110, Message::EditGradClip),
        ])
    } else {
        space().height(0).into()
    };

    column![
        metric_strip([
            ("Parameters", format_count(sz.total_params)),
            ("Safetensors", format_size_mb(sz.fp32_safetensors_mb)),
            ("4-Bit", format_size_mb(sz.int4_quant_mb)),
            ("Peak RAM", format_size_mb(sz.peak_train_ram_mb)),
        ]),
        column![group_title("Architecture"), grouped_card(arch_rows)].spacing(6),
        column![
            group_title("Scale"),
            grouped_card(vec![
                pill_choice_row("Tokens / Param", ratio_choices),
                input_row("Steps", "120", &app.steps_input, 110, Message::EditTotalSteps),
                picker_row(
                    "Optimizer",
                    OpenPicker::Optimizer,
                    app.open_picker,
                    h.optimizer.label(),
                    opt_opts,
                ),
                picker_row(
                    "Schedule",
                    OpenPicker::LrSchedule,
                    app.open_picker,
                    h.lr_schedule.label(),
                    sched_opts,
                ),
            ]),
            group_footer(format!(
                "{:.1} tokens/param · {} scheduled tokens · {} FP16",
                ratio.tokens_per_param,
                format_count(ratio.scheduled_tokens),
                format_size_mb(sz.fp16_bf16_mb)
            )),
        ]
        .spacing(6),
        disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
        adv,
    ]
    .spacing(16)
    .into()
}

// ── 4. HARDWARE ──────────────────────────────────────────────────────────────

fn hardware_tab(app: &App) -> Element<'_, Message> {
    let hw = &app.hardware;
    let exec = &app.cfg.hardware_exec;
    let ps = &app.optimization_plan.summary;

    let preset_options = ReferenceHardwarePreset::ALL
        .into_iter()
        .map(|p| {
            (
                p.label().to_owned(),
                String::new(),
                app.hw_preset == p,
                Message::SelectReferenceHardwarePreset(p),
            )
        })
        .collect();

    let target_choices = vec![
        (
            "Auto",
            exec.target == ComputeTarget::Auto,
            Message::SelectComputeTarget(ComputeTarget::Auto),
        ),
        (
            "CPU",
            exec.target == ComputeTarget::CpuSimd,
            Message::SelectComputeTarget(ComputeTarget::CpuSimd),
        ),
        (
            "GPU",
            exec.target == ComputeTarget::GpuWgsl,
            Message::SelectComputeTarget(ComputeTarget::GpuWgsl),
        ),
    ];

    let prec_choices = vec![
        (
            "FP32",
            exec.precision == PrecisionMode::Fp32Exact,
            Message::SelectPrecisionMode(PrecisionMode::Fp32Exact),
        ),
        (
            "BF16",
            exec.precision == PrecisionMode::Bf16Mixed,
            Message::SelectPrecisionMode(PrecisionMode::Bf16Mixed),
        ),
        (
            "FP16",
            exec.precision == PrecisionMode::Fp16WgslMixed,
            Message::SelectPrecisionMode(PrecisionMode::Fp16WgslMixed),
        ),
    ];

    let device_short = if ps.resolved_device_label.starts_with("GPU") {
        "GPU"
    } else {
        "CPU"
    };

    let adv: Element<'_, Message> = if app.advanced_open {
        let bench_val = match &app.compute_benchmark {
            Some(b) => format!("{:.1} GFLOP/s CPU · {}", b.cpu_gflops, b.recommended_winner),
            None => "Not run".to_owned(),
        };
        grouped_card(vec![
            stat_row("CPU", hw.cpu.brand.clone()),
            stat_row("SIMD", hw.cpu.simd_tier().to_owned()),
            action_row("Benchmark", bench_val, "Run", Some(Message::RunComputeBenchmark)),
            action_row(
                "Plan",
                "optimization_plan.toml".to_owned(),
                "Export",
                Some(Message::ExportOptimizationScript),
            ),
        ])
    } else {
        space().height(0).into()
    };

    column![
        metric_strip([
            ("Device", device_short.to_owned()),
            ("Cores", hw.cpu.logical_cores.to_string()),
            ("Peak RAM", format_size_mb(ps.estimated_peak_mb)),
            ("Budget", format!("{:.1} GB", ps.device_budget_mb / 1024.0)),
        ]),
        column![
            group_title("Compute"),
            grouped_card(vec![
                picker_row(
                    "Profile",
                    OpenPicker::HardwarePreset,
                    app.open_picker,
                    app.hw_preset.label(),
                    preset_options,
                ),
                pill_choice_row("Target", target_choices),
                pill_choice_row("Precision", prec_choices),
                stepper_row(
                    "Threads",
                    app.cfg.hyper.compute_threads.to_string(),
                    Message::AdjustComputeThreads(-1),
                    Message::AdjustComputeThreads(1),
                ),
                stepper_row(
                    "Batch Size",
                    app.cfg.hyper.batch_size.to_string(),
                    Message::AdjustBatchSize(-1),
                    Message::AdjustBatchSize(1),
                ),
                stepper_row(
                    "Grad Accum",
                    format!("{}×", app.cfg.hyper.grad_accum_steps),
                    Message::AdjustGradAccum(-1),
                    Message::AdjustGradAccum(1),
                ),
                toggle_row(
                    "Activation Slicing",
                    exec.activation_checkpointing,
                    Message::ToggleActivationCheckpointing,
                ),
                toggle_row(
                    "Tile-Align Vocab",
                    exec.pad_vocab_for_hardware,
                    Message::ToggleHardwareVocabPad,
                ),
                action_row(
                    "Optimize",
                    format!("{:.0}% headroom", ps.headroom_pct),
                    "Auto-Tune",
                    Some(Message::ApplyHardwareOptimizationPlan),
                ),
            ]),
        ]
        .spacing(6),
        disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
        adv,
    ]
    .spacing(16)
    .into()
}

// ── 5. SEEDS ─────────────────────────────────────────────────────────────────

fn seeds_tab(app: &App) -> Element<'_, Message> {
    let seeds = &app.cfg.seeds;
    let prng_opts = PrngAlgorithm::ALL
        .into_iter()
        .map(|a| {
            (
                a.label().to_owned(),
                String::new(),
                seeds.algorithm == a,
                Message::SelectPrngAlgorithm(a),
            )
        })
        .collect();

    let adv: Element<'_, Message> = if app.advanced_open {
        let sha_short = app
            .genesis_report
            .as_ref()
            .map(|r| r.sha256_hex.chars().take(16).collect::<String>())
            .unwrap_or_else(|| "—".to_owned());

        grouped_card(vec![
            picker_row(
                "PRNG",
                OpenPicker::PrngEngine,
                app.open_picker,
                seeds.algorithm.label(),
                prng_opts,
            ),
            toggle_row(
                "Derive Sub-Seeds",
                seeds.lock_subsystems_to_master,
                Message::ToggleLockSubsystemsToMaster,
            ),
            input_row("Weight Seed", "42", &app.weight_seed_input, 140, Message::EditWeightSeed),
            input_row("Data Seed", "42", &app.data_seed_input, 140, Message::EditDataSeed),
            input_row("Sample Seed", "42", &app.sample_seed_input, 140, Message::EditSampleSeed),
            action_row("Step-0 Hash", sha_short, "Verify", Some(Message::InspectGenesisNow)),
            input_row(
                "Reload File",
                "genesis_step0.safetensors",
                &seeds.genesis_reload_path,
                240,
                Message::EditGenesisReloadPath,
            ),
        ])
    } else {
        space().height(0).into()
    };

    column![
        column![
            group_title("Reproducibility"),
            grouped_card(vec![
                container(
                    row![
                        text("Master Seed").size(13.5).color(style::WHITE).width(Fill),
                        text_input("42", &app.seed_input)
                            .on_input(Message::EditMasterSeed)
                            .padding([6, 10])
                            .size(13)
                            .width(120)
                            .style(style::composer_input),
                        button(text("Random").size(12))
                            .padding([5, 10])
                            .on_press(Message::RandomizeSeed)
                            .style(style::tiny_button),
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .width(Fill)
                .padding([8, 16])
                .into(),
                toggle_row(
                    "Save Initial Weights",
                    seeds.auto_export_genesis_init,
                    Message::ToggleAutoExportGenesis,
                ),
                action_row(
                    "Provenance",
                    "JSON + step-0 weights".to_owned(),
                    "Export",
                    Some(Message::ExportProvenanceBundle {
                        include_genesis_weights: true,
                    }),
                ),
            ]),
        ]
        .spacing(6),
        disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
        adv,
    ]
    .spacing(16)
    .into()
}

// ── 6. VAULT ─────────────────────────────────────────────────────────────────

fn vault_tab(app: &App) -> Element<'_, Message> {
    let dir_str = storage::app_dir(APP_ID)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "—".to_owned());

    let secret_row = |label: &'static str,
                      draft: &str,
                      on_in: fn(RedactedInput) -> Message,
                      save_msg: Message,
                      clear_msg: Message|
     -> Element<'_, Message> {
        container(
            row![
                text(label).size(13.5).color(style::WHITE).width(120),
                text_input("Token…", draft)
                    .secure(true)
                    .on_input(move |s| on_in(RedactedInput(Zeroizing::new(s))))
                    .padding([6, 10])
                    .size(13)
                    .width(Fill)
                    .style(style::composer_input),
                button(text("Save").size(12))
                    .padding([5, 10])
                    .on_press(save_msg)
                    .style(style::control_button),
                button(text("Clear").size(12))
                    .padding([5, 8])
                    .on_press(clear_msg)
                    .style(style::ghost_button),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .width(Fill)
        .padding([8, 16])
        .into()
    };

    column![
        column![
            group_title("Run"),
            grouped_card(vec![
                input_row("Name", "Run name…", &app.cfg.name, 220, Message::EditRunName),
                stat_row("Storage", dir_str),
            ]),
        ]
        .spacing(6),
        column![
            group_title("Credentials"),
            grouped_card(vec![
                secret_row(
                    "Hugging Face",
                    &app.hf_secret_draft.0,
                    Message::EditHfSecretInput,
                    Message::SaveHfSecretToVault,
                    Message::ClearHfSecretFromVault,
                ),
                secret_row(
                    "Kaggle",
                    &app.kaggle_secret_draft.0,
                    Message::EditKaggleSecretInput,
                    Message::SaveKaggleSecretToVault,
                    Message::ClearKaggleSecretFromVault,
                ),
            ]),
            group_footer("Stored in your OS keychain."),
        ]
        .spacing(6),
        column![
            group_title("Reset"),
            grouped_card(vec![
                action_row("Saved Runs", String::new(), "Clear", Some(Message::WipeArea(AREA_RUNS))),
                action_row("Journal", String::new(), "Clear", Some(Message::WipeArea(AREA_JOURNAL))),
                action_row(
                    "Preferences",
                    String::new(),
                    "Reset",
                    Some(Message::WipeArea(AREA_SETTINGS)),
                ),
            ]),
        ]
        .spacing(6),
    ]
    .spacing(16)
    .into()
}
