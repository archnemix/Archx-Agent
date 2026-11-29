//! Purpose: Apple-minimalist `Train` workspace — zero paragraphs, one primary action, and clickable `FormStyle.grouped` rows that speak for themselves.

use iced::widget::{button, column, container, row, scrollable, space, stack, svg, text};
use iced::{Center, Element, Fill};

use archx_shared::style;

use crate::app::{App, Message, OpenPicker, PipelineStage, Surface};
use crate::charts::loss_chart_svg;
use crate::config::{DatasetSource, Preset, format_count, format_size_mb};
use crate::views::{
     banner_notice, grouped_card, hairline, metric_strip, nav_row, surface_card,
};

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

    let topbar = container(
        row![
            button(
                row![
                    text(format!("{preset_short} · {}", format_count(sz.total_params)))
                        .size(13)
                        .font(style::LABEL)
                        .color(style::WHITE),
                    text("▾").size(11).color(style::DIM),
                ]
                .spacing(7)
                .align_y(Center),
            )
            .padding([6, 12])
            .on_press(Message::TogglePicker(Some(OpenPicker::TopbarPreset)))
            .style(style::topbar_pill),
            space().width(Fill),
        ]
        .align_y(Center),
    )
    .width(Fill)
    .padding([12, 22]);

    let body: Element<'_, Message> = if app.history.is_empty() && !app.training_busy {
        launch_state(app, &sz, &ratio)
    } else {
        active_state(app)
    };

    let page = column![
        topbar,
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

fn short_source_name(src: DatasetSource) -> &'static str {
    match src {
        DatasetSource::BuiltinTinyDialogues => "Tiny Dialogues",
        DatasetSource::BuiltinRustCode => "Rust & Algorithms",
        DatasetSource::BuiltinLogicQa => "Logic Q&A",
        DatasetSource::BuiltinClassicVerse => "Classic Verse",
        DatasetSource::LocalPath => "Local Files",
        DatasetSource::HuggingFaceHub => "Hugging Face",
        DatasetSource::KaggleDataset => "Kaggle",
        DatasetSource::CustomUrl => "Custom URL",
    }
}

fn launch_state<'a>(
    app: &'a App,
    sz: &crate::config::SizePrediction,
    ratio: &crate::config::TokenParamRatioSummary,
) -> Element<'a, Message> {
    let preset_short = app
        .cfg
        .preset
        .label()
        .split(' ')
        .next()
        .unwrap_or("Custom");

    let compute_val = if app
        .optimization_plan
        .summary
        .resolved_device_label
        .starts_with("GPU")
    {
        "GPU".to_owned()
    } else {
        format!("CPU · {} threads", app.cfg.hyper.compute_threads)
    };

    column![
        banner_notice(app),
        space().height(64),
        text(app.cfg.name.clone())
            .size(28)
            .font(style::STRONG)
            .color(style::WHITE),
        space().height(6),
        text(format!(
            "{} params  ·  {}  ·  {} RAM",
            format_count(sz.total_params),
            format_size_mb(sz.fp32_safetensors_mb),
            format_size_mb(sz.peak_train_ram_mb)
        ))
        .size(13.5)
        .color(style::GREY),
        space().height(24),
        button(
            text("Start Training")
                .size(14)
                .font(style::STRONG)
                .color(style::BLACK),
        )
        .padding([10, 26])
        .on_press(Message::StartTraining)
        .style(style::primary_button),
        space().height(40),
        grouped_card(vec![
            nav_row(
                "Data",
                short_source_name(app.cfg.dataset.source),
                Message::SelectStage(PipelineStage::Data),
            ),
            nav_row(
                "Model",
                format!("{preset_short} · {} layers", app.cfg.model.n_layers),
                Message::SelectStage(PipelineStage::Architecture),
            ),
            nav_row(
                "Scale",
                format!("{} steps · {:.1}×", app.cfg.hyper.total_steps, ratio.tokens_per_param),
                Message::SelectStage(PipelineStage::Architecture),
            ),
            nav_row(
                "Compute",
                compute_val,
                Message::SelectStage(PipelineStage::Hardware),
            ),
        ]),
        space().height(40),
    ]
    .align_x(Center)
    .max_width(500)
    .padding([12, 24])
    .into()
}

fn active_state(app: &App) -> Element<'_, Message> {
    let last = app.history.last();
    let step_now = last.map(|p| p.step).unwrap_or(0);
    let loss_str = last
        .map(|p| format!("{:.3}", p.train_loss))
        .unwrap_or_else(|| "—".to_owned());
    let val_str = last
        .and_then(|p| p.val_loss)
        .map(|v| format!("{v:.3}"))
        .unwrap_or_else(|| "—".to_owned());
    let speed_str = last
        .map(|p| format!("{:.0}/s", p.tokens_per_sec))
        .unwrap_or_else(|| "—".to_owned());

    let actions: Element<'_, Message> = if app.training_busy {
        row![
            button(
                text(if app.training_paused { "Resume" } else { "Pause" })
                    .size(13)
                    .font(style::LABEL),
            )
            .padding([8, 14])
            .on_press(Message::TogglePauseTraining)
            .style(style::control_button),
            button(text("Save").size(13).font(style::LABEL))
                .padding([8, 14])
                .on_press(Message::RequestCheckpointSave)
                .style(style::control_button),
            button(text("Stop").size(13).font(style::LABEL))
                .padding([8, 12])
                .on_press(Message::StopTraining)
                .style(style::ghost_button),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    } else {
        row![
            button(text("Train Again").size(13).font(style::LABEL))
                .padding([8, 14])
                .on_press(Message::StartTraining)
                .style(style::control_button),
            button(
                text("Open Playground")
                    .size(13)
                    .font(style::STRONG)
                    .color(style::BLACK),
            )
            .padding([8, 16])
            .on_press(Message::OpenSurface(Surface::Playground))
            .style(style::primary_button),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    };

    column![
        banner_notice(app),
        space().height(20),
        row![
            text(app.cfg.name.clone())
                .size(22)
                .font(style::STRONG)
                .color(style::WHITE)
                .width(Fill),
            actions,
        ]
        .spacing(12)
        .align_y(Center),
        space().height(18),
        metric_strip([
            ("Step", format!("{step_now} / {}", app.cfg.hyper.total_steps)),
            ("Loss", loss_str),
            ("Validation", val_str),
            ("Tokens", speed_str),
        ]),
        space().height(16),
        surface_card(
            column![
                row![
                    text("Loss")
                        .size(13)
                        .font(style::LABEL)
                        .color(style::GREY)
                        .width(Fill),
                    button(
                        text(if app.log_loss_chart { "Log" } else { "Linear" }).size(11.5),
                    )
                    .padding([3, 10])
                    .on_press(Message::ToggleLossLogScale)
                    .style(style::tiny_button),
                ]
                .align_y(Center),
                space().height(10),
                svg(loss_chart_svg(&app.history, app.log_loss_chart))
                    .width(Fill)
                    .height(220),
            ],
        ),
        space().height(36),
    ]
    .max_width(680)
    .padding([12, 24])
    .into()
}

fn preset_popover(app: &App) -> Element<'_, Message> {
    let mut items = column![].spacing(2);
    for p in [Preset::Nano, Preset::Micro, Preset::Small, Preset::Base] {
        let active = app.cfg.preset == p;
        items = items.push(
            button(text(p.label()).size(13))
                .width(Fill)
                .padding([7, 10])
                .on_press(Message::SelectPreset(p))
                .style(move |t, s| style::provider_choice(active, t, s)),
        );
    }
    items = items.push(hairline());
    items = items.push(
        button(text("Auto-Size to Data").size(12.5))
            .width(Fill)
            .padding([7, 10])
            .on_press(Message::AutoSizeModelToDataset)
            .style(style::ghost_button),
    );
    items = items.push(
        button(text("Customize…").size(12.5))
            .width(Fill)
            .padding([7, 10])
            .on_press(Message::SelectStage(PipelineStage::Architecture))
            .style(style::ghost_button),
    );

    container(
        row![
            container(items)
                .width(220)
                .padding(8)
                .style(style::chat_panel),
            space().width(Fill),
        ],
    )
    .padding(iced::Padding {
        top: 48.0,
        right: 22.0,
        bottom: 0.0,
        left: 22.0,
    })
    .width(Fill)
    .into()
}
