//! Purpose: Shared `Archx Agent`-aligned chrome, left navigation rail, native switches, closed dropdown pickers, and root surface router for `Archx Training`.

use std::sync::LazyLock;

use iced::widget::{button, column, container, image, row, scrollable, space, svg, text};
use iced::{Center, Color, ContentFit, Element, Fill};

use archx_shared::style;

use crate::app::{App, Message, OpenPicker, PipelineStage, Surface};

static BRAND_MARK: LazyLock<image::Handle> = LazyLock::new(|| {
    image::Handle::from_bytes(
        include_bytes!("../../../shared/assets/brand/archnemix-sidebar.png").to_vec(),
    )
});

#[derive(Clone, Copy)]
pub enum Glyph {
    Monitor,
    Message,
    Settings,
    House,
    Plus,
    Send,
    Stop,
    Lock,
    Chevron,
    Info,
}

pub fn icon(glyph: Glyph, size: u32, color: Color) -> svg::Svg<'static> {
    let bytes: &'static [u8] = match glyph {
        Glyph::Monitor => include_bytes!("../../../shared/assets/icons/monitor.svg"),
        Glyph::Message => include_bytes!("../../../shared/assets/icons/message-square.svg"),
        Glyph::Settings => include_bytes!("../../../shared/assets/icons/settings-2.svg"),
        Glyph::House => include_bytes!("../../../shared/assets/icons/house.svg"),
        Glyph::Plus => include_bytes!("../../../shared/assets/icons/plus.svg"),
        Glyph::Send => include_bytes!("../../../shared/assets/icons/send.svg"),
        Glyph::Stop => include_bytes!("../../../shared/assets/icons/stop.svg"),
        Glyph::Lock => include_bytes!("../../../shared/assets/icons/lock.svg"),
        Glyph::Chevron => include_bytes!("../../../shared/assets/icons/chevron-down.svg"),
        Glyph::Info => include_bytes!("../../../shared/assets/icons/info.svg"),
    };
    svg(svg::Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
}

pub fn hairline() -> Element<'static, Message> {
    container(space().height(1))
        .width(Fill)
        .style(style::rail_divider)
        .into()
}

pub fn card_panel<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Fill)
        .padding(20)
        .style(style::card)
        .into()
}

pub fn card_eyebrow(label: &'static str) -> Element<'static, Message> {
    text(label)
        .size(11.5)
        .font(style::STRONG)
        .color(style::WHITE)
        .into()
}

/// Native 36×20 switch control matching `Archx Agent` (`style::switch_track` + `style::switch_knob`).
pub fn switch_row<'a>(
    label: &'static str,
    hint: &'static str,
    on: bool,
    msg: Message,
) -> Element<'a, Message> {
    let knob = container(space().width(14).height(14)).style(move |t| style::switch_knob(on, t));
    let track_inner: Element<'static, Message> = if on {
        row![space().width(Fill), knob]
            .align_y(Center)
            .width(Fill)
            .into()
    } else {
        row![knob, space().width(Fill)]
            .align_y(Center)
            .width(Fill)
            .into()
    };
    let toggle = button(track_inner)
        .width(36)
        .height(20)
        .padding([3, 3])
        .on_press(msg)
        .style(move |t, s| style::switch_track(on, t, s));

    row![
        column![
            text(label).size(13.5).font(style::LABEL).color(style::WHITE),
            text(hint).size(12).color(style::GREY),
        ]
        .spacing(2)
        .width(Fill),
        toggle,
    ]
    .spacing(16)
    .align_y(Center)
    .into()
}

/// Clean borderless inline stepper row — zero nested boxes inside cards.
pub fn inline_stepper<'a>(
    label: &'static str,
    hint: &'static str,
    value: String,
    minus: Message,
    plus: Message,
) -> Element<'a, Message> {
    row![
        column![
            text(label).size(13.5).font(style::LABEL).color(style::WHITE),
            text(hint).size(12).color(style::GREY),
        ]
        .spacing(2)
        .width(Fill),
        row![
            button(text("−").size(13))
                .padding([4, 10])
                .on_press(minus)
                .style(style::tiny_button),
            container(text(value).size(13).font(style::LABEL).color(style::WHITE))
                .width(86)
                .center_x(Fill),
            button(text("+").size(13))
                .padding([4, 10])
                .on_press(plus)
                .style(style::tiny_button),
        ]
        .spacing(6)
        .align_y(Center),
    ]
    .spacing(16)
    .align_y(Center)
    .into()
}

/// Closed dropdown selector matching `Archx Agent`'s `provider_picker` (1 row instead of 10 pills).
pub fn dropdown_picker<'a>(
    picker_id: OpenPicker,
    open_state: Option<OpenPicker>,
    current_label: String,
    options: Vec<(String, String, bool, Message)>,
) -> Element<'a, Message> {
    let is_open = open_state == Some(picker_id);
    let next_toggle = if is_open { None } else { Some(picker_id) };
    let header = button(
        row![
            text(current_label)
                .size(13)
                .font(style::LABEL)
                .color(style::WHITE)
                .width(Fill),
            text(if is_open { "▴" } else { "▾" })
                .size(11)
                .color(style::GREY),
        ]
        .align_y(Center),
    )
    .width(Fill)
    .padding([10, 12])
    .on_press(Message::TogglePicker(next_toggle))
    .style(style::topbar_pill);

    if !is_open {
        return header.into();
    }

    let mut list = column![].spacing(2);
    for (title, right_meta, selected, on_select) in options {
        list = list.push(
            button(
                row![
                    text(title)
                        .size(13)
                        .color(if selected { style::WHITE } else { style::GREY })
                        .width(Fill),
                    text(right_meta).size(11).color(style::DIM),
                ]
                .spacing(12)
                .align_y(Center),
            )
            .width(Fill)
            .padding([8, 10])
            .on_press(on_select)
            .style(move |t, s| style::provider_choice(selected, t, s)),
        );
    }

    let list_h = (options_height_px(list_len_hint(&list))).min(220.0);
    column![
        header,
        container(scrollable(list).height(list_h).style(style::quiet_scroll))
            .padding(6)
            .width(Fill)
            .style(style::card),
    ]
    .spacing(4)
    .width(Fill)
    .into()
}

fn list_len_hint<M>(_col: &iced::widget::Column<'_, M>) -> usize {
    6
}

fn options_height_px(n: usize) -> f32 {
    (n as f32 * 34.0).clamp(120.0, 220.0)
}

pub fn banner_notice(app: &App) -> Element<'_, Message> {
    let Some((ok, ref msg)) = app.banner else {
        return space().height(0).into();
    };
    column![
        container(
            row![
                container(space().width(7).height(7)).style(move |t| style::status_dot(ok, t)),
                text(msg.clone()).size(12.5).color(style::WHITE).width(Fill),
                button(text("Dismiss").size(11))
                    .padding([3, 9])
                    .on_press(Message::DismissBanner)
                    .style(style::tiny_button),
            ]
            .spacing(10)
            .align_y(Center),
        )
        .width(Fill)
        .padding([9, 12])
        .style(style::chat_panel),
        space().height(12),
    ]
    .into()
}

pub fn root_view(app: &App) -> Element<'_, Message> {
    let in_setup = matches!(app.surface, Surface::Settings)
        || (app.surface == Surface::Pipeline && app.stage != PipelineStage::Train);

    let main_pane: Element<'_, Message> = if in_setup {
        crate::view_setup::view(app)
    } else {
        match app.surface {
            Surface::Pipeline => crate::view_train::view(app),
            Surface::Playground => crate::view_playground::view(app),
            Surface::NeuralLive | Surface::Journal => crate::view_monitor::view(app),
            Surface::Settings => crate::view_setup::view(app),
        }
    };

    row![
        left_rail(app, in_setup),
        container(space().width(1)).height(Fill).style(style::rail_divider),
        container(main_pane)
            .width(Fill)
            .height(Fill)
            .style(style::canvas),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn nav_row(
    glyph: Glyph,
    label: &'static str,
    action: Message,
    active: bool,
) -> Element<'static, Message> {
    let fg = if active { style::WHITE } else { style::GREY };
    button(
        row![
            icon(glyph, 15, fg),
            text(label).size(13.5).font(style::LABEL).color(fg),
        ]
        .spacing(9)
        .align_y(Center),
    )
    .width(Fill)
    .padding([8, 10])
    .on_press(action)
    .style(move |t, s| style::side_nav(active, t, s))
    .into()
}

fn left_rail(app: &App, in_setup: bool) -> Element<'_, Message> {
    let on_train = app.surface == Surface::Pipeline && app.stage == PipelineStage::Train;
    let on_chat = app.surface == Surface::Playground;
    let on_monitor = matches!(app.surface, Surface::NeuralLive | Surface::Journal);

    let brand = row![
        image(BRAND_MARK.clone())
            .width(26)
            .height(26)
            .content_fit(ContentFit::Contain),
        text("Archx Training")
            .size(15)
            .font(style::STRONG)
            .color(style::WHITE),
    ]
    .spacing(9)
    .align_y(Center);

    let new_run = button(
        container(
            row![
                icon(Glyph::Plus, 14, style::BLACK),
                text("New run")
                    .size(13)
                    .font(style::STRONG)
                    .color(style::BLACK),
            ]
            .spacing(7)
            .align_y(Center),
        )
        .center_x(Fill),
    )
    .width(Fill)
    .padding([9, 12])
    .on_press(Message::NewRun)
    .style(style::primary_button);

    let mut runs_list = column![].spacing(3);
    let can_delete = app.runs.len() > 1 && !app.training_busy;
    for r in &app.runs {
        let selected = r.id == app.active_run_id;
        let dot_ready = r.has_best_ckpt || r.completed_steps > 0;
        let row_btn = button(
            row![
                container(space().width(6).height(6)).style(move |t| style::status_dot(dot_ready, t)),
                text(r.config.name.clone())
                    .size(12.5)
                    .color(if selected { style::WHITE } else { style::GREY })
                    .width(Fill),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .width(Fill)
        .padding([7, 10])
        .on_press(Message::SelectRun(r.id))
        .style(move |t, s| style::list_row(selected, t, s));

        if can_delete && selected {
            runs_list = runs_list.push(
                row![
                    row_btn,
                    button(text("×").size(12))
                        .padding([4, 7])
                        .on_press(Message::DeleteRun(r.id))
                        .style(style::ghost_button),
                ]
                .spacing(2)
                .align_y(Center),
            );
        } else {
            runs_list = runs_list.push(row_btn);
        }
    }

    let device_badge_text = if app
        .optimization_plan
        .summary
        .resolved_device_label
        .starts_with("GPU")
    {
        "GPU compute · local".to_owned()
    } else {
        format!("CPU · {} threads", app.cfg.hyper.compute_threads)
    };

    let footer = column![
        hairline(),
        space().height(8),
        button(
            row![
                container(space().width(7).height(7))
                    .style(move |t| style::status_dot(app.training_busy, t)),
                text(device_badge_text).size(11.5).color(style::GREY),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .width(Fill)
        .padding([7, 10])
        .on_press(Message::SelectStage(PipelineStage::Hardware))
        .style(style::endpoint_badge),
        row![
            icon(Glyph::Lock, 11, style::DIM),
            text("Local weights · OS vault").size(10.5).color(style::DIM).width(Fill),
            text(format!("v{}", crate::VERSION)).size(10.5).color(style::DIM),
        ]
        .spacing(5)
        .align_y(Center),
    ]
    .spacing(6);

    let col = column![
        brand,
        space().height(16),
        nav_row(Glyph::Monitor, "Train", Message::SelectStage(PipelineStage::Train), on_train),
        nav_row(Glyph::Message, "Playground", Message::OpenSurface(Surface::Playground), on_chat),
        nav_row(Glyph::Settings, "Setup", Message::SelectStage(PipelineStage::Architecture), in_setup),
        nav_row(Glyph::Info, "Monitor", Message::OpenSurface(Surface::NeuralLive), on_monitor),
        nav_row(Glyph::House, "Back to launcher", Message::BackToLauncher, false),
        space().height(12),
        new_run,
        space().height(16),
        text("RUNS · saved").size(10.5).color(style::DIM),
        space().height(6),
        scrollable(runs_list).height(Fill).style(style::quiet_scroll),
        footer,
    ]
    .spacing(4)
    .padding([18, 14])
    .width(214)
    .height(Fill);

    container(col).width(214).height(Fill).style(style::rail).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use archx_shared::storage;

    #[test]
    fn all_surfaces_and_pipeline_stages_render_without_panicking() {
        let dir = std::env::temp_dir().join(format!("archx-views-test-{}", std::process::id()));
        storage::set_thread_directory(Some(dir.clone()));

        let mut app = App::new(None);
        app.prepare_snapshot("home");

        for stage in PipelineStage::ALL {
            app.surface = Surface::Pipeline;
            app.stage = stage;
            let _ = crate::home::view(&app);
            app.advanced_open = true;
            let _ = crate::home::view(&app);
            app.advanced_open = false;
        }

        for surface in [
            Surface::Pipeline,
            Surface::NeuralLive,
            Surface::Playground,
            Surface::Settings,
            Surface::Journal,
        ] {
            app.surface = surface;
            let _ = crate::home::view(&app);
        }

        storage::set_thread_directory(None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
