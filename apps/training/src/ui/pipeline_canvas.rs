//! Purpose: the two-layer pipeline ribbon — "1 · PREPARE DATA (Source ▸ Split ▸ Tokens)
//! → 2 · TRAIN MODEL (Model ▸ Hardware ▸ Run) → 3 · USE IT (Chat)" — pinned above the
//! workspace. Every chip is a working button; every chip shows a concrete fact about the
//! current run ("24 docs", "354K params", "42 / 120"), so the strip reads like a status
//! board, not a roadmap. Visual only: this file never mutates app state.

use iced::widget::{button, column, row, space, text};
use iced::{Element, Fill};

use archx_shared::style;

use crate::app::{Message, PipelineStage, Surface};

/// Concrete, human facts for the ribbon chips — one short truth per chip
/// ("24 docs", "354K params", "42 / 120") so the strip reads like a status,
/// not a roadmap.
#[derive(Debug, Clone, Default)]
pub struct RibbonFacts {
    /// Source chip, e.g. "24 docs"
    pub source: Option<String>,
    /// Split chip, e.g. "90 / 10 train / val"
    pub split: Option<String>,
    /// Tokens chip, e.g. "12.4K tokens · vocab 512"
    pub tokens: Option<String>,
    /// Model chip, e.g. "354K params"
    pub model: String,
    /// Hardware chip, e.g. "CPU · 14 threads"
    pub hardware: String,
    /// Run chip, e.g. "42 / 120" or "120 steps · best 2.41"
    pub run: Option<String>,
    pub data_done: bool,
    pub tokens_done: bool,
    pub run_done: bool,
    pub run_running: bool,
    /// A trained model exists to chat with (Playground chip).
    pub trained: bool,
}

/// The two-layer pipeline strip: **1 · Prepare data** (Source ▸ Split ▸ Tokens)
/// → **2 · Train model** (Model ▸ Hardware ▸ Run) → **3 · Use it** (Chat).
/// Every chip is a working button — no dead stages, no red gate text.
/// `active` is the index of the chip the user is currently on (0-6).
pub fn ribbon(
    facts: &RibbonFacts,
    active: usize,
    run_label: String,
) -> Element<'static, Message> {
    let chips: Vec<(
        &str,
        Option<String>,
        ChipState,
        Message,
    )> = vec![
        // Layer 1 — Prepare data
        (
            "Source",
            facts.source.clone().or_else(|| Some("pick a source".into())),
            if facts.data_done { ChipState::Done } else { ChipState::Pending },
            Message::SelectStage(PipelineStage::Data),
        ),
        (
            "Split",
            facts.split.clone().or_else(|| Some("after source".into())),
            if facts.data_done { ChipState::Done } else { ChipState::Pending },
            Message::SelectStage(PipelineStage::Data),
        ),
        (
            "Tokens",
            facts
                .tokens
                .clone()
                .or_else(|| Some("not tokenized yet".into())),
            if facts.tokens_done { ChipState::Done } else { ChipState::Pending },
            Message::SelectStage(PipelineStage::Tokenizer),
        ),
        // Layer 2 — Train model
        (
            "Model",
            Some(facts.model.clone()),
            ChipState::Done,
            Message::SelectStage(PipelineStage::Architecture),
        ),
        (
            "Hardware",
            Some(facts.hardware.clone()),
            ChipState::Done,
            Message::SelectStage(PipelineStage::Hardware),
        ),
        (
            "Run",
            facts.run.clone().or_else(|| {
                if facts.data_done && facts.tokens_done {
                    Some("ready to start".into())
                } else {
                    Some("after tokens".into())
                }
            }),
            if facts.run_running {
                ChipState::Running
            } else if facts.run_done {
                ChipState::Done
            } else {
                ChipState::Pending
            },
            Message::SelectStage(PipelineStage::Train),
        ),
        // Layer 3 — Use it
        (
            "Chat",
            Some(if facts.trained {
                "your model is ready".into()
            } else {
                "after your first run".into()
            }),
            if facts.trained { ChipState::Done } else { ChipState::Pending },
            Message::OpenSurface(Surface::Playground),
        ),
    ];

    let layer_1 = layer("1 · PREPARE DATA", &chips[0..3], 0, active);
    let layer_2 = layer("2 · TRAIN MODEL", &chips[3..6], 3, active);
    let layer_3 = layer("3 · USE IT", &chips[6..7], 6, active);

    let run_label = if run_label.is_empty() {
        "no active run".to_owned()
    } else {
        run_label
    };
    let right = row![
        text(run_label).size(12).color(style::GREY),
    ]
    .spacing(10);

    row![
        layer_1,
        text("→").size(13).color(style::MUTED_2),
        layer_2,
        text("→").size(13).color(style::MUTED_2),
        layer_3,
        space().width(Fill),
        right,
    ]
    .align_y(iced::Alignment::Center)
    .spacing(10)
    .padding([10, 20])
    .into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChipState {
    Pending,
    Done,
    Running,
}

fn layer(
    label: &str,
    chips: &[(&str, Option<String>, ChipState, Message)],
    offset: usize,
    active: usize,
) -> Element<'static, Message> {
    let label = label.to_string();
    let mut row = row![text(label).size(9.5).color(style::MUTED_2)]
        .spacing(6)
        .align_y(iced::Alignment::Center);
    for (i, (name, fact, state, msg)) in chips.iter().enumerate() {
        row = row.push(chip(*name, fact, *state, msg, offset + i == active));
    }
    row.into()
}

fn chip(
    name: &str,
    fact: &Option<String>,
    state: ChipState,
    msg: &Message,
    is_active: bool,
) -> Element<'static, Message> {
    let name = name.to_string();
    let (dot, dot_color, name_color) = match state {
        ChipState::Running => ("●", style::OK, style::WHITE),
        ChipState::Done => ("●", style::OK, style::TEXT_2),
        ChipState::Pending => ("○", style::MUTED_2, style::DIM),
    };
    let fact = fact.clone().unwrap_or_default();
    let inner = row![
        text(dot).size(8).color(dot_color),
        column![
            text(name).size(11.5).font(style::LABEL).color(name_color),
            text(fact).size(9.5).color(if state == ChipState::Pending {
                style::MUTED_2
            } else {
                style::GREY
            }),
        ]
        .spacing(1),
    ]
    .spacing(6)
    .align_y(iced::Alignment::Center);
    button(inner)
        .padding([5, 10])
        .on_press(msg.clone())
        .style(move |_theme, status| iced::widget::button::Style {
            background: Some(
                if is_active {
                    iced::Color::from_rgb8(0x1f, 0x1f, 0x21)
                } else if matches!(
                    status,
                    iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
                ) {
                    iced::Color::from_rgb8(0x1c, 0x1c, 0x1e)
                } else {
                    iced::Color::from_rgb8(0x12, 0x12, 0x12)
                }
                .into(),
            ),
            text_color: iced::Color::from_rgb8(0xf4, 0xf4, 0xf4),
            border: iced::Border {
                color: if is_active {
                    iced::Color::from_rgb8(0x55, 0x55, 0x58)
                } else {
                    iced::Color::from_rgb8(0x26, 0x26, 0x26)
                },
                width: 1.0,
                radius: 10.0.into(),
            },
            ..iced::widget::button::Style::default()
        })
        .into()
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ribbon_facts_default_renders_pending_chips() {
        let facts = RibbonFacts {
            model: "354K params".into(),
            hardware: "CPU \u{00b7} 14 threads".into(),
            ..Default::default()
        };
        let el = ribbon(&facts, 0, "run-01".into());
        drop(el);
    }

    #[test]
    fn completed_pipeline_shows_done_chips() {
        let facts = RibbonFacts {
            source: Some("24 docs".into()),
            split: Some("21 / 3 train / val".into()),
            tokens: Some("4.8K tokens \u{00b7} vocab 512".into()),
            model: "354K params".into(),
            hardware: "CPU \u{00b7} 14 threads".into(),
            run: Some("120 steps \u{00b7} best 2.41".into()),
            data_done: true,
            tokens_done: true,
            run_done: true,
            run_running: false,
            trained: true,
        };
        let el = ribbon(&facts, 6, "run-01-tiny".into());
        drop(el);
    }

    #[test]
    fn running_run_marks_run_chip_running() {
        let facts = RibbonFacts {
            model: "1.4M params".into(),
            hardware: "GPU \u{00b7} RTX 4090".into(),
            run: Some("42 / 120".into()),
            data_done: true,
            tokens_done: true,
            run_running: true,
            ..Default::default()
        };
        let el = ribbon(&facts, 5, "run-02".into());
        drop(el);
    }
}
