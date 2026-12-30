use eframe::egui;
use egui::{pos2, vec2, Align, Color32, Layout, Rect, Response, Stroke, Ui};
use std::ops::RangeInclusive;

use super::{focus, state, State};
use crate::ui::palette::Palette;

#[derive(Default)]
pub struct SliderValue {
    draft: Option<i32>,
}

impl SliderValue {
    pub(super) fn from_draft(draft: Option<i32>) -> Self {
        Self { draft }
    }

    pub(super) fn draft(&self) -> Option<i32> {
        self.draft
    }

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
    slider_step(ui, name, saved, bounds, edit, 1)
}

pub(super) fn slider_step(
    ui: &mut Ui,
    name: &str,
    saved: i32,
    bounds: RangeInclusive<i32>,
    edit: &mut SliderValue,
    step: i32,
) -> Option<i32> {
    const FIELD: f32 = 68.0;
    let mut candidate = edit.draft.unwrap_or(saved);
    let gap = ui.spacing().item_spacing.x;
    let width = slider_width(ui, FIELD);
    ui.allocate_ui_with_layout(
        vec2(width + SLIDER_HANDLE + gap + FIELD, SLIDER_HEIGHT),
        Layout::left_to_right(Align::Center),
        |ui| {
            let rail = native_rail(
                ui,
                SliderRail::Horizontal(width),
                &mut candidate,
                bounds.clone(),
                f64::from(step),
            );
            ui.ctx()
                .accesskit_node_builder(rail.id, |node| node.set_label(name));
            ui.add_space(SLIDER_HANDLE);
            // The visible field uses a fixed slot, including while the number is being edited.
            let field = ui.add_sized(
                [FIELD, SLIDER_HEIGHT],
                egui::DragValue::new(&mut candidate)
                    .range(bounds.clone())
                    .clamp_existing_to_range(false)
                    .speed(f64::from(step))
                    .update_while_editing(false),
            );
            ui.ctx()
                .accesskit_node_builder(field.id, |node| node.set_label(format!("{name} value")));
            paint_slider(ui, &rail, SliderRail::Horizontal(width), candidate, &bounds);
            focus(ui, &rail);
            focus(ui, &field);
            let held = rail.is_pointer_button_down_on() || field.dragged();
            let released = ui.input(|input| input.pointer.primary_released());
            if ui.is_enabled() && (held || rail.changed() || field.changed() || (released && edit.draft.is_some())) {
                edit.update(saved, candidate, held, &bounds)
            } else {
                edit.draft = None;
                None
            }
        },
    )
    .inner
}

pub(super) const SLIDER_HANDLE: f32 = 9.0;
const SLIDER_HEIGHT: f32 = 32.0;

pub(super) fn slider_width(ui: &Ui, field_width: f32) -> f32 {
    (ui.available_width() - field_width - ui.spacing().item_spacing.x - SLIDER_HANDLE)
        .clamp(24.0, 180.0)
}

#[derive(Clone, Copy)]
pub enum SliderRail {
    Horizontal(f32),
    Logarithmic(f32),
    Vertical(Rect),
}

pub fn slider_rail<T: egui::emath::Numeric>(
    ui: &mut Ui,
    geometry: SliderRail,
    candidate: &mut T,
    bounds: RangeInclusive<T>,
    step: f64,
) -> Response {
    let response = native_rail(ui, geometry, candidate, bounds.clone(), step);
    paint_slider(ui, &response, geometry, *candidate, &bounds);
    response
}

pub(super) fn native_rail<T: egui::emath::Numeric>(
    ui: &mut Ui,
    geometry: SliderRail,
    candidate: &mut T,
    bounds: RangeInclusive<T>,
    step: f64,
) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = match geometry {
            SliderRail::Horizontal(width) | SliderRail::Logarithmic(width) => width,
            SliderRail::Vertical(rect) => rect.height(),
        };
        ui.spacing_mut().interact_size.y = SLIDER_HEIGHT;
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
        let slider = egui::Slider::new(candidate, bounds)
            .clamping(egui::SliderClamping::Edits)
            .trailing_fill(false)
            .step_by(step)
            .show_value(false)
            .handle_shape(egui::style::HandleShape::Rect {
                aspect_ratio: SLIDER_HANDLE / (SLIDER_HEIGHT / 2.5),
            });
        match geometry {
            SliderRail::Horizontal(_) => ui.add(slider),
            SliderRail::Logarithmic(_) => ui.add(slider.logarithmic(true)),
            SliderRail::Vertical(rect) => ui.put(rect, slider.vertical()),
        }
    })
    .inner
}

pub(super) fn paint_slider<T: egui::emath::Numeric>(
    ui: &Ui,
    rail: &Response,
    geometry: SliderRail,
    candidate: T,
    bounds: &RangeInclusive<T>,
) {
    let p = Palette::of(ui);
    let current = state(rail);
    let (neutral, accent) = if current == State::Disabled {
        (p.disabled_line, p.disabled_ink)
    } else {
        (p.control_line, p.accent)
    };
    let scale = |value: T| {
        let value = value.to_f64();
        if matches!(geometry, SliderRail::Logarithmic(_)) {
            value.log10()
        } else {
            value
        }
    };
    let start = scale(*bounds.start());
    let end = scale(*bounds.end());
    let fraction = if start == end {
        0.0
    } else {
        egui::remap_clamp(scale(candidate), start..=end, 0.0..=1.0) as f32
    };
    let (track, center, filled) = if let SliderRail::Vertical(rect) = geometry {
        let track = Rect::from_center_size(rect.center(), vec2(4.0, rect.height()));
        let y = egui::lerp(
            (track.bottom() - SLIDER_HANDLE)..=(track.top() + SLIDER_HANDLE),
            fraction,
        );
        let filled = Rect::from_min_max(pos2(track.left(), y), track.max);
        (track, pos2(track.center().x, y), filled)
    } else {
        let track = Rect::from_center_size(rail.rect.center(), vec2(rail.rect.width(), 4.0));
        let x = egui::lerp(
            (track.left() + SLIDER_HANDLE)..=(track.right() - SLIDER_HANDLE),
            fraction,
        );
        let filled = Rect::from_min_max(track.min, pos2(x, track.bottom()));
        (track, pos2(x, track.center().y), filled)
    };
    ui.painter().rect_filled(track, 2, neutral);
    ui.painter().rect_filled(filled, 2, accent);
    let fill = ui.visuals().text_edit_bg_color.unwrap_or(p.row);
    ui.painter()
        .circle(center, SLIDER_HANDLE - 0.5, fill, Stroke::new(1.0, neutral));
    let dot = match current {
        State::Hover => 5.0,
        State::Pressed => 3.0,
        _ => 4.0,
    };
    ui.painter().circle_filled(center, dot, accent);
}
