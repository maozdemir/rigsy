use eframe::egui;
use std::ops::RangeInclusive;

use egui::{
    pos2, vec2, Align, Align2, Color32, Layout, Rect, Response, Sense, Stroke, StrokeKind, Ui,
};

use super::{describe, focus, state, surface, State};
use crate::ui::{icons::Icon, palette::Palette, typography as ty};

#[derive(Clone, Copy)]
enum ButtonKind {
    Normal,
    Main,
    Danger,
    Choice(bool),
    Chip(bool),
}

pub fn button(ui: &mut Ui, label: &str) -> Response {
    text_button(ui, label, ButtonKind::Normal)
}

pub fn main_button(ui: &mut Ui, label: &str) -> Response {
    text_button(ui, label, ButtonKind::Main)
}

pub fn dangerous_button(ui: &mut Ui, label: &str) -> Response {
    text_button(ui, label, ButtonKind::Danger)
}

fn text_button(ui: &mut Ui, label: &str, kind: ButtonKind) -> Response {
    let font = egui::FontId::proportional(ty::BODY);
    let chip = matches!(kind, ButtonKind::Chip(_));
    let (_, rect) = ui.allocate_space(vec2(button_width(ui, label, chip), 32.0));
    let response = ui.interact(rect, ui.auto_id_with(label), Sense::click());
    let p = Palette::of(ui);
    let current = state(&response);
    let (fill, ink, edge) = match (kind, current) {
        (_, State::Disabled) => (p.row, p.disabled_ink, p.disabled_line),
        (ButtonKind::Main | ButtonKind::Choice(true) | ButtonKind::Chip(true), _) => {
            (accent(p, current), p.on_accent, Color32::TRANSPARENT)
        }
        (ButtonKind::Danger, _) => {
            let fill = match current {
                State::Hover => p.bad_hover,
                State::Pressed => p.bad_press,
                _ => p.bad_fill,
            };
            (fill, p.bad, p.bad)
        }
        _ => (surface(p, current), p.ink, outline(p, current)),
    };
    paint_button(ui, &response, fill, edge, if chip { 16 } else { 5 });
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, ink);
    if let ButtonKind::Choice(selected) | ButtonKind::Chip(selected) = kind {
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, response.enabled(), selected, label)
        });
    } else {
        describe(&response, egui::Role::Button, label);
    }
    response
}

pub(super) fn chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    text_button(ui, label, ButtonKind::Chip(selected))
}

pub(super) fn button_width(ui: &Ui, label: &str, chip: bool) -> f32 {
    let width = ui
        .painter()
        .layout_no_wrap(
            label.into(),
            egui::FontId::proportional(ty::BODY),
            Color32::WHITE,
        )
        .size()
        .x;
    (width + if chip { 20.0 } else { 24.0 }).max(44.0)
}

fn accent(p: Palette, state: State) -> Color32 {
    match state {
        State::Hover => p.accent_hover,
        State::Pressed => p.accent_press,
        _ => p.accent,
    }
}

fn outline(p: Palette, state: State) -> Color32 {
    match state {
        State::Pressed => p.focus,
        State::Disabled => p.disabled_line,
        _ => p.control_line,
    }
}

fn paint_button(ui: &Ui, response: &Response, fill: Color32, edge: Color32, radius: u8) {
    ui.painter().rect(
        response.rect,
        radius,
        fill,
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    focus(ui, response);
}

pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (_, rect) = ui.allocate_space(vec2(34.0, 32.0));
    let response = ui.interact(rect, ui.auto_id_with(label), Sense::click());
    let p = Palette::of(ui);
    let current = state(&response);
    paint_button(ui, &response, surface(p, current), outline(p, current), 5);
    let ink = if response.enabled() {
        p.ink
    } else {
        p.disabled_ink
    };
    icon.paint(ui.painter(), rect.center(), ink);
    describe(&response, egui::Role::Button, label);
    response.on_hover_text(label)
}

pub fn switch(ui: &mut Ui, name: &str, on: &mut bool) -> Response {
    let (_, rect) = ui.allocate_space(vec2(90.0, 32.0));
    let mut response = ui.interact(rect, ui.auto_id_with(name), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let p = Palette::of(ui);
    let current = state(&response);
    let track =
        egui::Rect::from_center_size(rect.right_center() - vec2(21.0, 0.0), vec2(42.0, 20.0));
    let (fill, knob) = match (*on, current) {
        (_, State::Disabled) => (p.row, p.disabled_ink),
        (true, _) => (accent(p, current), p.on_accent),
        _ => (surface(p, current), p.ink),
    };
    let stroke = if *on && response.enabled() {
        Stroke::NONE
    } else {
        Stroke::new(1.0, outline(p, current))
    };
    ui.painter()
        .rect(track, 10, fill, stroke, StrokeKind::Inside);
    let x = if *on { 11.0 } else { -11.0 };
    ui.painter()
        .circle_filled(track.center() + vec2(x, 0.0), 6.0, knob);
    ui.painter().text(
        rect.center() - vec2(12.0, 0.0),
        Align2::RIGHT_CENTER,
        if *on { "On" } else { "Off" },
        egui::FontId::proportional(ty::BODY),
        if current == State::Disabled {
            p.disabled_ink
        } else {
            p.ink
        },
    );
    describe(&response, egui::Role::Switch, name);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_toggled(if *on {
            egui::accesskit::Toggled::True
        } else {
            egui::accesskit::Toggled::False
        });
    });
    focus(ui, &response);
    response
}

pub fn drop_down<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    selected: &mut T,
    choices: &[(T, &str)],
) -> Response {
    let old = *selected;
    let label_for = |value| {
        choices
            .iter()
            .find(|(option, _)| *option == value)
            .map_or("Choose", |(_, label)| *label)
    };
    let current = label_for(old);
    let mut combo = egui::ComboBox::from_id_salt(name)
        .selected_text(current)
        .width(142.0)
        .icon(|ui, rect, visuals, open| {
            let icon = if open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            };
            icon.paint(ui.painter(), rect.center(), visuals.fg_stroke.color);
        })
        .show_ui(ui, |ui| {
            for &(value, label) in choices {
                ui.selectable_value(selected, value, label);
            }
        })
        .response;
    ui.ctx().accesskit_node_builder(combo.id, |node| {
        node.set_label(name);
        node.set_value(label_for(*selected));
    });
    if *selected != old {
        combo.mark_changed();
    }
    focus(ui, &combo);
    combo
}

pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    selected: &mut T,
    choices: &[(T, &str)],
) -> bool {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(egui::Role::RadioGroup);
            node.set_label(name);
        });
        let mut changed = false;
        for &(value, label) in choices {
            let picked = *selected == value;
            if text_button(ui, label, ButtonKind::Choice(picked)).clicked() && !picked {
                *selected = value;
                changed = true;
            }
        }
        changed
    })
    .inner
}

#[derive(Default)]
pub struct SliderValue {
    draft: Option<i32>,
}

impl SliderValue {
    pub fn update(
        &mut self,
        saved: i32,
        candidate: i32,
        held: bool,
        bounds: &RangeInclusive<i32>,
    ) -> Option<i32> {
        let value = candidate.clamp(*bounds.start(), *bounds.end());
        self.draft = held.then_some(value);
        (!held && value != saved).then_some(value)
    }
}

pub fn slider(
    ui: &mut Ui,
    name: &str,
    saved: i32,
    bounds: RangeInclusive<i32>,
    edit: &mut SliderValue,
) -> Option<i32> {
    const FIELD: f32 = 68.0;
    const HANDLE: f32 = 9.0;
    const HEIGHT: f32 = 32.0;
    let mut candidate = edit.draft.unwrap_or(saved);
    let gap = ui.spacing().item_spacing.x;
    let width = (ui.available_width() - FIELD - gap - HANDLE).clamp(24.0, 180.0);
    ui.allocate_ui_with_layout(
        vec2(width + HANDLE + gap + FIELD, HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            // Keep egui's pointer, keyboard and accessibility handling and paint the
            // rail and marker here. The native rectangle sets the marker's travel.
            let rail = ui
                .scope(|ui| {
                    ui.spacing_mut().slider_width = width;
                    ui.spacing_mut().interact_size.y = HEIGHT;
                    let visuals = ui.visuals_mut();
                    for widget in [
                        &mut visuals.widgets.inactive,
                        &mut visuals.widgets.hovered,
                        &mut visuals.widgets.active,
                        &mut visuals.widgets.noninteractive,
                    ] {
                        widget.bg_fill = Color32::TRANSPARENT;
                        widget.bg_stroke = Stroke::NONE;
                        widget.fg_stroke = Stroke::NONE;
                    }
                    ui.add(
                        egui::Slider::new(&mut candidate, bounds.clone())
                            .trailing_fill(false)
                            .show_value(false)
                            .handle_shape(egui::style::HandleShape::Rect {
                                aspect_ratio: HANDLE / (HEIGHT / 2.5),
                            }),
                    )
                })
                .inner;
            ui.ctx()
                .accesskit_node_builder(rail.id, |node| node.set_label(name));
            ui.add_space(HANDLE);
            // The visible field uses a fixed slot, including while the number is being edited.
            let field = ui.add_sized(
                [FIELD, HEIGHT],
                egui::DragValue::new(&mut candidate)
                    .range(bounds.clone())
                    .update_while_editing(false),
            );
            ui.ctx()
                .accesskit_node_builder(field.id, |node| node.set_label(format!("{name} value")));
            let p = Palette::of(ui);
            let current = state(&rail);
            let (neutral, accent) = if current == State::Disabled {
                (p.disabled_line, p.disabled_ink)
            } else {
                (p.control_line, p.accent)
            };
            let fraction = egui::remap_clamp(
                candidate as f64,
                f64::from(*bounds.start())..=f64::from(*bounds.end()),
                0.0..=1.0,
            ) as f32;
            let y = rail.rect.center().y;
            let track = Rect::from_center_size(rail.rect.center(), vec2(width, 4.0));
            let center = pos2(
                egui::lerp((track.left() + HANDLE)..=(track.right() - HANDLE), fraction),
                y,
            );
            ui.painter().rect_filled(track, 2, neutral);
            ui.painter().rect_filled(
                Rect::from_min_max(track.min, pos2(center.x, track.bottom())),
                2,
                accent,
            );
            let fill = ui.visuals().text_edit_bg_color.unwrap_or(p.row);
            ui.painter()
                .circle(center, HANDLE - 0.5, fill, Stroke::new(1.0, neutral));
            let dot = match current {
                State::Hover => 5.0,
                State::Pressed => 3.0,
                _ => 4.0,
            };
            ui.painter().circle_filled(center, dot, accent);
            focus(ui, &rail);
            focus(ui, &field);
            let held = rail.is_pointer_button_down_on() || field.dragged();
            edit.update(saved, candidate, held, &bounds)
        },
    )
    .inner
}
