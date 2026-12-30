use eframe::egui;
use egui::{vec2, Align, Frame, Id, Label, Layout, Response, RichText, Sense, Stroke, Ui};

use super::{button, describe, focus, state, surface};
use crate::ui::{icons::Icon, palette::Palette, typography as ty};

pub fn page_header<R>(ui: &mut Ui, title: &str, actions: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    if width < 560.0 {
        heading(ui, title, ty::PAGE_TITLE, 1);
        ui.allocate_ui_with_layout(
            vec2(width, 32.0),
            Layout::right_to_left(Align::Center).with_main_wrap(true),
            actions,
        )
        .inner
    } else {
        ui.horizontal(|ui| {
            ui.set_width(width);
            heading(ui, title, ty::PAGE_TITLE, 1);
            ui.with_layout(
                Layout::right_to_left(Align::Center).with_main_wrap(true),
                actions,
            )
            .inner
        })
        .inner
    }
}

fn heading(ui: &mut Ui, text: &str, size: f32, level: usize) {
    let response = ui.label(ty::strong(text, size));
    describe(&response, egui::Role::Heading, text);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_level(level));
}

pub fn section_heading(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    heading(ui, text, ty::SECTION, 2);
    ui.add_space(3.0);
}

pub struct Row<'a> {
    pub title: &'a str,
    pub icon: Option<Icon>,
    pub description: Option<&'a str>,
    pub disabled_reason: Option<&'a str>,
}

impl<'a> Row<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            icon: None,
            description: None,
            disabled_reason: None,
        }
    }
}

pub fn setting_row<R>(ui: &mut Ui, row: Row<'_>, control: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    let p = Palette::of(ui);
    let mut frame = row_frame(p).begin(ui);
    let body = &mut frame.content_ui;
    let group = body.unique_id();
    body.set_min_width(body.available_width());
    let contents = body
        .add_enabled_ui(row.disabled_reason.is_none(), |ui| {
            let text = |ui: &mut Ui| {
                ui.horizontal_top(|ui| {
                    if let Some(icon) = row.icon {
                        icon.show(ui, p.ink_soft);
                    }
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        ui.add(Label::new(row.title).wrap());
                        for detail in [row.description, row.disabled_reason].into_iter().flatten() {
                            ui.add(
                                Label::new(
                                    RichText::new(detail).size(ty::SECONDARY).color(p.ink_soft),
                                )
                                .wrap(),
                            );
                        }
                    });
                });
            };
            if width < 560.0 {
                text(ui);
                ui.horizontal_wrapped(control).inner
            } else {
                ui.horizontal(|ui| {
                    ui.set_min_height(32.0);
                    let control_width = (ui.available_width() * 0.60).min(400.0);
                    let text_width =
                        ui.available_width() - control_width - ui.spacing().item_spacing.x;
                    ui.allocate_ui_with_layout(
                        vec2(text_width, 0.0),
                        Layout::top_down(Align::Min),
                        text,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.set_min_width(control_width);
                        control(ui)
                    })
                    .inner
                })
                .inner
            }
        })
        .inner;
    body.set_min_height(32.0);
    let response = frame.allocate_space(ui);
    if row.disabled_reason.is_none() {
        frame.frame.fill = surface(p, state(&response));
    }
    frame.paint(ui);
    ui.ctx().accesskit_node_builder(group, |node| {
        node.set_role(egui::Role::Group);
        node.set_label(row.title);
        if let Some(detail) = row.disabled_reason.or(row.description) {
            node.set_description(detail);
        }
        if row.disabled_reason.is_some() {
            node.set_disabled();
        }
    });
    contents
}

pub(super) fn row_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.row)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(5)
        .inner_margin(egui::Margin::symmetric(12, 8))
}

pub(super) fn action_row(
    ui: &mut Ui,
    title: &str,
    icon: Option<Icon>,
    trailing_width: f32,
    end: impl FnOnce(&mut Ui),
) -> Response {
    let p = Palette::of(ui);
    let mut frame = row_frame(p).begin(ui);
    let body = &mut frame.content_ui;
    let width = body.available_width();
    body.horizontal(|ui| {
        ui.set_min_size(vec2(width, 32.0));
        let left_width = (width - trailing_width - ui.spacing().item_spacing.x).max(32.0);
        ui.allocate_ui_with_layout(
            vec2(left_width, 32.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                if let Some(icon) = icon {
                    icon.show(ui, p.ink_soft);
                }
                ui.add(Label::new(ty::strong(title, ty::BODY)).wrap());
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), end);
    });
    let rect = frame.allocate_space(ui).rect;
    let id = frame.content_ui.unique_id().with("open");
    let response = ui.interact(rect, id, Sense::click());
    describe(&response, egui::Role::Button, title);
    frame.frame.fill = surface(p, state(&response));
    frame.paint(ui);
    focus(ui, &response);
    response
}

pub fn expander(
    ui: &mut Ui,
    title: &str,
    icon: Option<Icon>,
    open: &mut bool,
    body: impl FnOnce(&mut Ui),
) {
    let response = action_row(ui, title, icon, 20.0, |ui| {
        let arrow = if *open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        arrow.show(ui, Palette::of(ui).ink_soft);
    });
    if response.clicked() {
        *open = !*open;
    }
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(*open));
    if *open {
        ui.indent(response.id, body);
    }
}

#[derive(Default)]
pub struct ChangedRow {
    entry: Option<(Id, String, f64)>,
}

impl ChangedRow {
    const SECONDS: f64 = 6.0;

    pub fn record(&mut self, row: Id, previous: impl Into<String>, now: f64) {
        self.entry = Some((row, previous.into(), now + Self::SECONDS));
    }

    pub fn previous(&self, row: Id, now: f64) -> Option<&str> {
        let (id, value, until) = self.entry.as_ref()?;
        (*id == row && now < *until).then_some(value.as_str())
    }

    pub fn take(&mut self, row: Id, now: f64) -> bool {
        let available = self.previous(row, now).is_some();
        if available {
            self.entry = None;
        }
        available
    }

    /// Always place this beside the control so the row keeps its dimensions when the hint expires.
    pub fn show(&mut self, ui: &mut Ui, row: Id, now: f64) -> bool {
        let previous = self.previous(row, now);
        if let Some((_, _, deadline)) = self.entry.as_ref().filter(|_| previous.is_some()) {
            ui.ctx().request_repaint_after_secs((deadline - now) as f32);
        }
        let visible = previous.is_some();
        let mut clicked = false;
        ui.allocate_ui_with_layout(
            vec2(138.0, 32.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_size(vec2(138.0, 32.0));
                if let Some(value) = previous {
                    let was = format!("Was {value}");
                    ui.add_sized(
                        [70.0, 24.0],
                        Label::new(RichText::new(&was).size(ty::SECONDARY)).truncate(),
                    )
                    .on_hover_text(was);
                    clicked = button(ui, "Undo").clicked();
                }
            },
        );
        visible && clicked && self.take(row, now)
    }
}
