//! The lighting engine: a stack of layers rendered to one colour per LED.
//!
//! Rendering is a pure function of the lighting setup and the clock, so the
//! preview on screen and the frame on the hardware are always the same thing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    color::{sample_line, sample_loop},
    layout::Layout,
    Rgb,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Effect {
    Solid { color: Rgb },
    /// Fades each colour in and out in turn.
    Breathe { colors: Vec<Rgb>, speed: f32 },
    /// Every LED moves round the colour wheel together.
    Cycle { speed: f32 },
    /// Colours travel across the device. `angle` is in degrees, 0 = rightwards.
    Wave { colors: Vec<Rgb>, speed: f32, angle: f32, width: f32 },
    /// A still blend from the first colour to the last.
    Gradient { colors: Vec<Rgb>, angle: f32 },
    /// Rings spreading from the middle.
    Ripple { colors: Vec<Rgb>, speed: f32, width: f32 },
    /// LEDs light at random and fade away.
    Twinkle { colors: Vec<Rgb>, speed: f32, density: f32 },
    /// Individually painted LEDs, by name.
    Paint { leds: BTreeMap<String, Rgb> },
}

impl Effect {
    pub const NAMES: [&'static str; 8] =
        ["Solid", "Breathe", "Cycle", "Wave", "Gradient", "Ripple", "Twinkle", "Paint"];

    pub fn name(&self) -> &'static str {
        Self::NAMES[self.ordinal()]
    }

    pub fn ordinal(&self) -> usize {
        match self {
            Effect::Solid { .. } => 0,
            Effect::Breathe { .. } => 1,
            Effect::Cycle { .. } => 2,
            Effect::Wave { .. } => 3,
            Effect::Gradient { .. } => 4,
            Effect::Ripple { .. } => 5,
            Effect::Twinkle { .. } => 6,
            Effect::Paint { .. } => 7,
        }
    }

    pub fn is_animated(&self) -> bool {
        !matches!(self, Effect::Solid { .. } | Effect::Gradient { .. } | Effect::Paint { .. })
    }

    pub fn colors(&self) -> Vec<Rgb> {
        match self {
            Effect::Solid { color } => vec![*color],
            Effect::Breathe { colors, .. }
            | Effect::Wave { colors, .. }
            | Effect::Gradient { colors, .. }
            | Effect::Ripple { colors, .. }
            | Effect::Twinkle { colors, .. } => colors.clone(),
            Effect::Cycle { .. } | Effect::Paint { .. } => Vec::new(),
        }
    }

    /// An effect of the named kind with sensible settings, keeping `colors`
    /// where the kind uses them.
    pub fn preset(name: &str, colors: &[Rgb]) -> Option<Effect> {
        let given = |fallback: &[Rgb]| {
            if colors.is_empty() { fallback.to_vec() } else { colors.to_vec() }
        };
        let tide = [Rgb(0, 214, 170), Rgb(20, 80, 255), Rgb(150, 40, 255)];
        Some(match name.to_ascii_lowercase().as_str() {
            "solid" => Effect::Solid { color: given(&[Rgb(0, 214, 170)])[0] },
            "breathe" => Effect::Breathe { colors: given(&tide[..1]), speed: 0.25 },
            "cycle" => Effect::Cycle { speed: 0.1 },
            "wave" => Effect::Wave { colors: given(&tide), speed: 0.25, angle: 0.0, width: 1.0 },
            "gradient" => Effect::Gradient { colors: given(&tide), angle: 0.0 },
            "ripple" => Effect::Ripple { colors: given(&tide), speed: 0.4, width: 0.6 },
            "twinkle" => Effect::Twinkle { colors: given(&tide), speed: 0.6, density: 0.35 },
            "paint" => Effect::Paint { leds: BTreeMap::new() },
            _ => return None,
        })
    }

    /// Colour and coverage of one LED at `t` seconds; `None` leaves the layers
    /// below visible.
    fn shade(&self, led: &LedPos, t: f32) -> Option<(Rgb, f32)> {
        let opaque = |c| Some((c, 1.0));
        match self {
            Effect::Solid { color } => opaque(*color),
            Effect::Breathe { colors, speed } => {
                let phase = t * speed;
                let color = *colors.get((phase as usize).checked_rem(colors.len())?)?;
                // Raised cosine: dark at both ends of the breath, no hard edge.
                let level = 0.5 - 0.5 * (phase.fract() * std::f32::consts::TAU).cos();
                opaque(color.scale(level))
            }
            Effect::Cycle { speed } => opaque(Rgb::from_hue(t * speed)),
            Effect::Wave { colors, speed, angle, width } => {
                opaque(sample_loop(colors, led.along(*angle) / width.max(0.05) - t * speed))
            }
            Effect::Gradient { colors, angle } => opaque(sample_line(colors, led.along(*angle))),
            Effect::Ripple { colors, speed, width } => {
                opaque(sample_loop(colors, led.radius / width.max(0.05) - t * speed))
            }
            Effect::Twinkle { colors, speed, density } => {
                if colors.is_empty() {
                    return None;
                }
                // Each LED runs its own clock, and rolls a new die every beat.
                let clock = t * speed + hash(led.seed, 0) * 7.0;
                let beat = clock as u32;
                if hash(led.seed, beat.wrapping_add(1)) > *density {
                    return None;
                }
                let pick = (hash(led.seed, beat ^ 0x5bd1) * colors.len() as f32) as usize;
                let fade = 1.0 - clock.fract();
                Some((colors[pick.min(colors.len() - 1)], fade * fade))
            }
            Effect::Paint { leds } => leds.get(led.name).map(|c| (*c, 1.0)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Blend {
    #[default]
    Cover,
    Add,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default)]
    pub blend: Blend,
    /// LEDs this layer touches; `None` means all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<BTreeSet<String>>,
    pub effect: Effect,
}

fn yes() -> bool {
    true
}
fn one() -> f32 {
    1.0
}

impl Layer {
    pub fn new(effect: Effect) -> Self {
        Layer { enabled: true, opacity: 1.0, blend: Blend::Cover, only: None, effect }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lighting {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    #[serde(default = "one")]
    pub brightness: f32,
    /// Bottom layer first.
    #[serde(default)]
    pub layers: Vec<Layer>,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting { off: false, brightness: 1.0, layers: Vec::new() }
    }
}

impl Lighting {
    pub fn single(effect: Effect) -> Self {
        Lighting { layers: vec![Layer::new(effect)], ..Self::default() }
    }

    pub fn is_animated(&self) -> bool {
        !self.off && self.layers.iter().any(|l| l.enabled && l.effect.is_animated())
    }

    /// One colour per LED, in layout order.
    pub fn render(&self, layout: &Layout, t: f32) -> Vec<Rgb> {
        if self.off {
            return vec![Rgb::BLACK; layout.leds.len()];
        }
        layout
            .leds
            .iter()
            .enumerate()
            .map(|(i, led)| {
                let pos = LedPos::new(layout, i);
                let mut out = Rgb::BLACK;
                for layer in self.layers.iter().filter(|l| l.enabled) {
                    if layer.only.as_ref().is_some_and(|set| !set.contains(&led.name)) {
                        continue;
                    }
                    if let Some((color, cover)) = layer.effect.shade(&pos, t) {
                        let k = cover * layer.opacity.clamp(0.0, 1.0);
                        out = match layer.blend {
                            Blend::Cover => out.mix(color, k),
                            Blend::Add => out.plus(color.scale(k)),
                        };
                    }
                }
                out.scale(self.brightness)
            })
            .collect()
    }
}

struct LedPos<'a> {
    name: &'a str,
    /// Centre of the LED relative to the middle of the device, scaled so the
    /// longer side spans -0.5..0.5.
    x: f32,
    y: f32,
    half: (f32, f32),
    radius: f32,
    seed: u32,
}

impl<'a> LedPos<'a> {
    fn new(layout: &'a Layout, i: usize) -> Self {
        let led = &layout.leds[i];
        let (cx, cy) = led.center();
        let long = layout.width.max(layout.height);
        let (x, y) = ((cx - layout.width / 2.0) / long, (cy - layout.height / 2.0) / long);
        LedPos {
            name: &led.name,
            x,
            y,
            half: (layout.width / long / 2.0, layout.height / long / 2.0),
            radius: x.hypot(y) * 2.0,
            seed: i as u32,
        }
    }

    /// Position along a direction, 0 at the near edge and 1 at the far edge.
    fn along(&self, degrees: f32) -> f32 {
        let (s, c) = degrees.to_radians().sin_cos();
        let reach = (self.half.0 * c).abs() + (self.half.1 * s).abs();
        (self.x * c + self.y * s) / (2.0 * reach) + 0.5
    }
}

/// Cheap integer hash to 0..1.
fn hash(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9e37_79b9) ^ b.wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0xc2b2_ae35);
    h = (h ^ (h >> 13)).wrapping_mul(0x27d4_eb2f);
    ((h ^ (h >> 16)) & 0xff_ffff) as f32 / 0x100_0000 as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::LayoutId;

    #[test]
    fn layers_stack_and_respect_masks() {
        let layout = LayoutId::Origins60.get();
        let mut lighting = Lighting::single(Effect::Solid { color: Rgb(0, 0, 200) });
        let mut top = Layer::new(Effect::Solid { color: Rgb(200, 0, 0) });
        top.only = Some(["W".to_string()].into());
        top.opacity = 0.5;
        lighting.layers.push(top);
        let frame = lighting.render(layout, 0.0);
        assert_eq!(frame[layout.index_of("W").unwrap()], Rgb(100, 0, 100));
        assert_eq!(frame[layout.index_of("A").unwrap()], Rgb(0, 0, 200));
        lighting.brightness = 0.5;
        assert_eq!(lighting.render(layout, 0.0)[0], Rgb(0, 0, 100));
    }

    #[test]
    fn gradient_spans_the_device_at_any_angle() {
        let layout = LayoutId::Origins.get();
        for angle in [0.0, 45.0, 90.0, 200.0] {
            for i in 0..layout.leds.len() {
                let a = LedPos::new(layout, i).along(angle);
                assert!((0.0..=1.0).contains(&a), "{angle} {a}");
            }
        }
    }

    #[test]
    fn every_effect_renders_even_with_no_colours() {
        for name in Effect::NAMES {
            let mut e = Effect::preset(name, &[]).unwrap();
            assert_eq!(e.name(), name);
            if let Effect::Breathe { colors, .. }
            | Effect::Wave { colors, .. }
            | Effect::Gradient { colors, .. }
            | Effect::Ripple { colors, .. }
            | Effect::Twinkle { colors, .. } = &mut e
            {
                colors.clear();
            }
            for t in [0.0, 0.5, 100.0, 90_000.0] {
                let n = LayoutId::MatTwenty.get();
                assert_eq!(Lighting::single(e.clone()).render(n, t).len(), n.leds.len());
            }
        }
    }
}
