//! Purpose: The pipeline ribbon — the six training-stage nodes (Data ▸ Architecture ▸ Compute ▸ Train ▸ Evaluate ▸ Export) pinned above the workspace. Visual only: state comes from `pipeline::PipelineState`; this file never mutates it.

use iced::widget::{button, column, container, row, text};
use iced::{Border, Element, Length, Theme};

use archx_shared::style;

use crate::app::{Message, PipelineStage, Surface};
use crate::pipeline::{PipelineState, Stage, StageState};

/// The visual state of one ribbon node, derived from the pipeline state plus
/// the currently running stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeStatus {
    /// Upstream complete; outputs exist and validate.
    Done,
    /// Work is in progress right now.
    Running,
    /// Ready to work; nothing done yet.
    Ready,
    /// The user's current focus.
    Active,
    /// Waiting on an upstream stage (carries the reason in the ribbon).
    Blocked,
}

/// Derive one node's visual status.
pub fn node_status(state: &PipelineState, stage: Stage, running: Option<Stage>) -> NodeStatus {
    if running == Some(stage) {
        return NodeStatus::Running;
    }
    match state.state_of(stage) {
        StageState::Done => NodeStatus::Done,
        StageState::Active => NodeStatus::Active,
        StageState::Ready => NodeStatus::Ready,
        StageState::Blocked(_) => NodeStatus::Blocked,
    }
}

/// Where clicking a node goes (R1 transition map; the Data destination opens
/// the Data Studio flow, Evaluate jumps to the Playground).
pub fn node_message(stage: Stage) -> Message {
    match stage {
        Stage::Data => Message::SelectStage(PipelineStage::Data),
        Stage::Architecture => Message::SelectStage(PipelineStage::Architecture),
        Stage::Compute => Message::SelectStage(PipelineStage::Hardware),
        Stage::Train => Message::SelectStage(PipelineStage::Train),
        Stage::Evaluate => Message::OpenSurface(Surface::Playground),
        Stage::Export => Message::SelectStage(PipelineStage::Train),
    }
}

/// One node: `NN Name` with a status dot, plus the block reason when blocked.
fn node<'a>(
    state: &'a PipelineState,
    running: Option<Stage>,
    stage: Stage,
    index: u8,
) -> Element<'a, Message> {
    let status = node_status(state, stage, running);
    let blocked = status == NodeStatus::Blocked;
    let reason = state
        .state_of(stage)
        .clone()
        .ok_block_reason();

    let name_color = match status {
        NodeStatus::Done => style::OK,
        NodeStatus::Running | NodeStatus::Active => style::WHITE,
        NodeStatus::Ready => style::TEXT_2,
        NodeStatus::Blocked => style::MUTED_2,
    };
    let dot = match status {
        NodeStatus::Done => style::OK,
        NodeStatus::Running => style::WHITE,
        NodeStatus::Active => style::WHITE,
        NodeStatus::Ready => style::MUTED_2,
        NodeStatus::Blocked => style::DANGER,
    };

    let body = column![
        row![
            text(format!("{index:02}"))
                .size(11)
                .color(style::MUTED_2),
            text(stage.name())
                .size(13)
                .color(name_color),
            text("●")
                .size(9)
                .color(dot),
        ]
        .spacing(7)
        .align_items(iced::Alignment::Center),
    ]
    .spacing(3)
    .padding([8, 12]);

    let with_reason = match reason {
        Some(r) => column![body, text(r).size(11).color(style::DANGER)]
            .spacing(3)
            .padding([8, 12]),
        None => body,
    };

    let label = container(with_reason)
        .width(Length::Shrink)
        .height(Length::Shrink);

    container(
        button(label)
            .style(move |_theme: &Theme, status: button::Status| node_style(status == button::Status::Hovered || status == button::Status::Pressed, blocked))
            .on_press_maybe(if blocked { None } else { Some(node_message(stage)) }),
    )
    .width(Length::Shrink)
    .into()
}

fn node_style(hovered: bool, blocked: bool) -> button::Style {
    button::Style {
        background: Some(
            if hovered && !blocked {
                style::PANEL_2
            } else {
                iced::Color::TRANSPARENT
            }
            .into(),
        ),
        text_color: style::WHITE,
        border: Border {
            radius: 10.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// The full ribbon: six nodes, chevron separators, and the run label with its
/// step cursor pinned at the right edge.
pub fn ribbon<'a>(
    state: &'a PipelineState,
    running: Option<Stage>,
    run_label: &str,
    step_cursor: Option<usize>,
) -> Element<'a, Message> {
    let focus = state.focus;
    let mut nodes = row![].spacing(2);
    for (i, stage) in Stage::ORDER.iter().enumerate() {
        if i > 0 {
            nodes = nodes.push(text("▸").size(11).color(style::MUTED_2));
        }
        // The focused node renders with its Active status; node_status already
        // reads state.focus, so nothing extra is needed.
        let _ = focus;
        nodes = nodes.push(node(state, running, *stage, (i + 1) as u8).into());
    }

    let label = if run_label.is_empty() { "no active run" } else { run_label };
    let right = match step_cursor {
        Some(step) => row![
            text(label).size(12).color(style::GREY),
            text(format!("step {step}")).size(12).color(style::TEXT_2),
        ]
        .spacing(10),
        None => row![text(label).size(12).color(style::GREY)].spacing(10),
    };

    row![container(nodes).width(Length::Fill), right]
        .align_items(iced::Alignment::Center)
        .spacing(16)
        .padding([10, 20])
        .into()
}

/// Small helper on StageState: the block reason, if blocked.
trait BlockReason {
    fn ok_block_reason(&self) -> Option<String>;
}
impl BlockReason for StageState {
    fn ok_block_reason(&self) -> Option<String> {
        match self {
            StageState::Blocked(r) => Some(r.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_status_maps_running_and_blocked_correctly() {
        let mut st = PipelineState::default();
        assert_eq!(node_status(&st, Stage::Data, None), NodeStatus::Active);
        assert_eq!(node_status(&st, Stage::Train, None), NodeStatus::Blocked);
        assert_eq!(node_status(&st, Stage::Train, Some(Stage::Train)), NodeStatus::Running);
        st.mark_done(Stage::Data);
        assert_eq!(node_status(&st, Stage::Data, None), NodeStatus::Done);
        assert_eq!(node_status(&st, Stage::Architecture, None), NodeStatus::Ready);
    }

    #[test]
    fn node_messages_target_the_transition_destinations() {
        match node_message(Stage::Evaluate) {
            Message::OpenSurface(s) => assert_eq!(s, Surface::Playground),
            _ => panic!("Evaluate must open the Playground"),
        }
        match node_message(Stage::Data) {
            Message::SelectStage(s) => assert_eq!(s, PipelineStage::Data),
            _ => panic!("Data must select the Data stage"),
        }
    }
}
