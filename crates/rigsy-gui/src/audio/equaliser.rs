use eframe::egui::{self, vec2, DragValue, Shape, Stroke, Ui};
use rigsy_core::protocol::headset::{curve_name, BANDS, CURVES, GAIN_MAX, GAIN_STEP};

use super::*;
use crate::ui::{
    palette::Palette,
    parts::{
        button,
        device_controls::{edit_on_release, name_control, wide_setting},
        main_button, slider_rail, SliderRail,
    },
};

pub fn equaliser(ui: &mut Ui, config: &mut DeviceConfig, device: &Device) {
    section_heading(ui, "Headset equaliser");
    let st = device.status();
    let reason = unavailable(&st);
    let Some(curve) = config.headset.as_ref().and_then(|h| h.equalizer) else {
        let row = audio_row(Row::new("Headset curve"), "The headset does not report its curve. Setting it here starts from flat and replaces all ten bands.", reason);
        if setting_row(ui, row, |ui| main_button(ui, "Set equaliser").clicked()) {
            config
                .headset
                .get_or_insert_with(Default::default)
                .equalizer = Some(CURVES[0].1);
        }
        return;
    };
    let mut updated = curve;
    preset(ui, &mut updated, reason);
    let row = audio_row(
        Row::new("Band gains"),
        "Gains are in decibels. Large boosts can distort at high volume.",
        reason,
    );
    wide_setting(ui, row, |ui| {
        if let Some(gains) = edit_on_release(ui, "Equaliser gains", updated, bands) {
            updated = gains;
        }
    });
    if setting_row(
        ui,
        audio_row(Row::new("Reset"), "Set every band to zero.", reason),
        |ui| button(ui, "Reset").clicked(),
    ) {
        updated = CURVES[0].1;
    }
    let release = setting_row(
        ui,
        audio_row(
            Row::new("Headset control"),
            "Stop setting the curve in this profile. The headset keeps the last curve.",
            reason,
        ),
        |ui| button(ui, "Leave to headset").clicked(),
    );
    let prefs = config.headset.get_or_insert_with(Default::default);
    prefs.equalizer = (!release).then_some(updated);
    if *prefs == HeadsetPrefs::default() {
        config.headset = None;
    }
}

fn preset(ui: &mut Ui, updated: &mut [f32; 10], reason: Option<&str>) {
    setting_row(
        ui,
        audio_row(
            Row::new("Curve"),
            "Choose a preset for all ten bands.",
            reason,
        ),
        |ui| {
            let mut selected = curve_name(updated);
            let mut options: Vec<_> = CURVES.iter().map(|(name, _)| (*name, *name)).collect();
            if !options.iter().any(|(name, _)| *name == selected) {
                options.push((selected, selected));
            }
            if drop_down(ui, "Equaliser curve", &mut selected, &options).changed() {
                *updated = CURVES
                    .iter()
                    .find(|(name, _)| *name == selected)
                    .map_or(*updated, |(_, preset)| *preset);
            }
        },
    );
}

fn bands(ui: &mut Ui, gains: &mut [f32; 10]) -> (bool, bool) {
    let count = if ui.available_width() < 620.0 { 5 } else { 10 };
    let mut result = (false, false);
    for (gains, names) in gains.chunks_mut(count).zip(BANDS.chunks(count)) {
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() - (count - 1) as f32 * ui.spacing().item_spacing.x)
                / count as f32;
            let zero = ui.painter().add(Shape::Noop);
            let mut span: Option<egui::Rect> = None;
            for (gain, name) in gains.iter_mut().zip(names) {
                let (track, changed, held) = band(ui, gain, name, width);
                result.0 |= changed;
                result.1 |= held;
                span = Some(span.map_or(track, |old| old.union(track)));
            }
            if let Some(span) = span {
                ui.painter().set(
                    zero,
                    Shape::hline(
                        span.expand(8.0).x_range(),
                        span.center().y,
                        Stroke::new(1.0, Palette::of(ui).control_line),
                    ),
                );
            }
        });
    }
    result
}

fn band(ui: &mut Ui, gain: &mut f32, name: &str, width: f32) -> (egui::Rect, bool, bool) {
    ui.allocate_ui_with_layout(
        vec2(width, 186.0),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.label(name);
            let (_, cell) = ui.allocate_space(vec2(width, 120.0));
            let rect = egui::Rect::from_center_size(cell.center(), vec2(24.0, 120.0));
            let rail = slider_rail(
                ui,
                SliderRail::Vertical(rect),
                gain,
                -GAIN_MAX..=GAIN_MAX,
                f64::from(GAIN_STEP),
            );
            name_control(ui, &rail, &format!("{name} gain"));
            let field = ui.add_sized(
                [width.min(58.0), 28.0],
                DragValue::new(gain)
                    .range(-GAIN_MAX..=GAIN_MAX)
                    .clamp_existing_to_range(false)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .update_while_editing(false),
            );
            name_control(ui, &field, &format!("{name} gain value"));
            if field.changed() {
                *gain = (*gain / GAIN_STEP).round() * GAIN_STEP;
            }
            (
                rect,
                rail.changed() || field.changed(),
                rail.is_pointer_button_down_on() || field.dragged(),
            )
        },
    )
    .inner
}
#[test]
fn opening_headset_equaliser_preserves_off_step_gains() {
    let ctx = egui::Context::default();
    let mut changed = None;
    ctx.run_ui(egui::RawInput::default(), |ui| {
        changed = edit_on_release(ui, "Equaliser gains", [1.3; 10], bands);
    }).textures_delta.clear();
    assert_eq!(changed, None);
}
