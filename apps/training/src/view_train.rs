//! Purpose: Renders the calm, centered pure-black `Train` main workspace modeled directly after `Archx Agent`'s primary workspace.

use iced::widget::{button, column, container, row, scrollable, space, stack, svg, text};
use iced::{Alignment, Center, Element, Fill};

use archx_shared::style;

use crate::app::{App, Message, OpenPicker, PipelineStage, Surface};
use crate::charts::loss_chart_svg;
use crate::config::{Preset, format_count, format_size_mb};
use crate::views::{Glyph, banner_notice, card_panel, hairline, icon};

pub fn view(app: &App) -> Element<'_, Message> {
    let sz = app.cfg.predict_sizes();
    let ratio = app.cfg.token_param_ratio(app.estimated_corpus_tokens());

    let preset_short = app
        .cfg
        .preset
        .label()
        .split(' ')
        .next()
        .unwrap_or("Custom");
    let topbar_label = format!(
        "{preset_short} · {} · {}",
        format_count(sz.total_params),
        format_size_mb(sz.fp32_safetensors_mb)
    );

    let status_text = if app.training_busy {
        if app.training_paused {
            "paused"
        } else {
            "training"
        }
    } else if !app.history.is_empty()
        || app
            .active_run()
            .is_some_and(|r| r.has_best_ckpt || r.completed_steps > 0)
    {
        "checkpoint ready"
    } else {
        "ready"
    };

    let topbar = container(
        row![
            button(
                row![
                    container(
                        text(preset_short.chars().next().unwrap_or('M').to_string())
                            .size(10.5)
                            .font(style::STRONG)
                            .color(style::WHITE)
                    )
                    .width(20)
                    .height(20)
                    .center_x(Fill)
                    .center_y(Fill)
                    .style(style::card),
                    text(topbar_label).size(13).font(style::LABEL).color(style::WHITE),
                    text("▾").size(11).color(style::GREY),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding([7, 12])
            .on_press(Message::TogglePicker(Some(OpenPicker::TopbarPreset)))
            .style(style::topbar_pill),
            space().width(Fill),
            row![
                container(space().width(7).height(7))
                    .style(move |t| style::status_dot(!app.history.is_empty() || app.training_busy, t)),
                text(status_text).size(12.5).color(style::GREY),
            ]
            .spacing(7)
            .align_y(Center),
            button(text("Setup").size(12.5).color(style::GREY))
                .padding([6, 10])
                .on_press(Message::SelectStage(PipelineStage::Architecture))
                .style(style::ghost_button),
        ]
        .spacing(10)
        .align_y(Center),
    )
    .width(Fill)
    .padding([12, 20]);

    let body: Element<'_, Message> = if app.history.is_empty() && !app.training_busy {
        calm_launch_state(app, &sz, &ratio)
    } else {
        active_or_completed_state(app, &sz)
    };

    let page = column![
        topbar,
        hairline(),
        scrollable(container(body).width(Fill).center_x(Fill))
            .width(Fill)
            .height(Fill)
            .style(style::quiet_scroll),
    ]
    .width(Fill)
    .height(Fill);

    if app.open_picker == Some(OpenPicker::TopbarPreset) {
        stack![page, preset_popover(app)]
            .width(Fill)
            .height(Fill)
            .into()
    } else {
        page.into()
    }
}

fn calm_launch_state<'a>(
    app: &'a App,
    sz: &crate::config::SizePrediction,
    ratio: &crate::config::TokenParamRatioSummary,
) -> Element<'a, Message> {
    let ds_summary = match &app.dataset {
        Some(ds) => format!(
            "{} · {} examples (~{} tokens)",
            app.cfg.dataset.source.label(),
            ds.total_kept(),
            format_count(app.estimated_corpus_tokens().unwrap_or(0))
        ),
        None => app.cfg.dataset.source.label().to_owned(),
    };

    let device_line = if app
        .optimization_plan
        .summary
        .resolved_device_label
        .starts_with("GPU")
    {
        format!(
            "GPU compute · {} peak RAM",
            format_size_mb(sz.peak_train_ram_mb)
        )
    } else {
        format!(
            "CPU ({} threads) · {} peak RAM",
            app.cfg.hyper.compute_threads,
            format_size_mb(sz.peak_train_ram_mb)
        )
    };

    let summary_row = |label: &'static str,
                       val: String,
                       action_lbl: &'static str,
                       msg: Message|
     -> Element<'static, Message> {
        row![
            text(label)
                .size(13)
                .color(style::GREY)
                .width(148),
            text(val)
                .size(13)
                .font(style::LABEL)
                .color(style::WHITE)
                .width(Fill),
            button(text(action_lbl).size(11.5))
                .padding([4, 10])
                .on_press(msg)
                .style(style::tiny_button),
        ]
        .spacing(12)
        .align_y(Center)
        .into()
    };

    let ratio_action_lbl = if (ratio.tokens_per_param - 20.0).abs() < 2.0 {
        "Adjust"
    } else {
        "Match 20×"
    };
    let ratio_action_msg = if (ratio.tokens_per_param - 20.0).abs() < 2.0 {
        Message::SelectStage(PipelineStage::Architecture)
    } else {
        Message::ApplyTokensPerParamRatio(20.0)
    };

    let hero = column![
        banner_notice(app),
        space().height(36),
        icon(Glyph::Monitor, 34, style::GREY),
        space().height(14),
        text(format!("Ready to train {}", app.cfg.name))
            .size(24)
            .font(style::STRONG)
            .color(style::WHITE),
        space().height(6),
        text(format!(
            "Trains a {}-parameter model locally on your computer.\nSaves a {} safetensors checkpoint ({} 4-bit) with no cloud keys required.",
            format_count(sz.total_params),
            format_size_mb(sz.fp32_safetensors_mb),
            format_size_mb(sz.int4_quant_mb)
        ))
        .size(14)
        .color(style::GREY)
        .align_x(Alignment::Center),
        space().height(20),
        row![
            button(
                text("Start training")
                    .size(13.5)
                    .font(style::STRONG)
                    .color(style::BLACK)
            )
            .padding([10, 20])
            .on_press(Message::StartTraining)
            .style(style::primary_button),
            button(text("Customize setup").size(13.5))
                .padding([10, 16])
                .on_press(Message::SelectStage(PipelineStage::Architecture))
                .style(style::ghost_button),
        ]
        .spacing(10)
        .align_y(Center),
        space().height(32),
        card_panel(
            column![
                summary_row(
                    "Training text",
                    ds_summary,
                    "Change",
                    Message::SelectStage(PipelineStage::Data)
                ),
                hairline(),
                summary_row(
                    "Model & file size",
                    format!(
                        "{} · {} ({} FP16)",
                        format_count(sz.total_params),
                        format_size_mb(sz.fp32_safetensors_mb),
                        format_size_mb(sz.fp16_bf16_mb)
                    ),
                    "Size",
                    Message::SelectStage(PipelineStage::Architecture)
                ),
                hairline(),
                summary_row(
                    "Tokens per param",
                    format!(
                        "{:.1}× · {} ({} steps)",
                        ratio.tokens_per_param, ratio.status_badge, app.cfg.hyper.total_steps
                    ),
                    ratio_action_lbl,
                    ratio_action_msg
                ),
                hairline(),
                summary_row(
                    "Compute & memory",
                    device_line,
                    "Hardware",
                    Message::SelectStage(PipelineStage::Hardware)
                ),
            ]
            .spacing(12)
        ),
        space().height(12),
        text("Checkpoints are saved locally on this computer · weights export as standard .safetensors")
            .size(11.5)
            .color(style::DIM),
        space().height(40),
    ]
    .align_x(Center)
    .max_width(680)
    .padding([16, 24]);

    hero.into()
}

fn active_or_completed_state<'a>(
    app: &'a App,
    sz: &crate::config::SizePrediction,
) -> Element<'a, Message> {
    let last = app.history.last();
    let step_now = last.map(|p| p.step).unwrap_or(0);
    let loss_str = last
        .map(|p| format!("{:.4}", p.train_loss))
        .unwrap_or_else(|| "—".to_owned());
    let val_str = last
        .and_then(|p| p.val_loss)
        .map(|v| format!("{v:.4}"))
        .unwrap_or_else(|| "—".to_owned());
    let speed_str = last
        .map(|p| format!("{:.0} tok/s", p.tokens_per_sec))
        .unwrap_or_else(|| "—".to_owned());

    let controls: Element<'_, Message> = if app.training_busy {
        row![
            button(
                text(if app.training_paused { "Resume" } else { "Pause" })
                    .size(13)
                    .font(style::LABEL)
            )
            .padding([8, 14])
            .on_press(Message::TogglePauseTraining)
            .style(style::control_button),
            button(text("Save checkpoint").size(13).font(style::LABEL))
                .padding([8, 14])
                .on_press(Message::RequestCheckpointSave)
                .style(style::control_button),
            button(text("Stop").size(13).font(style::LABEL))
                .padding([8, 14])
                .on_press(Message::StopTraining)
                .style(style::ghost_button),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    } else {
        row![
            button(
                text("Test in Playground")
                    .size(13)
                    .font(style::STRONG)
                    .color(style::BLACK)
            )
            .padding([9, 16])
            .on_press(Message::OpenSurface(Surface::Playground))
            .style(style::primary_button),
            button(text("Train again").size(13).font(style::LABEL))
                .padding([9, 14])
                .on_press(Message::StartTraining)
                .style(style::control_button),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    };

    column![
        banner_notice(app),
        row![
            column![
                text(app.cfg.name.clone())
                    .size(22)
                    .font(style::STRONG)
                    .color(style::WHITE),
                text(format!(
                    "Step {} of {} · Train loss {} · Val loss {} · {} · {}",
                    step_now,
                    app.cfg.hyper.total_steps,
                    loss_str,
                    val_str,
                    speed_str,
                    format_size_mb(sz.fp32_safetensors_mb)
                ))
                .size(13)
                .color(style::GREY),
            ]
            .spacing(4)
            .width(Fill),
            controls,
        ]
        .spacing(16)
        .align_y(Center),
        space().height(20),
        card_panel(
            column![
                row![
                    text("LOSS CURVE")
                        .size(11)
                        .font(style::STRONG)
                        .color(style::WHITE)
                        .width(Fill),
                    button(
                        text(if app.log_loss_chart {
                            "Log scale"
                        } else {
                            "Linear scale"
                        })
                        .size(11)
                    )
                    .padding([3, 9])
                    .on_press(Message::ToggleLossLogScale)
                    .style(style::tiny_button),
                ]
                .align_y(Center),
                space().height(12),
                svg(loss_chart_svg(&app.history, app.log_loss_chart))
                    .width(Fill)
                    .height(230),
            ]
        ),
        space().height(12),
        row![
            text(format!("Output folder: {}", app.active_run_dir().display()))
                .size(11.5)
                .color(style::DIM)
                .width(Fill),
            button(text("Inspect layers & journal").size(11.5))
                .padding([4, 10])
                .on_press(Message::OpenSurface(Surface::NeuralLive))
                .style(style::ghost_button),
        ]
        .align_y(Center),
        space().height(40),
    ]
    .max_width(820)
    .padding([28, 28])
    .into()
}

fn preset_popover(app: &App) -> Element<'_, Message> {
    let mut items = column![
        text("MODEL SIZE")
            .size(10)
            .font(style::LABEL)
            .color(style::DIM),
    ]
    .spacing(3);

    for p in [Preset::Nano, Preset::Micro, Preset::Small, Preset::Base] {
        let active = app.cfg.preset == p;
        items = items.push(
            button(text(p.label()).size(13))
                .width(Fill)
                .padding([8, 10])
                .on_press(Message::SelectPreset(p))
                .style(move |t, s| style::provider_choice(active, t, s)),
        );
    }
    items = items.push(hairline());
    items = items.push(
        button(text("Auto-size model to dataset").size(12.5))
            .width(Fill)
            .padding([8, 10])
            .on_press(Message::AutoSizeModelToDataset)
            .style(style::ghost_button),
    );
    items = items.push(
        button(text("More model & size options…").size(12))
            .width(Fill)
            .padding([7, 10])
            .on_press(Message::SelectStage(PipelineStage::Architecture))
            .style(style::ghost_button),
    );

    container(
        row![
            container(items)
                .width(260)
                .padding(12)
                .style(style::chat_panel),
            space().width(Fill),
        ],
    )
    .padding(iced::Padding {
        top: 52.0,
        right: 20.0,
        bottom: 0.0,
        left: 20.0,
    })
    .width(Fill)
    .into()
}
