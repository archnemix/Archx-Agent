//! Purpose: Apple macOS `FormStyle.grouped` Setup surface — multi-dataset combiner with Current & Final sizes, Model Category -> Subcategory hierarchy, active Ratio model sizing, and real-hardware 3-mode workload setups.

use iced::widget::{button, column, container, row, scrollable, space, text, text_input};
use iced::{Border, Center, Color, Element, Fill, Theme};
use zeroize::Zeroizing;

use archx_shared::{storage, style};

use crate::app::{
    APP_ID, AREA_JOURNAL, AREA_RUNS, AREA_SETTINGS, App, DocsTopic, Message, OpenPicker,
    PipelineStage, RedactedInput, Surface,
};
use crate::config::{
    ActivationKind, ComputeTarget, DatasetEntry, DatasetSource, DigitPolicy,
    EmbedScaleMode, InitDist, ResourceProfile,
    LrSchedule, ModelCategory, ModelSubcategory, NormKind, NormPlacement, OptimizerKind,
    PosEncoding, PreTokenizeMode, PrecisionMode, Preset, ResidualScaleMode, RopeScalingMode,
    Routing, TokenizerKind, UnicodeNorm, format_count, format_size_mb,
};
use crate::dataset::format_dataset_bytes;
use crate::hardware::compute_workload_tiers;
use crate::rng::PrngAlgorithm;
use crate::tokenizer::TokenPreviewMode;
use crate::views::{
    banner_notice, disclosure_row, group_footer, group_title, grouped_card, metric_strip,
    group_title_help, picker_row, picker_row_gated, pill_choice_row, pill_choice_row_dyn,
    pill_choice_row_help, segmented_bar, stat_row, stepper_row, stepper_row_help, surface_card,
    toggle_row, toggle_row_help,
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

    // The pipeline ribbon (rendered above this screen by `root_view`) is the
    // primary navigation; inside a stage we only switch sub-views.
    let section: Element<'_, Message> = match tab {
        Tab::Data => data_studio_view(app),
        Tab::Model => model_tab(app),
        Tab::Hardware => column![hardware_tab(app), space().height(16), seeds_tab(app)].spacing(16).into(),
        // Legacy destinations (older messages & doc links still target them).
        Tab::Vocab => vocab_tab(app),
        Tab::Seeds => seeds_tab(app),
        Tab::Vault => vault_tab(app),
    };

    let data_ok = app.dataset.is_some();
    let toks_ok = app.tokenizer.is_some();
    let go_train: Element<'static, Message> = button(
        text("Go to Train \u{2192}")
            .size(12)
            .font(style::STRONG)
            .color(style::BLACK),
    )
    .padding([7, 14])
    .on_press(Message::SelectStage(PipelineStage::Train))
    .style(style::primary_button)
    .into();
    let setup_note = column![
        row![
            text("Setup \u{2014} prepare the run (nothing trains here)")
                .size(14)
                .font(style::STRONG)
                .color(style::WHITE),
            space().width(Fill),
            text(if data_ok { "\u{2713} data" } else { "\u{25CB} data" })
                .size(10.5)
                .color(if data_ok { style::OK } else { style::MUTED }),
            text(if toks_ok { "\u{2713} tokens" } else { "\u{25CB} tokens" })
                .size(10.5)
                .color(if toks_ok { style::OK } else { style::MUTED }),
            text(format!("\u{2713} {} params", format_count(app.cfg.predict_sizes().total_params)))
                .size(10.5)
                .color(style::OK),
            go_train,
        ]
        .align_y(Center)
        .spacing(10),
        text("Pick your data, choose the model shape, check the hardware \u{2014} then Train is where the run actually happens.")
            .size(11.5)
            .color(style::GREY),
    ]
    .spacing(6)
    .padding([14, 16]);

    let form = column![
        container(setup_note)
            .width(Fill)
            .style(|_theme| {
                iced::widget::container::Style::default()
                    .background(style::PANEL_2)
                    .border(iced::Border {
                        color: style::BORDER,
                        width: 1.0,
                        radius: 12.0.into(),
                    })
            }),
        banner_notice(app),
        section,
        space().height(36),
    ]
    .spacing(16)
    .max_width(1020)
    .padding([8, 24]);

    scrollable(container(form).width(Fill).center_x(Fill))
        .width(Fill)
        .height(Fill)
        .style(style::quiet_scroll)
        .into()
}

/// Area ① — the Data Studio: a four-step progression (Sources ▸ Mix ▸
/// Tokenize ▸ Ready) above the active step's screen.
fn data_studio_view(app: &App) -> Element<'_, Message> {
    let st = app.derive_data_studio();
    let steps: Vec<(&'static str, bool, Message)> = crate::pipeline::stages::DataStep::ORDER
        .iter()
        .map(|s| (s.name(), st.focus == *s, Message::SelectDataStep(*s)))
        .collect();
    let bar = segmented_bar(steps);
    let screen: Element<'_, Message> = match st.focus {
        crate::pipeline::stages::DataStep::Sources => sources_view(app),
        crate::pipeline::stages::DataStep::Mix => mix_view(app),
        crate::pipeline::stages::DataStep::Tokenize => vocab_tab(app),
        crate::pipeline::stages::DataStep::Ready => ready_view(app),
    };
    column![
        container(bar)
            .width(Fill)
            .center_x(Fill)
            .padding([16, 20]),
        screen,
    ]
    .spacing(0)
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

fn input_row_help<'a>(
    label: &'static str,
    placeholder: &'static str,
    val: &'a str,
    width: u32,
    on_input: impl Fn(String) -> Message + 'a,
    topic: DocsTopic,
) -> Element<'a, Message> {
    container(
        row![
            row![
                text(label).size(13.5).color(style::WHITE),
                crate::views::help_button(topic),
            ]
            .spacing(6)
            .width(Fill),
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
    .padding([9, 16])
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

/// Row for a saved prepared bundle: identity + stats, with Use / Delete.
fn prepared_row(
    label: String,
    sub: String,
    on_use: Message,
    on_delete: Message,
) -> Element<'static, Message> {
    container(
        row![
            text(label).size(13.5).color(style::WHITE),
            text(sub).size(12.5).color(style::GREY).width(Fill),
            button(text("Use").size(12.5).font(style::LABEL))
                .padding([5, 12])
                .on_press(on_use)
                .style(style::control_button),
            button(text("Delete").size(12.5).font(style::LABEL))
                .padding([5, 12])
                .on_press(on_delete)
                .style(style::ghost_button),
        ]
        .spacing(10)
        .align_y(Center),
    )
    .width(Fill)
    .padding([8, 16])
    .into()
}

fn docs_jump_link(label: &'static str, topic: DocsTopic) -> Element<'static, Message> {
    button(text(label).size(12).color(style::DIM))
        .padding([4, 8])
        .on_press(Message::OpenDocsTopic(topic))
        .style(style::ghost_button)
        .into()
}

fn format_eta(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "—".to_owned();
    }
    if secs < 60.0 {
        format!("{secs:.0}s")
    } else if secs < 3600.0 {
        format!("{:.1}m", secs / 60.0)
    } else if secs < 86400.0 {
        format!("{:.1}h", secs / 3600.0)
    } else {
        format!("{:.1}d", secs / 86400.0)
    }
}

// ── 1. DATA (MULTI-DATASET COMBINER + CURRENT & FINAL SIZE) ──────────────────


/// (docs, chars) for a built-in corpus from the one-time App measurement.
fn builtin_size(app: &App, source: DatasetSource) -> Option<(usize, usize)> {
    let i = match source {
        DatasetSource::BuiltinTinyDialogues => 0,
        DatasetSource::BuiltinRustCode => 1,
        DatasetSource::BuiltinLogicQa => 2,
        DatasetSource::BuiltinClassicVerse => 3,
        _ => return None,
    };
    Some(app.builtin_sizes[i])
}

/// One mix row: checkbox · name + live size · weight stepper (×1…×8) · remove (external only).
// All row content is owned (names are cloned to String, ids/flags are Copy).
fn mix_row(app: &App, entry: &DatasetEntry) -> Element<'static, Message> {
    let eid = entry.id;
    let enabled = entry.enabled;
    let focused = eid == app.cfg.dataset.focused_entry_id;
    let stat = app.dataset.as_ref().and_then(|d| d.entry_stat(eid));
    let size_meta = match stat {
        Some(st) if st.raw_bytes > 0 => format!(
            "{} · {} docs",
            format_dataset_bytes(st.raw_bytes),
            st.raw_docs
        ),
        _ => match builtin_size(app, entry.source) {
            Some((docs, chars)) => {
                format!("{} · {} docs", format_dataset_bytes(chars), docs)
            }
            None => "—".to_owned(),
        },
    };

    let check_btn = button(
        text(if enabled { "✓" } else { "○" })
            .size(12)
            .font(style::STRONG),
    )
    .padding([3, 8])
    .on_press(Message::ToggleDatasetEntry(eid))
    .style(move |t, s| style::mini_toggle(enabled, t, s));

    let focus_btn = button(
        row![
            text(entry.display_name())
                .size(13.5)
                .font(if focused { style::STRONG } else { style::LABEL })
                .color(if enabled { style::WHITE } else { style::GREY })
                .width(Fill),
            text(size_meta).size(12).color(style::GREY),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .width(Fill)
    .padding([6, 8])
    .on_press(Message::FocusDatasetEntry(eid))
    .style(|_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if hovered {
                    style::PANEL_2
                } else {
                    Color::TRANSPARENT
                }
                .into(),
            ),
            text_color: style::WHITE,
            border: Border {
                radius: 8.0.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    });

    let mut right_controls = row![
        button(text("−").size(11.5))
            .padding([2, 7])
            .on_press(Message::AdjustDatasetEntryWeight(eid, -1))
            .style(style::tiny_button),
        text(format!("{}×", entry.repeat_weight))
            .size(11.5)
            .color(style::GREY),
        button(text("+").size(11.5))
            .padding([2, 7])
            .on_press(Message::AdjustDatasetEntryWeight(eid, 1))
            .style(style::tiny_button),
    ]
    .spacing(4)
    .align_y(Center);

    if eid > 4 {
        right_controls = right_controls.push(
            button(text("×").size(12).color(style::DIM))
                .padding([2, 6])
                .on_press(Message::RemoveDatasetEntry(eid))
                .style(style::ghost_button),
        );
    }

    container(
        row![check_btn, focus_btn, right_controls]
            .spacing(8)
            .align_y(Center),
    )
    .width(Fill)
    .padding([6, 12])
    .into()
}

/// ①-1 Sources — built-in corpora (lab-relevant first) + external feeds, with
/// the live Current/Final size strip.
fn sources_view(app: &App) -> Element<'_, Message> {
    let ds_cfg = &app.cfg.dataset;
    let lab = crate::labs::Lab::for_id(app.lab);
    let focused_id = ds_cfg.focused_entry_id;

    let (cur_bytes, cur_docs, _cur_name) = match &app.dataset {
        Some(ds) => {
            if let Some(st) = ds
                .entry_stat(focused_id)
                .or_else(|| ds.entry_stats.iter().find(|s| s.enabled))
                .or_else(|| ds.entry_stats.first())
            {
                (st.raw_bytes, st.raw_docs, st.name.clone())
            } else {
                (0, 0, "Selected Dataset".to_owned())
            }
        }
        None => (0, 0, "Selected Dataset".to_owned()),
    };
    let (final_bytes, _final_docs, _active_count) = match &app.dataset {
        Some(ds) => (
            ds.total_bytes,
            ds.train_docs.len() + ds.val_docs.len(),
            ds.active_sources,
        ),
        None => (0, 0, ds_cfg.enabled_count()),
    };
    let final_tokens = app.corpus_train_tokens + app.corpus_val_tokens;

    let mut builtin_rows: Vec<Element<'_, Message>> = Vec::new();
    for source in lab.builtin_priority {
        if let Some(entry) = ds_cfg.entries.iter().find(|e| e.source == source) {
            builtin_rows.push(mix_row(app, entry));
        }
    }
    let external_rows: Vec<Element<'_, Message>> = ds_cfg
        .entries
        .iter()
        .filter(|e| !e.source.is_builtin())
        .map(|e| mix_row(app, e))
        .collect();

    let external_sources = [
        DatasetSource::LocalPath,
        DatasetSource::HuggingFaceHub,
        DatasetSource::KaggleDataset,
        DatasetSource::CustomUrl,
    ];
    let selected_ext = if ds_cfg.source.is_builtin() {
        DatasetSource::LocalPath
    } else {
        ds_cfg.source
    };
    let ext_options = external_sources
        .into_iter()
        .map(|s| {
            (
                s.label().to_owned(),
                String::new(),
                selected_ext == s,
                Message::SelectDatasetSource(s),
            )
        })
        .collect();

    let mut add_rows: Vec<Element<'_, Message>> = vec![picker_row(
        "External Type",
        OpenPicker::DatasetSource,
        app.open_picker,
        selected_ext.label(),
        ext_options,
    )];

    match selected_ext {
        DatasetSource::LocalPath => add_rows.push(input_row(
            "File or Folder",
            "/path/to/corpus.jsonl",
            &ds_cfg.local_path,
            280,
            Message::EditLocalPath,
        )),
        DatasetSource::HuggingFaceHub => {
            add_rows.push(input_row(
                "Repository",
                "owner/dataset",
                &ds_cfg.hf_repo,
                240,
                Message::EditHfRepo,
            ));
            add_rows.push(input_row(
                "Split",
                "train",
                &ds_cfg.hf_split,
                140,
                Message::EditHfSplit,
            ));
        }
        DatasetSource::KaggleDataset => {
            add_rows.push(input_row(
                "Dataset",
                "owner/slug",
                &ds_cfg.kaggle_slug,
                240,
                Message::EditKaggleSlug,
            ));
            add_rows.push(input_row_help(
                "File",
                "train.jsonl",
                &ds_cfg.kaggle_file,
                180,
                Message::EditKaggleFile,
                DocsTopic::Datasets
            ));
        }
        DatasetSource::CustomUrl => add_rows.push(input_row(
            "URL",
            "https://…",
            &ds_cfg.custom_url,
            280,
            Message::EditCustomUrl,
        )),
        _ => {}
    }

    add_rows.push(action_row(
        "Combine",
        "Append source into active mix".to_owned(),
        if app.dataset_busy {
            "Fetching…"
        } else {
            "Add to Mix"
        },
        (!app.dataset_busy).then_some(Message::AddDatasetSourceToMix),
    ));

    column![
        metric_strip([
            ("Current Size", format_dataset_bytes(cur_bytes)),
            ("Current Docs", format!("{cur_docs}")),
            ("Final Size", format_dataset_bytes(final_bytes)),
            ("Final Tokens", format_count(final_tokens)),
        ]),
        column![
            group_title_help("Built-in Corpora", DocsTopic::Datasets),
            grouped_card(builtin_rows),
            group_footer("Lab-relevant corpora are listed first for the active lab."),
        ]
        .spacing(6),
        column![
            group_title_help("External Sources", DocsTopic::Datasets),
            grouped_card(external_rows),
            group_footer("Local files, Hugging Face repos, Kaggle datasets and direct URLs — weighted ×1…×8."),
        ]
        .spacing(6),
        preview_source_block(app),
        column![group_title("Add External Source"), grouped_card(add_rows)].spacing(6),
    ]
    .spacing(16)
    .into()
}

/// ①-2 Mix & Curate — split, dedup, length filters, shuffle seed + sample.
fn mix_view(app: &App) -> Element<'_, Message> {
    let ds_cfg = &app.cfg.dataset;

    let sample: Element<'_, Message> = if let Some(first) =
        app.dataset.as_ref().and_then(|d| d.train_docs.first())
    {
        column![
            group_title("Combined Sample"),
            surface_card(text(first.clone()).size(12.5).color(style::GREY)),
        ]
        .spacing(6)
        .into()
    } else {
        space().height(0).into()
    };

    let adv: Element<'_, Message> = if app.advanced_open {
        grouped_card(vec![
            input_row_help(
                "Text Column",
                "text",
                &ds_cfg.text_field,
                150,
                Message::EditTextField,
                DocsTopic::Datasets
            ),
            input_row_help(
                "Prompt Column",
                "prompt",
                &ds_cfg.prompt_field,
                150,
                Message::EditPromptField,
                DocsTopic::Datasets
            ),
            input_row_help(
                "Reply Column",
                "response",
                &ds_cfg.response_field,
                150,
                Message::EditResponseField,
                DocsTopic::Datasets
            ),
        ])
    } else {
        space().height(0).into()
    };

    let unified: Element<'_, Message> = match app.dataset.as_ref() {
        Some(ds) if !ds.entry_stats.is_empty() => {
            let active: Vec<_> = ds
                .entry_stats
                .iter()
                .filter(|s| s.enabled && s.raw_docs > 0)
                .collect();
            let rows: Vec<Element<'_, Message>> = active
                .iter()
                .map(|s| {
                    stat_row(
                        s.name.clone(),
                        format!(
                            "{} · {} docs · {}",
                            s.raw_format,
                            format_count(s.raw_docs),
                            s.modality_tag
                        ),
                    )
                })
                .collect();
            let summary = if active.is_empty() {
                "No active sources yet.".to_owned()
            } else if app.lab.data_kind() == "text" {
                let tags: Vec<&str> = active.iter().map(|s| s.modality_tag.as_str()).collect();
                let distinct: Vec<String> = {
                    let mut v: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
                    v.sort();
                    v.dedup();
                    v
                };
                format!(
                    "Model expects {} · tagged as {}",
                    app.lab.data_kind(),
                    distinct.join(" / ")
                )
            } else {
                format!(
                    "This lab prepares {} — every source here is text (engine: {}).",
                    app.lab.data_kind(),
                    app.lab.engine_status()
                )
            };
            let body: Vec<Element<'_, Message>> = if rows.is_empty() {
                vec![
                    text("No active sources with data yet — enable a source in step ①.")
                        .size(12.5)
                        .color(style::GREY)
                        .into()
                ]
            } else {
                let mut v = rows;
                v.push(stat_row("Model match", summary));
                v
            };
            column![
                group_title_help("Unified Format", DocsTopic::Datasets),
                grouped_card(body),
                group_footer(
                    "Every source is converted to one clean plain-text document format before tokenizing. Field mapping (Advanced) controls how rows become text.",
                ),
            ]
            .spacing(6)
            .into()
        }
        _ => space().height(0).into(),
    };

    column![
        unified,
        column![
            group_title("Curate the Mix"),
            grouped_card(vec![
                stepper_row_help(
                    "Train Split",
                    format!("{}%", ds_cfg.train_pct),
                    Message::AdjustTrainSplit(-5),
                    Message::AdjustTrainSplit(5),
                    DocsTopic::Datasets
                ),
                toggle_row_help(
                    "Deduplicate Across Mix",
                    ds_cfg.deduplicate,
                    Message::ToggleDeduplicate,
                    DocsTopic::OptionTradeoffs
                ),
                input_row_help(
                    "Min Length",
                    "8",
                    &app.min_chars_input,
                    110,
                    Message::EditMinChars,
                    DocsTopic::Datasets
                ),
                input_row_help(
                    "Max Length",
                    "8000",
                    &app.max_chars_input,
                    110,
                    Message::EditMaxChars,
                    DocsTopic::Datasets
                ),
                input_row_help(
                    "Shuffle Seed",
                    "42",
                    &app.shuffle_seed_input,
                    110,
                    Message::EditShuffleSeed,
                    DocsTopic::Datasets
                ),
            ]),
            group_footer(format!(
                "{} active source(s) · {} train tokens after the last prepare.",
                ds_cfg.enabled_count(),
                app.corpus_train_tokens
            )),
        ]
        .spacing(6),
        sample,
        row![
            disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
            space().width(Fill),
            docs_jump_link("Pros & Cons ›", DocsTopic::OptionTradeoffs),
            docs_jump_link("Guide: Combining Datasets ›", DocsTopic::Datasets),
        ]
        .spacing(10)
        .align_y(Center),
        adv,
    ]
    .spacing(16)
    .into()
}

/// ①-4 Data ready — validation summary + Prepare / Re-prepare.
fn ready_view(app: &App) -> Element<'_, Message> {
    let ds_cfg = &app.cfg.dataset;
    let (final_bytes, final_docs, active_count) = match &app.dataset {
        Some(ds) => (
            ds.total_bytes,
            ds.train_docs.len() + ds.val_docs.len(),
            ds.active_sources,
        ),
        None => (0, 0, ds_cfg.enabled_count()),
    };
    let final_tokens = app.corpus_train_tokens + app.corpus_val_tokens;
    let prepared = app
        .dataset
        .as_ref()
        .map(|d| !d.train_docs.is_empty())
        .unwrap_or(false);

    let status = if app.dataset_busy {
        text("Preparing…").size(13).color(style::GREY)
    } else if prepared {
        text("Prepared — the cached bundle is ready for the train pipeline.")
            .size(13)
            .color(style::OK)
    } else {
        text("Not prepared yet — press Prepare to validate, split and cache the combined bundle.")
            .size(13)
            .color(style::GREY)
    };

    let saved_bundles: Element<'_, Message> = if app.prepared_datasets.is_empty() {
        space().height(0).into()
    } else {
        let rows: Vec<Element<'_, Message>> = app
            .prepared_datasets
            .iter()
            .map(|d| {
                let short = if d.bundle_sha256.len() >= 12 {
                    d.bundle_sha256[..12].to_string()
                } else {
                    "bundle".to_owned()
                };
                let sub = format!(
                    "{} · {} docs · {}",
                    d.source_label,
                    d.total_kept(),
                    format_dataset_bytes(d.total_bytes)
                );
                prepared_row(
                    short,
                    sub,
                    Message::UsePreparedDataset(d.bundle_sha256.clone()),
                    Message::DeletePreparedDataset(d.bundle_sha256.clone()),
                )
            })
            .collect();
        column![
            group_title("Saved prepared datasets"),
            grouped_card(rows),
            group_footer(
                "Bundles are saved to this model's folder when you press Prepare — switch models and pick a bundle back without re-preparing.",
            ),
        ]
        .spacing(6)
        .into()
    };

    column![
        metric_strip([
            ("Final Size", format_dataset_bytes(final_bytes)),
            ("Final Docs", format!("{final_docs}")),
            ("Final Tokens", format_count(final_tokens)),
            ("Active Sources", format!("{active_count}")),
        ]),
        column![
            group_title("Validation"),
            grouped_card(vec![
                stat_row("Active sources", format!("{active_count}")),
                stat_row("Final size", format_dataset_bytes(final_bytes)),
                stat_row("Final docs", format!("{final_docs}")),
                stat_row("Final tokens", format_count(final_tokens)),
                stat_row(
                    "Train / val split",
                    format!("{}% / {}%", ds_cfg.train_pct, ds_cfg.val_pct),
                ),
                stat_row("Shuffle seed", format!("{}", ds_cfg.shuffle_seed)),
                stat_row(
                    "Bundle sha256",
                    match &app.dataset {
                        Some(d) if !d.bundle_sha256.is_empty() => {
                            format!("{}…", &d.bundle_sha256[..16])
                        }
                        _ => "—".to_owned(),
                    },
                ),
            ]),
            group_footer("The prepared bundle is sha256-hashed and cached to disk as the train pipeline's warm-up input."),
        ]
        .spacing(6),
        status,
        action_row(
            "Prepare",
            "Validate, dedup, split and cache the combined bundle".to_owned(),
            if app.dataset_busy {
                "Preparing…"
            } else if prepared {
                "Re-prepare"
            } else {
                "Prepare"
            },
            (!app.dataset_busy).then_some(Message::PrepareDataset),
        ),
        saved_bundles,
        docs_jump_link("Guide: Combining Datasets ›", DocsTopic::Datasets),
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
        input_row_help(
            "File",
            "/path/to/tokenizer.json",
            &tk_cfg.pretrained_path,
            260,
            Message::EditPretrainedTokenizerPath,
            DocsTopic::Tokenizers
        )
    } else {
        stepper_row_help(
            "Vocab Size",
            tk_cfg.vocab_size.to_string(),
            Message::AdjustVocabSize(-64),
            Message::AdjustVocabSize(64),
            DocsTopic::Tokenizers
        )
    };

    let built_str = app
        .tokenizer
        .as_ref()
        .map(|_| {
            format!(
                "{} tok/sample · {:.2} ch/tok",
                app.tokenizer_preview.tokens.len(),
                app.tokenizer_preview.chars_per_token
            )
        })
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
                format!(
                    "{} vocab · {:.2} ch/tok",
                    r.actual_vocab_size, r.chars_per_token
                ),
                "Select",
                Some(Message::SelectTokenizerKind(r.kind)),
            ));
        }

        column![
            grouped_card(vec![
                pill_choice_row_help(
                    "Boundaries",
                    vec![
                        (
                            "GPT-4",
                            tk_cfg.pre_tokenize == PreTokenizeMode::Gpt4Regex,
                            Message::SelectPreTokenize(PreTokenizeMode::Gpt4Regex),
                        ),
                        (
                            "Words",
                            tk_cfg.pre_tokenize == PreTokenizeMode::WhitespacePunct,
                            Message::SelectPreTokenize(PreTokenizeMode::WhitespacePunct),
                        ),
                        (
                            "Code",
                            tk_cfg.pre_tokenize == PreTokenizeMode::CodeIndentAware,
                            Message::SelectPreTokenize(PreTokenizeMode::CodeIndentAware),
                        ),
                        (
                            "Raw",
                            tk_cfg.pre_tokenize == PreTokenizeMode::RawStream,
                            Message::SelectPreTokenize(PreTokenizeMode::RawStream),
                        ),
                    ],
                    DocsTopic::Tokenizers
                ),
                pill_choice_row_help(
                    "Digits",
                    vec![
                        (
                            "Single",
                            tk_cfg.digit_policy == DigitPolicy::IndividualDigits,
                            Message::SelectDigitPolicy(DigitPolicy::IndividualDigits),
                        ),
                        (
                            "3-Digit",
                            tk_cfg.digit_policy == DigitPolicy::ChunksOf3,
                            Message::SelectDigitPolicy(DigitPolicy::ChunksOf3),
                        ),
                        (
                            "Whole",
                            tk_cfg.digit_policy == DigitPolicy::WholeNumbers,
                            Message::SelectDigitPolicy(DigitPolicy::WholeNumbers),
                        ),
                    ],
                    DocsTopic::Tokenizers
                ),
                pill_choice_row_help(
                    "Unicode",
                    vec![
                        (
                            "Lossless",
                            tk_cfg.normalization == UnicodeNorm::None,
                            Message::SelectUnicodeNorm(UnicodeNorm::None),
                        ),
                        (
                            "Clean",
                            tk_cfg.normalization == UnicodeNorm::CleanWhitespace,
                            Message::SelectUnicodeNorm(UnicodeNorm::CleanWhitespace),
                        ),
                        (
                            "Lower",
                            tk_cfg.normalization == UnicodeNorm::Lowercase,
                            Message::SelectUnicodeNorm(UnicodeNorm::Lowercase),
                        ),
                    ],
                    DocsTopic::Tokenizers
                ),
                stepper_row_help(
                    "Subword Dropout",
                    format!("{:.2}", tk_cfg.subword_dropout),
                    Message::AdjustSubwordDropout(-0.02),
                    Message::AdjustSubwordDropout(0.02),
                    DocsTopic::OptionTradeoffs
                ),
                toggle_row_help(
                    "Byte Fallback",
                    tk_cfg.byte_fallback,
                    Message::ToggleByteFallback,
                    DocsTopic::Tokenizers
                ),
                input_row_help(
                    "Special Tokens",
                    "<think>,</think>",
                    &tk_cfg.custom_special_tokens,
                    220,
                    Message::EditCustomSpecials,
                    DocsTopic::Tokenizers
                ),
            ]),
            column![group_title("Comparison"), grouped_card(arena_rows)].spacing(6),
        ]
        .spacing(16)
        .into()
    } else {
        space().height(0).into()
    };

    let sample_body: Element<'_, Message> = if app.token_preview_mode == TokenPreviewMode::DataDoc {
        match app.data_token_preview.as_ref() {
            None => {
                let hint = if app.tokenizer.is_none() {
                    "Build the vocabulary above first — then you can preview exactly what the model will see.".to_owned()
                } else {
                    "Prepare your data in step ① first — then any document from your mix can be previewed here.".to_owned()
                };
                text(hint).size(12).color(style::GREY).into()
            }
            Some(p) => {
                let tok_str: String = p
                    .preview
                    .tokens
                    .iter()
                    .take(24)
                    .map(|(_, tok)| format!("[{tok}]"))
                    .collect::<Vec<_>>()
                    .join(" ");
                column![
                    text(format!("“{}{}”", p.excerpt, if p.truncated { "…" } else { "" }))
                        .size(12)
                        .color(style::GREY),
                    text(tok_str).size(12).color(style::WHITE),
                    stat_row(
                        "Document",
                        format!(
                            "doc {} of {} · {} chars{}",
                            p.doc_index + 1,
                            p.doc_count,
                            format_count(p.doc_chars),
                            if p.truncated { " · first 240 shown" } else { "" }
                        ),
                    ),
                    stat_row(
                        "Sample tokens",
                        format!(
                            "{} tok · {:.2} ch/tok",
                            p.preview.tokens.len(),
                            p.preview.chars_per_token
                        ),
                    ),
                    action_row(
                        "Browse",
                        format!("{} train documents in the mix", p.doc_count),
                        "Next ▸",
                        Some(Message::NextDataPreviewDoc),
                    ),
                ]
                .spacing(10)
                .into()
            }
        }
    } else {
        column![
            text_input("Sample text…", &app.tokenizer_sample)
                .on_input(Message::EditTokenizerSample)
                .padding([7, 10])
                .size(13)
                .style(style::composer_input),
            text(tokens_str).size(12).color(style::GREY),
        ]
        .spacing(10)
        .into()
    };

    column![
        column![
            group_title_help("Tokenizer", DocsTopic::Tokenizers),
            grouped_card(vec![
                picker_row(
                    "Algorithm",
                    OpenPicker::TokenizerKind,
                    app.open_picker,
                    tk_cfg.kind.label(),
                    options,
                ),
                size_or_path,
                toggle_row_help(
                    "Sequence Packing",
                    tk_cfg.sequence_packing,
                    Message::ToggleSequencePacking,
                    DocsTopic::Tokenizers
                ),
                action_row(
                    "Vocabulary",
                    built_str,
                    "Rebuild",
                    Some(Message::BuildTokenizer),
                ),
            ]),
            group_footer(resource_profile_note(app)),
        ]
        .spacing(6),
        column![
            group_title("Sample"),
            surface_card(
                column![
                    pill_choice_row(
                        "Source",
                        vec![
                            (
                                "Typed text",
                                app.token_preview_mode == TokenPreviewMode::Typed,
                                Message::TokenPreviewModeChanged(TokenPreviewMode::Typed),
                            ),
                            (
                                "From your data",
                                app.token_preview_mode == TokenPreviewMode::DataDoc,
                                Message::TokenPreviewModeChanged(TokenPreviewMode::DataDoc),
                            ),
                        ],
                    ),
                    sample_body,
                ]
                .spacing(10),
            ),
        ]
        .spacing(6),
        row![
            disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
            space().width(Fill),
            docs_jump_link("Pros & Cons ›", DocsTopic::OptionTradeoffs),
            docs_jump_link("Guide: Tokenizers ›", DocsTopic::Tokenizers),
        ]
        .spacing(10)
        .align_y(Center),
        adv,
    ]
    .spacing(16)
    .into()
}

// ── 3. MODEL (CATEGORY -> SUBCATEGORY + ACTIVE RATIO RESIZING + USER STEPS) ─

fn live_spec_card(app: &App) -> Element<'_, Message> {
    let m = &app.cfg.model;
    let sz = app.cfg.predict_sizes();
    let head_dim = m.head_dim();
    let spec_line = format!(
        "{}L \u{00d7} {}d \u{00d7} {}H ({}d) \u{00b7} seq {} \u{00b7} {} \u{00b7} {} \u{00b7} {} {} \u{00b7} FFN {} \u{00b7} causal{}",
        m.n_layers,
        m.d_model,
        m.n_heads,
        head_dim,
        m.seq_len,
        m.activation.label(),
        m.pos_encoding.label(),
        m.norm.label(),
        m.norm_placement.label(),
        m.d_ff,
        if m.tie_embeddings { ", tied embeddings" } else { "" }
    );
    let routing_line = if m.routing == Routing::MoE {
        format!(
            "MoE \u{00b7} {} experts \u{00b7} top-{} \u{00b7} {} shared",
            m.moe.n_experts, m.moe.top_k, m.moe.n_shared_experts
        )
    } else {
        "Dense FFN".to_owned()
    };
    let context_line = if m.sliding_window > 0 {
        format!("sliding \u{00d7} {}", format_count(m.sliding_window))
    } else {
        format!("full \u{00d7} {}", format_count(m.seq_len))
    };

    surface_card(column![
        row![
            text("Live Spec").size(13).font(style::LABEL).color(style::GREY).width(Fill),
            text(app.cfg.model_subcategory.label().to_owned())
                .size(11)
                .color(style::MUTED_2),
        ],
        space().height(8),
        text(spec_line).size(12.5).color(style::WHITE),
        space().height(10),
        stat_row("Routing", routing_line),
        stat_row("Context", context_line),
        stat_row("KV heads", m.n_kv_heads.to_string()),
        stat_row(
            "Parameters",
            format_count(sz.total_params),
        ),
        stat_row(
            "Per layer",
            format_count(sz.total_params / m.n_layers.max(1)),
        ),
        stat_row("Safetensors", format_size_mb(sz.fp32_safetensors_mb)),
    ]
    .spacing(6))
}

fn model_tab(app: &App) -> Element<'_, Message> {
    let m = &app.cfg.model;
    let h = &app.cfg.hyper;
    let sz = app.cfg.predict_sizes();
    let corpus_tokens = app.estimated_corpus_tokens().unwrap_or(20_000);
    let ratio = app.cfg.token_param_ratio(Some(corpus_tokens));

    // Category -> Subcategory gated pickers (only Transformer enabled right now!)
    let cat_opts = ModelCategory::ALL
        .into_iter()
        .map(|c| {
            let enabled = c.is_enabled();
            (
                c.label().to_owned(),
                if enabled {
                    String::new()
                } else {
                    "Upcoming".to_owned()
                },
                app.cfg.model_category == c,
                enabled.then_some(Message::SelectModelCategory(c)),
            )
        })
        .collect();

    let sub_opts = ModelSubcategory::TRANSFORMER_ALL
        .into_iter()
        .map(|s| {
            let enabled = s.is_enabled();
            (
                s.label().to_owned(),
                if enabled {
                    String::new()
                } else {
                    "Upcoming".to_owned()
                },
                app.cfg.model_subcategory == s,
                enabled.then_some(Message::SelectModelSubcategory(s)),
            )
        })
        .collect();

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

    // Active Token-to-Parameter Ratio pills — changing ratio actively resizes the model!
    let ratio_choices: Vec<(&'static str, bool, Message)> = [
        (5.0, "5×"),
        (10.0, "10×"),
        (20.0, "20×"),
        (40.0, "40×"),
        (80.0, "80×"),
    ]
    .into_iter()
    .map(|(v, lbl)| {
        let on = app.cfg.auto_size_from_ratio
            && (app.cfg.target_tokens_per_param - v).abs() < (v * 0.12).max(0.5);
        (lbl, on, Message::ApplyTokensPerParamRatio(v))
    })
    .collect();

    let mut arch_rows: Vec<Element<'_, Message>> = vec![
        picker_row(
            "Manual Preset",
            OpenPicker::ModelPreset,
            app.open_picker,
            app.cfg.preset.label(),
            preset_opts,
        ),
        stepper_row_help(
            "Layers",
            m.n_layers.to_string(),
            Message::AdjustLayers(-1),
            Message::AdjustLayers(1),
            DocsTopic::ModelScaling
        ),
        stepper_row_help(
            "Width",
            m.d_model.to_string(),
            Message::AdjustDModel(-1),
            Message::AdjustDModel(1),
            DocsTopic::ModelScaling
        ),
        stepper_row_help(
            "Heads",
            m.n_heads.to_string(),
            Message::AdjustHeads(-1),
            Message::AdjustHeads(1),
            DocsTopic::ModelScaling
        ),
        stepper_row_help(
            "Context",
            m.seq_len.to_string(),
            Message::AdjustSeqLen(-32),
            Message::AdjustSeqLen(32),
            DocsTopic::ModelScaling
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

    let passes = (ratio.scheduled_tokens as f64) / (corpus_tokens.max(1) as f64);

    let adv: Element<'_, Message> = if app.advanced_open {
        grouped_card(vec![
            stepper_row_help(
                "KV Heads",
                m.n_kv_heads.to_string(),
                Message::AdjustKvHeads(-1),
                Message::AdjustKvHeads(1),
                DocsTopic::ModelScaling
            ),
            stepper_row_help(
                "FFN Width",
                m.d_ff.to_string(),
                Message::AdjustDff(-64),
                Message::AdjustDff(64),
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "Norm",
                NormKind::ALL
                    .into_iter()
                    .map(|n| (n.label(), m.norm == n, Message::SelectNorm(n)))
                    .collect(),
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "Placement",
                vec![
                    (
                        "Pre",
                        m.norm_placement == NormPlacement::PreNorm,
                        Message::SelectNormPlacement(NormPlacement::PreNorm),
                    ),
                    (
                        "Post",
                        m.norm_placement == NormPlacement::PostNorm,
                        Message::SelectNormPlacement(NormPlacement::PostNorm),
                    ),
                    (
                        "Sandwich",
                        m.norm_placement == NormPlacement::SandwichNorm,
                        Message::SelectNormPlacement(NormPlacement::SandwichNorm),
                    ),
                ],
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "Activation",
                ActivationKind::ALL
                    .into_iter()
                    .map(|a| (a.label(), m.activation == a, Message::SelectActivation(a)))
                    .collect(),
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "Position",
                vec![
                    (
                        "RoPE",
                        m.pos_encoding == PosEncoding::RoPE,
                        Message::SelectPosEncoding(PosEncoding::RoPE),
                    ),
                    (
                        "Sine",
                        m.pos_encoding == PosEncoding::Sinusoidal,
                        Message::SelectPosEncoding(PosEncoding::Sinusoidal),
                    ),
                    (
                        "Learned",
                        m.pos_encoding == PosEncoding::Learned,
                        Message::SelectPosEncoding(PosEncoding::Learned),
                    ),
                    (
                        "None",
                        m.pos_encoding == PosEncoding::None,
                        Message::SelectPosEncoding(PosEncoding::None),
                    ),
                ],
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "RoPE Scale",
                vec![
                    (
                        "1×",
                        m.rope_scaling == RopeScalingMode::None,
                        Message::SelectRopeScaling(RopeScalingMode::None),
                    ),
                    (
                        "2×",
                        m.rope_scaling == RopeScalingMode::Linear2x,
                        Message::SelectRopeScaling(RopeScalingMode::Linear2x),
                    ),
                    (
                        "4×",
                        m.rope_scaling == RopeScalingMode::Linear4x,
                        Message::SelectRopeScaling(RopeScalingMode::Linear4x),
                    ),
                    (
                        "NTK",
                        m.rope_scaling == RopeScalingMode::NtkDynamic,
                        Message::SelectRopeScaling(RopeScalingMode::NtkDynamic),
                    ),
                ],
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "Init",
                vec![
                    (
                        "Normal",
                        m.init_dist == InitDist::Normal,
                        Message::SelectInitDist(InitDist::Normal),
                    ),
                    (
                        "Trunc",
                        m.init_dist == InitDist::TruncatedNormal,
                        Message::SelectInitDist(InitDist::TruncatedNormal),
                    ),
                    (
                        "Xavier",
                        m.init_dist == InitDist::XavierUniform,
                        Message::SelectInitDist(InitDist::XavierUniform),
                    ),
                    (
                        "Kaiming",
                        m.init_dist == InitDist::KaimingNormal,
                        Message::SelectInitDist(InitDist::KaimingNormal),
                    ),
                ],
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "Embed Scale",
                vec![
                    (
                        "1×",
                        m.embed_scale == EmbedScaleMode::One,
                        Message::SelectEmbedScale(EmbedScaleMode::One),
                    ),
                    (
                        "√d",
                        m.embed_scale == EmbedScaleMode::SqrtDModel,
                        Message::SelectEmbedScale(EmbedScaleMode::SqrtDModel),
                    ),
                ],
                DocsTopic::ModelScaling
            ),
            pill_choice_row_help(
                "Residual Scale",
                vec![
                    (
                        "1×",
                        m.residual_scale_mode == ResidualScaleMode::Standard,
                        Message::SelectResidualScaleMode(ResidualScaleMode::Standard),
                    ),
                    (
                        "1/√2L",
                        m.residual_scale_mode == ResidualScaleMode::Gpt2DepthScaled,
                        Message::SelectResidualScaleMode(ResidualScaleMode::Gpt2DepthScaled),
                    ),
                    (
                        "μP",
                        m.residual_scale_mode == ResidualScaleMode::MuPWidthScaled,
                        Message::SelectResidualScaleMode(ResidualScaleMode::MuPWidthScaled),
                    ),
                ],
                DocsTopic::ModelScaling
            ),
            toggle_row_help(
                "Tie Embeddings",
                m.tie_embeddings,
                Message::ToggleTieEmbeddings,
                DocsTopic::OptionTradeoffs
            ),
            toggle_row_help("QK-Norm", m.qk_norm, Message::ToggleQkNorm, DocsTopic::OptionTradeoffs),
            toggle_row_help("NaN Rollback", h.nan_rollback, Message::ToggleNanRollback, DocsTopic::OptionTradeoffs),
            input_row_help(
                "Learning Rate",
                "0.0030",
                &app.lr_input,
                110,
                Message::EditLearningRate,
                DocsTopic::ModelScaling
            ),
            input_row_help(
                "Weight Decay",
                "0.010",
                &app.weight_decay_input,
                110,
                Message::EditWeightDecay,
                DocsTopic::OptionTradeoffs
            ),
            input_row_help(
                "Grad Clip",
                "1.00",
                &app.grad_clip_input,
                110,
                Message::EditGradClip,
                DocsTopic::OptionTradeoffs
            ),
        ])
    } else {
        space().height(0).into()
    };

    column![
        metric_strip([
            ("Parameters", format_count(sz.total_params)),
            ("Safetensors", format_size_mb(sz.fp32_safetensors_mb)),
            ("Train Tokens", format_count(corpus_tokens)),
            ("Peak RAM", format_size_mb(sz.peak_train_ram_mb)),
        ]),
        live_spec_card(app),
        column![
            group_title("This model"),
            grouped_card(vec![
                text_input("Model name \u{2014} save points are stored under this name", &app.model_name_input)
                    .on_input(Message::EditRunName)
                    .into(),
            ]),
            group_footer("Every checkpoint, resume state and saved config lives in a folder named after this model."),
        ]
        .spacing(6),
        column![
            group_title_help("Model Family", DocsTopic::ModelScaling),
            grouped_card(vec![
                picker_row_gated(
                    "Category",
                    OpenPicker::ModelCategory,
                    app.open_picker,
                    app.cfg.model_category.label(),
                    cat_opts,
                ),
                picker_row_gated(
                    "Subcategory",
                    OpenPicker::ModelSubcategory,
                    app.open_picker,
                    app.cfg.model_subcategory.label(),
                    sub_opts,
                ),
            ]),
            group_footer("Transformer is enabled right now; additional categories unlock in upcoming engines."),
        ]
        .spacing(6),
        column![
            group_title("Ratio Model Sizing"),
            grouped_card(vec![
                toggle_row_help(
                    "Auto-Size Model from Ratio",
                    app.cfg.auto_size_from_ratio,
                    Message::ToggleAutoSizeFromRatio,
                    DocsTopic::ModelScaling
                ),
                pill_choice_row_help("Tokens / Param", ratio_choices, DocsTopic::ModelScaling),
                input_row_help(
                    "Target Ratio",
                    "20",
                    &app.target_ratio_input,
                    100,
                    Message::EditTokensPerParamRatio,
                    DocsTopic::ModelScaling
                ),
            ]),
            group_footer(format!(
                "Dataset {} tokens ÷ {:.0}× ratio → {} params ({}L × {}d). Higher ratio or smaller dataset resizes the model smaller automatically.",
                format_count(corpus_tokens),
                app.cfg.target_tokens_per_param,
                format_count(sz.total_params),
                m.n_layers,
                m.d_model
            )),
        ]
        .spacing(6),
        column![group_title("Architecture"), grouped_card(arch_rows)].spacing(6),
        column![
            group_title("Steps & Optimizer"),
            grouped_card(vec![
                input_row_help(
                    "Steps (User-Controlled)",
                    "120",
                    &app.steps_input,
                    110,
                    Message::EditTotalSteps,
                    DocsTopic::ModelScaling
                ),
                pill_choice_row_help(
                    "Set Steps by Passes",
                    vec![
                        ("1 Pass", false, Message::ApplyEpochSteps(1.0)),
                        ("3 Passes", false, Message::ApplyEpochSteps(3.0)),
                        ("5 Passes", false, Message::ApplyEpochSteps(5.0)),
                    ],
                    DocsTopic::ModelScaling
                ),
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
                "{} steps × {} tok/step = {} scheduled tokens (~{passes:.1} passes over dataset).",
                h.total_steps,
                ratio.tokens_per_step,
                format_count(ratio.scheduled_tokens),
            )),
        ]
        .spacing(6),
        row![
            disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
            space().width(Fill),
            docs_jump_link("Pros & Cons ›", DocsTopic::OptionTradeoffs),
            docs_jump_link("Guide: Model Size, Ratio & Steps ›", DocsTopic::ModelScaling),
        ]
        .spacing(10)
        .align_y(Center),
        adv,
    ]
    .spacing(16)
    .into()
}

// ── 4. HARDWARE (REAL GPU ONLY + BENCHMARK -> 3 WORKLOAD MODES) ──────────────

fn capacity_card(app: &App) -> Element<'_, Message> {
    let hw = &app.live_hardware;
    let est = app.cfg.estimate_specs();
    let tiers = compute_workload_tiers(hw, &app.cfg, app.compute_benchmark.as_ref());
    let active = tiers
        .iter()
        .find(|t| t.mode == app.cfg.hardware_exec.workload_mode)
        .unwrap_or(&tiers[1]);

    // Training working set \u{2248} 16 B per parameter (fp32 weights + grads + Adam state);
    // only 60% of available RAM is treated as usable headroom.
    let usable_mb = hw.memory.available_ram_mb as f64 * 0.6;
    let max_train_params = (usable_mb * 1024.0 * 1024.0 / 16.0) as usize;
    let current = est.total_params.max(1);
    let headroom = max_train_params as f64 / current as f64;

    let headroom_line = if headroom >= 1.0 {
        format!("{headroom:.1}\u{00d7} of limit \u{00b7} fits with room to grow")
    } else {
        format!("{:.0}% of limit \u{00b7} consider a smaller model", headroom * 100.0)
    };

    let planned_tokens = (active.est_duration_secs.max(1.0) * active.est_tokens_per_sec) as usize;
    let eta_line = format!(
        "{} \u{00b7} {} tokens @ ~{}/s",
        format_eta(active.est_duration_secs),
        format_count(planned_tokens),
        format_count(active.est_tokens_per_sec.round() as usize),
    );

    surface_card(column![
        text("Capacity & Time Estimator").size(13).font(style::LABEL).color(style::GREY),
        space().height(8),
        stat_row("Trainable max (this host)", format_count(max_train_params)),
        stat_row("Current model", format_count(current)),
        stat_row("Headroom", headroom_line),
        stat_row("Active setup ETA", eta_line),
    ]
    .spacing(6))
}

/// Optimization self-test: one click verifies the active threads, batch and
/// memory fit this machine; results render as plain-English checks.
fn self_test_card(app: &App) -> Element<'_, Message> {
    let (sub, btn) = match &app.self_test_report {
        None => (
            "Check that the active threads, batch and memory fit this machine".to_owned(),
            "Run",
        ),
        Some(r) => {
            let bad = r.checks.iter().filter(|c| !c.ok).count();
            if bad == 0 {
                ("All checks passed on this machine".to_owned(), "Re-run")
            } else {
                (format!("{bad} check(s) need attention"), "Re-run")
            }
        }
    };
    let mut rows: Vec<Element<'_, Message>> =
        vec![action_row("Self-test", sub, btn, Some(Message::RunOptimizationSelfTest))];
    if let Some(r) = &app.self_test_report {
        for c in &r.checks {
            rows.push(stat_row(
                c.label,
                format!("{} {}", if c.ok { "✓" } else { "⚠" }, c.detail),
            ));
        }
    }
    column![
        group_title_help("Optimization Self-Test", DocsTopic::HardwareModes),
        grouped_card(rows),
    ]
    .spacing(6)
    .into()
}

fn hardware_tab(app: &App) -> Element<'_, Message> {
    let hw = &app.live_hardware;
    let exec = &app.cfg.hardware_exec;
    let has_real_gpu = hw.has_real_gpu();
    let tiers = compute_workload_tiers(hw, &app.cfg, app.compute_benchmark.as_ref());

    let active_tier = tiers
        .iter()
        .find(|t| t.mode == exec.workload_mode)
        .unwrap_or(&tiers[1]);

    let device_label = if has_real_gpu && exec.target == ComputeTarget::Gpu {
        "GPU".to_owned()
    } else {
        format!("CPU · {}T", app.cfg.hyper.compute_threads)
    };

    let bench_sub = match &app.compute_benchmark {
        Some(b) => {
            if has_real_gpu {
                format!(
                    "CPU {:.1} GF/s · {}",
                    b.idle_gflops,
                    b.gpu_gflops
                        .map(|g| format!("GPU {g:.1} GF/s"))
                        .unwrap_or_else(|| "Calibrated".to_owned())
                )
            } else {
                format!(
                    "Idle {:.1} · Light {:.1} · Heavy {:.1} GF/s — best: {}",
                    b.idle_gflops,
                    b.light_gflops,
                    b.heavy_gflops,
                    b.best_workload_mode().label()
                )
            }
        }
        None => "Calibrate 3 setups on your hardware".to_owned(),
    };

    // 3 selectable workload setups (Idle PC, Light Work, Heavy Background Work)
    let mut tier_rows: Vec<Element<'_, Message>> = vec![action_row(
        "Benchmark",
        bench_sub,
        "Run Benchmark",
        Some(Message::RunComputeBenchmark),
    )];

    // Save-best: the highest-throughput measured tier becomes the active workload.
    if let Some(b) = &app.compute_benchmark {
        let best = b.best_workload_mode();
        let already = exec.workload_mode == best;
        tier_rows.push(action_row(
            "Save best",
            if already {
                "Active workload is the best benchmarked one ✓".to_owned()
            } else {
                format!(
                    "Switch to {} — {:.1} GF/s, the highest measured",
                    best.label(),
                    b.best_gflops()
                )
            },
            if already { "Saved ✓" } else { "Use best" },
            if already { None } else { Some(Message::UseBestBenchmarkedWorkload) },
        ));
    }

    for spec in &tiers {
        let selected = exec.workload_mode == spec.mode;
        let mode = spec.mode;
        let detail = format!(
            "{}T · Batch {}×{}{} · ~{}/s · {}",
            spec.threads,
            spec.batch_size,
            spec.grad_accum,
            if spec.activation_slicing {
                " · Sliced"
            } else {
                ""
            },
            format_count(spec.est_tokens_per_sec.round() as usize),
            format_size_mb(spec.est_peak_ram_mb)
        );

        tier_rows.push(
            button(
                row![
                    column![
                        text(spec.mode.label())
                            .size(13.5)
                            .font(if selected { style::STRONG } else { style::LABEL })
                            .color(style::WHITE),
                        text(spec.mode.subtitle()).size(11.5).color(style::DIM),
                    ]
                    .spacing(2)
                    .width(Fill),
                    column![
                        text(detail).size(12).color(style::GREY),
                        text(if selected { "Active ✓" } else { "Select" })
                            .size(11.5)
                            .font(style::LABEL)
                            .color(if selected { style::WHITE } else { style::DIM }),
                    ]
                    .spacing(2)
                    .align_x(iced::Alignment::End),
                ]
                .spacing(12)
                .align_y(Center),
            )
            .width(Fill)
            .padding([10, 16])
            .on_press(Message::SelectWorkloadMode(mode))
            .style(move |t, s| style::list_row(selected, t, s))
            .into(),
        );
    }

    // Fine-grain controls — GPU rows appear IF AND ONLY IF `has_real_gpu` is true!
    let mut compute_rows: Vec<Element<'_, Message>> = Vec::new();
    if has_real_gpu {
        compute_rows.push(pill_choice_row(
            "Compute Target",
            vec![
                (
                    "Auto",
                    exec.target == ComputeTarget::Auto,
                    Message::SelectComputeTarget(ComputeTarget::Auto),
                ),
                (
                    "CPU",
                    exec.target == ComputeTarget::Cpu,
                    Message::SelectComputeTarget(ComputeTarget::Cpu),
                ),
                (
                    "GPU",
                    exec.target == ComputeTarget::Gpu,
                    Message::SelectComputeTarget(ComputeTarget::Gpu),
                ),
            ],
        ));
        for gpu in hw.hardware_gpus() {
            let is_pref = exec.preferred_gpu_index == gpu.index && exec.target == ComputeTarget::Gpu;
            compute_rows.push(action_row(
                "Hardware GPU",
                format!("{} ({})", gpu.name, gpu.backend),
                if is_pref { "Selected" } else { "Use GPU" },
                Some(Message::SelectPreferredGpu(gpu.index)),
            ));
        }
    }

    let cores_now = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let active_profile = app.cfg.hardware_exec.resource_profile
        .filter(|p| p.threads_for(cores_now) == app.cfg.hyper.compute_threads);
    let resource_choices = ResourceProfile::ALL
        .iter()
        .map(|p| {
            (
                format!("{} \u{00b7} {}T", p.label(), p.threads_for(cores_now)),
                active_profile == Some(*p),
                Message::SelectResourceProfile(*p),
            )
        })
        .collect();
    compute_rows.push(pill_choice_row_dyn(
        "CPU resources \u{2014} shared by tokenizing, benchmarking & training",
        resource_choices,
    ));
    compute_rows.push(stepper_row_help(
        "CPU Threads",
        app.cfg.hyper.compute_threads.to_string(),
        Message::AdjustComputeThreads(-1),
        Message::AdjustComputeThreads(1),
        DocsTopic::HardwareModes
    ));
    compute_rows.push(stepper_row_help(
        "Micro-Batch Size",
        app.cfg.hyper.batch_size.to_string(),
        Message::AdjustBatchSize(-1),
        Message::AdjustBatchSize(1),
        DocsTopic::HardwareModes
    ));
    compute_rows.push(stepper_row_help(
        "Grad Accumulation",
        format!("{}×", app.cfg.hyper.grad_accum_steps),
        Message::AdjustGradAccum(-1),
        Message::AdjustGradAccum(1),
        DocsTopic::OptionTradeoffs
    ));
    compute_rows.push(toggle_row_help(
        "Activation Memory Slicing",
        exec.activation_checkpointing,
        Message::ToggleActivationCheckpointing,
        DocsTopic::OptionTradeoffs
    ));

    let adv: Element<'_, Message> = if app.advanced_open {
        let mut adv_rows: Vec<Element<'_, Message>> = vec![
            stat_row("Detected CPU", hw.cpu.brand.clone()),
            stat_row("SIMD Vector Tier", hw.cpu.simd_tier().to_owned()),
            stat_row(
                "System RAM",
                format!("{:.1} GB", hw.memory.total_ram_mb as f64 / 1024.0),
            ),
        ];
        if has_real_gpu {
            adv_rows.push(pill_choice_row_help(
                "Precision",
                vec![
                    (
                        "FP32",
                        exec.precision == PrecisionMode::Fp32Strict,
                        Message::SelectPrecisionMode(PrecisionMode::Fp32Strict),
                    ),
                    (
                        "BF16",
                        exec.precision == PrecisionMode::Bf16MixedPlan,
                        Message::SelectPrecisionMode(PrecisionMode::Bf16MixedPlan),
                    ),
                    (
                        "FP16",
                        exec.precision == PrecisionMode::Fp16Wgsl,
                        Message::SelectPrecisionMode(PrecisionMode::Fp16Wgsl),
                    ),
                ],
                DocsTopic::HardwareModes
            ));
        }
        adv_rows.push(toggle_row_help(
            "Tile-Align Vocab",
            exec.pad_vocab_for_hardware,
            Message::ToggleHardwareVocabPad,
            DocsTopic::OptionTradeoffs
        ));
        adv_rows.push(action_row(
            "Hardware Rescan",
            "Re-probe host CPU & GPU".to_owned(),
            "Rescan",
            Some(Message::RescanHardware),
        ));
        adv_rows.push(action_row(
            "Plan Export",
            "optimization_plan.toml".to_owned(),
            "Export",
            Some(Message::ExportOptimizationScript),
        ));
        grouped_card(adv_rows)
    } else {
        space().height(0).into()
    };

    column![
        metric_strip([
            ("Active Device", device_label),
            (
                "Est. Speed",
                format!(
                    "~{}/s",
                    format_count(active_tier.est_tokens_per_sec.round() as usize)
                ),
            ),
            ("Peak RAM", format_size_mb(active_tier.est_peak_ram_mb)),
            ("Run ETA", format_eta(active_tier.est_duration_secs)),
        ]),
        column![
            group_title_help("Workload Setups", DocsTopic::HardwareModes),
            grouped_card(tier_rows),
            group_footer(if has_real_gpu {
                "Select Idle PC for peak throughput, Light Work for everyday use, or Heavy Work for minimal background footprint."
            } else {
                "CPU-only host detected — GPU controls hidden. Select Idle PC, Light Work, or Heavy Work to scale threads and RAM."
            }),
        ]
        .spacing(6),
        capacity_card(app),
        scenario_card(app),
        column![group_title_help("Execution Tuning", DocsTopic::OptionTradeoffs), grouped_card(compute_rows)].spacing(6),
        self_test_card(app),
        bench_card(app),
        row![
            disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
            space().width(Fill),
            docs_jump_link("Pros & Cons ›", DocsTopic::OptionTradeoffs),
            docs_jump_link("Guide: Benchmark & Workload Modes ›", DocsTopic::HardwareModes),
        ]
        .spacing(10)
        .align_y(Center),
        adv,
    ]
    .spacing(16)
    .into()
}

/// The Training Speed Test: runs real forward/backward/optimizer steps on the
/// user's own machine at four model levels, then estimates how long a real
/// training run of each size would take here. No dataset or tokenizer needed.
/// Stage 4 — Scenario Estimator: rotate model scale, data amount and
/// sequence length and watch the projected size and training time update
/// live. The rate comes from the active workload setup, which is
/// benchmark-informed when a Training Speed Test has been run.
fn scenario_card(app: &App) -> Element<'_, Message> {
    let sz = app.cfg.predict_sizes();
    let hw = &app.live_hardware;
    let tiers = compute_workload_tiers(hw, &app.cfg, app.compute_benchmark.as_ref());
    let active = tiers
        .iter()
        .find(|t| t.mode == app.cfg.hardware_exec.workload_mode)
        .unwrap_or(&tiers[1]);

    let scale_opts = [0.5f64, 1.0, 2.0, 4.0]
        .iter()
        .map(|&s| {
            (
                format!("{}\u{00d7} params", if s.fract() == 0.0 { format!("{s:.0}") } else { format!("{s:.1}") }),
                (app.estimate_scale - s).abs() < f64::EPSILON,
                Message::SelectEstimateScale(s),
            )
        })
        .collect();
    let token_opts = [10_000_000usize, 100_000_000, 1_000_000_000]
        .iter()
        .map(|&v| {
            (
                format_count(v),
                app.estimate_tokens == v,
                Message::SelectEstimateTokens(v),
            )
        })
        .collect();
    let seq_opts = [128usize, 256, 512, 1024]
        .iter()
        .map(|&v| {
            (
                format!("{v} ctx"),
                app.cfg.model.seq_len == v,
                Message::SelectSeqLen(v),
            )
        })
        .collect();

    let params = (sz.total_params as f64 * app.estimate_scale) as usize;
    let seq_len = app.cfg.model.seq_len.max(32);
    let base_params = sz.total_params.max(1) as f64;
    let tps = (active.est_tokens_per_sec
        * base_params / params.max(1) as f64
        * (128.0 / seq_len as f64).sqrt())
        .max(1.0);
    let secs = app.estimate_tokens as f64 / tps;
    let fp32_mb = params as f64 * 4.0 / (1024.0 * 1024.0);
    let fp16_mb = params as f64 * 2.0 / (1024.0 * 1024.0);
    let informed = match &app.compute_benchmark {
        Some(b) if b.cpu_gflops > 0.0 => "from your benchmark",
        _ => "estimated from detected hardware",
    };

    surface_card(column![
        row![
            text("What will this cost?").size(13).font(style::LABEL).color(style::GREY),
            space().width(8),
            text(format!("rate {informed}")).size(10.5).color(style::DIM),
            space().width(Fill),
            text(format_count(app.estimate_tokens)).size(11).color(style::MUTED_2),
        ]
        .align_y(Center),
        space().height(8),
        pill_choice_row_dyn("Model scale", scale_opts),
        pill_choice_row_dyn("Training tokens", token_opts),
        pill_choice_row_dyn("Sequence length", seq_opts),
        space().height(6),
        stat_row(
            "Estimated size",
            format!("{} params \u{00b7} {:.1} GB fp32 / {:.1} GB fp16", format_count(params), fp32_mb / 1024.0, fp16_mb / 1024.0),
        ),
        stat_row(
            "Estimated training time",
            format!("~{} at ~{}/s", format_eta(secs), format_count(tps as usize)),
        ),
    ]
    .spacing(6))
}

fn bench_card(app: &App) -> Element<'_, Message> {
    let seq_opts = [32usize, 64, 128, 256]
        .iter()
        .map(|&v| {
            (
                format!("{} tokens", v),
                app.bench_seq_len == v,
                Message::SelectBenchSeqLen(v),
            )
        })
        .collect();
    let batch_opts = [1usize, 2, 4, 8]
        .iter()
        .map(|&v| {
            (
                format!("{} ×", v),
                app.bench_batch == v,
                Message::SelectBenchBatch(v),
            )
        })
        .collect();
    let steps_opts = [10usize, 20, 40]
        .iter()
        .map(|&v| {
            (
                format!("{} steps", v),
                app.bench_steps == v,
                Message::SelectBenchSteps(v),
            )
        })
        .collect();

    let mut rows: Vec<Element<'_, Message>> = vec![
        pill_choice_row_dyn("Sequence Length", seq_opts),
        pill_choice_row_dyn("Batch Size", batch_opts),
        pill_choice_row_dyn("Steps per Level", steps_opts),
    ];

    // Results + live status
    if !app.bench_rows.is_empty() || app.bench_busy {
        let has_rows = !app.bench_rows.is_empty();
        if has_rows {
            rows.push(stat_row(
                "Level",
                "params · ms/step · tokens/s · ≈ 100K steps here".to_owned(),
            ));
        }
        for r in &app.bench_rows {
            rows.push(stat_row(
                format!("{} ✓", r.preset.label()),
                format!(
                    "{} · {:.0} ms · {}/s · {}",
                    format_count(r.total_params),
                    r.ms_per_step,
                    format_count(r.tokens_per_sec as usize),
                    crate::bench::format_bench_secs(r.estimate_secs(100_000))
                ),
            ));
        }
        if let Some(live) = &app.bench_live {
            if let Some(preset) = live.preset {
                rows.push(stat_row(
                    format!("{} — running", preset.label()),
                    format!(
                        "step {}/{} · last {:.0} ms",
                        live.step, live.total_steps, live.last_ms
                    ),
                ));
            }
        }
    }

    let action: Element<'_, Message> = if app.bench_busy {
        button(
            text("Stop Benchmark").size(12.5).font(style::STRONG).color(style::WHITE),
        )
        .padding([8, 18])
        .on_press(Message::StopBenchmark)
        .style(style::quiet_button)
        .into()
    } else {
        button(
            text("Run Training Speed Test").size(12.5).font(style::STRONG).color(style::BLACK),
        )
        .padding([8, 18])
        .on_press(Message::StartBenchmark)
        .style(style::primary_button)
        .into()
    };

    rows.push(
        row![
            action,
            space().width(Fill),
            text("Real training engine, random data — no dataset needed.")
                .size(10.5)
                .color(style::MUTED),
        ]
        .align_y(Center)
        .spacing(10)
        .into(),
    );

    column![
        group_title_help("Training Speed Test — how long will YOUR training take?", DocsTopic::HardwareModes),
        grouped_card(rows),
        group_footer(
            "Runs Nano → Base models with real forward + backward passes on this machine, then estimates wall-clock time for a 100K-step run at each level.",
        ),
    ]
    .spacing(6)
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
            toggle_row_help(
                "Derive Sub-Seeds",
                seeds.lock_subsystems_to_master,
                Message::ToggleLockSubsystemsToMaster,
                DocsTopic::QuickStart
            ),
            input_row_help(
                "Weight Seed",
                "42",
                &app.weight_seed_input,
                140,
                Message::EditWeightSeed,
                DocsTopic::QuickStart
            ),
            input_row_help(
                "Data Seed",
                "42",
                &app.data_seed_input,
                140,
                Message::EditDataSeed,
                DocsTopic::QuickStart
            ),
            input_row_help(
                "Sample Seed",
                "42",
                &app.sample_seed_input,
                140,
                Message::EditSampleSeed,
                DocsTopic::QuickStart
            ),
            action_row(
                "Step-0 Hash",
                sha_short,
                "Verify",
                Some(Message::InspectGenesisNow),
            ),
            input_row_help(
                "Reload File",
                "genesis_step0.safetensors",
                &seeds.genesis_reload_path,
                240,
                Message::EditGenesisReloadPath,
                DocsTopic::QuickStart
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
                        text("Master Seed")
                            .size(13.5)
                            .color(style::WHITE)
                            .width(Fill),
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
                toggle_row_help(
                    "Save Initial Weights",
                    seeds.auto_export_genesis_init,
                    Message::ToggleAutoExportGenesis,
                    DocsTopic::QuickStart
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
        row![
            disclosure_row("Advanced", app.advanced_open, Message::ToggleAdvancedOptions),
            space().width(Fill),
            docs_jump_link("Pros & Cons ›", DocsTopic::OptionTradeoffs),
            docs_jump_link("Guide: Pause & Resume ›", DocsTopic::PauseResume),
        ]
        .spacing(10)
        .align_y(Center),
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
                input_row_help("Name", "Run name…", &app.cfg.name, 220, Message::EditRunName, DocsTopic::QuickStart),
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
                action_row(
                    "Saved Runs",
                    String::new(),
                    "Clear",
                    Some(Message::WipeArea(AREA_RUNS)),
                ),
                action_row(
                    "Journal",
                    String::new(),
                    "Clear",
                    Some(Message::WipeArea(AREA_JOURNAL)),
                ),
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

/// Caption under the Tokenizer card: tokenizing obeys the shared CPU budget.
fn resource_profile_note(app: &App) -> String {
    let label = app
        .cfg
        .hardware_exec
        .resource_profile
        .map(|p| p.label().to_string())
        .unwrap_or_else(|| "Custom".to_string());
    format!(
        "Tokenizing uses the shared CPU budget: {} \u{00b7} {} thread(s) (set on Hardware).",
        label, app.cfg.hyper.compute_threads
    )
}

/// Pre-download inspection: show splits, fields and a sample of the
/// focused remote source before the user commits to the download.
fn preview_source_block(app: &App) -> Element<'_, Message> {
    let focused = app
        .cfg
        .dataset
        .entries
        .iter()
        .find(|e| e.id == app.cfg.dataset.focused_entry_id);
    let remote = focused.filter(|e| !e.source.is_builtin()).is_some();
    let label = focused
        .map(|e| e.display_name())
        .unwrap_or_else(|| "No remote source focused".to_owned());

    let action: Element<'_, Message> = action_row(
        "Preview before download",
        if remote { label } else { "Focus a remote source (HF / Kaggle / URL)".to_string() },
        if app.dataset_busy { "Previewing…" } else { "Preview" },
        (remote && !app.dataset_busy).then_some(Message::PreviewSource),
    );

    let result: Element<'_, Message> = match &app.source_preview {
        Some(pv) => {
            let splits = pv
                .splits
                .iter()
                .map(|(s, n)| format!("{s} · {}", format_count(*n as usize)))
                .collect::<Vec<_>>()
                .join(", ");
            let fields = if pv.fields.len() > 12 {
                let rest = pv.fields.len() - 12;
                format!("{} … (+{rest} more)", pv.fields.iter().take(12).cloned().collect::<Vec<_>>().join(", "))
            } else {
                pv.fields.join(", ")
            };
            let sample = pv.sample.join("\n");
            let splits_v = if splits.is_empty() { "—".to_string() } else { splits };
            let fields_v = if fields.is_empty() { "—".to_string() } else { fields };
            column![
                stat_row("Splits / sizes", splits_v),
                stat_row("Fields", fields_v),
                stat_row("Source", pv.note.clone()),
                if sample.is_empty() {
                    Element::from(space().height(0))
                } else {
                    surface_card(
                        column![
                            text("Sample (first records)").size(11.5).color(style::DIM),
                            space().height(4),
                            text(sample).size(11.5).color(style::GREY),
                        ]
                        .spacing(4),
                    )
                    .into()
                },
            ]
            .spacing(6)
            .into()
        }
        None => space().height(0).into(),
    };

    column![group_title("What you get"), grouped_card(vec![action]), result]
        .spacing(6)
        .into()
}
