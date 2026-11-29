//! Purpose: Renders the `Archx Agent`-twin `Playground` chat surface with quiet topbar checkpoint selector, unboxed assistant replies, and centered bottom composer.

use iced::widget::{button, column, container, row, scrollable, space, stack, text, text_input};
use iced::{Alignment, Center, Element, Fill, FillPortion};

use archx_shared::style;

use crate::app::{App, CheckpointChoice, Message, OpenPicker, PipelineStage};
use crate::views::{Glyph, banner_notice, hairline, icon};

pub fn view(app: &App) -> Element<'_, Message> {
    let has_ckpt = app
        .active_run()
        .map(|r| r.has_best_ckpt || r.has_latest_ckpt)
        .unwrap_or(false);

    let topbar = container(
        row![
            button(
                row![
                    text(format!("{} · {}", app.cfg.name, app.playground_ckpt.label()))
                        .size(13)
                        .font(style::LABEL)
                        .color(style::WHITE),
                    text("▾").size(11).color(style::GREY),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding([7, 12])
            .on_press(Message::TogglePicker(Some(OpenPicker::PlaygroundCkpt)))
            .style(style::topbar_pill),
            space().width(Fill),
            row![
                container(space().width(7).height(7)).style(move |t| style::status_dot(has_ckpt, t)),
                text(if has_ckpt { "checkpoint loaded" } else { "untrained" })
                    .size(12.5)
                    .color(style::GREY),
            ]
            .spacing(7)
            .align_y(Center),
            button(text(if app.cfg.sampling.compare_ab { "A/B on" } else { "A/B" }).size(11.5))
                .padding([5, 11])
                .on_press(Message::ToggleAbCompare)
                .style(move |t, s| style::mini_toggle(app.cfg.sampling.compare_ab, t, s)),
            button(text("Clear").size(12))
                .padding([5, 10])
                .on_press(Message::ClearPlaygroundChat)
                .style(style::ghost_button),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .width(Fill)
    .padding([12, 20]);

    let messages_area: Element<'_, Message> = if app.playground_turns.is_empty() && !app.generating {
        container(
            column![
                banner_notice(app),
                space().height(48),
                icon(Glyph::Monitor, 34, style::GREY),
                space().height(14),
                text(if has_ckpt {
                    "Test your trained model"
                } else {
                    "No checkpoint trained yet"
                })
                .size(23)
                .font(style::STRONG)
                .color(style::WHITE),
                space().height(6),
                text(if has_ckpt {
                    "Send a prompt below to stream tokens directly from your local .safetensors weights."
                } else {
                    "Run training first so Playground has a saved checkpoint to load.\nWeights stay on this computer."
                })
                .size(13.5)
                .color(style::GREY)
                .align_x(Alignment::Center),
                space().height(18),
                if has_ckpt {
                    Element::from(space().height(0))
                } else {
                    button(
                        text("Go to Train")
                            .size(13)
                            .font(style::STRONG)
                            .color(style::BLACK),
                    )
                    .padding([9, 18])
                    .on_press(Message::SelectStage(PipelineStage::Train))
                    .style(style::primary_button)
                    .into()
                },
            ]
            .align_x(Center)
            .max_width(560),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .padding([20, 24])
        .into()
    } else {
        let mut feed = column![banner_notice(app)].spacing(18).max_width(820).width(Fill);
        for turn in &app.playground_turns {
            feed = feed.push(turn_block(
                &turn.user,
                &turn.reply_primary,
                turn.reply_secondary.as_deref(),
            ));
        }
        if app.generating {
            feed = feed.push(
                text(format!("{}▍", app.streaming_primary))
                    .size(14.5)
                    .color(style::WHITE),
            );
        }
        scrollable(container(feed).width(Fill).center_x(Fill).padding([24, 28]))
            .width(Fill)
            .height(Fill)
            .style(style::quiet_scroll)
            .into()
    };

    let send_or_stop: Element<'_, Message> = if app.generating {
        button(container(icon(Glyph::Stop, 14, style::BLACK)).center_x(Fill).center_y(Fill))
            .width(34)
            .height(34)
            .padding(0)
            .on_press(Message::StopGeneration)
            .style(style::chat_send)
            .into()
    } else {
        button(container(icon(Glyph::Send, 14, style::BLACK)).center_x(Fill).center_y(Fill))
            .width(34)
            .height(34)
            .padding(0)
            .on_press_maybe(has_ckpt.then_some(Message::SendPlaygroundPrompt))
            .style(style::chat_send)
            .into()
    };

    let composer = container(
        column![
            container(
                column![
                    text_input(
                        "Send a prompt to your local model…  (Enter to send)",
                        &app.playground_input
                    )
                    .on_input(Message::EditPlaygroundPrompt)
                    .on_submit_maybe(
                        (has_ckpt && !app.generating).then_some(Message::SendPlaygroundPrompt)
                    )
                    .padding([10, 12])
                    .size(14)
                    .style(style::composer_input),
                    row![
                        button(text("−").size(11))
                            .padding([2, 7])
                            .on_press(Message::AdjustTemperature(-0.1))
                            .style(style::tiny_button),
                        text(format!("Temp {:.1}", app.cfg.sampling.temperature))
                            .size(11.5)
                            .color(style::DIM),
                        button(text("+").size(11))
                            .padding([2, 7])
                            .on_press(Message::AdjustTemperature(0.1))
                            .style(style::tiny_button),
                        space().width(Fill),
                        if let Some(tps) = app.last_gen_tps {
                            Element::from(text(format!("{tps:.1} tok/s")).size(11.5).color(style::DIM))
                        } else {
                            Element::from(space().width(0))
                        },
                        send_or_stop,
                    ]
                    .spacing(6)
                    .align_y(Center),
                ]
                .spacing(8),
            )
            .max_width(780)
            .width(Fill)
            .padding(12)
            .style(style::card),
            text(format!(
                "Local CPU inference · max {} tokens · seed {}",
                app.cfg.sampling.max_new_tokens, app.cfg.sampling.seed
            ))
            .size(11.5)
            .color(style::DIM),
        ]
        .spacing(8)
        .align_x(Center)
        .width(Fill),
    )
    .width(Fill)
    .padding([10, 24]);

    let page = column![topbar, hairline(), messages_area, composer]
        .width(Fill)
        .height(Fill);

    if app.open_picker == Some(OpenPicker::PlaygroundCkpt) {
        stack![page, ckpt_popover(app)].width(Fill).height(Fill).into()
    } else {
        page.into()
    }
}

fn turn_block<'a>(
    user_msg: &'a str,
    primary: &'a str,
    secondary: Option<&'a str>,
) -> Element<'a, Message> {
    let user_row = row![
        space().width(Fill),
        container(text(user_msg).size(14.5).color(style::WHITE))
            .padding([10, 14])
            .max_width(560)
            .style(style::card),
    ];

    let reply: Element<'a, Message> = if let Some(sec) = secondary {
        row![
            container(
                column![
                    text("best.safetensors").size(11).color(style::DIM),
                    text(primary).size(14.5).color(style::WHITE),
                ]
                .spacing(4)
            )
            .width(FillPortion(1))
            .padding(14)
            .style(style::card),
            container(
                column![
                    text("latest.safetensors").size(11).color(style::DIM),
                    text(sec).size(14.5).color(style::WHITE),
                ]
                .spacing(4)
            )
            .width(FillPortion(1))
            .padding(14)
            .style(style::card),
        ]
        .spacing(12)
        .into()
    } else {
        row![
            container(
                text("A")
                    .size(11)
                    .font(style::STRONG)
                    .color(style::BLACK)
            )
            .width(26)
            .height(26)
            .center_x(Fill)
            .center_y(Fill)
            .style(|_| container::Style::default()
                .background(style::ACCENT)
                .border(iced::Border {
                    radius: 13.0.into(),
                    ..iced::Border::default()
                })),
            text(primary).size(14.5).color(style::WHITE).width(Fill),
        ]
        .spacing(12)
        .into()
    };

    column![user_row, reply].spacing(14).into()
}

fn ckpt_popover(app: &App) -> Element<'_, Message> {
    let mut items = column![text("CHECKPOINT").size(10).color(style::DIM)].spacing(3);
    for ch in [CheckpointChoice::Best, CheckpointChoice::Latest] {
        let active = app.playground_ckpt == ch;
        items = items.push(
            button(text(ch.label()).size(13))
                .width(Fill)
                .padding([8, 10])
                .on_press(Message::SelectPlaygroundCheckpoint(ch))
                .style(move |t, s| style::provider_choice(active, t, s)),
        );
    }
    container(
        row![
            container(items).width(230).padding(12).style(style::chat_panel),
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
