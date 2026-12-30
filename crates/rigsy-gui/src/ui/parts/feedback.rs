use eframe::egui;
use egui::{vec2, Align, Label, Layout, Response, RichText, Ui};

use super::{action_row, button, icon_button};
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
                dismissed: icon_button(ui, Icon::Cross, "Dismiss message").clicked(),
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
                let reserved = if action.is_some() { 145.0 } else { 45.0 };
                ui.allocate_ui_with_layout(
                    vec2((width - reserved).max(32.0), 32.0),
                    Layout::top_down(Align::Min),
                    |ui| {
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
        ui.painter().rect_filled(fill, 1, p.accent);
        let digits = if battery.charging { 90.0 } else { 38.0 };
        let response = ui.add_sized(
            [digits, 20.0],
            Label::new(RichText::new(&text).size(ty::SECONDARY)),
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
    Disconnected,
}

pub fn connection_text(ui: &mut Ui, connection: Connection) -> Response {
    let (label, icon) = match connection {
        Connection::Usb => ("USB", Icon::Plug),
        Connection::Wireless => ("Connected", Icon::Check),
        Connection::Disconnected => ("Disconnected", Icon::Warning),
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
}

pub struct QuickControls<'a> {
    ui: &'a mut Ui,
    remaining: u8,
}

impl QuickControls<'_> {
    pub fn add<R>(&mut self, control: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        Some(self.ui.scope(control).inner)
    }
}

pub fn device_panel(
    ui: &mut Ui,
    name: &str,
    icon: Icon,
    status: DeviceStatus,
    controls: impl FnOnce(&mut QuickControls<'_>),
) -> bool {
    let p = Palette::of(ui);
    egui::Frame::new()
        .fill(p.row)
        .stroke(egui::Stroke::new(1.0, p.line))
        .corner_radius(5)
        .show(ui, |ui| {
            let trailing_width = match status {
                DeviceStatus::Battery(Battery { charging: true, .. }) => 118.0,
                DeviceStatus::Battery(_) => 66.0,
                DeviceStatus::Usb => 62.0,
            };
            let open = action_row(ui, name, Some(icon), trailing_width, |ui| {
                match status {
                    DeviceStatus::Battery(battery) => battery_sign(ui, battery),
                    DeviceStatus::Usb => connection_text(ui, Connection::Usb),
                };
            })
            .clicked();
            ui.horizontal_wrapped(|ui| {
                ui.add_space(12.0);
                controls(&mut QuickControls { ui, remaining: 3 });
            });
            ui.add_space(5.0);
            open
        })
        .inner
}
