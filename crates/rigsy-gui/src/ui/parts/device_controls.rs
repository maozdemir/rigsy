use std::ops::RangeInclusive;

use eframe::egui::{self, Response, Ui};
use rigsy_core::Rgb;

use super::slider::{native_rail, paint_slider, slider_width, SliderRail, SLIDER_HANDLE};
use super::{control_enabled, expander, focus, info_bar, row_frame, setting_row, Row, Severity};
use crate::ui::{icons::Icon, palette::Palette};

pub fn setting<R>(ui: &mut Ui, title: &str, text: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    setting_row(
        ui,
        Row {
            description: (!text.is_empty()).then_some(text),
            ..Row::new(title)
        },
        control,
    )
}

pub fn wide_setting<R>(ui: &mut Ui, row: Row<'_>, control: impl FnOnce(&mut Ui) -> R) -> R {
    row_frame(Palette::of(ui))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(egui::Role::Group);
                node.set_label(row.title);
                if let Some(detail) = row.disabled_reason.or(row.description) {
                    node.set_description(detail);
                }
                if row.disabled_reason.is_some() {
                    node.set_disabled();
                }
            });
            ui.label(row.title);
            for text in [row.description, row.disabled_reason].into_iter().flatten() {
                ui.weak(text);
            }
            control_enabled(ui, row.disabled_reason.is_none(), control)
        })
        .inner
}

pub fn disclosure(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(title);
    let mut open = ui.data(|data| data.get_temp(id).unwrap_or(false));
    expander(ui, title, None, &mut open, body);
    ui.data_mut(|data| data.insert_temp(id, open));
}

pub fn notice(ui: &mut Ui, severity: Severity, message: &str) {
    let id = ui.make_persistent_id(("notice", message));
    let hidden = ui.data(|data| data.get_temp(id).unwrap_or(false));
    let hidden = if hidden {
        let response = super::button(ui, "Show message").on_hover_text(message);
        !response.clicked()
    } else {
        info_bar(ui, severity, message, None).dismissed
    };
    ui.data_mut(|data| data.insert_temp(id, hidden));
}

/// Keep a draft while a control holds the pointer. Only the returned value is saved.
pub fn edit_on_release<T>(
    ui: &mut Ui,
    name: &str,
    saved: T,
    edit: impl FnOnce(&mut Ui, &mut T) -> (bool, bool),
) -> Option<T>
where
    T: Copy + PartialEq + Send + Sync + 'static,
{
    let id = ui.make_persistent_id(("draft", name));
    let frame = ui.ctx().cumulative_frame_nr();
    let draft = ui
        .data_mut(|data| {
            let draft = data.get_temp::<(u64, T, T)>(id);
            data.remove::<(u64, T, T)>(id);
            draft
        })
        .filter(|(last, original, _)| frame <= last + 1 && *original == saved);
    let mut value = draft.map_or(saved, |(_, _, value)| value);
    let (changed, held) = edit(ui, &mut value);
    if held && ui.is_enabled() {
        ui.data_mut(|data| data.insert_temp(id, (frame, saved, value)));
        return None;
    }
    let released = ui.input(|input| input.pointer.primary_released());
    (ui.is_enabled() && (changed || (released && draft.is_some())) && value != saved)
        .then_some(value)
}

pub fn number(
    ui: &mut Ui,
    name: &str,
    value: f32,
    range: RangeInclusive<f32>,
    step: f64,
    suffix: &str,
) -> Option<f32> {
    edit_on_release(ui, name, value, |ui, candidate| {
        let field_width = match suffix {
            "" => 60.0,
            " /s" => 90.0,
            _ => 76.0,
        };
        let gap = ui.spacing().item_spacing.x;
        let rail_width = slider_width(ui, field_width);
        ui.allocate_ui_with_layout(
            egui::vec2(rail_width + SLIDER_HANDLE + gap + field_width, 32.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let rail = native_rail(
                    ui,
                    SliderRail::Horizontal(rail_width),
                    candidate,
                    range.clone(),
                    step,
                );
                name_control(ui, &rail, name);
                ui.add_space(SLIDER_HANDLE);
                let field = ui.add_sized(
                    [field_width, 32.0],
                    egui::DragValue::new(candidate)
                        .range(range.clone())
                        .clamp_existing_to_range(false)
                        .speed(step)
                        .suffix(suffix)
                        .update_while_editing(false),
                );
                name_control(ui, &field, &format!("{name} value"));
                if field.changed() {
                    *candidate = ((f64::from(*candidate) / step).round() * step) as f32;
                }
                paint_slider(
                    ui,
                    &rail,
                    SliderRail::Horizontal(rail_width),
                    *candidate,
                    &range,
                );
                (
                    rail.changed() || field.changed(),
                    rail.is_pointer_button_down_on() || field.dragged(),
                )
            },
        )
        .inner
    })
}

pub fn name_control(ui: &Ui, response: &Response, name: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(name));
    focus(ui, response);
}

pub fn text_field(ui: &mut Ui, name: &str, value: &mut String, width: f32) -> Response {
    let width = width.min(ui.available_width());
    let response = ui.add(egui::TextEdit::singleline(value).desired_width(width));
    name_control(ui, &response, name);
    response
}

pub fn rgb(c: Rgb) -> egui::Color32 {
    egui::Color32::from_rgb(c.0, c.1, c.2)
}

pub fn colour_well(ui: &mut Ui, value: &mut Rgb, name: &str) {
    let p = Palette::of(ui);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(34.0, 32.0), egui::Sense::click());
    ui.painter().rect(
        rect,
        5,
        rgb(*value),
        egui::Stroke::new(1.0, p.control_line),
        egui::StrokeKind::Inside,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, response.enabled(), name));
    name_control(ui, &response, name);
    if !response.enabled() {
        return;
    }
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(236.0);
            if let Some(picked) = edit_on_release(ui, name, *value, picker) {
                *value = picked;
            }
        });
    response.on_hover_text(format!("{name} {value}"));
}

fn picker(ui: &mut Ui, value: &mut Rgb) -> (bool, bool) {
    let mut colour = rgb(*value);
    let mut changed = egui::color_picker::color_picker_color32(
        ui,
        &mut colour,
        egui::color_picker::Alpha::Opaque,
    );
    let held = ui.input(|input| input.pointer.primary_down());
    if changed {
        *value = Rgb(colour.r(), colour.g(), colour.b());
    }
    changed |= quick_colours(ui, value);
    ui.horizontal(|ui| {
        ui.label("Hex");
        let id = ui.make_persistent_id("hex draft");
        let mut text = ui
            .data(|data| data.get_temp(id))
            .unwrap_or_else(|| value.to_string());
        let response = text_field(ui, "Hex colour", &mut text, 90.0);
        if let Some(colour) = response.changed().then(|| text.parse().ok()).flatten() {
            *value = colour;
            changed = true;
        }
        ui.data_mut(|data| {
            if response.has_focus() {
                data.insert_temp(id, text);
            } else {
                data.remove::<String>(id);
            }
        });
    });
    (changed, held)
}

fn quick_colours(ui: &mut Ui, value: &mut Rgb) -> bool {
    let mut changed = false;
    egui::Grid::new("quick colours").show(ui, |ui| {
        for (i, colour) in QUICK.into_iter().enumerate() {
            let (rect, response) =
                ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::click());
            ui.painter().rect(
                rect,
                4,
                rgb(colour),
                egui::Stroke::new(1.0, Palette::of(ui).control_line),
                egui::StrokeKind::Inside,
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ColorWell, true, colour.to_string())
            });
            focus(ui, &response);
            if response.clicked() {
                *value = colour;
                changed = true;
            }
            if i % 8 == 7 {
                ui.end_row();
            }
        }
    });
    changed
}

const QUICK: [Rgb; 16] = [
    Rgb(255, 0, 0),
    Rgb(255, 72, 0),
    Rgb(255, 150, 0),
    Rgb(255, 220, 0),
    Rgb(140, 255, 0),
    Rgb(0, 255, 60),
    Rgb(0, 214, 170),
    Rgb(0, 200, 255),
    Rgb(20, 80, 255),
    Rgb(90, 0, 255),
    Rgb(180, 0, 255),
    Rgb(255, 0, 170),
    Rgb(255, 255, 255),
    Rgb(255, 180, 107),
    Rgb(120, 120, 120),
    Rgb(0, 0, 0),
];

pub fn colour_list(ui: &mut Ui, colours: &mut Vec<Rgb>) {
    let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
    ui.with_layout(layout, |ui| {
        for (i, colour) in colours.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                colour_well(ui, colour, &format!("Colour {}", i + 1))
            });
        }
        if colours.len() < 8 && super::icon_button(ui, Icon::Plus, "Add colour").clicked() {
            colours.push(colours.last().copied().unwrap_or(Rgb::WHITE));
        }
        if colours.len() > 1 && super::icon_button(ui, Icon::Minus, "Remove last colour").clicked()
        {
            colours.pop();
        }
    });
}

#[cfg(test)]
mod tests;
