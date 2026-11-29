//! Purpose: The Lab home — first screen inside the Training Studio. A template gallery of the six Model Labs (Create ML pattern): glyph, name, one-liner, engine-status chip, and *Open lab*. Opening a card sets the lab context (with its defaults) and reveals the pipeline.

use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Element, Fill};

use archx_shared::style;

use crate::app::{App, Message};
use crate::labs::Lab;

fn lab_card(lab: Lab) -> Element<'static, Message> {
    let chip = if lab.id.has_live_engine() {
        text(lab.id.engine_status()).size(11).color(style::OK)
    } else {
        text(lab.id.engine_status()).size(11).color(style::GREY)
    };

    let head = row![
        text(lab.id.glyph())
            .size(20)
            .color(style::WHITE),
        column![
            text(lab.id.name())
                .size(15)
                .font(style::STRONG)
                .color(style::WHITE),
            text(lab.id.summary())
                .size(12.5)
                .color(style::GREY),
        ]
        .spacing(3),
        space().width(Fill),
        chip,
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center);

    let foot = row![
        button(text("Open lab").size(13).font(style::STRONG))
            .padding([7, 14])
            .on_press(Message::OpenLab(lab.id))
            .style(style::ghost_button),
        space().width(Fill),
        text(format!("data · {}", lab.id.data_kind()))
            .size(11)
            .color(style::MUTED_2),
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center);

    crate::ui::surface_card(
        column![head, foot]
            .spacing(14)
            .width(Fill),
    )
}

pub fn view(_app: &App) -> Element<'_, Message> {
    let labs = Lab::all();

    let left = column![lab_card(labs[0]), lab_card(labs[2]), lab_card(labs[4])]
        .spacing(16)
        .width(Fill);
    let right = column![lab_card(labs[1]), lab_card(labs[3]), lab_card(labs[5])]
        .spacing(16)
        .width(Fill);

    let grid = row![
        container(left).width(Fill),
        space().width(16),
        container(right).width(Fill),
    ]
    .spacing(0)
    .align_y(iced::Alignment::Start);

    let header = column![
        text("Model Labs").size(20).font(style::STRONG).color(style::WHITE),
        text("Pick the model family you're building — Data Studio, defaults and metrics adapt to it.")
            .size(13)
            .color(style::GREY),
    ]
    .spacing(5);

    let form = column![header, grid, space().height(40)].spacing(24).padding([28, 32]);

    scrollable(container(form).width(Fill).center_x(Fill))
        .width(Fill)
        .height(Fill)
        .style(style::quiet_scroll)
        .into()
}
