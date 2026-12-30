use eframe::egui;
use egui::{
    vec2, Align, FontId, Frame, Id, Label, Layout, Rect, Response, RichText, Sense, Stroke, Ui,
    UiBuilder,
};

use super::{button, control_enabled, describe, focus, state, surface};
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
    ui.add_space(28.0 - (ui.next_widget_position().y - ui.min_rect().bottom()));
    heading(ui, text, ty::SECTION, 2);
    ui.add_space(8.0 - ui.spacing().item_spacing.y);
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
    setting_content(ui, row, None, |ui, row| labelled_control(ui, row, control))
}

pub fn full_row<R>(ui: &mut Ui, name: &str, contents: impl FnOnce(&mut Ui) -> R) -> R {
    setting_content(ui, Row::new(name), None, |ui, _| {
        ui.set_width(ui.available_width());
        contents(ui)
    })
}

pub fn tab_list<T: Copy + PartialEq>(ui: &mut Ui, name: &str, selected: &mut T, choices: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(egui::Role::TabList);
            node.set_label(name);
        });
        for &(value, label) in choices {
            let picked = *selected == value;
            let response = ui.add(egui::Button::selectable(picked, label));
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, picked, label));
            focus(ui, &response);
            if response.clicked() {
                *selected = value;
            }
        }
    });
}
pub fn own_setting_row<R>(
    ui: &mut Ui,
    row: Row<'_>,
    everywhere: &str,
    control: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    setting_content(ui, row, Some(everywhere), |ui, row| {
        let contents = labelled_control(ui, row, control);
        let reset = everywhere_line(ui, everywhere, row.disabled_reason.is_none());
        (contents, reset)
    })
}

pub(super) fn setting_content<R>(
    ui: &mut Ui,
    row: Row<'_>,
    everywhere: Option<&str>,
    contents: impl FnOnce(&mut Ui, &Row<'_>) -> R,
) -> R {
    let p = Palette::of(ui);
    let fill = if everywhere.is_some() {
        p.own_fill
    } else {
        p.row
    };
    let mut frame = row_frame(p)
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(13, 7))
        .begin(ui);
    let body = &mut frame.content_ui;
    let group = body.unique_id();
    body.visuals_mut().text_edit_bg_color = Some(fill);
    let contents = contents(body, &row);
    frame.end(ui);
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

/// The two columns share a measured height, including when the description wraps.
pub(super) fn labelled_control<R>(
    ui: &mut Ui,
    row: &Row<'_>,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let p = Palette::of(ui);
    let details = [row.description, row.disabled_reason];
    let gap = ui.spacing().item_spacing.x;
    let width = ui.available_width();
    let control_width = (width * 0.48).clamp(142.0, 400.0).min(width * 0.65);
    let text_width = (width - control_width - gap).max(0.0);
    let icon_width = row.icon.map_or(0.0, |_| 20.0 + gap);
    let text = |value: &str, size, ink| {
        ui.painter().layout(
            value.into(),
            FontId::proportional(size),
            ink,
            (text_width - icon_width).max(1.0),
        )
    };
    let mut lines = vec![text(row.title, ty::BODY, p.ink)];
    lines.extend(
        details
            .into_iter()
            .flatten()
            .map(|detail| text(detail, ty::SECONDARY, p.ink_soft)),
    );
    let text_height =
        lines.iter().map(|line| line.size().y).sum::<f32>() + 3.0 * (lines.len() - 1) as f32;
    let height = if lines.len() == 1 {
        text_height.max(32.0)
    } else {
        (text_height + 7.0).max(48.0)
    };
    let (_, rect) = ui.allocate_space(vec2(width, height.ceil()));
    let top = rect.center().y - text_height / 2.0;
    if let Some(icon) = row.icon {
        icon.paint(
            ui.painter(),
            egui::pos2(rect.left() + 10.0, top + lines[0].size().y / 2.0),
            p.ink_soft,
        );
    }
    let mut labels = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(rect.left() + icon_width, top),
                egui::pos2(rect.left() + text_width, rect.bottom()),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    labels.spacing_mut().item_spacing.y = 3.0;
    for line in lines {
        labels.add(Label::new(line));
    }
    let mut trailing = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(rect.right() - control_width, rect.top()),
                rect.max,
            ))
            .layout(Layout::right_to_left(Align::Center)),
    );
    control_enabled(&mut trailing, row.disabled_reason.is_none(), control)
}

pub(super) fn everywhere_line(ui: &mut Ui, value: &str, enabled: bool) -> bool {
    let p = Palette::of(ui);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Everywhere: {value}"))
                .size(ty::SECONDARY)
                .color(p.ink_soft),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            control_enabled(ui, enabled, |ui| button(ui, "Reset").clicked())
        })
        .inner
    })
    .inner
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
                        Label::new(RichText::new(&was).size(ty::SECONDARY)).extend(),
                    )
                    .on_hover_text(was);
                    clicked = button(ui, "Undo").clicked();
                }
            },
        );
        visible && clicked && self.take(row, now)
    }
}
