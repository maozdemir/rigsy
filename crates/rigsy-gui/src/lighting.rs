mod layers;
mod properties;

use std::collections::BTreeSet;

use eframe::egui::Ui;
use rigsy_core::{
    effects::{Effect, Layer, Lighting},
    layout::Layout,
    profile::DeviceConfig,
    Rgb,
};

use crate::{
    stage::Touch,
    ui::parts::{
        button,
        device_controls::{disclosure, setting},
        main_button, section_heading,
    },
};

pub struct LightUi {
    pub layer: usize,
    pub picked: BTreeSet<String>,
    pub brush: Rgb,
    pub erase: bool,
}

impl Default for LightUi {
    fn default() -> Self {
        LightUi {
            layer: 0,
            picked: BTreeSet::new(),
            brush: Rgb(255, 150, 0),
            erase: false,
        }
    }
}

impl LightUi {
    fn current<'a>(&self, c: &'a DeviceConfig) -> Option<&'a Layer> {
        c.lighting.as_ref()?.layers.get(self.layer)
    }

    pub fn painting(&self, c: &DeviceConfig) -> bool {
        matches!(
            self.current(c),
            Some(Layer {
                effect: Effect::Paint { .. },
                ..
            })
        )
    }

    /// Applies a click or drag on the device drawing.
    pub fn touch(&mut self, c: &mut DeviceConfig, t: Touch, extend: bool) {
        let paint = c.lighting.as_mut().and_then(|lighting| {
            match &mut lighting.layers.get_mut(self.layer)?.effect {
                Effect::Paint { leds } => Some((leds, &mut lighting.off)),
                _ => None,
            }
        });
        if let Some((leds, off)) = paint {
            let (Touch::Hit(names) | Touch::Box(names)) = t;
            for n in names {
                let changed = if self.erase {
                    leds.remove(&n).is_some()
                } else {
                    leds.insert(n, self.brush) != Some(self.brush)
                };
                if changed {
                    *off = false;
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
        (
            "Tide",
            "Blue-green colours rolling sideways",
            p("wave", &[]),
        ),
        (
            "Embers",
            "Warm sparks that glow and fade",
            p("twinkle", &[Rgb(255, 60, 0), Rgb(255, 150, 20)]),
        ),
        (
            "Spectrum",
            "The whole device moving through the colour wheel",
            p("cycle", &[]),
        ),
        (
            "Reading lamp",
            "One steady warm white",
            p("solid", &[Rgb(255, 180, 107)]),
        ),
    ]
}

pub fn show(ui: &mut Ui, s: &mut LightUi, c: &mut DeviceConfig, layout: &Layout) {
    section_heading(ui, "Lighting");
    let Some(lighting) = &mut c.lighting else {
        c.lighting = stored_effect(ui);
        s.layer = 0;
        return;
    };
    if !lights_on(lighting)
        && setting(ui, "Lights off", "", |ui| {
            main_button(ui, "Turn on").clicked()
        })
    {
        turn_on_lights(lighting);
    }
    let before = lighting.off.then(|| lighting.clone());
    s.layer = s.layer.min(lighting.layers.len().saturating_sub(1));
    if let Some(layer) = lighting.layers.get_mut(s.layer) {
        ui.push_id(s.layer, |ui| {
            properties::show(ui, s, layer, layout, &mut lighting.brightness)
        });
    }
    disclosure(ui, "Layers", |ui| layers::show(ui, s, lighting));
    if before.is_some_and(|before| before != *lighting) {
        lighting.off = false;
    }
    if setting(
        ui,
        "Stored effect",
        "Let the device show its stored effect.",
        |ui| button(ui, "Release lights").clicked(),
    ) {
        c.lighting = None;
    }
}

pub(super) fn lights_on(lights: &Lighting) -> bool {
    !lights.off && lights.layers.iter().any(|layer| layer.enabled)
}

pub(super) fn turn_on_lights(lights: &mut Lighting) {
    if lights.layers.is_empty() {
        lights.layers = default_lights().layers;
    } else if !lights.layers.iter().any(|layer| layer.enabled) {
        for layer in &mut lights.layers {
            layer.enabled = true;
        }
    }
    lights.off = false;
}

pub(super) fn default_lights() -> Lighting {
    Lighting::single(Effect::Solid {
        color: Rgb(255, 180, 107),
    })
}

fn stored_effect(ui: &mut Ui) -> Option<Lighting> {
    ui.weak("The device is showing its own stored effect. Choose an effect to take over.");
    let mut lighting = None;
    for (name, description, effect) in starters() {
        if setting(ui, name, description, |ui| {
            main_button(ui, "Use effect").clicked()
        }) {
            lighting = Some(Lighting::single(effect));
        }
    }
    lighting
}

/// Shows the on/off state in one line for the caller's header.
pub fn headline(c: &DeviceConfig) -> String {
    match &c.lighting {
        None => "Showing the device's stored effect".into(),
        Some(l) if l.off => "Lights off".into(),
        Some(l) => match l.layers.iter().rev().find(|x| x.enabled) {
            None => "Lights off".into(),
            Some(_) if l.layers.len() > 1 => format!("{} layers", l.layers.len()),
            Some(one) => one.effect.name().into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput, Role};
    use rigsy_core::layout::LayoutId;

    #[test]
    fn simple_lighting_has_an_all_lights_action_and_collapsed_layers() {
        let ctx = Context::default();
        crate::ui::install(&ctx);
        ctx.enable_accesskit();
        let mut config = DeviceConfig {
            lighting: Some(Lighting::single(Effect::Solid { color: Rgb::WHITE })),
            ..Default::default()
        };
        let mut light = LightUi::default();
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            show(ui, &mut light, &mut config, LayoutId::Origins.get());
        });
        output.textures_delta.clear();
        let tree = output.platform_output.accesskit_update.unwrap();
        for label in ["All lights", "Layers"] {
            assert!(
                tree.nodes.iter().any(|(_, node)| {
                    node.role() == Role::Button && node.label() == Some(label)
                }),
                "missing action: {label}"
            );
        }
        assert!(!tree
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Add layer")));
    }
}
