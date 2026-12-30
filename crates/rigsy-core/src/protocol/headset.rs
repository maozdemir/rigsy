//! Wireless headsets: battery, microphone and sidetone.
//!
//! Five families with the same ideas and different framing. A [`Setting`] is
//! something Rigsy can change; a [`Reading`] is something it learned.

use super::{quadcast::{self, PolarPattern}, universal, Protocol, Report, ReportKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    MicMuted(bool),
    Sidetone(bool),
    SidetoneVolume(u8),
    /// Minutes of silence before the headset turns off; 0 = never.
    AutoOff(u8),
    VoicePrompts(bool),
    Filters(u8),
    Polar(PolarPattern),
    MonitorBalance(u8),
    /// One equaliser band, in hundredths of a decibel.
    Band { band: u8, gain: i16 },
}

/// Equaliser gains in decibels, lowest band first.
pub type Curve = [f32; 10];
/// Centre of each equaliser band.
pub const BANDS: [&str; 10] = [
    "32 Hz", "64 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz",
];
/// NGENUITY's own limit; not known to be safe beyond it.
pub const GAIN_MAX: f32 = 8.0;
pub const GAIN_STEP: f32 = 0.5;
pub const CURVES: [(&str, Curve); 5] = [
    ("Flat", [0.0; 10]),
    ("More bass", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Clear voices", [-4.0, -3.0, -1.0, 0.0, 2.0, 4.0, 4.0, 3.0, 0.0, -1.0]),
    ("Footsteps", [-5.0, -4.0, -2.0, 0.0, 1.0, 2.0, 4.0, 5.0, 3.0, 0.0]),
    ("Softer highs", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -3.0, -5.0, -6.0]),
];

/// Name of the ready-made curve, or "Custom".
pub fn curve_name(c: &Curve) -> &'static str {
    CURVES.iter().find(|(_, p)| p == c).map_or("Custom", |(n, _)| n)
}

/// The settings that move the equaliser from `old` to `new`. Headsets don't
/// report their curve, so an unknown `old` sends every band.
pub fn curve_changes(old: Option<&Curve>, new: &Curve) -> Vec<Setting> {
    (0..new.len())
        .filter(|i| old.is_none_or(|o| o[*i] != new[*i]))
        .map(|i| {
            let gain = (new[i].clamp(-GAIN_MAX, GAIN_MAX) * 100.0).round() as i16;
            Setting::Band { band: i as u8, gain }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Linked(bool),
    Battery(u8),
    Colour(u8),
    Charging(bool),
    MicMuted(bool),
    MicAttached(bool),
    Sidetone(bool),
    SidetoneVolume(u8),
    AutoOff(u8),
    AutoOffSeconds(u32),
    LowBattery,
    DeviceProfile(u8),
    VoicePrompts(bool),
    Surround(bool),
    UniversalStatus { firmware: u16, secondary_firmware: Option<u16>, features: u32 },
    Audio(universal::AudioBlock),
    AudioValue(universal::AudioField, u8),
    RefreshAudio,
    Polar(PolarPattern),
    MonitorBalance(u8),
    BalanceStatus(u8),
    BatteryDetails { charging: u8, temperature: i16, voltage: u16, low_threshold: u8 },
}

/// Which settings a family accepts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    pub mute: bool,
    pub sidetone: bool,
    pub sidetone_volume: bool,
    pub auto_off: bool,
    pub voice_prompts: bool,
    pub equalizer: bool,
}

pub fn abilities(p: Protocol) -> Abilities {
    match p {
        Protocol::CloudII => Abilities { sidetone: true, auto_off: true, ..Default::default() },
        Protocol::CloudIII | Protocol::CloudIII0fcc => Abilities {
            mute: true, sidetone: true, sidetone_volume: p == Protocol::CloudIII, auto_off: true, ..Default::default()
        },
        Protocol::CloudIIIWired => Abilities { sidetone: true, ..Default::default() },
        Protocol::QuadCast2S => Abilities { mute: true, ..Default::default() },
        Protocol::Universal(device) => Abilities { auto_off: device.wireless(), ..Default::default() },
        Protocol::Stinger3 => Abilities { sidetone: true, auto_off: true, ..Default::default() },
        Protocol::CloudIIIS => Abilities {
            mute: true, sidetone: true, auto_off: true, voice_prompts: true, equalizer: true,
            ..Default::default()
        },
        Protocol::CloudAlpha => Abilities {
            mute: true, sidetone: true, sidetone_volume: true, auto_off: true, voice_prompts: true,
            ..Default::default()
        },
        _ => Abilities::default(),
    }
}

fn cloud2(cmd: u8, value: u8) -> Vec<Report> {
    let mut prime = vec![0u8; 64];
    prime[0] = 0x06;
    let mut b = vec![0u8; 62];
    b[0] = 0x06;
    b[2] = 0x02;
    b[4] = 0x9a;
    b[7..11].copy_from_slice(&[0x68, 0x4a, 0x8e, 0x0a]);
    b[14] = 0xbb;
    b[15] = cmd;
    b[16] = value;
    vec![Report { kind: ReportKind::Prime, bytes: prime, settle_ms: 0 }, Report::output(b).settle(50)]
}

fn cloud3(cmd: u8, value: u8) -> Vec<Report> {
    let mut b = vec![0u8; 62];
    b[..3].copy_from_slice(&[0x66, cmd, value]);
    vec![Report::output(b).settle(20)]
}

/// `query` marks a question; without it the value is stored. The dongle can
/// lock up when written to in bursts, hence the long pause.
fn cloud3s(query: bool, cmd: u8, value: &[u8]) -> Vec<Report> {
    let mut b = vec![0u8; 64];
    b[..6].copy_from_slice(&[0x0c, 0x02, 0x03, query as u8, 0, cmd]);
    b[6..6 + value.len()].copy_from_slice(value);
    vec![Report::output(b).settle(50)]
}

fn wired(cmd: u8, value: u8) -> Vec<Report> {
    let mut bytes = vec![0; 64];
    bytes[..3].copy_from_slice(&[0x20, cmd, value]);
    vec![Report::feature(bytes).settle(10)]
}

fn alpha(cmd: u8, value: u8) -> Vec<Report> {
    let mut b = vec![0u8; 64];
    b[..4].copy_from_slice(&[0x21, 0xbb, cmd, value]);
    vec![Report::output(b).settle(20)]
}

/// Reports that change one setting; empty when the family has no such control.
pub fn set(p: Protocol, s: Setting) -> Vec<Report> {
    match (p, s) {
        (Protocol::QuadCast2S, setting) => quadcast::set(setting).into_iter().collect(),
        (Protocol::Universal(device), Setting::AutoOff(min)) if device.wireless() => {
            universal::auto_off(min).into_iter().collect()
        }
        (Protocol::CloudIIIWired, Setting::Sidetone(on)) => wired(0x86, on as u8),
        (Protocol::CloudII, Setting::Sidetone(on)) => cloud2(25, on as u8),
        (Protocol::CloudII, Setting::AutoOff(min)) => cloud2(24, min),
        (Protocol::CloudIII | Protocol::CloudIII0fcc, Setting::Sidetone(on)) => cloud3(1, on as u8),
        (Protocol::CloudIII | Protocol::CloudIII0fcc, Setting::AutoOff(min)) => cloud3(2, min),
        (Protocol::CloudIII | Protocol::CloudIII0fcc, Setting::MicMuted(on)) => cloud3(3, on as u8),
        (Protocol::CloudIII, Setting::SidetoneVolume(v)) => cloud3(5, v),
        (Protocol::CloudIIIS, Setting::MicMuted(on)) => cloud3s(false, 0x01, &[on as u8]),
        (Protocol::CloudIIIS, Setting::VoicePrompts(on)) => cloud3s(false, 0x0b, &[on as u8]),
        (Protocol::CloudIIIS | Protocol::Stinger3, Setting::Sidetone(on)) => cloud3s(false, 0x0d, &[on as u8]),
        (Protocol::CloudIIIS, Setting::AutoOff(min)) => {
            cloud3s(false, 0x4a, &(u16::from(min) * 60).to_be_bytes())
        }
        (Protocol::Stinger3, Setting::AutoOff(min @ (0 | 10 | 20 | 30))) => {
            cloud3s(false, 0x4a, &(u16::from(min) * 60).to_be_bytes())
        }
        // One band per report; the headset ignores any more.
        (Protocol::CloudIIIS, Setting::Band { band, gain }) if (band as usize) < BANDS.len() => {
            let [hi, lo] = gain.to_be_bytes();
            cloud3s(false, 0x5f, &[band, hi, lo])
        }
        (Protocol::CloudAlpha, Setting::Sidetone(on)) => alpha(16, on as u8),
        (Protocol::CloudAlpha, Setting::SidetoneVolume(v)) => alpha(17, v),
        (Protocol::CloudAlpha, Setting::AutoOff(min)) => alpha(18, min),
        (Protocol::CloudAlpha, Setting::VoicePrompts(on)) => alpha(19, on as u8),
        (Protocol::CloudAlpha, Setting::MicMuted(on)) => alpha(21, on as u8),
        _ => Vec::new(),
    }
}

/// Asks for the shell colour. It never changes, so one answer is enough.
pub fn ask_colour(p: Protocol) -> Vec<Report> {
    match p {
        Protocol::CloudIIIS | Protocol::Stinger3 => cloud3s(true, 0x4d, &[]),
        Protocol::CloudIII | Protocol::CloudIII0fcc => cloud3(0x8f, 0),
        Protocol::CloudIIIWired => wired(0x04, 0),
        Protocol::Universal(_) => vec![universal::ask_status()],
        _ => Vec::new(),
    }
}

/// Reports that ask for everything the headset can tell us, except its colour.
pub fn ask_all(p: Protocol) -> Vec<Report> {
    match p {
        Protocol::CloudIIIWired => wired(0x06, 0),
        Protocol::Universal(device) => universal::questions(device),
        Protocol::QuadCast2S => quadcast::questions(),
        Protocol::CloudII => [1u8, 2, 3, 26].iter().flat_map(|c| cloud2(*c, 0)).collect(),
        Protocol::CloudIII | Protocol::CloudIII0fcc => [0x82, 0x89, 0x8a, 0x86, 0x84, 0x88, 0x85]
            .into_iter()
            .filter(|&cmd| cmd != 0x88 || p == Protocol::CloudIII)
            .flat_map(|cmd| cloud3(cmd, 0))
            .collect(),
        Protocol::CloudIIIS => {
            [0x02u8, 0x06, 0x48, 0x04, 0x16, 0x4b, 0x14].iter().flat_map(|c| cloud3s(true, *c, &[])).collect()
        }
        Protocol::Stinger3 => [2, 6, 4, 0x16, 0x4b].into_iter()
            .flat_map(|cmd| cloud3s(true, cmd, &[])).collect(),
        Protocol::CloudAlpha => {
            [3u8, 11, 12, 10, 8, 5, 6, 7, 9].iter().flat_map(|c| alpha(*c, 0)).collect()
        }
        Protocol::CloudFlight => {
            let mut b = vec![0u8; 64];
            b[..3].copy_from_slice(&[0x21, 0xff, 0x05]);
            vec![Report::output(b).settle(20)]
        }
        _ => Vec::new(),
    }
}

/// Cell voltage in millivolts against charge, for the Cloud Flight, which
/// reports voltage only. Read as "at least this many millivolts".
const FLIGHT_CURVE: [(u16, u8); 20] = [
    (3328, 5), (3584, 10), (3674, 15), (3704, 20), (3732, 25), (3744, 30), (3754, 35), (3764, 40),
    (3774, 45), (3784, 50), (3794, 55), (3804, 60), (3824, 65), (3840, 70), (3860, 75), (3890, 80),
    (3910, 85), (3940, 90), (3960, 95), (3970, 100),
];

pub fn decode(p: Protocol, m: &[u8]) -> Vec<Reading> {
    use Reading::*;
    let on = |b: u8| b == 1;
    match (p, m) {
        (Protocol::Universal(_), _) => universal::decode(m),
        (Protocol::QuadCast2S, _) => quadcast::decode(m).into_iter().collect(),
        (Protocol::CloudIIIWired, [0x20, 4, v, ..]) => vec![Colour(*v)],
        (Protocol::CloudIIIWired, [0x20, 6, v, ..]) => vec![Sidetone(on(*v))],
        (Protocol::CloudII, [0x0b, _, 0xbb, cmd, v, rest @ ..]) => match cmd {
            1 => vec![Linked(matches!(v, 1 | 4))],
            2 => rest.get(2).map(|b| Battery((*b).min(100))).into_iter().collect(),
            3 => vec![Charging(on(*v))],
            8 => vec![MicMuted(on(*v))],
            25 => vec![Sidetone(on(*v))],
            26 => vec![AutoOff(*v)],
            _ => vec![],
        },
        (Protocol::CloudII, [0x0a, _, dsp, ..]) => vec![Surround(dsp & 2 != 0)],
        (Protocol::CloudIII | Protocol::CloudIII0fcc, [0x66, cmd, v, rest @ ..]) => match cmd {
            134 | 10 => vec![MicMuted(on(*v))],
            130 | 11 => vec![Linked(on(*v))],
            138 | 12 => vec![Charging(on(*v))],
            137 | 13 => match rest {
                // Two zero bytes mean "no measurement yet", not an empty cell.
                [hi, level, ..] if *v != 0 || *hi != 0 => vec![Battery((*level).min(100))],
                _ => vec![],
            },
            133 => vec![AutoOff(*v)],
            132 => vec![Sidetone(on(*v))],
            136 if p == Protocol::CloudIII => vec![SidetoneVolume(*v)],
            0x8f if *v != 0xff => vec![Colour(if matches!(v, 0 | 2) { *v } else { 255 })],
            _ => vec![],
        },
        // An unreachable headset still answers the link question through its dongle.
        (Protocol::CloudIIIS | Protocol::Stinger3, [0x0c, 2, 3, _, _, 0x02, v, ..]) => vec![Linked(*v == 2)],
        // FF in the other answers means there is no reading.
        (Protocol::CloudIIIS | Protocol::Stinger3, [0x0c, 2, 3, _, _, cmd, v, rest @ ..]) if *v != 0xff => match cmd {
            0x04 => vec![MicMuted(on(*v))],
            0x06 => vec![Battery((*v).min(100))],
            0x14 if p == Protocol::CloudIIIS => vec![VoicePrompts(on(*v))],
            0x16 => vec![Sidetone(on(*v))],
            0x48 if p == Protocol::CloudIIIS => vec![Charging(on(*v))],
            0x4d => vec![Colour(*v)],
            0x4b => rest
                .first()
                .map(|lo| AutoOff((u16::from_be_bytes([*v, *lo]) / 60).min(255) as u8))
                .into_iter()
                .collect(),
            _ => vec![],
        },
        // Something changed on the headset itself.
        (Protocol::CloudIIIS | Protocol::Stinger3, [0x0d, _, _, _, kind, v, ..]) => match kind {
            1 => vec![Battery((*v).min(100))],
            3 => vec![MicMuted(on(*v))],
            5 => vec![Sidetone(on(*v))],
            9 if p == Protocol::Stinger3 => vec![MicAttached(on(*v))],
            10 if p == Protocol::CloudIIIS => vec![Charging(on(*v))],
            12 => vec![Linked(on(*v))],
            _ => vec![],
        },
        (Protocol::CloudIIIS, [0x05, keys, ..]) => vec![MicMuted(keys & 2 != 0)],
        (Protocol::CloudAlpha, [0x21, 0xbb, cmd, v, ..]) => match cmd {
            3 | 36 => vec![Linked(*v == 2)],
            11 | 37 => vec![Battery((*v).min(100))],
            12 | 38 => vec![Charging(on(*v))],
            10 | 21 | 35 => vec![MicMuted(on(*v))],
            8 => vec![MicAttached(on(*v))],
            5 | 16 | 34 => vec![Sidetone(on(*v))],
            6 | 17 => vec![SidetoneVolume(*v)],
            7 | 18 => vec![AutoOff(*v)],
            9 | 19 => vec![VoicePrompts(on(*v))],
            _ => vec![],
        },
        (Protocol::CloudFlight, [0x64, 1 | 3, ..]) => vec![Linked(true)],
        (Protocol::CloudFlight, [0x65, state, ..]) => vec![MicMuted(*state == 4)],
        (Protocol::CloudFlight, [0x21, 0xff, 0x05, hi, lo, ..]) => {
            let mv = u16::from_be_bytes([*hi, *lo]);
            // A charger holds the reading above what the cell can reach alone.
            if mv >= 0x1014 {
                vec![Linked(true), Charging(true)]
            } else {
                let pct = FLIGHT_CURVE.iter().rev().find(|(v, _)| mv >= *v).map_or(5, |c| c.1);
                vec![Linked(true), Charging(false), Battery(pct)]
            }
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests;
