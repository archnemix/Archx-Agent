//! Purpose: Apple HIG / `FormStyle.grouped`-inspired monochrome primitives, sidebar chrome, and surface router for `archx-training`.

use iced::widget::{button, column, container, row, scrollable, space, svg, text};
use iced::{Border, Center, Color, Element, Fill, Theme};

use archx_shared::style;

use crate::app::{App, DocsTopic, Message, OpenPicker, PipelineStage, Surface};

const ICON_MONITOR: &[u8] = include_bytes!("../../../../shared/assets/icons/monitor.svg");
const ICON_CHAT: &[u8] = include_bytes!("../../../../shared/assets/icons/message-square.svg");
const ICON_SLIDERS: &[u8] = include_bytes!("../../../../shared/assets/icons/settings-2.svg");
const ICON_HOME: &[u8] = include_bytes!("../../../../shared/assets/icons/house.svg");
const ICON_PLUS: &[u8] = include_bytes!("../../../../shared/assets/icons/plus.svg");
const ICON_SEND: &[u8] = include_bytes!("../../../../shared/assets/icons/send.svg");
const ICON_STOP: &[u8] = include_bytes!("../../../../shared/assets/icons/stop.svg");
const ICON_ACTIVITY: &[u8] = include_bytes!("../../../../shared/assets/icons/info.svg");
const ICON_DOCS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z"/><path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z"/></svg>"#;
const ICON_DATABASE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/></svg>"#;
const ICON_HASH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" x2="20" y1="9" y2="9"/><line x1="4" x2="20" y1="15" y2="15"/><line x1="10" x2="8" y1="3" y2="21"/><line x1="16" x2="14" y1="3" y2="21"/></svg>"#;
const ICON_BOX: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/></svg>"#;
const ICON_CPU: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="9" y="9" width="6" height="6"/><path d="M15 2v2"/><path d="M15 20v2"/><path d="M2 15h2"/><path d="M2 9h2"/><path d="M20 15h2"/><path d="M20 9h2"/><path d="M9 2v2"/><path d="M9 20v2"/></svg>"#;
const ICON_PLAY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 3 20 12 6 21 6 3"/></svg>"#;
const ICON_HELP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/></svg>"#;

#[derive(Clone, Copy)]
pub enum Glyph {
    Monitor,
    Chat,
    Sliders,
    Home,
    Plus,
    Send,
    Stop,
    Activity,
    Docs,
    Database,
    Hash,
    Box,
    Cpu,
    Play,
    Help,
}

pub fn icon(glyph: Glyph, size: u32, color: Color) -> Element<'static, Message> {
    let bytes = match glyph {
        Glyph::Monitor => ICON_MONITOR,
        Glyph::Chat => ICON_CHAT,
        Glyph::Sliders => ICON_SLIDERS,
        Glyph::Home => ICON_HOME,
        Glyph::Plus => ICON_PLUS,
        Glyph::Send => ICON_SEND,
        Glyph::Stop => ICON_STOP,
        Glyph::Activity => ICON_ACTIVITY,
        Glyph::Docs => ICON_DOCS,
        Glyph::Database => ICON_DATABASE,
        Glyph::Hash => ICON_HASH,
        Glyph::Box => ICON_BOX,
        Glyph::Cpu => ICON_CPU,
        Glyph::Play => ICON_PLAY,
        Glyph::Help => ICON_HELP,
    };
    svg(svg::Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

fn brand_mark_svg() -> svg::Handle {
    let raw = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none">
<path d="M5 18.5L12 5.5L19 18.5" stroke="#f4f4f4" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
<path d="M8 14H16" stroke="#8e8e8e" stroke-width="1.8" stroke-linecap="round"/>
</svg>"##;
    svg::Handle::from_memory(raw.as_bytes().to_vec())
}

/// Small-caps group header inside the left rail.
fn rail_group_label(label: &str) -> Element<'static, Message> {
    container(text(label.to_string()).size(9.5).color(style::MUTED_2))
        .padding([0, 10])
        .into()
}

/// Group title with a small `?` that opens the matching Docs chapter.
/// The small `?` button used beside individual settings — opens Docs on
/// the topic that explains the setting.
pub fn help_button(topic: DocsTopic) -> Element<'static, Message> {
    button(
        container(icon(Glyph::Help, 11, style::DIM))
            .center_x(16)
            .center_y(16),
    )
    .width(16)
    .height(16)
    .padding(0)
    .on_press(Message::OpenDocsTopic(topic))
    .style(style::ghost_button)
    .into()
}

pub fn group_title_help(title: &'static str, topic: DocsTopic) -> Element<'static, Message> {
    row![
        group_title(title),
        button(
            container(icon(Glyph::Help, 13, style::DIM))
                .center_x(22)
                .center_y(22),
        )
        .width(22)
        .height(22)
        .padding(0)
        .on_press(Message::OpenDocsTopic(topic))
        .style(style::ghost_button),
    ]
    .align_y(Center)
    .spacing(8)
    .into()
}

/// Full-bleed `1px` divider.
pub fn hairline() -> Element<'static, Message> {
    container(space().height(1))
        .width(Fill)
        .style(style::rail_divider)
        .into()
}

/// Inset `1px` divider inside an Apple `FormStyle.grouped` card (`16px` horizontal inset).
pub fn row_divider() -> Element<'static, Message> {
    container(
        container(space().height(1))
            .width(Fill)
            .style(style::rail_divider),
    )
    .width(Fill)
    .padding([0, 16])
    .into()
}

/// Quiet sentence-case group header placed directly above a `grouped_card`.
pub fn group_title(title: &'static str) -> Element<'static, Message> {
    container(
        text(title)
            .size(12.5)
            .font(style::LABEL)
            .color(style::GREY),
    )
    .padding([0, 6])
    .into()
}

/// Optional short caption placed directly below a `grouped_card` (`Form` section footer).
pub fn group_footer(note: impl Into<String>) -> Element<'static, Message> {
    container(text(note.into()).size(11.5).color(style::DIM))
        .padding([0, 6])
        .into()
}

/// Apple `FormStyle.grouped` container: zero outer padding so clickable rows span edge-to-edge,
/// separated cleanly by `row_divider()`.
pub fn grouped_card<'a>(rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut col = column![].width(Fill);
    let len = rows.len();
    for (idx, item) in rows.into_iter().enumerate() {
        col = col.push(item);
        if idx + 1 < len {
            col = col.push(row_divider());
        }
    }
    container(col)
        .width(Fill)
        .padding([3, 0])
        .style(style::card)
        .into()
}

/// Standard padded surface card for charts or previews.
pub fn surface_card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Fill)
        .padding(18)
        .style(style::card)
        .into()
}

/// Centered macOS-style segmented tab bar (`[ Data | Vocab | Model | ... ]`).
pub fn segmented_bar<'a>(items: Vec<(&'static str, bool, Message)>) -> Element<'a, Message> {
    let mut bar = row![].spacing(2).align_y(Center);
    for (label, active, msg) in items {
        bar = bar.push(
            button(
                text(label)
                    .size(12.5)
                    .font(if active { style::STRONG } else { style::LABEL }),
            )
            .padding([6, 14])
            .on_press(msg)
            .style(move |_, status| segment_pill(active, status)),
        );
    }
    container(bar)
        .padding(3)
        .style(|_| {
            container::Style::default()
                .background(style::PANEL)
                .border(Border {
                    color: style::BORDER,
                    width: 1.0,
                    radius: 11.0.into(),
                })
        })
        .into()
}

fn segment_pill(active: bool, status: button::Status) -> button::Style {
    if active {
        button::Style {
            background: Some(style::ACCENT.into()),
            text_color: style::BLACK,
            border: Border {
                radius: 8.5.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    } else {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if hovered {
                    style::PANEL_2
                } else {
                    Color::TRANSPARENT
                }
                .into(),
            ),
            text_color: if hovered { style::WHITE } else { style::GREY },
            border: Border {
                radius: 8.5.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    }
}

fn flat_row_button(_: &Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(
            if hovered {
                style::PANEL_2
            } else {
                Color::TRANSPARENT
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

/// Full-width clickable `NavigationLink` row (`Label` left, muted `Value ›` right).
pub fn nav_row(
    label: &'static str,
    value: impl Into<String>,
    on_press: Message,
) -> Element<'static, Message> {
    button(
        row![
            text(label)
                .size(13.5)
                .color(style::WHITE)
                .width(Fill),
            text(value.into()).size(13.5).color(style::GREY),
            text("›").size(15).color(style::DIM),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .width(Fill)
    .padding([11, 16])
    .on_press(on_press)
    .style(flat_row_button)
    .into()
}

/// Read-only key/value row (`Label` left in grey, `Value` right in white).
pub fn stat_row(label: impl Into<String>, value: impl Into<String>) -> Element<'static, Message> {
    let label = label.into();
    container(
        row![
            text(label).size(13.5).color(style::GREY).width(Fill),
            text(value.into())
                .size(13.5)
                .font(style::LABEL)
                .color(style::WHITE),
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([11, 16])
    .into()
}

/// Single-line Apple toggle row (`Label` left, `40×22` oval switch right).
pub fn toggle_row(
    label: &'static str,
    on: bool,
    on_toggle: Message,
) -> Element<'static, Message> {
    let knob = container(space().width(16).height(16)).style(move |t| style::switch_knob(on, t));
    let track_inner: Element<'static, Message> = if on {
        row![space().width(Fill), knob].align_y(Center).into()
    } else {
        row![knob, space().width(Fill)].align_y(Center).into()
    };
    let switch = button(track_inner)
        .width(40)
        .height(22)
        .padding([3, 3])
        .on_press(on_toggle)
        .style(move |t, s| style::switch_track(on, t, s));

    container(
        row![
            text(label).size(13.5).color(style::WHITE).width(Fill),
            switch,
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([10, 16])
    .into()
}

/// `toggle_row` with a `?` button opening Docs on `topic`.
pub fn toggle_row_help(
    label: &'static str,
    on: bool,
    on_toggle: Message,
    topic: DocsTopic,
) -> Element<'static, Message> {
    let knob = container(space().width(16).height(16)).style(move |t| style::switch_knob(on, t));
    let track_inner: Element<'static, Message> = if on {
        row![space().width(Fill), knob].align_y(Center).into()
    } else {
        row![knob, space().width(Fill)].align_y(Center).into()
    };
    let switch = button(track_inner)
        .width(40)
        .height(22)
        .padding([3, 3])
        .on_press(on_toggle)
        .style(move |t, s| style::switch_track(on, t, s));

    container(
        row![
            row![
                text(label).size(13.5).color(style::WHITE).width(Fill),
                help_button(topic),
            ]
            .spacing(6),
            switch,
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([10, 16])
    .into()
}

/// Single-line Apple stepper row (`Label` left, `−  Value  +` right).
pub fn stepper_row(
    label: &'static str,
    value: impl Into<String>,
    dec: Message,
    inc: Message,
) -> Element<'static, Message> {
    container(
        row![
            text(label).size(13.5).color(style::WHITE).width(Fill),
            row![
                button(text("−").size(13))
                    .padding([3, 10])
                    .on_press(dec)
                    .style(style::tiny_button),
                container(
                    text(value.into())
                        .size(13.5)
                        .font(style::LABEL)
                        .color(style::WHITE),
                )
                .width(74)
                .center_x(74),
                button(text("+").size(13))
                    .padding([3, 10])
                    .on_press(inc)
                    .style(style::tiny_button),
            ]
            .spacing(6)
            .align_y(Center),
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([9, 16])
    .into()
}

/// `stepper_row` with a `?` button opening Docs on `topic`.
pub fn stepper_row_help(
    label: &'static str,
    value: impl Into<String>,
    dec: Message,
    inc: Message,
    topic: DocsTopic,
) -> Element<'static, Message> {
    container(
        row![
            row![
                text(label).size(13.5).color(style::WHITE),
                help_button(topic),
            ]
            .spacing(6)
            .width(Fill),
            row![
                button(text("−").size(13))
                    .padding([3, 10])
                    .on_press(dec)
                    .style(style::tiny_button),
                container(
                    text(value.into())
                        .size(13.5)
                        .font(style::LABEL)
                        .color(style::WHITE),
                )
                .width(74)
                .center_x(74),
                button(text("+").size(13))
                    .padding([3, 10])
                    .on_press(inc)
                    .style(style::tiny_button),
            ]
            .spacing(6)
            .align_y(Center),
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([9, 16])
    .into()
}

/// Single-line Apple menu picker row (`Label` left, right-aligned `Selected ▾` button; expands inline list when open).
pub fn picker_row<'a>(
    label: &'static str,
    picker_id: OpenPicker,
    current_open: Option<OpenPicker>,
    selected_label: impl Into<String>,
    options: Vec<(String, String, bool, Message)>,
) -> Element<'a, Message> {
    let is_open = current_open == Some(picker_id);
    let next_state = if is_open { None } else { Some(picker_id) };

    let trigger_row = container(
        row![
            text(label).size(13.5).color(style::WHITE).width(Fill),
            button(
                row![
                    text(selected_label.into())
                        .size(13)
                        .color(style::GREY),
                    text(if is_open { "▴" } else { "▾" })
                        .size(11)
                        .color(style::DIM),
                ]
                .spacing(6)
                .align_y(Center),
            )
            .padding([5, 10])
            .on_press(Message::TogglePicker(next_state))
            .style(style::ghost_button),
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([7, 12]);

    if !is_open {
        return trigger_row.into();
    }

    let mut menu = column![].spacing(2).width(Fill);
    for (opt_title, opt_meta, active, on_select) in options {
        let right: Element<'_, Message> = if opt_meta.is_empty() {
            text(if active { "✓" } else { "" })
                .size(12)
                .color(style::WHITE)
                .into()
        } else {
            text(opt_meta).size(11.5).color(style::DIM).into()
        };
        menu = menu.push(
            button(
                row![
                    text(opt_title).size(13).width(Fill),
                    right,
                ]
                .spacing(8)
                .align_y(Center),
            )
            .width(Fill)
            .padding([7, 12])
            .on_press(on_select)
            .style(move |t, s| style::provider_choice(active, t, s)),
        );
    }

    column![
        trigger_row,
        container(menu)
            .width(Fill)
            .padding([4, 10])
            .style(|_| container::Style::default().background(style::BLACK)),
    ]
    .width(Fill)
    .into()
}

/// Picker row supporting both enabled (`Some(Message)`) and upcoming/disabled (`None`) options.
pub fn picker_row_gated<'a>(
    label: &'static str,
    picker_id: OpenPicker,
    current_open: Option<OpenPicker>,
    selected_label: impl Into<String>,
    options: Vec<(String, String, bool, Option<Message>)>,
) -> Element<'a, Message> {
    let is_open = current_open == Some(picker_id);
    let next_state = if is_open { None } else { Some(picker_id) };

    let trigger_row = container(
        row![
            text(label).size(13.5).color(style::WHITE).width(Fill),
            button(
                row![
                    text(selected_label.into()).size(13).color(style::GREY),
                    text(if is_open { "▴" } else { "▾" })
                        .size(11)
                        .color(style::DIM),
                ]
                .spacing(6)
                .align_y(Center),
            )
            .padding([5, 10])
            .on_press(Message::TogglePicker(next_state))
            .style(style::ghost_button),
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([7, 12]);

    if !is_open {
        return trigger_row.into();
    }

    let mut menu = column![].spacing(2).width(Fill);
    for (opt_title, opt_meta, active, maybe_msg) in options {
        let enabled = maybe_msg.is_some();
        let title_col = if enabled { style::WHITE } else { style::DIM };
        let right_str = if active {
            "✓".to_owned()
        } else {
            opt_meta
        };
        let right_col = if active { style::WHITE } else { style::DIM };
        menu = menu.push(
            button(
                row![
                    text(opt_title).size(13).color(title_col).width(Fill),
                    text(right_str).size(11.5).color(right_col),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .width(Fill)
            .padding([7, 12])
            .on_press_maybe(maybe_msg)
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

    column![
        trigger_row,
        container(menu)
            .width(Fill)
            .padding([4, 10])
            .style(|_| container::Style::default().background(style::BLACK)),
    ]
    .width(Fill)
    .into()
}

/// Compact inline segmented pill row inside a form card (`Label` left, 2–4 small pills right).
pub fn pill_choice_row(
    label: &'static str,
    choices: Vec<(&'static str, bool, Message)>,
) -> Element<'static, Message> {
    let mut pills = row![].spacing(5).align_y(Center);
    for (lbl, active, msg) in choices {
        pills = pills.push(
            button(text(lbl).size(11.5))
                .padding([4, 10])
                .on_press(msg)
                .style(move |t, s| style::mini_toggle(active, t, s)),
        );
    }
    container(
        row![
            text(label).size(13.5).color(style::WHITE).width(Fill),
            pills,
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([9, 16])
    .into()
}

/// `pill_choice_row` with a `?` button opening Docs on `topic`.
pub fn pill_choice_row_help(
    label: &'static str,
    choices: Vec<(&'static str, bool, Message)>,
    topic: DocsTopic,
) -> Element<'static, Message> {
    let mut pills = row![].spacing(5).align_y(Center);
    for (lbl, active, msg) in choices {
        pills = pills.push(
            button(text(lbl).size(11.5))
                .padding([4, 10])
                .on_press(msg)
                .style(move |t, s| style::mini_toggle(active, t, s)),
        );
    }
    container(
        row![
            row![
                text(label).size(13.5).color(style::WHITE),
                help_button(topic),
            ]
            .spacing(6)
            .width(Fill),
            pills,
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([9, 16])
    .into()
}

/// Same as `pill_choice_row` but with dynamic (`String`) labels/values.
pub fn pill_choice_row_dyn(
    label: impl Into<String>,
    choices: Vec<(String, bool, Message)>,
) -> Element<'static, Message> {
    let mut pills = row![].spacing(5).align_y(Center);
    for (lbl, active, msg) in choices {
        pills = pills.push(
            button(text(lbl).size(11.5))
                .padding([4, 10])
                .on_press(msg)
                .style(move |t, s| style::mini_toggle(active, t, s)),
        );
    }
    container(
        row![
            text(label.into()).size(13.5).color(style::WHITE).width(Fill),
            pills,
        ]
        .spacing(12)
        .align_y(Center),
    )
    .width(Fill)
    .padding([9, 16])
    .into()
}

/// Quiet progressive-disclosure row (`Advanced` with rotating chevron).
pub fn disclosure_row(label: &'static str, open: bool, msg: Message) -> Element<'static, Message> {
    button(
        row![
            text(label)
                .size(13)
                .font(style::LABEL)
                .color(style::GREY),
            text(if open { "⌄" } else { "›" })
                .size(13)
                .color(style::DIM),
        ]
        .spacing(6)
        .align_y(Center),
    )
    .padding([6, 8])
    .on_press(msg)
    .style(style::ghost_button)
    .into()
}

/// Horizontal 4-metric Apple hardware/spec strip (crisp numbers speak without prose).
pub fn metric_strip(items: [(&'static str, String); 4]) -> Element<'static, Message> {
    let mut r = row![].width(Fill).align_y(Center);
    for (idx, (lbl, val)) in items.into_iter().enumerate() {
        r = r.push(
            container(
                column![
                    text(val)
                        .size(18)
                        .font(style::STRONG)
                        .color(style::WHITE),
                    text(lbl).size(11.5).color(style::DIM),
                ]
                .spacing(2),
            )
            .width(Fill)
            .padding([12, 16]),
        );
        if idx + 1 < 4 {
            r = r.push(
                container(space().width(1).height(30))
                    .style(style::rail_divider),
            );
        }
    }
    container(r).width(Fill).style(style::card).into()
}

/// Quiet dismissible status toast.
pub fn banner_notice(app: &App) -> Element<'_, Message> {
    let Some((is_err, msg)) = &app.banner else {
        return space().height(0).into();
    };
    let text_col = if *is_err { style::WHITE } else { style::TEXT_2 };
    container(
        row![
            text(msg.clone()).size(12.5).color(text_col).width(Fill),
            button(text("×").size(14).color(style::GREY))
                .padding([2, 8])
                .on_press(Message::DismissBanner)
                .style(style::ghost_button),
        ]
        .spacing(10)
        .align_y(Center),
    )
    .width(Fill)
    .padding([9, 14])
    .style(style::card)
    .into()
}

/// Minimal `208px` Apple-style sidebar: zero competing white primary buttons, single-word navigation, quiet run list.
pub fn left_rail(app: &App) -> Element<'_, Message> {
    let on_stage = |st: PipelineStage| {
        app.surface == Surface::Pipeline && app.stage == st
    };
    let on_sources = on_stage(PipelineStage::Data);
    let on_tokens = on_stage(PipelineStage::Tokenizer);
    let on_model = on_stage(PipelineStage::Architecture) || app.surface == Surface::Settings;
    let on_hardware = on_stage(PipelineStage::Hardware);
    let on_repro = on_stage(PipelineStage::Repro);
    let on_train = on_stage(PipelineStage::Train);
    let on_playground = app.surface == Surface::Playground;
    let on_monitor = matches!(app.surface, Surface::NeuralLive | Surface::Journal);
    let on_docs = app.surface == Surface::Docs;

    let nav_item = |glyph: Glyph,
                    label: &'static str,
                    active: bool,
                    msg: Message|
     -> Element<'static, Message> {
        let icon_col = if active { style::WHITE } else { style::GREY };
        button(
            row![
                icon(glyph, 15, icon_col),
                text(label).size(13.5).font(style::LABEL),
            ]
            .spacing(10)
            .align_y(Center),
        )
        .width(Fill)
        .padding([8, 10])
        .on_press(msg)
        .style(move |t, s| style::side_nav(active, t, s))
        .into()
    };

    let mut runs_list = column![].spacing(2);
    for run in &app.runs {
        let selected = run.id == app.active_run_id;
        let ready = run.has_best_ckpt || run.completed_steps > 0 || run.resumable_step.is_some();
        let right_badge: Element<'_, Message> = if let Some(s) = run.resumable_step {
            text(format!("{s}/{}", run.config.hyper.total_steps))
                .size(10.5)
                .color(style::DIM)
                .into()
        } else {
            space().width(0).into()
        };
        let item = button(
            row![
                container(space().width(6).height(6)).style(move |t| style::status_dot(ready, t)),
                text(run.config.name.clone()).size(12.5).width(Fill),
                right_badge,
            ]
            .spacing(8)
            .align_y(Center),
        )
        .width(Fill)
        .padding([7, 10])
        .on_press(Message::SelectRun(run.id))
        .style(move |t, s| style::list_row(selected, t, s));

        if app.runs.len() > 1 && selected {
            runs_list = runs_list.push(
                row![
                    item.width(Fill),
                    button(text("×").size(12).color(style::DIM))
                        .padding([4, 7])
                        .on_press(Message::DeleteRun(run.id))
                        .style(style::ghost_button),
                ]
                .spacing(2)
                .align_y(Center),
            );
        } else {
            runs_list = runs_list.push(item);
        }
    }

    container(
        column![
            row![
                svg(brand_mark_svg()).width(18).height(18),
                text("Training")
                    .size(14.5)
                    .font(style::STRONG)
                    .color(style::WHITE)
                    .width(Fill),
                button(
                    container(icon(Glyph::Plus, 14, style::GREY))
                        .center_x(26)
                        .center_y(26),
                )
                .width(26)
                .height(26)
                .padding(0)
                .on_press(Message::NewRun)
                .style(style::ghost_button),
            ]
            .spacing(8)
            .align_y(Center)
            .padding([4, 4]),
            space().height(12),
            column![
                rail_group_label("1 \u{00b7} Prepare data"),
                nav_item(
                    Glyph::Database,
                    "Sources",
                    on_sources,
                    Message::SelectStage(PipelineStage::Data)
                ),
                nav_item(
                    Glyph::Hash,
                    "Tokenize",
                    on_tokens,
                    Message::SelectStage(PipelineStage::Tokenizer)
                ),
                space().height(8),
                rail_group_label("2 \u{00b7} Train model"),
                nav_item(
                    Glyph::Box,
                    "Model",
                    on_model,
                    Message::SelectStage(PipelineStage::Architecture)
                ),
                nav_item(
                    Glyph::Cpu,
                    "Hardware",
                    on_hardware,
                    Message::SelectStage(PipelineStage::Hardware)
                ),
                nav_item(
                    Glyph::Sliders,
                    "Repro",
                    on_repro,
                    Message::SelectStage(PipelineStage::Repro)
                ),
                nav_item(
                    Glyph::Play,
                    "Train",
                    on_train,
                    Message::SelectStage(PipelineStage::Train)
                ),
                space().height(8),
                nav_item(
                    Glyph::Chat,
                    "Playground",
                    on_playground,
                    Message::OpenSurface(Surface::Playground)
                ),
                nav_item(
                    Glyph::Activity,
                    "Monitor",
                    on_monitor,
                    Message::OpenSurface(Surface::NeuralLive)
                ),
                nav_item(
                    Glyph::Docs,
                    "Docs",
                    on_docs,
                    Message::OpenSurface(Surface::Docs)
                ),
            ]
            .spacing(2),
            space().height(18),
            container(text("Runs").size(11.5).color(style::DIM)).padding([0, 10]),
            space().height(4),
            scrollable(runs_list).height(Fill).style(style::quiet_scroll),
            hairline(),
            space().height(6),
            nav_item(Glyph::Home, "Launcher", false, Message::BackToLauncher),
        ]
        .padding([14, 12])
        .height(Fill),
    )
    .width(208)
    .height(Fill)
    .style(style::rail)
    .into()
}

/// Root workspace router (`208px` quiet sidebar + `1px` hairline + `#000000` canvas).
pub fn root_view(app: &App) -> Element<'_, Message> {
    let content: Element<'_, Message> = match app.surface {
        Surface::Pipeline if !app.lab_open => crate::ui::screen_lab_home::view(app),
        Surface::Pipeline if app.stage == PipelineStage::Train => crate::ui::screen_train::view(app),
        Surface::Pipeline | Surface::Settings => crate::ui::screen_setup::view(app),
        Surface::Playground => crate::ui::screen_playground::view(app),
        Surface::NeuralLive | Surface::Journal => crate::ui::screen_monitor::view(app),
        Surface::Docs => crate::ui::screen_docs::view(app),
    };

    // The Training Studio surfaces carry the pipeline ribbon + lab context above the content.
    let content: Element<'_, Message> = if app.surface == Surface::Pipeline {
        let (_, running) = app.derive_pipeline_state();
        let run_label = app
            .runs
            .iter()
            .find(|r| r.id == app.active_run_id)
            .map(|r| r.slug.clone())
            .unwrap_or_default();
        let fmt_count = crate::config::format_count;
        let best_loss = app
            .history
            .iter()
            .map(|p| p.train_loss)
            .fold(f32::INFINITY, f32::min);
        let facts = crate::ui::pipeline_canvas::RibbonFacts {
            source: app
                .dataset
                .as_ref()
                .map(|d| format!("{} docs", fmt_count(d.train_docs.len()))),
            split: app.dataset.as_ref().map(|_| {
                format!(
                    "{}/{} train / val",
                    app.cfg.dataset.train_pct, app.cfg.dataset.val_pct
                )
            }),
            tokens: app.tokenizer.as_ref().map(|tk| {
                let toks = app
                    .estimated_corpus_tokens()
                    .map(fmt_count)
                    .unwrap_or_default();
                format!("{} tokens \u{00b7} vocab {}", toks, fmt_count(tk.vocab_size()))
            }),
            model: format!(
                "{} params",
                fmt_count(app.cfg.predict_sizes().total_params)
            ),
            hardware: if app.live_hardware.has_real_gpu()
                && app.cfg.hardware_exec.target == crate::config::ComputeTarget::Gpu
            {
                app.live_hardware
                    .hardware_gpus()
                    .first()
                    .map(|g| g.name.clone())
                    .unwrap_or_else(|| "GPU".to_owned())
            } else {
                format!("CPU \u{00b7} {} threads", app.cfg.hyper.compute_threads)
            },
            run: app.history.last().map(|p| {
                if running.is_some() {
                    format!("step {} / {}", p.step, app.cfg.hyper.total_steps)
                } else {
                    format!("{} steps \u{00b7} best {:.2}", p.step, best_loss)
                }
            }),
            data_done: app.dataset.is_some(),
            tokens_done: app.tokenizer.is_some(),
            run_done: !app.history.is_empty() && !app.training_busy,
            run_running: running.is_some(),
            trained: !app.history.is_empty(),
        };
        let active = match app.surface {
            Surface::Playground => 6,
            Surface::NeuralLive => 5,
            _ => match app.stage {
                PipelineStage::Data => 0,
                PipelineStage::Tokenizer => 2,
                PipelineStage::Architecture | PipelineStage::Repro => 3,
                PipelineStage::Hardware => 4,
                PipelineStage::Train => 5,
            },
        };
        let ribbon = crate::ui::pipeline_canvas::ribbon(&facts, active, run_label);
        column![
            container(ribbon)
                .width(Fill)
                .padding([0, 0]),
            hairline(),
            content,
        ]
        .width(Fill)
        .height(Fill)
        .into()
    } else {
        content
    };

    row![
        left_rail(app),
        container(space().width(1))
            .height(Fill)
            .style(style::rail_divider),
        container(content)
            .width(Fill)
            .height(Fill)
            .style(style::canvas),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::DocsTopic;
    use crate::config::{Routing, UiComplexity};

    #[test]
    fn all_surfaces_and_pipeline_stages_render_without_panicking() {
        let mut app = App::new(None);
        app.prepare_snapshot("pipeline");

        for complexity in UiComplexity::ALL {
            app.ui_complexity = complexity;
            app.advanced_open = complexity == UiComplexity::Expert;
            for routing in [Routing::Dense, Routing::MoE] {
                app.cfg.model.routing = routing;
                for stage in PipelineStage::ALL {
                    app.surface = Surface::Pipeline;
                    app.stage = stage;
                    let _ = root_view(&app);
                }
                for surface in [
                    Surface::Playground,
                    Surface::NeuralLive,
                    Surface::Journal,
                    Surface::Settings,
                    Surface::Docs,
                ] {
                    app.surface = surface;
                    let _ = root_view(&app);
                }
                for topic in DocsTopic::ALL {
                    app.surface = Surface::Docs;
                    app.docs_topic = topic;
                    let _ = root_view(&app);
                }
            }
        }
    }
}
