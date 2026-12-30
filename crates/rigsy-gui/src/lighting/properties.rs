use super::*;
use rigsy_core::{apps::Setting, effects::Blend};

use crate::ui::parts::{
    device_controls::{colour_list, colour_well, number},
    drop_down, setting_row, Row,
};

pub(super) fn show(
    ui: &mut Ui,
    s: &mut LightUi,
    layer: &mut Layer,
    layout: &Layout,
    brightness: &mut f32,
) {
    setting(ui, "Effect", "", |ui| {
        let choices = Effect::NAMES.map(|name| (name, name));
        let mut effect = layer.effect.name();
        if drop_down(ui, "Lighting effect", &mut effect, &choices).changed() {
            layer.effect = Effect::preset(effect, &layer.effect.colors()).expect("known effect");
        }
    });
    colours(ui, s, &mut layer.effect, layout);
    percentage(
        ui,
        Row::new("Brightness").for_setting(Setting::Brightness),
        brightness,
    );
    movement(ui, &mut layer.effect);
    if !matches!(layer.effect, Effect::Paint { .. }) && layout.leds.len() > 1 {
        scope(ui, s, layer, layout);
    }
    disclosure(ui, "Layer mixing", |ui| {
        percentage(ui, Row::new("Strength"), &mut layer.opacity);
        setting(
            ui,
            "Mix with below",
            "Choose how this layer combines with the lights below.",
            |ui| {
                drop_down(
                    ui,
                    "Mix with below",
                    &mut layer.blend,
                    &[(Blend::Cover, "Cover"), (Blend::Add, "Add light")],
                );
            },
        );
    });
}

fn colours(ui: &mut Ui, s: &mut LightUi, effect: &mut Effect, layout: &Layout) {
    match effect {
        Effect::Solid { color } => {
            setting(ui, "Colour", "", |ui| colour_well(ui, color, "Colour"));
        }
        Effect::Breathe { colors, .. }
        | Effect::Wave { colors, .. }
        | Effect::Gradient { colors, .. }
        | Effect::Ripple { colors, .. }
        | Effect::Twinkle { colors, .. } => {
            let controls = colors.len() as f32
                + (if colors.len() < 8 { 1.0 } else { 0.0 })
                + (if colors.len() > 1 { 1.0 } else { 0.0 });
            let width = controls * 34.0 + (controls - 1.0) * ui.spacing().item_spacing.x;
            crate::ui::parts::trailing_row(ui, Row::new("Colours"), width, |ui| {
                colour_list(ui, colors);
            });
        }
        Effect::Paint { leds } => brush(ui, s, leds, layout),
        Effect::Cycle { .. } => {}
    }
}

fn brush(
    ui: &mut Ui,
    s: &mut LightUi,
    leds: &mut std::collections::BTreeMap<String, Rgb>,
    layout: &Layout,
) {
    setting(
        ui,
        "Brush mode",
        "Use the drawing to paint or erase lights.",
        |ui| {
            drop_down(
                ui,
                "Brush mode",
                &mut s.erase,
                &[(false, "Paint"), (true, "Erase")],
            );
        },
    );
    if !s.erase {
        setting(ui, "Brush colour", "", |ui| {
            colour_well(ui, &mut s.brush, "Brush colour")
        });
    }
    setting(
        ui,
        "Paint all lights",
        "Fill the drawing with the brush colour.",
        |ui| {
            if button(ui, "Fill all").clicked() {
                leds.extend(layout.leds.iter().map(|l| (l.name.clone(), s.brush)));
            }
        },
    );
    clear_paint(ui, leds);
}

fn clear_paint(ui: &mut Ui, leds: &mut std::collections::BTreeMap<String, Rgb>) {
    let reason = leds.is_empty().then_some("No lights are painted.");
    crate::ui::parts::setting_row(
        ui,
        Row {
            disabled_reason: reason,
            ..Row::new("Clear paint")
        },
        |ui| {
            if button(ui, "Clear").clicked() {
                leds.clear();
            }
        },
    );
}

fn movement(ui: &mut Ui, effect: &mut Effect) {
    match effect {
        Effect::Cycle { speed }
        | Effect::Breathe { speed, .. }
        | Effect::Wave { speed, .. }
        | Effect::Ripple { speed, .. }
        | Effect::Twinkle { speed, .. } => {
            slider(ui, "Speed", "", speed, 0.0..=2.0, 0.01, " /s");
        }
        _ => {}
    }
    match effect {
        Effect::Wave { angle, .. } | Effect::Gradient { angle, .. } => {
            let font = eframe::egui::TextStyle::Button.resolve(ui.style());
            let degrees = if ui.fonts_mut(|fonts| fonts.has_glyph(&font, '°')) {
                "°"
            } else {
                " deg"
            };
            slider(
                ui,
                "Direction",
                "Set the angle across the device.",
                angle,
                0.0..=360.0,
                1.0,
                degrees,
            );
        }
        _ => {}
    }
    size_and_amount(ui, effect);
}

fn size_and_amount(ui: &mut Ui, effect: &mut Effect) {
    match effect {
        Effect::Wave { width, .. } | Effect::Ripple { width, .. } => {
            slider(ui, "Width", "", width, 0.2..=3.0, 0.1, "");
        }
        Effect::Twinkle { density, .. } => percentage(ui, Row::new("Amount"), density),
        _ => {}
    }
}

fn scope(ui: &mut Ui, s: &mut LightUi, layer: &mut Layer, layout: &Layout) {
    let detail = layer.only.as_ref().map_or_else(
        || "The effect covers the whole device.".into(),
        |set| {
            format!(
                "The effect covers {} of {} lights.",
                set.len(),
                layout.leds.len()
            )
        },
    );
    if setting(ui, "Applies to", &detail, |ui| {
        button(ui, "All lights").clicked()
    }) {
        layer.only = None;
        s.picked.clear();
    }
    if !s.picked.is_empty() {
        let detail = format!("{} lights picked on the drawing.", s.picked.len());
        setting(ui, "Picked lights", &detail, |ui| {
            if button(ui, "Use picked").clicked() {
                layer.only = Some(std::mem::take(&mut s.picked));
            }
            if button(ui, "Unpick").clicked() {
                s.picked.clear();
            }
        });
    } else if let Some(set) = &layer.only {
        if setting(
            ui,
            "Edit selection",
            "Pick the lights used by this effect on the drawing.",
            |ui| button(ui, "Pick these").clicked(),
        ) {
            s.picked.clone_from(set);
        }
    } else {
        ui.weak("Use the drawing to pick individual lights.");
    }
}

fn percentage(ui: &mut Ui, row: Row<'_>, value: &mut f32) {
    let title = row.title;
    let old = (*value * 100.0).round();
    let pct = setting_row(ui, row, |ui| number(ui, title, old, 0.0..=100.0, 1.0, "%"));
    if let Some(pct) = pct.filter(|&pct| pct != old) {
        *value = pct / 100.0;
    }
}

fn slider(
    ui: &mut Ui,
    title: &str,
    text: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    suffix: &str,
) {
    if let Some(next) = setting(ui, title, text, |ui| {
        number(ui, title, *value, range, step, suffix)
    }) {
        *value = next;
    }
}
