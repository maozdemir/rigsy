use eframe::egui;

use egui::{vec2, Align, Align2, Color32, Layout, Rect, Response, Sense, Stroke, StrokeKind, Ui};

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
    let (_, rect) = ui.allocate_space(vec2(button_width(ui, label), 32.0));
    let response = ui.interact(rect, ui.auto_id_with(label), Sense::click());
    let p = Palette::of(ui);
    let current = state(&response);
    let (fill, ink, edge) = match (kind, current) {
        (_, State::Disabled) => (p.row, p.disabled_ink, p.disabled_line),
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
    paint_button(ui, &response, fill, edge, 5);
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

pub(super) fn tab_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    text_button(ui, label, ButtonKind::Choice(selected))
}

pub(crate) fn button_width(ui: &Ui, label: &str) -> f32 {
    let width = ui
        .painter()
        .layout_no_wrap(
            label.into(),
            egui::FontId::proportional(ty::BODY),
            Color32::WHITE,
        )
        .size()
        .x;
    (width + 24.0).max(44.0)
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

pub const DROP_DOWN_WIDTH: f32 = 162.0;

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
    let width = ui.available_width().clamp(90.0, DROP_DOWN_WIDTH);
    let (_, rect) = ui.allocate_space(vec2(width, 32.0));
    let mut combo = ui.interact(rect, ui.auto_id_with(name), Sense::click());
    let p = Palette::of(ui);
    let mode = state(&combo);
    paint_button(ui, &combo, surface(p, mode), outline(p, mode), 5);
    let ink = if combo.enabled() {
        p.ink
    } else {
        p.disabled_ink
    };
    let arrow = Icon::ChevronDown;
    arrow.paint(ui.painter(), rect.right_center() - vec2(14.0, 0.0), ink);
    let label_rect = Rect::from_min_max(rect.min + vec2(12.0, 0.0), rect.max - vec2(27.0, 0.0));
    let (_, galley, _) = egui::Label::new(egui::RichText::new(current).color(ink))
        .truncate()
        .layout_in_ui(
            &mut ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(label_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            ),
        );
    ui.painter().galley(
        label_rect.left_center() - vec2(0.0, galley.size().y / 2.0),
        galley,
        ink,
    );
    describe(&combo, egui::Role::ComboBox, name);
    if combo.enabled() {
        egui::Popup::menu(&combo).width(width).show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for &(value, label) in choices {
                        if tab_button(ui, label, *selected == value).clicked() {
                            *selected = value;
                            ui.close();
                        }
                    }
                });
        });
    }
    ui.ctx()
        .accesskit_node_builder(combo.id, |node| node.set_value(label_for(*selected)));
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
