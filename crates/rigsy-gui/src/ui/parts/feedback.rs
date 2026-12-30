use eframe::egui;
use egui::{vec2, Align, Label, Layout, Rect, Response, RichText, Sense, Ui, UiBuilder};

use super::{button, describe, focus, icon_button, labelled_control, state, surface, Row};
use crate::ui::{icons::Icon, palette::Palette, typography as ty};

#[derive(Clone, Copy)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Default)]
pub struct InfoResult {
    pub dismissed: bool,
    pub action: bool,
}

pub fn info_bar(ui: &mut Ui, severity: Severity, text: &str, action: Option<&str>) -> InfoResult {
    message(ui, severity, text, action, true)
}

pub fn info_note(ui: &mut Ui, severity: Severity, text: &str) {
    message(ui, severity, text, None, false);
}

fn message(
    ui: &mut Ui,
    severity: Severity,
    text: &str,
    action: Option<&str>,
    dismissible: bool,
) -> InfoResult {
    let p = Palette::of(ui);
    let (fill, ink, icon, role) = match severity {
        Severity::Info => (p.info_fill, p.ink, Icon::Info, egui::Role::Status),
        Severity::Warning => (p.warn_fill, p.warn, Icon::Warning, egui::Role::Alert),
        Severity::Error => (p.bad_fill, p.bad, Icon::Warning, egui::Role::Alert),
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(5)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(role);
                node.set_label(text);
            });
            let buttons = |ui: &mut Ui| InfoResult {
                dismissed: dismissible && icon_button(ui, Icon::Cross, "Dismiss message").clicked(),
                action: action.is_some_and(|label| button(ui, label).clicked()),
            };
            if ui.available_width() < 340.0 && action.is_some() {
                ui.horizontal(|ui| {
                    icon.show(ui, ink);
                    ui.add(Label::new(RichText::new(text).color(ink)).wrap());
                });
                return ui.horizontal_wrapped(buttons).inner;
            }
            ui.horizontal(|ui| {
                ui.set_min_width(ui.available_width());
                icon.show(ui, ink);
                let width = ui.available_width();
                let reserved = if action.is_some() {
                    145.0
                } else if dismissible {
                    45.0
                } else {
                    0.0
                };
                ui.allocate_ui_with_layout(
                    vec2((width - reserved).max(32.0), 32.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_size(vec2((width - reserved).max(32.0), 32.0));
                        ui.add(Label::new(RichText::new(text).color(ink)).wrap());
                    },
                );
                ui.with_layout(
                    Layout::right_to_left(Align::Center).with_main_wrap(true),
                    buttons,
                )
                .inner
            })
            .inner
        })
        .inner
}

#[derive(Clone, Copy)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

pub fn battery_sign(ui: &mut Ui, battery: Battery) -> Response {
    let p = Palette::of(ui);
    let percent = battery.percent.min(100);
    let text = if battery.charging {
        format!("{percent}% charging")
    } else {
        format!("{percent}%")
    };
    ui.horizontal(|ui| {
        let (_, rect) = ui.allocate_space(vec2(20.0, 20.0));
        Icon::Battery.paint(ui.painter(), rect.center(), p.ink_soft);
        let origin = rect.left_top();
        let fill = egui::Rect::from_min_size(
            origin + vec2(4.0, 7.0),
            vec2(f32::from(percent) * 0.10, 6.0),
        );
        let ink = if percent <= 15 { p.warn } else { p.ink_soft };
        ui.painter().rect_filled(fill, 1, ink);
        let digits = if battery.charging { 90.0 } else { 38.0 };
        let response = ui.add_sized(
            [digits, 20.0],
            Label::new(RichText::new(&text).size(ty::SECONDARY).color(ink)),
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(egui::Role::Status);
            node.set_label("Battery");
            node.set_value(text);
        });
    })
    .response
}

#[derive(Clone, Copy)]
pub enum Connection {
    Usb,
    Wireless,
}

pub fn connection_text(ui: &mut Ui, connection: Connection) -> Response {
    let (label, icon) = match connection {
        Connection::Usb => ("USB", Icon::Plug),
        Connection::Wireless => ("Connected", Icon::Check),
    };
    let p = Palette::of(ui);
    ui.horizontal(|ui| {
        icon.show(ui, p.ink_soft);
        let response = ui.label(RichText::new(label).size(ty::SECONDARY).color(p.ink_soft));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(egui::Role::Status);
            node.set_label("Connection");
            node.set_value(label);
        });
    })
    .response
}

#[derive(Clone, Copy)]
pub enum DeviceStatus {
    Battery(Battery),
    Usb,
    Connected,
}

pub struct QuickControls<'a> {
    ui: &'a mut Ui,
}

impl QuickControls<'_> {
    pub fn with_ui<R>(&mut self, body: impl FnOnce(&mut Ui) -> R) -> R {
        body(self.ui)
    }

    pub fn show<R>(ui: &mut Ui, body: impl FnOnce(&mut QuickControls<'_>) -> R) -> R {
        body(&mut QuickControls { ui })
    }

    pub fn own_value<R>(&mut self, row: &Row<'_>, body: impl FnOnce(&mut Ui) -> R) -> R {
        let scoped = super::row_scope(self.ui, row.setting);
        let palette = Palette::of(self.ui);
        let fill = scoped
            .as_ref()
            .map_or(egui::Color32::TRANSPARENT, |row| row.fill(palette));
        egui::Frame::new()
            .fill(fill)
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(7, 2))
            .show(self.ui, |ui| {
                let result = body(ui);
                if let Some(row) = scoped {
                    row.show(ui);
                }
                result
            })
            .inner
    }

    pub fn with_id(&mut self, id: impl egui::AsIdSalt, body: impl FnOnce(&mut QuickControls<'_>)) {
        self.ui.push_id(id, |ui| body(&mut QuickControls { ui }));
    }

    pub fn edit<T>(
        &mut self,
        edits: &mut super::RowEdit,
        row: Row<'_>,
        value: &mut T,
        control: impl FnOnce(&mut Ui, &mut T),
        label: impl FnOnce(&T) -> String,
    ) where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        self.edit_inner(edits, row, value, control, label, false);
    }

    pub fn edit_with_undo<T>(
        &mut self,
        edits: &mut super::RowEdit,
        row: Row<'_>,
        value: &mut T,
        control: impl FnOnce(&mut Ui, &mut T),
        label: impl FnOnce(&T) -> String,
    ) where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        self.edit_inner(edits, row, value, control, label, true);
    }

    fn edit_inner<T>(
        &mut self,
        edits: &mut super::RowEdit,
        row: Row<'_>,
        value: &mut T,
        control: impl FnOnce(&mut Ui, &mut T),
        label: impl FnOnce(&T) -> String,
        undo_in_app: bool,
    ) where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        let id = self.ui.make_persistent_id(row.title);
        let mut next = value.clone();
        self.own_value(&row, |ui| {
            labelled_control(ui, &row, |ui| control(ui, &mut next));
            *value = if !undo_in_app && super::editing_app(ui) {
                // Profile history restores both the value and its inheritance.
                next
            } else {
                edits.track(ui, id, row.setting, value.clone(), next, label)
            };
        });
    }

    pub fn add<R>(&mut self, row: Row<'_>, control: impl FnOnce(&mut Ui) -> R) -> R {
        let fill = Palette::of(self.ui).row;
        self.own_value(&row, |ui| {
            ui.visuals_mut().text_edit_bg_color = Some(fill);
            labelled_control(ui, &row, control)
        })
    }
}

pub struct DevicePanel<'a> {
    pub name: &'a str,
    pub icon: Icon,
    pub status: DeviceStatus,
}

pub fn device_grid(
    ui: &mut Ui,
    panels: &[DevicePanel<'_>],
    mut controls: impl FnMut(usize, &mut QuickControls<'_>),
) -> Option<usize> {
    let p = Palette::of(ui);
    let width = ui.available_width();
    let columns = if width >= 760.0 { 2 } else { 1 };
    let gap = ui.spacing().item_spacing.x;
    let panel_width = (width - (columns - 1) as f32 * gap) / columns as f32;
    let style = egui::Frame::new()
        .fill(p.row)
        .stroke(egui::Stroke::new(1.0, p.line))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(6, 6));
    let mut opened = None;
    for (row, panels) in panels.chunks(columns).enumerate() {
        let origin = ui.next_widget_position();
        let mut frames = Vec::with_capacity(panels.len());
        let mut height: f32 = 0.0;
        for (column, panel) in panels.iter().enumerate() {
            let index = row * columns + column;
            let left = origin + vec2(column as f32 * (panel_width + gap), 0.0);
            let bounds = Rect::from_min_max(
                left,
                egui::pos2(left.x + panel_width, ui.max_rect().bottom().max(left.y)),
            );
            let (cell, frame, picked) = device_cell(ui, style, bounds, index, panel, |rows| {
                controls(index, rows)
            });
            if picked {
                opened = Some(index);
            }
            height = height.max(frame.content_ui.min_size().y);
            frames.push((cell, frame));
        }
        for (mut cell, mut frame) in frames {
            let origin = frame.content_ui.min_rect().min;
            frame
                .content_ui
                .expand_to_include_rect(Rect::from_min_size(origin, vec2(0.0, height)));
            frame.end(&mut cell);
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(
            origin,
            vec2(width, height + style.total_margin().sum().y),
        ));
    }
    opened
}

fn device_cell(
    ui: &mut Ui,
    style: egui::Frame,
    bounds: Rect,
    index: usize,
    panel: &DevicePanel<'_>,
    controls: impl FnOnce(&mut QuickControls<'_>),
) -> (Ui, egui::containers::frame::Prepared, bool) {
    let mut cell = ui.new_child(UiBuilder::new().id_salt(index).max_rect(bounds));
    let mut frame = style.begin(&mut cell);
    let body = &mut frame.content_ui;
    let picked = panel_header(body, panel).clicked();
    let (_, line) = body.allocate_space(vec2(body.available_width(), 1.0));
    body.painter().rect_filled(line, 0, Palette::of(body).line);
    controls(&mut QuickControls { ui: body });
    (cell, frame, picked)
}

fn panel_header(ui: &mut Ui, panel: &DevicePanel<'_>) -> Response {
    let p = Palette::of(ui);
    let width = ui.available_width();
    let backdrop = ui.painter().add(egui::Shape::Noop);
    let trailing = match panel.status {
        DeviceStatus::Battery(Battery { charging: true, .. }) => 118.0,
        DeviceStatus::Battery(_) => 66.0,
        DeviceStatus::Usb => 60.0,
        DeviceStatus::Connected => 105.0,
    };
    let name_width = (width - trailing - 34.0 - 4.0 * ui.spacing().item_spacing.x).max(30.0);
    let rect = ui
        .horizontal(|ui| {
            ui.set_min_size(vec2(width, 34.0));
            ui.add_space(7.0);
            panel.icon.show(ui, p.ink_soft);
            ui.allocate_ui_with_layout(
                vec2(name_width, 20.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(name_width);
                    ui.add(Label::new(ty::strong(panel.name, ty::BODY)).truncate())
                        .on_hover_text(panel.name);
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(7.0);
                match panel.status {
                    DeviceStatus::Battery(battery) => battery_sign(ui, battery),
                    DeviceStatus::Usb => connection_text(ui, Connection::Usb),
                    DeviceStatus::Connected => connection_text(ui, Connection::Wireless),
                };
            });
        })
        .response
        .rect;
    let response = ui.interact(rect, ui.auto_id_with(panel.name), Sense::click());
    describe(&response, egui::Role::Button, panel.name);
    ui.painter().set(
        backdrop,
        egui::epaint::RectShape::filled(rect, 4, surface(p, state(&response))),
    );
    focus(ui, &response);
    response
}
