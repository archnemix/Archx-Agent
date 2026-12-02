//! Purpose: Apple-minimalist `Playground` chat surface — zero redundant prose, single-line pill composer, and unboxed assistant replies.

use iced::widget::{button, column, container, row, scrollable, space, stack, text, text_input};
use iced::{Border, Center, Color, Element, Fill, FillPortion, Theme};

use archx_shared::style;

use crate::app::{App, CheckpointChoice, Message, OpenPicker, PipelineStage};
use crate::views::{Glyph, banner_notice, icon};

pub fn view(app: &App) -> Element<'_, Message> {
    let has_ckpt = app
        .active_run()
        .map(|r| r.has_best_ckpt || r.has_latest_ckpt)
        .unwrap_or(false);

    let topbar = container(
        row![
            button(
                row![
                    text(app.playground_ckpt.label())
                        .size(13)
                        .font(style::LABEL)
                        .color(style::WHITE),
                    text("▾").size(11).color(style::DIM),
                ]
                .spacing(7)
                .align_y(Center),
            )
            .padding([6, 12])
            .on_press(Message::TogglePicker(Some(OpenPicker::PlaygroundCkpt)))
            .style(style::topbar_pill),
            space().width(Fill),
            button(text(format!("Models \u{00b7} {}", app.runs.len())).size(11.5))
                .padding([5, 11])
                .on_press(Message::TogglePlaygroundModels)
                .style(move |t, s| style::mini_toggle(app.playground_models_open, t, s)),
            button(text("A/B").size(11.5))
                .padding([5, 11])
                .on_press(Message::ToggleAbCompare)
                .style(move |t, s| style::mini_toggle(app.cfg.sampling.ab_compare, t, s)),
            button(text("Clear").size(12.5).color(style::GREY))
                .padding([5, 10])
                .on_press(Message::ClearPlaygroundChat)
                .style(style::ghost_button),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .width(Fill)
    .padding([12, 22]);

    let messages_area: Element<'_, Message> =
        if app.playground_turns.is_empty() && !app.generating {
            container(
                column![
                    banner_notice(app),
                    space().height(90),
                    text(if has_ckpt {
                        "Ask anything"
                    } else {
                        "Train a model first"
                    })
                    .size(24)
                    .font(style::STRONG)
                    .color(style::WHITE),
                    space().height(16),
                    if has_ckpt {
                        Element::from(space().height(0))
                    } else {
                        button(
                            text("Train")
                                .size(13.5)
                                .font(style::STRONG)
                                .color(style::BLACK),
                        )
                        .padding([9, 22])
                        .on_press(Message::SelectStage(PipelineStage::Train))
                        .style(style::primary_button)
                        .into()
                    },
                ]
                .align_x(Center)
                .max_width(620),
            )
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .padding([16, 24])
            .into()
        } else {
            let mut feed = column![banner_notice(app)]
                .spacing(18)
                .max_width(960)
                .width(Fill);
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
            scrollable(container(feed).width(Fill).center_x(Fill).padding([20, 24]))
                .width(Fill)
                .height(Fill)
                .style(style::quiet_scroll)
                .into()
        };

    let send_or_stop: Element<'_, Message> = if app.generating {
        button(
            container(icon(Glyph::Stop, 13, style::BLACK))
                .center_x(32)
                .center_y(32),
        )
        .width(32)
        .height(32)
        .padding(0)
        .on_press(Message::StopGeneration)
        .style(style::chat_send)
        .into()
    } else {
        button(
            container(icon(Glyph::Send, 13, style::BLACK))
                .center_x(32)
                .center_y(32),
        )
        .width(32)
        .height(32)
        .padding(0)
        .on_press_maybe(has_ckpt.then_some(Message::SendPlaygroundPrompt))
        .style(style::chat_send)
        .into()
    };

    let composer = container(
        container(
            row![
                text_input("Message…", &app.playground_input)
                    .on_input(Message::EditPlaygroundPrompt)
                    .on_submit_maybe(
                        (has_ckpt && !app.generating).then_some(Message::SendPlaygroundPrompt),
                    )
                    .padding([8, 10])
                    .size(14)
                    .width(Fill)
                    .style(bare_input),
                button(text("−").size(12))
                    .padding([2, 7])
                    .on_press(Message::AdjustTemperature(-0.1))
                    .style(style::ghost_button),
                text(format!("{:.1}", app.cfg.sampling.temperature))
                    .size(12)
                    .color(style::DIM),
                button(text("+").size(12))
                    .padding([2, 7])
                    .on_press(Message::AdjustTemperature(0.1))
                    .style(style::ghost_button),
                send_or_stop,
            ]
            .spacing(4)
            .align_y(Center),
        )
        .max_width(960)
        .width(Fill)
        .padding([6, 8])
        .style(style::card),
    )
    .width(Fill)
    .center_x(Fill)
    .padding([12, 24]);

    let models_panel: Element<'_, Message> = if app.playground_models_open {
        models_list(app)
    } else {
        space().height(0).into()
    };
    let page = column![topbar, models_panel, messages_area, composer]
        .width(Fill)
        .height(Fill);

    if app.open_picker == Some(OpenPicker::PlaygroundCkpt) {
        stack![page, ckpt_popover(app)].width(Fill).height(Fill).into()
    } else {
        page.into()
    }
}

fn bare_input(_: &Theme, _: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        icon: style::GREY,
        placeholder: style::DIM,
        value: style::WHITE,
        selection: style::BORDER,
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
            .padding([9, 14])
            .max_width(640)
            .style(style::card),
    ];

    let reply: Element<'a, Message> = if let Some(sec) = secondary {
        row![
            container(
                column![
                    text("Best").size(11.5).color(style::DIM),
                    text(primary).size(14.5).color(style::WHITE),
                ]
                .spacing(4),
            )
            .width(FillPortion(1))
            .padding(14)
            .style(style::card),
            container(
                column![
                    text("Latest").size(11.5).color(style::DIM),
                    text(sec).size(14.5).color(style::WHITE),
                ]
                .spacing(4),
            )
            .width(FillPortion(1))
            .padding(14)
            .style(style::card),
        ]
        .spacing(12)
        .into()
    } else {
        text(primary).size(14.5).color(style::WHITE).into()
    };

    column![user_row, reply].spacing(12).into()
}

fn ckpt_popover(app: &App) -> Element<'_, Message> {
    let mut items = column![].spacing(2);
    for ch in [CheckpointChoice::Best, CheckpointChoice::Latest] {
        let active = app.playground_ckpt == ch;
        items = items.push(
            button(text(ch.label()).size(13))
                .width(Fill)
                .padding([7, 10])
                .on_press(Message::SelectPlaygroundCheckpoint(ch))
                .style(move |t, s| style::provider_choice(active, t, s)),
        );
    }
    container(
        row![
            container(items).width(210).padding(8).style(style::chat_panel),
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

/// The saved-models shelf: every trained run, with Use / open folder / delete.
fn models_list(app: &App) -> Element<'_, Message> {
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for run in &app.runs {
        let trained = run.has_best_ckpt || run.has_latest_ckpt;
        let steps = if run.completed_steps > 0 {
            format!("{} steps", run.completed_steps)
        } else {
            "not trained yet".to_owned()
        };
        let is_active = run.id == app.active_run_id;
        let name = if is_active {
            format!("{} \u{00b7} active", run.config.name)
        } else {
            run.config.name.clone()
        };
        let use_btn: Element<'_, Message> = if is_active {
            container(text("In use").size(11.5).color(style::DIM))
                .padding([5, 10])
                .into()
        } else {
            button(text("Use").size(11.5))
                .padding([5, 10])
                .on_press(Message::SelectRun(run.id))
                .style(style::ghost_button)
                .into()
        };
        let delete_btn: Element<'_, Message> = if is_active && app.training_busy {
            container(text("\u{2014}").size(11.5).color(style::DIM))
                .padding([5, 10])
                .into()
        } else {
            button(text("Delete").size(11.5).color(style::DIM))
                .padding([5, 10])
                .on_press(Message::DeleteRun(run.id))
                .style(style::ghost_button)
                .into()
        };
        rows.push(
            row![
                text(name).size(12.5).font(style::LABEL).color(style::WHITE),
                space().width(8),
                text(format!("{} \u{00b7} {}", steps, if trained { "checkpoint saved" } else { "no checkpoint" }))
                    .size(11)
                    .color(style::MUTED_2),
                space().width(Fill),
                button(text("Folder").size(11.5))
                    .padding([5, 10])
                    .on_press(Message::OpenRunFolder(run.id))
                    .style(style::ghost_button),
                space().width(6),
                use_btn,
                space().width(6),
                delete_btn,
            ]
            .spacing(8)
            .align_y(Center)
            .into(),
        );
    }
    container(
        column![
            text("Your models").size(12.5).font(style::LABEL).color(style::GREY),
            space().height(8),
            {
                let mut inner = column![].spacing(8);
                for r in rows {
                    inner = inner.push(r);
                }
                inner
            },
            text("Each model keeps its own checkpoints, tokenizer and saved config in a folder named after it.")
                .size(10.5)
                .color(style::DIM),
        ]
        .spacing(8)
        .padding([12, 16]),
    )
    .width(Fill)
    .max_width(960)
    .center_x(Fill)
    .style(style::card)
    .into()
}

