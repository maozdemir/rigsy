use std::collections::BTreeSet;

use eframe::egui::{self, Slider, Ui};
use halyard_core::{
    effects::{Blend, Effect, Layer, Lighting},
    layout::Layout,
    profile::DeviceConfig,
    Rgb,
};

use crate::{
    stage::Touch,
    theme::*,
    widgets::{icon_button, palette, primary, row, segmented, swatch, Icon},
};

pub struct LightUi {
    pub layer: usize,
    pub picked: BTreeSet<String>,
    pub brush: Rgb,
    pub erase: bool,
}

impl Default for LightUi {
    fn default() -> Self {
        LightUi { layer: 0, picked: BTreeSet::new(), brush: Rgb(255, 150, 0), erase: false }
    }
}

impl LightUi {
    fn current<'a>(&self, c: &'a DeviceConfig) -> Option<&'a Layer> {
        c.lighting.as_ref()?.layers.get(self.layer)
    }

    pub fn painting(&self, c: &DeviceConfig) -> bool {
        matches!(self.current(c), Some(Layer { effect: Effect::Paint { .. }, .. }))
    }

    /// Applies a click or drag on the device drawing.
    pub fn touch(&mut self, c: &mut DeviceConfig, t: Touch, extend: bool) {
        let layer = c.lighting.as_mut().and_then(|l| l.layers.get_mut(self.layer));
        if let Some(Layer { effect: Effect::Paint { leds }, .. }) = layer {
            let (Touch::Hit(names) | Touch::Box(names)) = t;
            for n in names {
                if self.erase {
                    leds.remove(&n);
                } else {
                    leds.insert(n, self.brush);
                }
            }
            return;
        }
        match t {
            Touch::Hit(names) if names.is_empty() => self.picked.clear(),
            Touch::Hit(names) => {
                for n in names {
                    if !self.picked.remove(&n) {
                        self.picked.insert(n);
                    }
                }
            }
            Touch::Box(names) => {
                if !extend {
                    self.picked.clear();
                }
                self.picked.extend(names);
            }
        }
    }
}

fn starters() -> [(&'static str, &'static str, Effect); 4] {
    let p = |n, c: &[Rgb]| Effect::preset(n, c).expect("known effect");
    [
        ("Tide", "Blue-green colours rolling sideways", p("wave", &[])),
        ("Embers", "Warm sparks that glow and fade", p("twinkle", &[Rgb(255, 60, 0), Rgb(255, 150, 20)])),
        ("Spectrum", "The whole device moving through the colour wheel", p("cycle", &[])),
        ("Reading lamp", "One steady warm white", p("solid", &[Rgb(255, 180, 107)])),
    ]
}

pub fn show(ui: &mut Ui, s: &mut LightUi, c: &mut DeviceConfig, layout: &Layout) {
    let Some(l) = &mut c.lighting else {
        ui.label(title("Halyard isn't controlling these lights"));
        ui.label(soft("The device is showing its own stored effect. Pick a starting point to take over."));
        ui.add_space(6.0);
        for (name, what, effect) in starters() {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(name).min_size(egui::vec2(120.0, 30.0))).clicked() {
                    c.lighting = Some(Lighting::single(effect));
                    s.layer = 0;
                }
                ui.label(soft(what));
            });
        }
        return;
    };
    s.layer = s.layer.min(l.layers.len().saturating_sub(1));

    let mut release = false;
    ui.horizontal(|ui| {
        ui.label(soft("Brightness"));
        percent(ui, &mut l.brightness);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            release = ui
                .button("Release lights")
                .on_hover_text("Remove this lighting and let the device show its stored effect")
                .clicked();
        });
    });
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui(egui::vec2(250.0, 0.0), |ui| ui.vertical(|ui| layers(ui, s, l)));
        ui.add_space(14.0);
        ui.vertical(|ui| {
            if let Some(layer) = l.layers.get_mut(s.layer) {
                properties(ui, s, layer, layout);
            } else {
                ui.label(title("Lights off"));
                ui.label(soft("There are no layers, so every light is dark. Add one to begin."));
            }
        });
    });
    if release {
        c.lighting = None;
    }
}

fn layers(ui: &mut Ui, s: &mut LightUi, l: &mut Lighting) {
    ui.set_width(250.0);
    ui.horizontal(|ui| {
        ui.label(title("Layers"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let add = icon_button(ui, Icon::Plus, "Add layer");
            egui::Popup::menu(&add).show(|ui| {
                for name in Effect::NAMES {
                    if ui.button(name).clicked() {
                        let effect = Effect::preset(name, &[]).expect("known effect");
                        l.layers.push(Layer::new(effect));
                        s.layer = l.layers.len() - 1;
                    }
                }
            });
        });
    });
    // Top of the list is the top of the stack.
    let mut swap = None;
    let mut remove = None;
    let n = l.layers.len();
    for i in (0..n).rev() {
        let on = i == s.layer;
        let layer = &mut l.layers[i];
        egui::Frame::new()
            .fill(if on { ACCENT_TINT } else { WELL })
            .stroke(egui::Stroke::new(1.0, if on { ACCENT } else { LINE }))
            .corner_radius(RADIUS)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.checkbox(&mut layer.enabled, "").on_hover_text("Show this layer");
                    let scope = match (&layer.effect, &layer.only) {
                        (Effect::Paint { leds }, _) => format!("{} painted", leds.len()),
                        (_, Some(set)) => format!("{} lights", set.len()),
                        _ => String::new(),
                    };
                    let label = (layer.effect.name(), soft(scope).small(), egui::Atom::grow());
                    let name = egui::Button::new(label).frame(false).min_size(egui::vec2(116.0, 28.0));
                    if ui.add(name).clicked() {
                        s.layer = i;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Cross, "Delete layer").clicked() {
                            remove = Some(i);
                        }
                        ui.add_enabled_ui(i > 0, |ui| {
                            if icon_button(ui, Icon::Down, "Move down").clicked() {
                                swap = Some((i, i - 1));
                            }
                        });
                        ui.add_enabled_ui(i + 1 < n, |ui| {
                            if icon_button(ui, Icon::Up, "Move up").clicked() {
                                swap = Some((i, i + 1));
                            }
                        });
                    });
                });
            });
    }
    if let Some((a, b)) = swap {
        l.layers.swap(a, b);
        s.layer = b;
    }
    if let Some(i) = remove {
        l.layers.remove(i);
        s.layer = s.layer.min(l.layers.len().saturating_sub(1));
    }
}

fn properties(ui: &mut Ui, s: &mut LightUi, layer: &mut Layer, layout: &Layout) {
    row(ui, "Effect", |ui| {
        egui::ComboBox::from_id_salt("effect").selected_text(layer.effect.name()).show_ui(ui, |ui| {
            for name in Effect::NAMES {
                if ui.selectable_label(layer.effect.name() == name, name).clicked()
                    && layer.effect.name() != name
                {
                    layer.effect =
                        Effect::preset(name, &layer.effect.colors()).expect("known effect");
                }
            }
        });
    });
    match &mut layer.effect {
        Effect::Solid { color } => {
            row(ui, "Colour", |ui| swatch(ui, color, "Colour"));
        }
        Effect::Cycle { speed: v } => speed(ui, v),
        Effect::Breathe { colors, speed: v } => {
            row(ui, "Colours", |ui| palette(ui, colors));
            speed(ui, v);
        }
        Effect::Wave { colors, speed: v, angle: a, width } => {
            row(ui, "Colours", |ui| palette(ui, colors));
            speed(ui, v);
            angle(ui, a);
            row(ui, "Width", |ui| ui.add(Slider::new(width, 0.2..=3.0).fixed_decimals(1)));
        }
        Effect::Gradient { colors, angle: a } => {
            row(ui, "Colours", |ui| palette(ui, colors));
            angle(ui, a);
        }
        Effect::Ripple { colors, speed: v, width } => {
            row(ui, "Colours", |ui| palette(ui, colors));
            speed(ui, v);
            row(ui, "Width", |ui| ui.add(Slider::new(width, 0.2..=3.0).fixed_decimals(1)));
        }
        Effect::Twinkle { colors, speed: v, density } => {
            row(ui, "Colours", |ui| palette(ui, colors));
            speed(ui, v);
            row(ui, "Amount", |ui| percent(ui, density));
        }
        Effect::Paint { leds } => {
            row(ui, "Brush", |ui| {
                segmented(ui, &mut s.erase, &[(false, "Paint"), (true, "Erase")]);
                if !s.erase {
                    swatch(ui, &mut s.brush, "Brush colour");
                }
                if ui.button("Fill all").clicked() {
                    leds.extend(layout.leds.iter().map(|l| (l.name.clone(), s.brush)));
                }
                if ui.add_enabled(!leds.is_empty(), egui::Button::new("Clear")).clicked() {
                    leds.clear();
                }
            });
            ui.label(soft("Click or drag across the drawing above."));
        }
    }
    row(ui, "Strength", |ui| percent(ui, &mut layer.opacity));
    row(ui, "Mix with below", |ui| {
        segmented(ui, &mut layer.blend, &[(Blend::Cover, "Cover"), (Blend::Add, "Add light")]);
    });
    if matches!(layer.effect, Effect::Paint { .. }) || layout.leds.len() < 2 {
        return;
    }
    row(ui, "Applies to", |ui| {
        match &layer.only {
            None => ui.label("Whole device"),
            Some(set) => ui.label(format!("{} of {} lights", set.len(), layout.leds.len())),
        };
        if !s.picked.is_empty() {
            if primary(ui, &format!("Limit to {} picked", s.picked.len())).clicked() {
                layer.only = Some(std::mem::take(&mut s.picked));
            }
            if ui.button("Unpick").clicked() {
                s.picked.clear();
            }
        } else if let Some(set) = layer.only.clone() {
            if ui.button("Use whole device").clicked() {
                layer.only = None;
            }
            if ui.button("Pick these").clicked() {
                s.picked = set;
            }
        } else {
            ui.label(soft("Drag on the drawing to pick lights"));
        }
    });
}

fn percent(ui: &mut Ui, v: &mut f32) {
    let mut pct = (*v * 100.0).round();
    if ui.add(Slider::new(&mut pct, 0.0..=100.0).integer().suffix("%")).changed() {
        *v = pct / 100.0;
    }
}

fn speed(ui: &mut Ui, v: &mut f32) {
    row(ui, "Speed", |ui| {
        ui.add(Slider::new(v, 0.0..=2.0).fixed_decimals(2).suffix(" per s"));
    });
}

fn angle(ui: &mut Ui, v: &mut f32) {
    row(ui, "Direction", |ui| {
        ui.add(Slider::new(v, 0.0..=360.0).integer().suffix("°"));
    });
}

/// Shows the on/off state in one line for the caller's header.
pub fn headline(c: &DeviceConfig) -> String {
    match &c.lighting {
        None => "Showing the device's stored effect".into(),
        Some(l) => match l.layers.iter().rev().find(|x| x.enabled) {
            None => "Lights off".into(),
            Some(_) if l.layers.len() > 1 => format!("{} layers", l.layers.len()),
            Some(one) => one.effect.name().into(),
        },
    }
}
