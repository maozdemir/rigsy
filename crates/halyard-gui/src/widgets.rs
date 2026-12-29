use eframe::egui::{
    self, Align2, Color32, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, Role,
};
use halyard_core::Rgb;

use crate::theme::*;

pub fn color32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

fn focus_ring(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(
            r.rect.expand(2.0),
            f32::from(RADIUS) + 2.0,
            Stroke::new(2.0, ACCENT),
            StrokeKind::Outside,
        );
    }
}

/// On/off switch with its label to the right.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let enabled = ui.is_enabled();
    let ink = if enabled { INK } else { INK_SOFT };
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
    let track = egui::vec2(38.0, 22.0);
    let gap = if label.is_empty() { 0.0 } else { 9.0 };
    let size = egui::vec2(track.x + gap + text.size().x, ui.spacing().interact_size.y);
    let (rect, mut r) = ui.allocate_exact_size(size, Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, *on, label));
    let t = ui.ctx().animate_bool_responsive(r.id, *on);
    let track = egui::Rect::from_min_size(egui::pos2(rect.min.x, rect.center().y - 11.0), track);
    let off = Color32::from_rgb(0x8b, 0x9b, 0x94);
    let mut fill = off.lerp_to_gamma(ACCENT, t);
    if !enabled {
        fill = fill.gamma_multiply(0.5);
    }
    ui.painter().rect_filled(track, 11.0, fill);
    let knob = egui::pos2(egui::lerp(track.min.x + 11.0..=track.max.x - 11.0, t), track.center().y);
    ui.painter().circle_filled(knob, 8.0, WELL);
    ui.painter().galley(
        egui::pos2(track.max.x + gap, rect.center().y - text.size().y / 2.0),
        text,
        ink,
    );
    focus_ring(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One choice out of a few, all visible.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new().fill(CHASSIS).corner_radius(RADIUS + 1).inner_margin(3).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            for (option, label) in options {
                let on = value == option;
                let text = egui::RichText::new(*label).color(if on { Color32::WHITE } else { INK });
                let b = egui::Button::new(text)
                    .fill(if on { ACCENT } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .selected(false);
                let r = ui.add(b);
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *label));
                focus_ring(ui, &r);
                if r.clicked() && !on {
                    *value = *option;
                    changed = true;
                }
            }
        });
    });
    changed
}

pub fn primary(ui: &mut Ui, label: &str) -> Response {
    let text = egui::RichText::new(label).color(Color32::WHITE);
    let r = ui.add(egui::Button::new(text).fill(ACCENT).stroke(Stroke::NONE));
    focus_ring(ui, &r);
    r
}

const QUICK: [Rgb; 16] = [
    Rgb(255, 0, 0), Rgb(255, 72, 0), Rgb(255, 150, 0), Rgb(255, 220, 0),
    Rgb(140, 255, 0), Rgb(0, 255, 60), Rgb(0, 214, 170), Rgb(0, 200, 255),
    Rgb(20, 80, 255), Rgb(90, 0, 255), Rgb(180, 0, 255), Rgb(255, 0, 170),
    Rgb(255, 255, 255), Rgb(255, 180, 107), Rgb(120, 120, 120), Rgb(0, 0, 0),
];

/// A colour well that opens a picker with quick colours and a hex field.
pub fn swatch(ui: &mut Ui, color: &mut Rgb, label: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(Vec2::new(34.0, 28.0), Sense::click());
    let edge = if r.hovered() || r.has_focus() { INK } else { INK_SOFT };
    ui.painter().rect(rect, RADIUS, color32(*color), Stroke::new(1.0, edge), StrokeKind::Inside);
    ui.painter().rect_stroke(rect.shrink(1.0), RADIUS - 1, Stroke::new(1.5, WELL), StrokeKind::Inside);
    focus_ring(ui, &r);
    r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, format!("{label}: {color}")));
    let mut changed = false;
    egui::Popup::menu(&r)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(236.0);
            ui.spacing_mut().slider_width = 220.0;
            let mut c = color32(*color);
            if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
                *color = Rgb(c.r(), c.g(), c.b());
                changed = true;
            }
            egui::Grid::new("quick").spacing([5.0, 5.0]).show(ui, |ui| {
                for (i, q) in QUICK.iter().enumerate() {
                    let (cell, cr) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                    let line = Stroke::new(1.0, if cr.hovered() { INK } else { LINE });
                    ui.painter().rect(cell, 4, color32(*q), line, StrokeKind::Inside);
                    cr.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, q.to_string()));
                    if cr.clicked() {
                        *color = *q;
                        changed = true;
                    }
                    if i % 8 == 7 {
                        ui.end_row();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Hex");
                let id = ui.scope_id().with("hex");
                let mut text: String =
                    ui.data(|d| d.get_temp(id)).unwrap_or_else(|| color.to_string());
                let edit = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0));
                if edit.changed() {
                    if let Ok(c) = text.parse() {
                        *color = c;
                        changed = true;
                    }
                }
                // Keep half-typed text only while the field has focus.
                if edit.has_focus() {
                    ui.data_mut(|d| d.insert_temp(id, text));
                } else {
                    ui.data_mut(|d| d.remove::<String>(id));
                }
            });
        });
    if changed {
        r.mark_changed();
    }
    r.on_hover_text(format!("{label} {color}"))
}

/// A row of colours that can grow and shrink.
pub fn palette(ui: &mut Ui, colors: &mut Vec<Rgb>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (i, c) in colors.iter_mut().enumerate() {
            ui.push_id(i, |ui| swatch(ui, c, &format!("Colour {}", i + 1)));
        }
        if colors.len() < 8 && icon_button(ui, Icon::Plus, "Add colour").clicked() {
            let last = colors.last().copied().unwrap_or(Rgb::WHITE);
            colors.push(last);
        }
        if colors.len() > 1 && icon_button(ui, Icon::Minus, "Remove last colour").clicked() {
            colors.pop();
        }
    });
}

#[derive(Clone, Copy)]
pub enum Icon {
    Plus,
    Minus,
    Up,
    Down,
    Cross,
}

/// Small square button with a drawn icon.
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let v = ui.style().interact(&r);
    if r.hovered() && enabled {
        ui.painter().rect(rect, RADIUS, v.weak_bg_fill, v.bg_stroke, StrokeKind::Inside);
    }
    let ink = if enabled { INK } else { INK_SOFT.gamma_multiply(0.45) };
    let stroke = Stroke::new(1.7, ink);
    let c = rect.center();
    let p = ui.painter();
    let at = |x: f32, y: f32| egui::pos2(c.x + x, c.y + y);
    match icon {
        Icon::Plus => {
            p.line_segment([at(-5.0, 0.0), at(5.0, 0.0)], stroke);
            p.line_segment([at(0.0, -5.0), at(0.0, 5.0)], stroke);
        }
        Icon::Minus => {
            p.line_segment([at(-5.0, 0.0), at(5.0, 0.0)], stroke);
        }
        Icon::Up => {
            p.line(vec![at(-5.0, 2.5), at(0.0, -2.5), at(5.0, 2.5)], stroke);
        }
        Icon::Down => {
            p.line(vec![at(-5.0, -2.5), at(0.0, 2.5), at(5.0, -2.5)], stroke);
        }
        Icon::Cross => {
            p.line_segment([at(-4.0, -4.0), at(4.0, 4.0)], stroke);
            p.line_segment([at(-4.0, 4.0), at(4.0, -4.0)], stroke);
        }
    }
    focus_ring(ui, &r);
    r.on_hover_text(label)
}

/// Label column plus control, so settings line up down the panel.
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(128.0, 30.0), Sense::hover());
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, label, font, INK_SOFT);
        add(ui)
    })
    .inner
}

/// Battery outline with a level, 26 x 12.
pub fn battery(ui: &Ui, at: egui::Pos2, percent: u8, charging: bool) {
    let p = ui.painter();
    let body = egui::Rect::from_min_size(at, egui::vec2(23.0, 12.0));
    let ink = if percent <= 15 && !charging { BAD } else { INK };
    p.rect_stroke(body, 2, Stroke::new(1.2, ink), StrokeKind::Inside);
    p.rect_filled(
        egui::Rect::from_min_size(egui::pos2(body.max.x + 1.0, at.y + 3.5), egui::vec2(2.0, 5.0)),
        0,
        ink,
    );
    let mut level = body.shrink(2.5);
    level.set_width(level.width() * f32::from(percent) / 100.0);
    p.rect_filled(level, 1, if charging { ACCENT } else { ink });
}
