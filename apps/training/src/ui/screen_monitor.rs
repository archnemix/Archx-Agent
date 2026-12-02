//! Purpose: Apple-minimalist `Monitor` surface — centered `Live` / `Journal` segmented bar and monochrome telemetry cards with zero redundant prose.

use iced::widget::{button, column, container, row, scrollable, space, svg, text};
use iced::{Center, Element, Fill, FillPortion};

use archx_shared::style;

use crate::app::{App, Message, Surface};
use crate::charts::{heatmap_16x16_svg, lr_grad_chart_svg, moe_load_svg};
use crate::telemetry::TelemetryMode;
use crate::views::{banner_notice, grouped_card, pill_choice_row, segmented_bar, stat_row, surface_card};

pub fn view(app: &App) -> Element<'_, Message> {
    let on_journal = app.surface == Surface::Journal;

    let tabs = segmented_bar(vec![
        (
            "Live",
            !on_journal,
            Message::OpenSurface(Surface::NeuralLive),
        ),
        (
            "Journal",
            on_journal,
            Message::OpenSurface(Surface::Journal),
        ),
    ]);

    let body = if on_journal {
        journal_pane(app)
    } else {
        live_pane(app)
    };

    column![
        container(tabs).width(Fill).center_x(Fill).padding([16, 20]),
        scrollable(
            container(
                column![banner_notice(app), body, space().height(36)]
                    .spacing(16)
                    .max_width(1020)
                    .padding([8, 24]),
            )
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

fn live_pane(app: &App) -> Element<'_, Message> {
    let choices = vec![
        (
            "Off",
            app.telemetry_mode == TelemetryMode::Off,
            Message::SelectTelemetryMode(TelemetryMode::Off),
        ),
        (
            "25 Steps",
            app.telemetry_mode == TelemetryMode::Every25,
            Message::SelectTelemetryMode(TelemetryMode::Every25),
        ),
        (
            "10 Steps",
            app.telemetry_mode == TelemetryMode::Every10,
            Message::SelectTelemetryMode(TelemetryMode::Every10),
        ),
        (
            "Paused",
            app.telemetry_mode == TelemetryMode::OnPauseOnly,
            Message::SelectTelemetryMode(TelemetryMode::OnPauseOnly),
        ),
        (
            "Live",
            app.telemetry_mode == TelemetryMode::Live,
            Message::SelectTelemetryMode(TelemetryMode::Live),
        ),
    ];

    let tiles: Element<'_, Message> = if let Some(snap) = &app.latest_neural {
        let moe: Element<'_, Message> = if !snap.expert_load_pct.is_empty() {
            surface_card(
                column![
                    text("Experts").size(12.5).color(style::GREY),
                    svg(moe_load_svg(&snap.expert_load_pct))
                        .width(Fill)
                        .height(105),
                ]
                .spacing(8),
            )
        } else {
            space().height(0).into()
        };

        column![
            surface_card(
                row![
                    column![
                        text("Weights").size(12.5).color(style::GREY),
                        svg(heatmap_16x16_svg(&snap.weight_tile, false))
                            .width(Fill)
                            .height(180),
                    ]
                    .spacing(8)
                    .width(FillPortion(1)),
                    column![
                        text("Gradients").size(12.5).color(style::GREY),
                        svg(heatmap_16x16_svg(&snap.grad_tile, false))
                            .width(Fill)
                            .height(180),
                    ]
                    .spacing(8)
                    .width(FillPortion(1)),
                ]
                .spacing(16),
            ),
            moe,
        ]
        .spacing(16)
        .into()
    } else {
        space().height(0).into()
    };

    column![
        grouped_card(vec![
            pill_choice_row("Telemetry", choices),
            container(
                row![
                    text("Snapshot").size(13.5).color(style::WHITE).width(Fill),
                    button(text("Capture").size(12.5).font(style::LABEL))
                        .padding([5, 12])
                        .on_press(Message::CaptureNeuralSnapshotNow)
                        .style(style::control_button),
                ]
                .align_y(Center),
            )
            .width(Fill)
            .padding([8, 16])
            .into(),
        ]),
        surface_card(
            column![
                text("Schedule & Gradient Norm")
                    .size(12.5)
                    .color(style::GREY),
                svg(lr_grad_chart_svg(&app.history))
                    .width(Fill)
                    .height(150),
            ]
            .spacing(8),
        ),
        tiles,
    ]
    .spacing(16)
    .into()
}

fn journal_pane(app: &App) -> Element<'_, Message> {
    if app.journal.is_empty() {
        return grouped_card(vec![stat_row("Events", "None")]);
    }
    let rows = app
        .journal
        .iter()
        .rev()
        .map(|entry| {
            container(
                row![
                    text(entry.category.clone())
                        .size(12)
                        .color(style::DIM)
                        .width(84),
                    text(entry.detail.clone())
                        .size(13)
                        .color(style::WHITE)
                        .width(Fill),
                ]
                .spacing(10)
                .align_y(Center),
            )
            .width(Fill)
            .padding([9, 16])
            .into()
        })
        .collect();

    grouped_card(rows)
}
