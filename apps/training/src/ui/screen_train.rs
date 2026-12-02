//! Purpose: Apple-minimalist `Train` workspace — shows active Model Category -> Subcategory, combined dataset scale, live 3-tier workload switcher, and Pause-Tonight / Resume-Tomorrow controls while keeping configuration cleanly separated on `Setup`.

use iced::widget::{button, column, container, row, scrollable, space, stack, svg, text};
use iced::{Alignment, Border, Center, Color, Element, Fill};

use archx_shared::style;

use crate::app::{App, DocsTopic, Message, OpenPicker, PipelineStage, Surface};
use crate::charts::{heatmap_16x16_svg, loss_chart_svg, moe_load_svg};
use crate::config::{
    ComputeTarget, ModelCategory, ModelSubcategory, WorkloadMode, format_count, format_size_mb,
};
use crate::dataset::format_dataset_bytes;
use crate::ui::chrome::pill_choice_row;
use crate::views::{banner_notice, grouped_card, hairline, metric_strip, nav_row, surface_card, toggle_row};

pub fn view(app: &App) -> Element<'_, Message> {
    let sz = app.cfg.predict_sizes();
    let resumable = app.active_run().and_then(|r| r.resumable_step);

    let mut workload_pills = row![].spacing(4).align_y(Center);
    for mode in WorkloadMode::THREE {
        let active = app.cfg.hardware_exec.workload_mode == mode;
        workload_pills = workload_pills.push(
            button(text(mode.label()).size(11.5))
                .padding([4, 9])
                .on_press(Message::SelectWorkloadMode(mode))
                .style(move |t, s| style::mini_toggle(active, t, s)),
        );
    }

    let topbar = container(
        row![
            button(
                row![
                    text(format!(
                        "{} · {} · {}",
                        app.cfg.model_category.label(),
                        app.cfg.model_subcategory.short_label(),
                        format_count(sz.total_params)
                    ))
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
            workload_pills,
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([12, 22]);

    let body: Element<'_, Message> = if app.history.is_empty() && !app.training_busy {
        launch_state(app, &sz)
    } else {
        active_state(app, resumable)
    };

    let train_note = container(
        text("Train \u{2014} where the run happens: start, watch, pause, save checkpoints. Model shape, data & hardware are set in Setup.")
            .size(11)
            .color(style::MUTED),
    )
    .width(Fill)
    .padding([0, 4]);

    let page = column![
        topbar,
        train_note,
        scrollable(container(body).width(Fill).center_x(Fill))
            .width(Fill)
            .height(Fill)
            .style(style::quiet_scroll),
    ]
    .width(Fill)
    .height(Fill);

    if app.open_picker == Some(OpenPicker::TopbarPreset) {
        stack![page, model_hierarchy_popover(app)]
            .width(Fill)
            .height(Fill)
            .into()
    } else {
        page.into()
    }
}

fn dataset_summary_line(app: &App) -> String {
    match &app.dataset {
        Some(ds) => {
            let count_lbl = if ds.active_sources <= 1 {
                "1 dataset".to_owned()
            } else {
                format!("{} combined", ds.active_sources)
            };
            format!(
                "{count_lbl} · {} ({} tok)",
                format_dataset_bytes(ds.total_bytes),
                format_count(app.estimated_corpus_tokens().unwrap_or(0))
            )
        }
        None => "Configure in Setup".to_owned(),
    }
}

fn hardware_summary_line(app: &App) -> String {
    let mode_lbl = app.cfg.hardware_exec.workload_mode.label();
    let using_real_gpu = app.live_hardware.has_real_gpu()
        && (app.cfg.hardware_exec.target == ComputeTarget::Gpu
            || app
                .optimization_plan
                .summary
                .resolved_device_label
                .starts_with("GPU"));
    if using_real_gpu {
        format!("{mode_lbl} · GPU")
    } else {
        format!("{mode_lbl} · CPU {}T", app.cfg.hyper.compute_threads)
    }
}

fn launch_state<'a>(app: &'a App, sz: &crate::config::SizePrediction) -> Element<'a, Message> {
    let resumable = app.active_run().and_then(|r| r.resumable_step);

    let cta_area: Element<'a, Message> = if let Some(saved_step) = resumable {
        column![
            button(
                text(format!(
                    "Resume Training · Step {saved_step} / {}",
                    app.cfg.hyper.total_steps
                ))
                .size(14)
                .font(style::STRONG)
                .color(style::BLACK),
            )
            .padding([10, 26])
            .on_press(Message::ResumeTraining)
            .style(style::primary_button),
            row![
                button(text("Start Over").size(12.5).color(style::GREY))
                    .padding([5, 12])
                    .on_press(Message::RestartTrainingFromZero)
                    .style(style::ghost_button),
                button(text("Open Playground").size(12.5).color(style::GREY))
                    .padding([5, 12])
                    .on_press(Message::OpenSurface(Surface::Playground))
                    .style(style::ghost_button),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(10)
        .align_x(Center)
        .into()
    } else {
        button(
            text("Start Training")
                .size(14)
                .font(style::STRONG)
                .color(style::BLACK),
        )
        .padding([10, 26])
        .on_press(Message::StartTraining)
        .style(style::primary_button)
        .into()
    };

    let scale_mode = if app.cfg.auto_size_from_ratio {
        format!(
            "{:.0}× ratio · {} steps",
            app.cfg.target_tokens_per_param, app.cfg.hyper.total_steps
        )
    } else {
        format!("Manual · {} steps", app.cfg.hyper.total_steps)
    };

    column![
        banner_notice(app),
        space().height(54),
        text(app.cfg.name.clone())
            .size(28)
            .font(style::STRONG)
            .color(style::WHITE),
        space().height(6),
        text(format!(
            "{} · {}  ·  {} params  ·  {}",
            app.cfg.model_category.label(),
            app.cfg.model_subcategory.label(),
            format_count(sz.total_params),
            format_size_mb(sz.fp32_safetensors_mb),
        ))
        .size(13.5)
        .color(style::GREY),
        space().height(24),
        cta_area,
        space().height(36),
        grouped_card(vec![
            nav_row(
                "Model",
                format!(
                    "{} › {} · {}L × {}d",
                    app.cfg.model_category.label(),
                    app.cfg.model_subcategory.short_label(),
                    app.cfg.model.n_layers,
                    app.cfg.model.d_model
                ),
                Message::SelectStage(PipelineStage::Architecture),
            ),
            nav_row(
                "Datasets",
                dataset_summary_line(app),
                Message::SelectStage(PipelineStage::Data),
            ),
            nav_row(
                "Scale",
                scale_mode,
                Message::SelectStage(PipelineStage::Architecture),
            ),
            nav_row(
                "Hardware",
                hardware_summary_line(app),
                Message::SelectStage(PipelineStage::Hardware),
            ),
            nav_row(
                "Model name",
                app.cfg.name.clone(),
                Message::SelectStage(PipelineStage::Architecture),
            ),
        ]),
        pill_choice_row(
            "Checkpoint policy",
            vec![
                (
                    "Keep all",
                    app.cfg.checkpoint_policy == crate::config::CheckpointPolicy::KeepAll,
                    Message::SelectCheckpointPolicy(crate::config::CheckpointPolicy::KeepAll),
                ),
                (
                    "Keep last 3",
                    app.cfg.checkpoint_policy == crate::config::CheckpointPolicy::KeepLast3,
                    Message::SelectCheckpointPolicy(crate::config::CheckpointPolicy::KeepLast3),
                ),
            ],
        ),
        space().height(10),
        button(
            text("How configuration settings affect training ›")
                .size(12)
                .color(style::DIM),
        )
        .padding([4, 10])
        .on_press(Message::OpenDocsTopic(DocsTopic::QuickStart))
        .style(style::ghost_button),
        space().height(36),
    ]
    .align_x(Center)
    .max_width(940)
    .padding([12, 24])
    .into()
}

fn active_state<'a>(app: &'a App, resumable: Option<usize>) -> Element<'a, Message> {
    let last = app.history.last();
    let step_now = last.map(|p| p.step).or(resumable).unwrap_or(0);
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

    let actions: Element<'a, Message> = if app.training_busy {
        row![
            button(
                text(if app.training_paused {
                    "Resume"
                } else {
                    "Pause & Save"
                })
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
    } else if let Some(saved_step) = resumable {
        row![
            button(text("Start Over").size(13).font(style::LABEL))
                .padding([8, 12])
                .on_press(Message::RestartTrainingFromZero)
                .style(style::ghost_button),
            button(text("Playground").size(13).font(style::LABEL))
                .padding([8, 14])
                .on_press(Message::OpenSurface(Surface::Playground))
                .style(style::control_button),
            button(
                text(format!(
                    "Resume · {saved_step} / {}",
                    app.cfg.hyper.total_steps
                ))
                .size(13)
                .font(style::STRONG)
                .color(style::BLACK),
            )
            .padding([8, 16])
            .on_press(Message::ResumeTraining)
            .style(style::primary_button),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    } else {
        row![
            button(text("Train Again").size(13).font(style::LABEL))
                .padding([8, 14])
                .on_press(Message::RestartTrainingFromZero)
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

    let sz = app.cfg.predict_sizes();
    let resume_bar: Element<'a, Message> = if app.training_paused {
        container(
            text(format!(
                "Paused at step {step_now} / {} — weights and optimizer state saved to disk. Safe to close and resume tomorrow.",
                app.cfg.hyper.total_steps
            ))
            .size(12.5)
            .color(style::TEXT_2),
        )
        .width(Fill)
        .padding([10, 14])
        .style(style::card)
        .into()
    } else if let Some(saved_step) = resumable {
        container(
            text(format!(
                "Saved session ready at step {saved_step} / {} — click Resume to continue without restarting.",
                app.cfg.hyper.total_steps
            ))
            .size(12.5)
            .color(style::TEXT_2),
        )
        .width(Fill)
        .padding([10, 14])
        .style(style::card)
        .into()
    } else {
        space().height(0).into()
    };

    // Live neural activity — off by default, one-click reveal.
    let neural_on = app.telemetry_mode != crate::telemetry::TelemetryMode::Off;
    let neural_strip: Element<'a, Message> = if neural_on {
        match &app.latest_neural {
            Some(snap) => {
                let numbers = app.neural_view == crate::app::NeuralView::Numbers;
                let view_pills = row![
                    button(text("Heat").size(11))
                        .padding([3, 9])
                        .on_press(Message::SelectNeuralView(crate::app::NeuralView::Heat))
                        .style(move |t, s| style::mini_toggle(!numbers, t, s)),
                    button(text("Numbers + graph").size(11))
                        .padding([3, 9])
                        .on_press(Message::SelectNeuralView(crate::app::NeuralView::Numbers))
                        .style(move |t, s| style::mini_toggle(numbers, t, s)),
                ]
                .spacing(4)
                .align_y(Center);
                let visuals: Element<'a, Message> = if numbers {
                    row![
                        column![
                            text("Exact weights 16×16 (normalized to peak)")
                                .size(11)
                                .color(style::MUTED_2),
                            text(tile_grid(&snap.weight_tile))
                                .size(9.5)
                                .color(style::GREY),
                            text(format!(
                                "peak {:.3} · grad peak {:.3}",
                                snap.weight_peak, snap.grad_peak
                            ))
                            .size(11)
                            .color(style::MUTED_2),
                        ]
                        .spacing(4),
                        space().width(14),
                        column![
                            text("Layer activity (live)").size(11).color(style::MUTED_2),
                            svg(crate::charts::nn_graph_svg(&snap.layers)),
                        ]
                        .spacing(4),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Start)
                    .into()
                } else {
                    row![
                        column![
                            text("Weights 16×16").size(11).color(style::MUTED_2),
                            svg(heatmap_16x16_svg(&snap.weight_tile, false)),
                            text(format!("peak {:.3}", snap.weight_peak))
                                .size(11)
                                .color(style::MUTED_2),
                        ]
                        .spacing(4),
                        space().width(14),
                        column![
                            text("Gradients 16×16").size(11).color(style::MUTED_2),
                            svg(heatmap_16x16_svg(&snap.grad_tile, false)),
                            text(format!("peak {:.3}", snap.grad_peak))
                                .size(11)
                                .color(style::MUTED_2),
                        ]
                        .spacing(4),
                        space().width(14),
                        column![
                            text("Expert load").size(11).color(style::MUTED_2),
                            svg(moe_load_svg(&snap.expert_load_pct)),
                        ]
                        .spacing(4),
                    ]
                    .spacing(8)
                    .into()
                };
                column![
                    row![
                        text(format!(
                            "Neural activity · layer {} · step {}",
                            snap.inspected_layer, snap.step
                        ))
                        .size(12.5)
                        .color(style::GREY),
                        space().width(10),
                        view_pills,
                        space().width(Fill),
                        text(snap.inspected_matrix_name.clone())
                            .size(11)
                            .color(style::MUTED_2),
                    ]
                    .spacing(8)
                    .align_y(Center),
                    visuals,
                ]
                .spacing(8)
                .into()
            }
            None => text("Capturing neural activity…")
                .size(12)
                .color(style::GREY)
                .into(),
        }
    } else {
        space().height(0).into()
    };

    column![
        banner_notice(app),
        space().height(16),
        row![
                    column![
                text(app.cfg.name.clone())
                    .size(22)
                    .font(style::STRONG)
                    .color(style::WHITE),
                text(format!(
                    "{} › {}  ·  {} params  ·  {}",
                    app.cfg.model_category.label(),
                    app.cfg.model_subcategory.short_label(),
                    format_count(sz.total_params),
                    app.cfg.hardware_exec.workload_mode.label()
                ))
                .size(12.5)
                .color(style::GREY),
            ]
            .spacing(3)
            .width(Fill),
            actions,
        ]
        .spacing(12)
        .align_y(Center),
        space().height(14),
        resume_bar,
        space().height(12),
        metric_strip([
            ("Step", format!("{step_now} / {}", app.cfg.hyper.total_steps)),
            ("Loss", loss_str),
            ("Validation", val_str),
            ("Tokens", speed_str),
        ]),
        space().height(16),
        surface_card(column![
            row![
                text("Loss")
                    .size(13)
                    .font(style::LABEL)
                    .color(style::GREY)
                    .width(Fill),
                button(text(if app.log_loss_chart { "Log" } else { "Linear" }).size(11.5))
                    .padding([3, 10])
                    .on_press(Message::ToggleLossLogScale)
                    .style(style::tiny_button),
            ]
            .align_y(Center),
            space().height(10),
            svg(loss_chart_svg(&app.history, app.log_loss_chart))
                .width(Fill)
                .height(220),
        ]),
        space().height(16),
        row![
            container(
                toggle_row(
                    "Neural activity — LIVE watch the parameters change (updates every step)",
                    neural_on,
                    Message::SelectTelemetryMode(if neural_on {
                        crate::telemetry::TelemetryMode::Off
                    } else {
                        crate::telemetry::TelemetryMode::Live
                    }),
                ),
            )
            .width(Fill),
            button(
                row![
                    crate::ui::chrome::icon(
                        crate::ui::chrome::Glyph::Help,
                        13,
                        style::DIM,
                    ),
                    text("slows training slightly").size(10.5).color(style::MUTED_2),
                ]
                .spacing(5)
                .align_y(Center),
            )
            .padding([6, 10])
            .on_press(Message::OpenDocsTopic(DocsTopic::OptionTradeoffs))
            .style(style::ghost_button),
        ]
        .align_y(Center),
        neural_strip,
        space().height(36),
    ]
    .max_width(1020)
    .padding([12, 24])
    .into()
}

fn model_hierarchy_popover(app: &App) -> Element<'_, Message> {
    let mut items = column![].spacing(2);
    items = items.push(
        container(text("Category").size(11).color(style::DIM)).padding([4, 10]),
    );
    for cat in ModelCategory::ALL {
        let enabled = cat.is_enabled();
        let active = app.cfg.model_category == cat;
        items = items.push(
            button(
                row![
                    text(cat.label())
                        .size(12.5)
                        .color(if enabled { style::WHITE } else { style::DIM })
                        .width(Fill),
                    text(if active {
                        "✓"
                    } else if enabled {
                        ""
                    } else {
                        "Upcoming"
                    })
                    .size(11)
                    .color(if active { style::WHITE } else { style::DIM }),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .width(Fill)
            .padding([6, 10])
            .on_press_maybe(enabled.then_some(Message::SelectModelCategory(cat)))
            .style(move |t, s| {
                if enabled {
                    style::provider_choice(active, t, s)
                } else {
                    button::Style {
                        background: Some(Color::TRANSPARENT.into()),
                        text_color: style::DIM,
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }
            }),
        );
    }

    items = items.push(hairline());
    items = items.push(
        container(text("Transformer Subcategory").size(11).color(style::DIM)).padding([4, 10]),
    );
    for sub in ModelSubcategory::TRANSFORMER_ALL {
        let enabled = sub.is_enabled();
        let active = app.cfg.model_subcategory == sub;
        items = items.push(
            button(
                row![
                    text(sub.label())
                        .size(12.5)
                        .color(if enabled { style::WHITE } else { style::DIM })
                        .width(Fill),
                    text(if active {
                        "✓"
                    } else if enabled {
                        ""
                    } else {
                        "Upcoming"
                    })
                    .size(11)
                    .color(if active { style::WHITE } else { style::DIM }),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .width(Fill)
            .padding([6, 10])
            .on_press_maybe(enabled.then_some(Message::SelectModelSubcategory(sub)))
            .style(move |t, s| {
                if enabled {
                    style::provider_choice(active, t, s)
                } else {
                    button::Style {
                        background: Some(Color::TRANSPARENT.into()),
                        text_color: style::DIM,
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }
            }),
        );
    }

    items = items.push(hairline());
    items = items.push(
        button(text("Open Model Setup ›").size(12.5))
            .width(Fill)
            .padding([7, 10])
            .on_press(Message::SelectStage(PipelineStage::Architecture))
            .style(style::ghost_button),
    );

    container(
        row![
            container(items)
                .width(268)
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

/// Render a 16×16 normalized tile as a fixed-width text grid.
fn tile_grid(tile: &[f32]) -> String {
    let mut out = String::new();
    for r in 0..16 {
        for c in 0..16 {
            let v = tile.get(r * 16 + c).copied().unwrap_or(0.0);
            out.push_str(&format!("{:+6.3}", v));
            if c < 15 {
                out.push(' ');
            }
        }
        if r < 15 {
            out.push('\n');
        }
    }
    out
}
