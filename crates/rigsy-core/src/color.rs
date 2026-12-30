use std::{fmt, str::FromStr};

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

/// A 24-bit colour as sent to the hardware. Serialised as `#rrggbb`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);

    /// Linear blend from `self` to `other`; `t` is clamped to 0..=1.
    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb(ch(self.0, other.0), ch(self.1, other.1), ch(self.2, other.2))
    }

    pub fn scale(self, k: f32) -> Rgb {
        Rgb::BLACK.mix(self, k)
    }

    /// Channel-wise saturating sum, for additive layers.
    pub fn plus(self, o: Rgb) -> Rgb {
        Rgb(
            self.0.saturating_add(o.0),
            self.1.saturating_add(o.1),
            self.2.saturating_add(o.2),
        )
    }

    /// Fully saturated colour for a hue in turns (0..1 wraps).
    pub fn from_hue(turns: f32) -> Rgb {
        let h = turns.rem_euclid(1.0) * 6.0;
        let x = 1.0 - (h % 2.0 - 1.0).abs();
        let (r, g, b) = match h as u32 {
            0 => (1.0, x, 0.0),
            1 => (x, 1.0, 0.0),
            2 => (0.0, 1.0, x),
            3 => (0.0, x, 1.0),
            4 => (x, 0.0, 1.0),
            _ => (1.0, 0.0, x),
        };
        let c = |v: f32| (v * 255.0).round() as u8;
        Rgb(c(r), c(g), c(b))
    }
}

/// Samples a palette as a closed loop, so the last colour flows into the first.
pub fn sample_loop(palette: &[Rgb], t: f32) -> Rgb {
    match palette {
        [] => Rgb::BLACK,
        [only] => *only,
        _ => {
            let pos = t.rem_euclid(1.0) * palette.len() as f32;
            let i = pos as usize % palette.len();
            palette[i].mix(palette[(i + 1) % palette.len()], pos.fract())
        }
    }
}

/// Samples a palette from first to last colour, clamping at both ends.
pub fn sample_line(palette: &[Rgb], t: f32) -> Rgb {
    match palette {
        [] => Rgb::BLACK,
        [only] => *only,
        _ => {
            let pos = t.clamp(0.0, 1.0) * (palette.len() - 1) as f32;
            let i = (pos as usize).min(palette.len() - 2);
            palette[i].mix(palette[i + 1], pos - i as f32)
        }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

impl FromStr for Rgb {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let hex = s.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("\"{s}\" is not a colour; use six hex digits such as #ff8800"));
        }
        let v = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
        Ok(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints_hex() {
        assert_eq!("#Ff8800".parse::<Rgb>().unwrap(), Rgb(255, 136, 0));
        assert_eq!(Rgb(1, 2, 255).to_string(), "#0102ff");
        assert!("#fff".parse::<Rgb>().is_err());
        assert!("ééé".parse::<Rgb>().is_err());
    }

    #[test]
    fn palettes_wrap_and_clamp() {
        let p = [Rgb::BLACK, Rgb::WHITE];
        assert_eq!(sample_loop(&p, 0.0), sample_loop(&p, 1.0));
        assert_eq!(sample_line(&p, 2.0), Rgb::WHITE);
        assert_eq!(sample_line(&p, -1.0), Rgb::BLACK);
    }
}
