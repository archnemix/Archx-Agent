//! Purpose: Renders the `Archx Agent`-aligned `Monitor` surface (`Neural monitor` and `Run journal`) with a quiet `200px` sub-rail and centered `max_width(860)` panels on `#000000` black.

use iced::widget::{button, column, container, row, scrollable, space, svg, text};
use iced::{Center, Element, Fill, FillPortion};

use archx_shared::style;

use crate::app::{App, Message, Surface};
use crate::charts::{heatmap_16x16_svg, lr_grad_chart_svg, moe_load_svg};
use crate::telemetry::TelemetryMode;
use crate::views::{banner_notice, card_eyebrow, card_panel, hairline};

pub fn view(app: &App) -> Element<'_, Message> {
    let on_journal = app.surface == Surface::Journal;

    let page_head = container(
        column![
            text("Monitor")
                .size(24)
                .font(style::STRONG)
                .color(style::WHITE),
            text("Inspect layer activations, gradient health, and session audit logs without slowing training.")
                .size(12.5)
                .color(style::GREY),
        ]
        .spacing(5),
    )
    .width(Fill)
    .padding([18, 28])
    .style(style::settings_header);

    let sub_link = |label: &'static str, active: bool, msg: Message| -> Element<'static, Message> {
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
        button(row![bar, text(label).size(13.5).font(style::LABEL)].spacing(10).align_y(Center))
            .width(Fill)
            .padding([8, 10])
            .on_press(msg)
            .style(move |t, s| style::sub_nav(active, t, s))
            .into()
    };

    let category = container(
        column![
            sub_link("Neural monitor", !on_journal, Message::OpenSurface(Surface::NeuralLive)),
            sub_link("Run journal", on_journal, Message::OpenSurface(Surface::Journal)),
        ]
        .spacing(4)
        .padding([16, 12]),
    )
    .width(200)
    .height(Fill)
    .style(style::rail);

    let inner = if on_journal {
        journal_pane(app)
    } else {
        neural_pane(app)
    };

    column![
        page_head,
        hairline(),
        row![
            category,
            container(space().width(1)).height(Fill).style(style::rail_divider),
            scrollable(
                container(inner)
                    .max_width(860)
                    .center_x(Fill)
                    .padding(iced::Padding {
                        top: 24.0,
                        right: 28.0,
                        bottom: 40.0,
                        left: 28.0,
                    })
            )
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

fn neural_pane(app: &App) -> Element<'_, Message> {
    let mut mode_row = row![].spacing(6);
    for tm in TelemetryMode::ALL {
        let on = app.telemetry_mode == tm;
        mode_row = mode_row.push(
            button(text(tm.label()).size(11.5))
                .padding([5, 11])
                .on_press(Message::SelectTelemetryMode(tm))
                .style(move |t, s| style::mini_toggle(on, t, s)),
        );
    }

    let snap_view: Element<'_, Message> = if let Some(snap) = &app.latest_neural {
        let moe_card: Element<'_, Message> = if !snap.expert_load_pct.is_empty() {
            card_panel(
                column![
                    card_eyebrow("MOE ROUTER LOAD"),
                    svg(moe_load_svg(&snap.expert_load_pct)).width(Fill).height(110),
                ]
                .spacing(10),
            )
        } else {
            space().height(0).into()
        };

        column![
            card_panel(
                row![
                    column![
                        card_eyebrow("WEIGHT MATRIX TILE (16×16)"),
                        svg(heatmap_16x16_svg(&snap.weight_tile, false))
                            .width(Fill)
                            .height(190),
                    ]
                    .spacing(10)
                    .width(FillPortion(1)),
                    column![
                        card_eyebrow("GRADIENT TILE (16×16)"),
                        svg(heatmap_16x16_svg(&snap.grad_tile, false))
                            .width(Fill)
                            .height(190),
                    ]
                    .spacing(10)
                    .width(FillPortion(1)),
                ]
                .spacing(16),
            ),
            moe_card,
        ]
        .spacing(16)
        .into()
    } else {
        card_panel(
            column![
                card_eyebrow("NEURAL SNAPSHOTS"),
                text("Telemetry defaults to 0% overhead. Enable a mode above during training or click Capture snapshot.")
                    .size(13)
                    .color(style::GREY),
            ]
            .spacing(8),
        )
    };

    column![
        banner_notice(app),
        text("Neural monitor")
            .size(20)
            .font(style::STRONG)
            .color(style::WHITE),
        space().height(6),
        text("Opt-in attention, activation, and learning-rate / gradient norm curves.")
            .size(13)
            .color(style::GREY),
        space().height(16),
        card_panel(
            row![
                mode_row,
                space().width(Fill),
                button(text("Capture snapshot").size(12))
                    .padding([6, 12])
                    .on_press(Message::CaptureNeuralSnapshotNow)
                    .style(style::control_button),
            ]
            .align_y(Center),
        ),
        space().height(16),
        card_panel(
            column![
                card_eyebrow("LEARNING RATE & GRADIENT NORM"),
                svg(lr_grad_chart_svg(&app.history)).width(Fill).height(160),
            ]
            .spacing(10),
        ),
        space().height(16),
        snap_view,
    ]
    .width(Fill)
    .into()
}

fn journal_pane(app: &App) -> Element<'_, Message> {
    let mut rows = column![].spacing(10);
    if app.journal.is_empty() {
        rows = rows.push(text("No run events recorded in this session yet.").size(13).color(style::GREY));
    } else {
        for entry in app.journal.iter().rev() {
            rows = rows.push(
                row![
                    text(entry.category.clone())
                        .size(11.5)
                        .font(style::LABEL)
                        .color(style::DIM)
                        .width(90),
                    text(entry.detail.clone())
                        .size(13)
                        .color(style::WHITE)
                        .width(Fill),
                ]
                .spacing(12)
                .align_y(Center),
            );
        }
    }

    column![
        banner_notice(app),
        text("Run journal")
            .size(20)
            .font(style::STRONG)
            .color(style::WHITE),
        space().height(6),
        text("Local audit trail of dataset splits, tokenizer builds, hardware plans, and checkpoints.")
            .size(13)
            .color(style::GREY),
        space().height(16),
        card_panel(rows),
    ]
    .width(Fill)
    .into()
}
