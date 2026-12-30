//! Live lighting frames. Each function takes the hardware colour buffer,
//! indexed by [`Led::slot`](crate::layout::Led::slot).

use super::{dart, Protocol, Report};
use crate::{layout::Layout, Rgb};

/// Reports that show `frame` (one colour per LED, in layout order).
pub fn frame(protocol: Protocol, layout: &Layout, frame: &[Rgb]) -> Vec<Report> {
    let size = layout.leds.iter().map(|l| l.slot + 1).max().unwrap_or(0);
    let mut slots = vec![Rgb::BLACK; size];
    for (led, color) in layout.leds.iter().zip(frame) {
        slots[led.slot] = *color;
    }
    match protocol {
        Protocol::Stream { packets, announce } => stream(&slots, packets, announce),
        Protocol::OriginsCore => origins_core(&slots),
        Protocol::Haste => haste(&slots),
        Protocol::Surge => surge(&slots),
        Protocol::LegacyMouse => legacy_mouse(&slots),
        Protocol::Microphone => microphone(&slots),
        Protocol::Dart => dart::live_colors(&slots),
        Protocol::Hidpp
        | Protocol::CloudIIIWired
        | Protocol::CloudII
        | Protocol::CloudIII
        | Protocol::CloudIII0fcc
        | Protocol::CloudIIIS
        | Protocol::Stinger3
        | Protocol::Universal(_)
        | Protocol::QuadCast2S
        | Protocol::CloudAlpha
        | Protocol::CloudFlight => {
            Vec::new()
        }
    }
}

/// `04 F2` tells the controller that live colour data follows.
fn begin_live() -> Vec<u8> {
    let mut b = vec![0u8; 65];
    b[1] = 0x04;
    b[2] = 0xf2;
    b
}

fn cell(buf: &mut [u8], at: usize, c: Rgb) {
    buf[at..at + 4].copy_from_slice(&[0x81, c.0, c.1, c.2]);
}

fn stream(slots: &[Rgb], packets: usize, announce: Option<u8>) -> Vec<Report> {
    let mut begin = begin_live();
    begin[9] = announce.unwrap_or(0);
    let mut out = vec![Report::feature(begin)];
    for p in 0..packets {
        let mut b = vec![0u8; 65];
        for i in 0..16 {
            cell(&mut b, 1 + i * 4, slots.get(p * 16 + i).copied().unwrap_or_default());
        }
        out.push(Report::feature(b));
    }
    out
}

/// The TKL board takes planar data: blocks of 48 bytes hold 12 LEDs as green,
/// red and blue planes of 16 bytes, each plane two runs of six plus padding.
fn origins_core(slots: &[Rgb]) -> Vec<Report> {
    const LEDS: usize = 94;
    const BYTES: usize = 380;
    let mut planes = [0u8; BYTES];
    for (i, c) in slots.iter().take(LEDS).enumerate() {
        let at = (i / 12) * 48 + ((i / 6) % 2) * 8 + i % 6;
        planes[at] = c.1;
        planes[at + 16] = c.0;
        planes[at + 32] = c.2;
    }
    planes
        .chunks(60)
        .enumerate()
        .map(|(seq, chunk)| {
            let mut b = vec![0u8; 5 + chunk.len()];
            b[1] = 0xa2;
            b[2] = seq as u8;
            b[4] = chunk.len() as u8;
            b[5..].copy_from_slice(chunk);
            Report::output(b)
        })
        .collect()
}

fn haste(slots: &[Rgb]) -> Vec<Report> {
    let mut begin = begin_live();
    begin[8] = 0x02;
    let mut b = vec![0u8; 65];
    cell(&mut b, 1, slots[0]);
    b[8] = 0x02;
    vec![Report::feature(begin), Report::feature(b)]
}

fn legacy_mouse(slots: &[Rgb]) -> Vec<Report> {
    let mut b = vec![0u8; 264];
    b[0] = 0x07;
    b[1] = 0x0a;
    for (i, c) in slots.iter().take(2).enumerate() {
        b[2 + i * 3..5 + i * 3].copy_from_slice(&[c.0, c.1, c.2]);
    }
    b[8] = 0xa0;
    vec![Report::feature(b).settle(10)]
}

fn surge(slots: &[Rgb]) -> Vec<Report> {
    let mut b = vec![0u8; 264];
    b[0] = 0x07;
    b[1] = 0x14;
    b[3] = 0xa0;
    for (i, c) in slots.iter().take(32).enumerate() {
        b[0x08 + i] = c.0;
        b[0x28 + i] = c.1;
        b[0x48 + i] = c.2;
    }
    let logo = slots[32];
    b[0x6c..0x6f].copy_from_slice(&[logo.0, logo.1, logo.2]);
    vec![Report::feature(b)]
}

fn microphone(slots: &[Rgb]) -> Vec<Report> {
    let mut colors = vec![0u8; 65];
    cell(&mut colors, 1, slots[0]);
    cell(&mut colors, 5, slots[1]);
    let mut show = begin_live();
    show[9] = 0x01;
    vec![Report::feature(colors).settle(15), Report::feature(show).settle(15)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog, protocol::ReportKind};

    fn lit(slug: &str, led: &str, c: Rgb) -> Vec<Report> {
        let m = catalog::by_slug(slug).unwrap();
        let mut f = vec![Rgb::BLACK; m.layout().leds.len()];
        f[m.layout().index_of(led).unwrap()] = c;
        frame(m.protocol, m.layout(), &f)
    }

    #[test]
    fn origins_puts_each_key_in_its_slot() {
        let r = lit("alloy-origins", "NumEnter", Rgb(1, 2, 3));
        assert_eq!(r.len(), 10);
        assert_eq!(&r[0].bytes[..10], &[0, 4, 0xf2, 0, 0, 0, 0, 0, 0, 9]);
        // Slot 125 = packet 7, cell 13.
        assert_eq!(&r[8].bytes[1 + 13 * 4..5 + 13 * 4], &[0x81, 1, 2, 3]);
        assert!(r.iter().all(|r| r.bytes.len() == 65 && r.kind == ReportKind::Feature));
    }

    #[test]
    fn core_uses_planar_green_red_blue() {
        // 'Right' is LED 92: block 7, second run, position 2 => byte 346.
        let r = lit("alloy-origins-core", "Right", Rgb(10, 20, 30));
        assert_eq!(r.len(), 7);
        let data: Vec<u8> = r.iter().flat_map(|r| r.bytes[5..].to_vec()).collect();
        assert_eq!(data.len(), 380);
        assert_eq!((data[346], data[362], data[378]), (20, 10, 30));
        assert_eq!(&r[6].bytes[..5], &[0, 0xa2, 6, 0, 20]);
    }

    #[test]
    fn every_lit_model_produces_frames() {
        for m in catalog::MODELS.iter().filter(|m| m.has_lights()) {
            let f = vec![Rgb::WHITE; m.layout().leds.len()];
            assert!(!frame(m.protocol, m.layout(), &f).is_empty(), "{}", m.slug);
        }
    }

    #[test]
    fn raid_and_surge_layouts() {
        let r = lit("pulsefire-raid", "Wheel", Rgb(7, 8, 9));
        assert_eq!(&r[0].bytes[..9], &[7, 0x0a, 0, 0, 0, 7, 8, 9, 0xa0]);
        let s = lit("pulsefire-surge", "Logo", Rgb(7, 8, 9));
        assert_eq!(&s[0].bytes[0x6c..0x6f], &[7, 8, 9]);
    }
}
