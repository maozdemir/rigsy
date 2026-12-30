use eframe::egui;
use std::ops::RangeInclusive;

use egui::{vec2, Align2, Color32, Response, Sense, Stroke, StrokeKind, Ui};

use super::{describe, focus, state, surface, State};
use crate::ui::{icons::Icon, palette::Palette, typography as ty};

#[derive(Clone, Copy)]
enum ButtonKind {
    Normal,
    Main,
    Danger,
    Choice(bool),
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
    let width = ui
        .painter()
        .layout_no_wrap(label.into(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let (_, rect) = ui.allocate_space(vec2((width + 24.0).max(44.0), 32.0));
    let response = ui.interact(rect, ui.auto_id_with(label), Sense::click());
    let p = Palette::of(ui);
    let current = state(&response);
    let (fill, ink, edge) = match (kind, current) {
        (_, State::Disabled) => (p.row, p.ink_soft, p.control_line),
        (ButtonKind::Main | ButtonKind::Choice(true), _) => {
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
    paint_button(ui, &response, fill, edge);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, ink);
    if let ButtonKind::Choice(selected) = kind {
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, response.enabled(), selected, label)
        });
    } else {
        describe(&response, egui::Role::Button, label);
    }
    response
}

fn accent(p: Palette, state: State) -> Color32 {
    match state {
        State::Hover => p.accent_hover,
        State::Pressed => p.accent_press,
        _ => p.accent,
    }
}

fn outline(p: Palette, state: State) -> Color32 {
    if state == State::Pressed {
        p.focus
    } else {
        p.control_line
    }
}

fn paint_button(ui: &Ui, response: &Response, fill: Color32, edge: Color32) {
    ui.painter().rect(
        response.rect,
        5,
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
    paint_button(ui, &response, surface(p, current), outline(p, current));
    let ink = if response.enabled() {
        p.ink
    } else {
        p.ink_soft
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
    let track = egui::Rect::from_center_size(rect.center() + vec2(19.0, 0.0), vec2(42.0, 20.0));
    let (fill, knob) = match (*on, current) {
        (_, State::Disabled) => (p.row, p.ink_soft),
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
        p.ink,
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
    let mut candidate = edit.draft.unwrap_or(saved);
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 78.0).clamp(48.0, 110.0);
        let rail = ui.add(egui::Slider::new(&mut candidate, bounds.clone()).show_value(false));
        ui.ctx()
            .accesskit_node_builder(rail.id, |node| node.set_label(name));
        focus(ui, &rail);
        // The visible field uses a fixed slot, including while the number is being edited.
        let field = ui.add_sized(
            [68.0, 32.0],
            egui::DragValue::new(&mut candidate)
                .range(bounds.clone())
                .update_while_editing(false),
        );
        ui.ctx()
            .accesskit_node_builder(field.id, |node| node.set_label(format!("{name} value")));
        focus(ui, &field);
        let held = rail.is_pointer_button_down_on() || field.dragged();
        edit.update(saved, candidate, held, &bounds)
    })
    .inner
}
