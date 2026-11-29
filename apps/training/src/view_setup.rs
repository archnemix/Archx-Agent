//! Purpose: Renders the `Archx Agent`-style two-column `Setup` surface (`200px` category rail + `max_width(880)` centered cards on `#000000` black, with closed dropdown pickers and quiet progressive disclosure for advanced research settings).

use iced::widget::{button, column, container, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill, FillPortion};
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
use crate::tokenizer::tokenizer_guide;
use crate::views::{
    banner_notice, card_eyebrow, card_panel, dropdown_picker, hairline, inline_stepper, switch_row,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetupTab {
    Data,
    Vocab,
    ModelSize,
    Hardware,
    Repro,
    Storage,
}

impl SetupTab {
    const ALL: [Self; 6] = [
        Self::Data,
        Self::Vocab,
        Self::ModelSize,
        Self::Hardware,
        Self::Repro,
        Self::Storage,
    ];

    fn from_app(app: &App) -> Self {
        if app.surface == Surface::Settings {
            return Self::Storage;
        }
        match app.stage {
            PipelineStage::Data => Self::Data,
            PipelineStage::Tokenizer => Self::Vocab,
            PipelineStage::Architecture | PipelineStage::Train => Self::ModelSize,
            PipelineStage::Hardware => Self::Hardware,
            PipelineStage::Repro => Self::Repro,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Data => "Data",
            Self::Vocab => "Vocabulary",
            Self::ModelSize => "Model & size",
            Self::Hardware => "Hardware",
            Self::Repro => "Reproducibility",
            Self::Storage => "Storage & vault",
        }
    }

    fn message(self) -> Message {
        match self {
            Self::Data => Message::SelectStage(PipelineStage::Data),
            Self::Vocab => Message::SelectStage(PipelineStage::Tokenizer),
            Self::ModelSize => Message::SelectStage(PipelineStage::Architecture),
            Self::Hardware => Message::SelectStage(PipelineStage::Hardware),
            Self::Repro => Message::SelectStage(PipelineStage::Repro),
            Self::Storage => Message::OpenSurface(Surface::Settings),
        }
    }
}

pub fn view(app: &App) -> Element<'_, Message> {
    let tab = SetupTab::from_app(app);
    let (heading, description) = match tab {
        SetupTab::Data => (
            "Data",
            "Choose a starter text pack, local files, or remote corpus for this training run.",
        ),
        SetupTab::Vocab => (
            "Vocabulary",
            "Select how text splits into tokens and inspect live splits on sample sentences.",
        ),
        SetupTab::ModelSize => (
            "Model & size",
            "Choose model dimensions, inspect multi-format file sizes, and balance training tokens per parameter.",
        ),
        SetupTab::Hardware => (
            "Hardware",
            "Select CPU or GPU execution, simulate popular consumer hardware, and apply memory-safe batching.",
        ),
        SetupTab::Repro => (
            "Reproducibility",
            "Set a repeatable seed, save provenance, and archive or reload the initial random weights.",
        ),
        SetupTab::Storage => (
            "Storage & vault",
            "Manage run name, OS credential vault keys for optional Hub datasets, and local data wipes.",
        ),
    };

    let page_head = container(
        row![
            column![
                text("Setup")
                    .size(24)
                    .font(style::STRONG)
                    .color(style::WHITE),
                text("Each run keeps its own setup: essentials stay upfront, advanced research options expand on demand.")
                    .size(12.5)
                    .color(style::GREY),
            ]
            .spacing(5)
            .width(Fill),
            button(
                text("Back to Train")
                    .size(12.5)
                    .font(style::STRONG)
                    .color(style::BLACK),
            )
            .padding([8, 14])
            .on_press(Message::SelectStage(PipelineStage::Train))
            .style(style::primary_button),
        ]
        .align_y(Center),
    )
    .width(Fill)
    .padding([18, 28])
    .style(style::settings_header);

    let category = container(
        scrollable(
            column(SetupTab::ALL.into_iter().map(|t| tab_link(t, tab)))
                .spacing(4)
                .padding([16, 12]),
        )
        .height(Fill)
        .style(style::quiet_scroll),
    )
    .width(200)
    .height(Fill)
    .style(style::rail);

    let section_body = match tab {
        SetupTab::Data => data_section(app),
        SetupTab::Vocab => vocab_section(app),
        SetupTab::ModelSize => model_size_section(app),
        SetupTab::Hardware => hardware_section(app),
        SetupTab::Repro => repro_section(app),
        SetupTab::Storage => storage_section(app),
    };

    let body = column![
        text("RUN SETUP")
            .size(11.5)
            .font(style::STRONG)
            .color(style::WHITE),
        space().height(8),
        text(heading)
            .size(20)
            .font(style::STRONG)
            .color(style::WHITE),
        space().height(6),
        text(description).size(13).color(style::GREY),
        space().height(20),
        banner_notice(app),
        section_body,
    ]
    .width(Fill)
    .padding(iced::Padding {
        top: 24.0,
        right: 28.0,
        bottom: 40.0,
        left: 28.0,
    });

    column![
        page_head,
        hairline(),
        row![
            category,
            container(space().width(1))
                .height(Fill)
                .style(style::rail_divider),
            scrollable(container(body).max_width(880).center_x(Fill))
                .width(Fill)
                .height(Fill)
                .style(style::quiet_scroll),
        ]
        .width(Fill)
        .height(Fill),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn tab_link(tab: SetupTab, current: SetupTab) -> Element<'static, Message> {
    let active = tab == current;
    let bar: Element<'static, Message> = if active {
        container(space().width(2).height(16))
            .style(|_| {
                container::Style::default()
                    .background(style::ACCENT)
                    .border(iced::Border {
                        radius: 1.0.into(),
                        ..iced::Border::default()
                    })
            })
            .into()
    } else {
        space().width(2).height(16).into()
    };
    button(
        row![bar, text(tab.label()).size(13.5).font(style::LABEL)]
            .spacing(10)
            .align_y(Center),
    )
    .width(Fill)
    .padding([8, 10])
    .on_press(tab.message())
    .style(move |t, s| style::sub_nav(active, t, s))
    .into()
}

fn advanced_toggle_bar(open: bool, hint: &'static str) -> Element<'static, Message> {
    row![
        text(hint).size(12).color(style::DIM).width(Fill),
        button(
            text(if open {
                "Hide advanced options  ▴"
            } else {
                "Advanced options  ▾"
            })
            .size(12)
            .font(style::LABEL),
        )
        .padding([6, 12])
        .on_press(Message::ToggleAdvancedOptions)
        .style(style::control_button),
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

fn kv_line(label: &'static str, value: String) -> Element<'static, Message> {
    row![
        text(label).size(13).color(style::GREY).width(Fill),
        text(value)
            .size(13)
            .font(style::LABEL)
            .color(style::WHITE),
    ]
    .align_y(Center)
    .into()
}

// ── 1. DATA SECTION ──────────────────────────────────────────────────────────

fn data_section(app: &App) -> Element<'_, Message> {
    let ds_cfg = &app.cfg.dataset;
    let options = DatasetSource::ALL
        .into_iter()
        .map(|src| {
            let tag = if src.is_builtin() { "offline" } else { "external" };
            (
                src.label().to_owned(),
                tag.to_owned(),
                ds_cfg.source == src,
                Message::SelectDatasetSource(src),
            )
        })
        .collect();

    let source_fields: Element<'_, Message> = match ds_cfg.source {
        DatasetSource::LocalPath => column![
            text("File or folder path (.txt, .md, .jsonl, .json, .csv)")
                .size(12)
                .color(style::GREY),
            text_input("/path/to/dataset.jsonl or folder…", &ds_cfg.local_path)
                .on_input(Message::EditLocalPath)
                .padding([9, 11])
                .size(13)
                .style(style::composer_input),
        ]
        .spacing(6)
        .into(),
        DatasetSource::HuggingFaceHub => column![
            text("Hugging Face dataset repository").size(12).color(style::GREY),
            row![
                text_input("owner/dataset", &ds_cfg.hf_repo)
                    .on_input(Message::EditHfRepo)
                    .padding([9, 11])
                    .size(13)
                    .width(FillPortion(2))
                    .style(style::composer_input),
                text_input("split (train)", &ds_cfg.hf_split)
                    .on_input(Message::EditHfSplit)
                    .padding([9, 11])
                    .size(13)
                    .width(FillPortion(1))
                    .style(style::composer_input),
            ]
            .spacing(8),
        ]
        .spacing(6)
        .into(),
        DatasetSource::KaggleDataset => column![
            text("Kaggle dataset slug & filename").size(12).color(style::GREY),
            row![
                text_input("owner/dataset-slug", &ds_cfg.kaggle_slug)
                    .on_input(Message::EditKaggleSlug)
                    .padding([9, 11])
                    .size(13)
                    .width(FillPortion(2))
                    .style(style::composer_input),
                text_input("train.jsonl", &ds_cfg.kaggle_file)
                    .on_input(Message::EditKaggleFile)
                    .padding([9, 11])
                    .size(13)
                    .width(FillPortion(1))
                    .style(style::composer_input),
            ]
            .spacing(8),
        ]
        .spacing(6)
        .into(),
        DatasetSource::CustomUrl => column![
            text("HTTPS dataset URL").size(12).color(style::GREY),
            text_input("https://example.org/corpus.jsonl", &ds_cfg.custom_url)
                .on_input(Message::EditCustomUrl)
                .padding([9, 11])
                .size(13)
                .style(style::composer_input),
        ]
        .spacing(6)
        .into(),
        _ => space().height(0).into(),
    };

    let status_text = match &app.dataset {
        Some(ds) => format!(
            "{} train · {} validation examples (~{} tokens)",
            ds.train_docs.len(),
            ds.val_docs.len(),
            format_count(app.estimated_corpus_tokens().unwrap_or(0))
        ),
        None => "Not loaded yet".to_owned(),
    };

    let adv_card: Element<'_, Message> = if app.advanced_open {
        card_panel(
            column![
                card_eyebrow("SPLIT, DEDUPLICATION & SCHEMA MAPPING"),
                inline_stepper(
                    "Train / validation split",
                    "Percentage of documents held out for validation loss.",
                    format!("{}% / {}%", ds_cfg.train_pct, ds_cfg.val_pct),
                    Message::AdjustTrainSplit(-5),
                    Message::AdjustTrainSplit(5),
                ),
                switch_row(
                    "Exact-hash deduplication",
                    "Removes duplicate documents before splitting so validation loss stays honest.",
                    ds_cfg.deduplicate,
                    Message::ToggleDeduplicate,
                ),
                hairline(),
                row![
                    column![
                        text("Min chars").size(11.5).color(style::DIM),
                        text_input("8", &app.min_chars_input)
                            .on_input(Message::EditMinChars)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Max chars").size(11.5).color(style::DIM),
                        text_input("8000", &app.max_chars_input)
                            .on_input(Message::EditMaxChars)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Shuffle seed").size(11.5).color(style::DIM),
                        text_input("42", &app.shuffle_seed_input)
                            .on_input(Message::EditShuffleSeed)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                ]
                .spacing(10),
                row![
                    column![
                        text("JSON text column").size(11.5).color(style::DIM),
                        text_input("text", &ds_cfg.text_field)
                            .on_input(Message::EditTextField)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Prompt column").size(11.5).color(style::DIM),
                        text_input("prompt", &ds_cfg.prompt_field)
                            .on_input(Message::EditPromptField)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Response column").size(11.5).color(style::DIM),
                        text_input("response", &ds_cfg.response_field)
                            .on_input(Message::EditResponseField)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                ]
                .spacing(10),
            ]
            .spacing(14),
        )
    } else {
        space().height(0).into()
    };

    let sample_preview: Element<'_, Message> = if let Some(ds) = &app.dataset {
        if let Some(first) = ds.train_docs.first() {
            card_panel(
                column![
                    card_eyebrow("SAMPLE DOCUMENT"),
                    text(first.clone()).size(12.5).color(style::TEXT_2),
                ]
                .spacing(8),
            )
        } else {
            space().height(0).into()
        }
    } else {
        space().height(0).into()
    };

    column![
        card_panel(
            column![
                card_eyebrow("TEXT SOURCE"),
                dropdown_picker(
                    OpenPicker::DatasetSource,
                    app.open_picker,
                    ds_cfg.source.label().to_owned(),
                    options,
                ),
                source_fields,
                hairline(),
                row![
                    text(status_text).size(12.5).color(style::GREY).width(Fill),
                    button(
                        text(if app.dataset_busy {
                            "Loading…"
                        } else {
                            "Load & split dataset"
                        })
                        .size(12.5)
                        .font(style::LABEL),
                    )
                    .padding([8, 14])
                    .on_press_maybe((!app.dataset_busy).then_some(Message::PrepareDataset))
                    .style(style::control_button),
                ]
                .align_y(Center),
            ]
            .spacing(14),
        ),
        sample_preview,
        advanced_toggle_bar(
            app.advanced_open,
            "Train/val split, deduplication, length filters, and JSON/CSV column names."
        ),
        adv_card,
    ]
    .spacing(16)
    .into()
}

// ── 2. VOCABULARY SECTION ────────────────────────────────────────────────────

fn vocab_section(app: &App) -> Element<'_, Message> {
    let tk_cfg = &app.cfg.tokenizer;
    let guide = tokenizer_guide(tk_cfg.kind);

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

    let preview_str: String = app
        .tokenizer_preview
        .tokens
        .iter()
        .take(28)
        .map(|(_, tok)| format!("[{tok}]"))
        .collect::<Vec<_>>()
        .join(" ");

    let adv_card: Element<'_, Message> = if app.advanced_open {
        let mut arena_lines = column![card_eyebrow("4-TOKENIZER COMPARISON ON ACTIVE DATASET")].spacing(8);
        for r in &app.tokenizer_arena {
            arena_lines = arena_lines.push(
                row![
                    text(r.kind.label())
                        .size(12.5)
                        .color(style::WHITE)
                        .width(FillPortion(2)),
                    text(format!("{} vocab · {} tokens · {:.2} ch/tok", r.actual_vocab_size, r.token_count, r.chars_per_token))
                        .size(12)
                        .color(style::GREY)
                        .width(FillPortion(3)),
                    button(text("Use").size(11))
                        .padding([3, 10])
                        .on_press(Message::SelectTokenizerKind(r.kind))
                        .style(style::tiny_button),
                ]
                .align_y(Center),
            );
        }

        let pill_bar = |items: Vec<(&'static str, bool, Message)>| -> Element<'static, Message> {
            let mut r = row![].spacing(6);
            for (lbl, on, msg) in items {
                r = r.push(
                    button(text(lbl).size(11))
                        .padding([4, 10])
                        .on_press(msg)
                        .style(move |t, s| style::mini_toggle(on, t, s)),
                );
            }
            r.into()
        };

        column![
            card_panel(
                column![
                    card_eyebrow("PRE-TOKENIZATION, DIGITS & HARDWARE TILE ALIGNMENT"),
                    text("Boundary rule").size(12).color(style::GREY),
                    pill_bar(
                        PreTokenizeMode::ALL
                            .into_iter()
                            .map(|m| (m.label(), tk_cfg.pre_tokenize == m, Message::SelectPreTokenize(m)))
                            .collect()
                    ),
                    text("Number & digit splitting").size(12).color(style::GREY),
                    pill_bar(
                        DigitPolicy::ALL
                            .into_iter()
                            .map(|d| (d.label(), tk_cfg.digit_policy == d, Message::SelectDigitPolicy(d)))
                            .collect()
                    ),
                    text("Unicode normalization").size(12).color(style::GREY),
                    pill_bar(
                        UnicodeNorm::ALL
                            .into_iter()
                            .map(|u| (u.label(), tk_cfg.normalization == u, Message::SelectUnicodeNorm(u)))
                            .collect()
                    ),
                    inline_stepper(
                        "Subword dropout",
                        "Stochastic BPE merge regularization during training.",
                        format!("{:.2}", tk_cfg.subword_dropout),
                        Message::AdjustSubwordDropout(-0.02),
                        Message::AdjustSubwordDropout(0.02),
                    ),
                    switch_row(
                        "UTF-8 byte fallback",
                        "Prevents unknown tokens on unseen characters and emojis.",
                        tk_cfg.byte_fallback,
                        Message::ToggleByteFallback,
                    ),
                    column![
                        text("Custom special tokens (comma-separated)").size(12).color(style::GREY),
                        text_input("<think>,</think>,<tool>", &tk_cfg.custom_special_tokens)
                            .on_input(Message::EditCustomSpecials)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4),
                ]
                .spacing(12),
            ),
            card_panel(arena_lines),
        ]
        .spacing(16)
        .into()
    } else {
        space().height(0).into()
    };

    column![
        card_panel(
            column![
                card_eyebrow("TOKENIZER & VOCABULARY SIZE"),
                dropdown_picker(
                    OpenPicker::TokenizerKind,
                    app.open_picker,
                    tk_cfg.kind.label().to_owned(),
                    options,
                ),
                text(guide.mechanism).size(12.5).color(style::GREY),
                hairline(),
                if tk_cfg.kind == TokenizerKind::PretrainedFile {
                    Element::from(
                        text_input("/path/to/tokenizer.json", &tk_cfg.pretrained_path)
                            .on_input(Message::EditPretrainedTokenizerPath)
                            .padding([9, 11])
                            .size(13)
                            .style(style::composer_input),
                    )
                } else {
                    inline_stepper(
                        "Vocabulary size",
                        "Total token IDs learned from your dataset.",
                        tk_cfg.vocab_size.to_string(),
                        Message::AdjustVocabSize(-64),
                        Message::AdjustVocabSize(64),
                    )
                },
                switch_row(
                    "Sequence packing",
                    "Packs short documents together so training steps never waste compute on padding.",
                    tk_cfg.sequence_packing,
                    Message::ToggleSequencePacking,
                ),
                row![
                    text(
                        app.tokenizer
                            .as_ref()
                            .map(|t| t.summary().to_owned())
                            .unwrap_or_else(|| "Not built yet".to_owned())
                    )
                    .size(12)
                    .color(style::DIM)
                    .width(Fill),
                    button(text("Rebuild vocabulary").size(12.5).font(style::LABEL))
                        .padding([8, 14])
                        .on_press(Message::BuildTokenizer)
                        .style(style::control_button),
                ]
                .align_y(Center),
            ]
            .spacing(14),
        ),
        card_panel(
            column![
                row![
                    card_eyebrow("SAMPLE TOKEN SPLIT"),
                    space().width(Fill),
                    text(format!(
                        "{} tokens · {:.2} chars/token",
                        app.tokenizer_preview.tokens.len(),
                        app.tokenizer_preview.chars_per_token
                    ))
                    .size(12)
                    .color(style::DIM),
                ]
                .align_y(Center),
                text_input("Type a sentence to inspect splits…", &app.tokenizer_sample)
                    .on_input(Message::EditTokenizerSample)
                    .padding([9, 11])
                    .size(13)
                    .style(style::composer_input),
                text(preview_str).size(12).color(style::TEXT_2),
            ]
            .spacing(10),
        ),
        advanced_toggle_bar(
            app.advanced_open,
            "Boundary regex rules, math digit policy, Unicode normalization, and 4-tokenizer comparison."
        ),
        adv_card,
    ]
    .spacing(16)
    .into()
}

// ── 3. MODEL & SIZE SECTION ──────────────────────────────────────────────────

fn model_size_section(app: &App) -> Element<'_, Message> {
    let m = &app.cfg.model;
    let h = &app.cfg.hyper;
    let sz = app.cfg.predict_sizes();
    let ratio = app.cfg.token_param_ratio(app.estimated_corpus_tokens());

    let preset_opts = Preset::ALL
        .into_iter()
        .map(|p| (p.label().to_owned(), String::new(), app.cfg.preset == p, Message::SelectPreset(p)))
        .collect();

    let opt_opts = OptimizerKind::ALL
        .into_iter()
        .map(|o| (o.label().to_owned(), String::new(), h.optimizer == o, Message::SelectOptimizer(o)))
        .collect();

    let sched_opts = LrSchedule::ALL
        .into_iter()
        .map(|s| (s.label().to_owned(), String::new(), h.lr_schedule == s, Message::SelectLrSchedule(s)))
        .collect();

    let mut ratio_btns = row![].spacing(6);
    for (r_val, lbl) in [
        (2.0, "2× Quick"),
        (10.0, "10× Draft"),
        (20.0, "20× Optimal"),
        (40.0, "40× Deep"),
    ] {
        let near = (ratio.tokens_per_param - r_val).abs() < (r_val * 0.18).max(0.8);
        ratio_btns = ratio_btns.push(
            button(text(lbl).size(11.5))
                .padding([5, 11])
                .on_press(Message::ApplyTokensPerParamRatio(r_val))
                .style(move |t, s| style::mini_toggle(near, t, s)),
        );
    }
    ratio_btns = ratio_btns.push(
        button(text("Auto-size model to dataset").size(11.5))
            .padding([5, 12])
            .on_press(Message::AutoSizeModelToDataset)
            .style(style::control_button),
    );

    let moe_rows: Element<'_, Message> = if m.routing == Routing::MoE {
        column![
            hairline(),
            inline_stepper(
                "Routed experts",
                "Total specialist FFN experts per layer.",
                m.moe.n_experts.to_string(),
                Message::AdjustExperts(-1),
                Message::AdjustExperts(1),
            ),
            inline_stepper(
                "Active top-k",
                "Experts activated per token.",
                m.moe.top_k.to_string(),
                Message::AdjustTopK(-1),
                Message::AdjustTopK(1),
            ),
        ]
        .spacing(12)
        .into()
    } else {
        space().height(0).into()
    };

    let adv_card: Element<'_, Message> = if app.advanced_open {
        let pill_bar = |items: Vec<(&'static str, bool, Message)>| -> Element<'static, Message> {
            let mut r = row![].spacing(6);
            for (lbl, on, msg) in items {
                r = r.push(
                    button(text(lbl).size(11))
                        .padding([4, 10])
                        .on_press(msg)
                        .style(move |t, s| style::mini_toggle(on, t, s)),
                );
            }
            r.into()
        };

        card_panel(
            column![
                card_eyebrow("TRANSFORMER TOPOLOGY, NORMALIZATION, ROPE & REGULARIZATION"),
                inline_stepper(
                    "KV heads (GQA / MQA)",
                    "Grouped-query attention key/value heads.",
                    format!("{} ({})", m.n_kv_heads, m.attention_mode_label()),
                    Message::AdjustKvHeads(-1),
                    Message::AdjustKvHeads(1),
                ),
                inline_stepper(
                    "FFN hidden width (d_ff)",
                    "Feed-forward intermediate projection width.",
                    m.d_ff.to_string(),
                    Message::AdjustDff(-64),
                    Message::AdjustDff(64),
                ),
                hairline(),
                text("Normalization & placement").size(12).color(style::GREY),
                pill_bar(
                    NormKind::ALL
                        .into_iter()
                        .map(|n| (n.label(), m.norm == n, Message::SelectNorm(n)))
                        .collect()
                ),
                pill_bar(
                    NormPlacement::ALL
                        .into_iter()
                        .map(|np| (np.label(), m.norm_placement == np, Message::SelectNormPlacement(np)))
                        .collect()
                ),
                text("Activation & positional encoding").size(12).color(style::GREY),
                pill_bar(
                    ActivationKind::ALL
                        .into_iter()
                        .map(|a| (a.label(), m.activation == a, Message::SelectActivation(a)))
                        .collect()
                ),
                pill_bar(
                    PosEncoding::ALL
                        .into_iter()
                        .map(|pe| (pe.label(), m.pos_encoding == pe, Message::SelectPosEncoding(pe)))
                        .collect()
                ),
                pill_bar(
                    RopeScalingMode::ALL
                        .into_iter()
                        .map(|rs| (rs.label(), m.rope_scaling == rs, Message::SelectRopeScaling(rs)))
                        .collect()
                ),
                text("Embedding, residual & initialization").size(12).color(style::GREY),
                pill_bar(
                    EmbedScaleMode::ALL
                        .into_iter()
                        .map(|es| (es.label(), m.embed_scale == es, Message::SelectEmbedScale(es)))
                        .collect()
                ),
                pill_bar(
                    ResidualScaleMode::ALL
                        .into_iter()
                        .map(|rm| (rm.label(), m.residual_scale_mode == rm, Message::SelectResidualScaleMode(rm)))
                        .collect()
                ),
                pill_bar(
                    InitDist::ALL
                        .into_iter()
                        .map(|id| (id.label(), m.init_dist == id, Message::SelectInitDist(id)))
                        .collect()
                ),
                switch_row(
                    "Tie input & output embeddings",
                    "Shares token embedding matrix with LM head to reduce file size.",
                    m.tie_embeddings,
                    Message::ToggleTieEmbeddings,
                ),
                switch_row(
                    "QK-Norm attention",
                    "Normalizes queries and keys before attention softmax for stability.",
                    m.qk_norm,
                    Message::ToggleQkNorm,
                ),
                switch_row(
                    "NaN / Inf automatic rollback",
                    "Restores previous weights and halves LR if a numerical spike occurs.",
                    h.nan_rollback,
                    Message::ToggleNanRollback,
                ),
                row![
                    column![
                        text("Peak learning rate").size(11.5).color(style::DIM),
                        text_input("0.0030", &app.lr_input)
                            .on_input(Message::EditLearningRate)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Weight decay").size(11.5).color(style::DIM),
                        text_input("0.010", &app.weight_decay_input)
                            .on_input(Message::EditWeightDecay)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Grad clip norm").size(11.5).color(style::DIM),
                        text_input("1.00", &app.grad_clip_input)
                            .on_input(Message::EditGradClip)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                ]
                .spacing(10),
            ]
            .spacing(13),
        )
    } else {
        space().height(0).into()
    };

    column![
        // Card 1: Predicted File Size & Memory
        card_panel(
            column![
                card_eyebrow("PREDICTED MODEL FILE SIZE & MEMORY"),
                kv_line(
                    "Total parameters",
                    format!(
                        "{} ({} active per token)",
                        format_count(sz.total_params),
                        format_count(sz.active_params)
                    )
                ),
                kv_line(
                    "Exact FP32 .safetensors file",
                    format_size_mb(sz.fp32_safetensors_mb)
                ),
                kv_line(
                    "Half-precision (BF16 / FP16)",
                    format_size_mb(sz.fp16_bf16_mb)
                ),
                kv_line(
                    "Quantized estimates (INT8 / INT4)",
                    format!(
                        "{} / {}",
                        format_size_mb(sz.int8_quant_mb),
                        format_size_mb(sz.int4_quant_mb)
                    )
                ),
                kv_line(
                    "Full run folder on disk (best + latest + step-0)",
                    format_size_mb(sz.full_run_folder_mb)
                ),
                kv_line(
                    "Peak training RAM / Chat inference RAM",
                    format!(
                        "{} / {}",
                        format_size_mb(sz.peak_train_ram_mb),
                        format_size_mb(sz.chat_fp32_ram_mb)
                    )
                ),
            ]
            .spacing(10),
        ),
        // Card 2: Parameter-to-Token Ratio Adjuster
        card_panel(
            column![
                row![
                    card_eyebrow("PARAMETER-TO-TOKEN RATIO (CHINCHILLA SCALING)"),
                    space().width(Fill),
                    text(format!("{:.1} tokens / param · {}", ratio.tokens_per_param, ratio.status_badge))
                        .size(12)
                        .color(style::GREY),
                ]
                .align_y(Center),
                text(ratio.plain_advice).size(12.5).color(style::GREY),
                ratio_btns,
                hairline(),
                row![
                    column![
                        text("Target tokens / param").size(11.5).color(style::DIM),
                        text_input("20.0", &app.target_ratio_input)
                            .on_input(Message::EditTokensPerParamRatio)
                            .padding([8, 10])
                            .size(13)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Training steps").size(11.5).color(style::DIM),
                        text_input("120", &app.steps_input)
                            .on_input(Message::EditTotalSteps)
                            .padding([8, 10])
                            .size(13)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Scheduled tokens").size(11.5).color(style::DIM),
                        container(
                            text(format_count(ratio.scheduled_tokens))
                                .size(13)
                                .font(style::LABEL)
                                .color(style::WHITE)
                        )
                        .padding([9, 0]),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                ]
                .spacing(12),
            ]
            .spacing(12),
        ),
        // Card 3: Dimensions & Optimizer
        card_panel(
            column![
                card_eyebrow("DIMENSIONS & OPTIMIZER"),
                dropdown_picker(
                    OpenPicker::ModelPreset,
                    app.open_picker,
                    format!("Size preset: {}", app.cfg.preset.label()),
                    preset_opts,
                ),
                switch_row(
                    "Sparse Mixture-of-Experts (MoE)",
                    "Routes each token to top-k specialist feed-forward experts instead of one dense block.",
                    m.routing == Routing::MoE,
                    Message::SelectRouting(if m.routing == Routing::MoE {
                        Routing::Dense
                    } else {
                        Routing::MoE
                    }),
                ),
                inline_stepper(
                    "Layers",
                    "Transformer blocks stacked sequentially.",
                    m.n_layers.to_string(),
                    Message::AdjustLayers(-1),
                    Message::AdjustLayers(1),
                ),
                inline_stepper(
                    "Hidden width (d_model)",
                    "Embedding and residual stream width.",
                    m.d_model.to_string(),
                    Message::AdjustDModel(-1),
                    Message::AdjustDModel(1),
                ),
                inline_stepper(
                    "Attention heads",
                    "Query heads per block.",
                    m.n_heads.to_string(),
                    Message::AdjustHeads(-1),
                    Message::AdjustHeads(1),
                ),
                inline_stepper(
                    "Context window",
                    "Maximum tokens read per training window.",
                    m.seq_len.to_string(),
                    Message::AdjustSeqLen(-32),
                    Message::AdjustSeqLen(32),
                ),
                moe_rows,
                hairline(),
                dropdown_picker(
                    OpenPicker::Optimizer,
                    app.open_picker,
                    format!("Optimizer: {}", h.optimizer.label()),
                    opt_opts,
                ),
                dropdown_picker(
                    OpenPicker::LrSchedule,
                    app.open_picker,
                    format!("Schedule: {}", h.lr_schedule.label()),
                    sched_opts,
                ),
            ]
            .spacing(13),
        ),
        advanced_toggle_bar(
            app.advanced_open,
            "Norm placement, RoPE scaling, QK-Norm, weight tying, learning rate, and gradient clipping."
        ),
        adv_card,
    ]
    .spacing(16)
    .into()
}

// ── 4. HARDWARE SECTION ──────────────────────────────────────────────────────

fn hardware_section(app: &App) -> Element<'_, Message> {
    let hw = &app.hardware;
    let exec = &app.cfg.hardware_exec;
    let plan = &app.optimization_plan;
    let ps = &plan.summary;

    let preset_options = ReferenceHardwarePreset::ALL
        .into_iter()
        .map(|p| {
            let kind = if p == ReferenceHardwarePreset::MyDetectedPc {
                "live probe"
            } else {
                "simulator"
            };
            (
                p.label().to_owned(),
                kind.to_owned(),
                app.hw_preset == p,
                Message::SelectReferenceHardwarePreset(p),
            )
        })
        .collect();

    let mut target_row = row![].spacing(6);
    for t_opt in ComputeTarget::ALL {
        let on = exec.target == t_opt;
        target_row = target_row.push(
            button(text(t_opt.label()).size(11.5))
                .padding([6, 12])
                .on_press(Message::SelectComputeTarget(t_opt))
                .style(move |t, s| style::mini_toggle(on, t, s)),
        );
    }

    let mut prec_row = row![].spacing(6);
    for pm in PrecisionMode::ALL {
        let on = exec.precision == pm;
        prec_row = prec_row.push(
            button(text(pm.label()).size(11.5))
                .padding([6, 12])
                .on_press(Message::SelectPrecisionMode(pm))
                .style(move |t, s| style::mini_toggle(on, t, s)),
        );
    }

    let gpu_desc = hw
        .best_hardware_gpu()
        .map(|g| format!("{} ({} · {} MB buffer)", g.name, g.backend, g.max_buffer_mb))
        .unwrap_or_else(|| "Integrated / CPU SIMD".to_owned());

    let adv_card: Element<'_, Message> = if app.advanced_open {
        let bench_line = match &app.compute_benchmark {
            Some(b) => format!(
                "{}×{} SGEMM — CPU: {:.2} ms ({:.1} GFLOP/s) · Winner: {}",
                b.matrix_dim, b.matrix_dim, b.cpu_ms, b.cpu_gflops, b.recommended_winner
            ),
            None => "Run the 256×256 kernel benchmark to measure live CPU SIMD vs WGSL GPU throughput.".to_owned(),
        };

        card_panel(
            column![
                row![
                    card_eyebrow("KERNEL BENCHMARK & GENERATED OPTIMIZATION PLAN"),
                    space().width(Fill),
                    button(text("Run benchmark").size(11.5))
                        .padding([4, 10])
                        .on_press(Message::RunComputeBenchmark)
                        .style(style::tiny_button),
                    button(text("Export .toml").size(11.5))
                        .padding([4, 10])
                        .on_press(Message::ExportOptimizationScript)
                        .style(style::tiny_button),
                ]
                .spacing(8)
                .align_y(Center),
                text(bench_line).size(12.5).color(style::GREY),
                hairline(),
                scrollable(
                    text(plan.custom_script_toml.clone())
                        .size(11.5)
                        .color(style::TEXT_2)
                )
                .height(150)
                .style(style::quiet_scroll),
            ]
            .spacing(12),
        )
    } else {
        space().height(0).into()
    };

    column![
        card_panel(
            column![
                row![
                    card_eyebrow("ACTIVE HARDWARE OR POPULAR GPU / CPU SIMULATOR"),
                    space().width(Fill),
                    button(text("Rescan PC").size(11.5))
                        .padding([4, 10])
                        .on_press(Message::RescanHardware)
                        .style(style::tiny_button),
                ]
                .align_y(Center),
                dropdown_picker(
                    OpenPicker::HardwarePreset,
                    app.open_picker,
                    app.hw_preset.label().to_owned(),
                    preset_options,
                ),
                hairline(),
                kv_line(
                    "Processor & SIMD",
                    format!("{} ({} cores · {})", hw.cpu.brand, hw.cpu.logical_cores, hw.cpu.simd_tier())
                ),
                kv_line(
                    "System memory",
                    format!(
                        "{:.1} GB available / {:.1} GB total",
                        hw.memory.available_ram_mb as f64 / 1024.0,
                        hw.memory.total_ram_mb as f64 / 1024.0
                    )
                ),
                kv_line("Graphics adapter", gpu_desc),
                kv_line(
                    "Memory fit",
                    format!(
                        "{} peak / {:.1} GB safe budget ({:.0}% free)",
                        format_size_mb(ps.estimated_peak_mb),
                        ps.device_budget_mb / 1024.0,
                        ps.headroom_pct
                    )
                ),
            ]
            .spacing(11),
        ),
        card_panel(
            column![
                row![
                    card_eyebrow("EXECUTION TARGET & MEMORY OPTIMIZATIONS"),
                    space().width(Fill),
                    button(text("Auto-tune for hardware").size(12).font(style::LABEL))
                        .padding([6, 12])
                        .on_press(Message::ApplyHardwareOptimizationPlan)
                        .style(style::control_button),
                ]
                .align_y(Center),
                target_row,
                prec_row,
                hairline(),
                inline_stepper(
                    "CPU worker threads",
                    "Parallel Rayon threads used for host tensor ops.",
                    app.cfg.hyper.compute_threads.to_string(),
                    Message::AdjustComputeThreads(-1),
                    Message::AdjustComputeThreads(1),
                ),
                inline_stepper(
                    "Micro-batch size",
                    "Sequences processed per forward/backward pass.",
                    app.cfg.hyper.batch_size.to_string(),
                    Message::AdjustBatchSize(-1),
                    Message::AdjustBatchSize(1),
                ),
                inline_stepper(
                    "Gradient accumulation",
                    "Accumulates detached micro-step gradients before updating weights to save RAM.",
                    format!("{}×", app.cfg.hyper.grad_accum_steps),
                    Message::AdjustGradAccum(-1),
                    Message::AdjustGradAccum(1),
                ),
                switch_row(
                    "Low-memory activation slicing",
                    "Splits micro-batches with immediate backward release to halve peak activation RAM.",
                    exec.activation_checkpointing,
                    Message::ToggleActivationCheckpointing,
                ),
                switch_row(
                    "Align vocabulary to hardware tiles",
                    "Pads embedding & LM-head rows to 64× (CPU SIMD) or 128× (GPU tiles).",
                    exec.pad_vocab_for_hardware,
                    Message::ToggleHardwareVocabPad,
                ),
            ]
            .spacing(13),
        ),
        advanced_toggle_bar(
            app.advanced_open,
            "256×256 CPU vs WGSL GPU kernel benchmark and generated optimization_plan.toml."
        ),
        adv_card,
    ]
    .spacing(16)
    .into()
}

// ── 5. REPRODUCIBILITY SECTION ───────────────────────────────────────────────

fn repro_section(app: &App) -> Element<'_, Message> {
    let seeds = &app.cfg.seeds;
    let prng_opts = PrngAlgorithm::ALL
        .into_iter()
        .map(|a| {
            (
                a.label().to_owned(),
                "portable".to_owned(),
                seeds.algorithm == a,
                Message::SelectPrngAlgorithm(a),
            )
        })
        .collect();

    let adv_card: Element<'_, Message> = if app.advanced_open {
        let sha_line = app
            .genesis_report
            .as_ref()
            .map(|r| {
                format!(
                    "Step-0 SHA-256: {}  ({} tensors · μ={:+.4}, σ={:.4})",
                    r.sha256_hex, r.total_tensors, r.global_mean, r.global_std
                )
            })
            .unwrap_or_else(|| "No step-0 inspection cached yet.".to_owned());

        card_panel(
            column![
                row![
                    card_eyebrow("SUBSYSTEM SEEDS & STEP-0 TENSOR PROVENANCE"),
                    space().width(Fill),
                    button(text("Inspect step-0").size(11.5))
                        .padding([4, 10])
                        .on_press(Message::InspectGenesisNow)
                        .style(style::tiny_button),
                ]
                .align_y(Center),
                dropdown_picker(
                    OpenPicker::PrngEngine,
                    app.open_picker,
                    seeds.algorithm.label().to_owned(),
                    prng_opts,
                ),
                switch_row(
                    "Derive subsystem seeds from master seed",
                    "Keeps weight init, data shuffle, MoE jitter, and chat sampling collision-free.",
                    seeds.lock_subsystems_to_master,
                    Message::ToggleLockSubsystemsToMaster,
                ),
                row![
                    column![
                        text("Weight seed").size(11.5).color(style::DIM),
                        text_input("weight", &app.weight_seed_input)
                            .on_input(Message::EditWeightSeed)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Data seed").size(11.5).color(style::DIM),
                        text_input("data", &app.data_seed_input)
                            .on_input(Message::EditDataSeed)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                    column![
                        text("Sampling seed").size(11.5).color(style::DIM),
                        text_input("42", &app.sample_seed_input)
                            .on_input(Message::EditSampleSeed)
                            .padding([8, 10])
                            .size(12.5)
                            .style(style::composer_input),
                    ]
                    .spacing(4)
                    .width(FillPortion(1)),
                ]
                .spacing(10),
                hairline(),
                text(sha_line).size(12).color(style::GREY),
                column![
                    text("Reload initial random state from saved .safetensors (optional)")
                        .size(12)
                        .color(style::GREY),
                    text_input(
                        "Leave empty to sample fresh from seed, or paste /path/to/genesis_step0.safetensors",
                        &seeds.genesis_reload_path
                    )
                    .on_input(Message::EditGenesisReloadPath)
                    .padding([8, 10])
                    .size(12.5)
                    .style(style::composer_input),
                ]
                .spacing(4),
            ]
            .spacing(12),
        )
    } else {
        space().height(0).into()
    };

    column![
        card_panel(
            column![
                card_eyebrow("SEED & PROVENANCE ARCHIVE"),
                text("Keeping the same seed produces the exact same starting weights across Windows, macOS, and Linux.")
                    .size(12.5)
                    .color(style::GREY),
                row![
                    text_input("42", &app.seed_input)
                        .on_input(Message::EditMasterSeed)
                        .padding([9, 11])
                        .size(13)
                        .width(220)
                        .style(style::composer_input),
                    button(text("Randomize seed").size(12.5))
                        .padding([8, 14])
                        .on_press(Message::RandomizeSeed)
                        .style(style::control_button),
                ]
                .spacing(8)
                .align_y(Center),
                hairline(),
                switch_row(
                    "Save starting random weights (genesis_step0.safetensors)",
                    "Archives the untouched step-0 brain before training begins so any experiment can be audited or replayed.",
                    seeds.auto_export_genesis_init,
                    Message::ToggleAutoExportGenesis,
                ),
                row![
                    button(text("Export setup & hardware JSON").size(12.5))
                        .padding([8, 14])
                        .on_press(Message::ExportProvenanceBundle {
                            include_genesis_weights: false
                        })
                        .style(style::control_button),
                    button(text("Export setup + starting weights").size(12.5))
                        .padding([8, 14])
                        .on_press(Message::ExportProvenanceBundle {
                            include_genesis_weights: true
                        })
                        .style(style::control_button),
                ]
                .spacing(8),
            ]
            .spacing(14),
        ),
        advanced_toggle_bar(
            app.advanced_open,
            "PRNG algorithm selector, independent subsystem seeds, step-0 SHA-256 hash, and genesis reload."
        ),
        adv_card,
    ]
    .spacing(16)
    .into()
}

// ── 6. STORAGE & VAULT SECTION ───────────────────────────────────────────────

fn storage_section(app: &App) -> Element<'_, Message> {
    let dir_str = storage::app_dir(APP_ID)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(unavailable)".to_owned());

    column![
        card_panel(
            column![
                card_eyebrow("RUN NAME & LOCAL STORAGE"),
                text("Run name").size(12).color(style::GREY),
                text_input("Run name…", &app.cfg.name)
                    .on_input(Message::EditRunName)
                    .padding([9, 11])
                    .size(13)
                    .style(style::composer_input),
                kv_line("Storage folder", dir_str),
            ]
            .spacing(10),
        ),
        card_panel(
            column![
                card_eyebrow("OS CREDENTIAL VAULT (OPTIONAL REMOTE DATASETS)"),
                text("Tokens are stored in your OS credential store and never written to JSON or logs.")
                    .size(12.5)
                    .color(style::GREY),
                row![
                    text_input("Paste Hugging Face token…", &app.hf_secret_draft.0)
                        .secure(true)
                        .on_input(|s| Message::EditHfSecretInput(RedactedInput(Zeroizing::new(s))))
                        .padding([9, 11])
                        .size(13)
                        .width(Fill)
                        .style(style::composer_input),
                    button(text("Save").size(12))
                        .padding([8, 14])
                        .on_press(Message::SaveHfSecretToVault)
                        .style(style::control_button),
                    button(text("Clear").size(12))
                        .padding([8, 12])
                        .on_press(Message::ClearHfSecretFromVault)
                        .style(style::tiny_button),
                ]
                .spacing(8)
                .align_y(Center),
                row![
                    text_input("Paste Kaggle API token…", &app.kaggle_secret_draft.0)
                        .secure(true)
                        .on_input(|s| Message::EditKaggleSecretInput(RedactedInput(Zeroizing::new(s))))
                        .padding([9, 11])
                        .size(13)
                        .width(Fill)
                        .style(style::composer_input),
                    button(text("Save").size(12))
                        .padding([8, 14])
                        .on_press(Message::SaveKaggleSecretToVault)
                        .style(style::control_button),
                    button(text("Clear").size(12))
                        .padding([8, 12])
                        .on_press(Message::ClearKaggleSecretFromVault)
                        .style(style::tiny_button),
                ]
                .spacing(8)
                .align_y(Center),
            ]
            .spacing(12),
        ),
        card_panel(
            column![
                card_eyebrow("DATA WIPE"),
                text("Clears local Archx Training state only; Archx Agent files are never touched.")
                    .size(12.5)
                    .color(style::GREY),
                row![
                    button(text("Wipe saved runs").size(12))
                        .padding([7, 12])
                        .on_press(Message::WipeArea(AREA_RUNS))
                        .style(style::tiny_button),
                    button(text("Wipe journal").size(12))
                        .padding([7, 12])
                        .on_press(Message::WipeArea(AREA_JOURNAL))
                        .style(style::tiny_button),
                    button(text("Wipe preferences").size(12))
                        .padding([7, 12])
                        .on_press(Message::WipeArea(AREA_SETTINGS))
                        .style(style::tiny_button),
                ]
                .spacing(8),
            ]
            .spacing(10),
        ),
    ]
    .spacing(16)
    .into()
}
