//! Wireless headsets: battery, microphone and sidetone.
//!
//! Five families with the same ideas and different framing. A [`Setting`] is
//! something Rigsy can change; a [`Reading`] is something it learned.

use super::{Protocol, Report, ReportKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    MicMuted(bool),
    Sidetone(bool),
    SidetoneVolume(u8),
    /// Minutes of silence before the headset turns off; 0 = never.
    AutoOff(u8),
    VoicePrompts(bool),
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
    VoicePrompts(bool),
    Surround(bool),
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
        Protocol::CloudIII => Abilities {
            mute: true, sidetone: true, sidetone_volume: true, auto_off: true, ..Default::default()
        },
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

fn alpha(cmd: u8, value: u8) -> Vec<Report> {
    let mut b = vec![0u8; 64];
    b[..4].copy_from_slice(&[0x21, 0xbb, cmd, value]);
    vec![Report::output(b).settle(20)]
}

/// Reports that change one setting; empty when the family has no such control.
pub fn set(p: Protocol, s: Setting) -> Vec<Report> {
    match (p, s) {
        (Protocol::CloudII, Setting::Sidetone(on)) => cloud2(25, on as u8),
        (Protocol::CloudII, Setting::AutoOff(min)) => cloud2(24, min),
        (Protocol::CloudIII, Setting::Sidetone(on)) => cloud3(1, on as u8),
        (Protocol::CloudIII, Setting::AutoOff(min)) => cloud3(2, min),
        (Protocol::CloudIII, Setting::MicMuted(on)) => cloud3(3, on as u8),
        (Protocol::CloudIII, Setting::SidetoneVolume(v)) => cloud3(5, v),
        (Protocol::CloudIIIS, Setting::MicMuted(on)) => cloud3s(false, 0x01, &[on as u8]),
        (Protocol::CloudIIIS, Setting::VoicePrompts(on)) => cloud3s(false, 0x0b, &[on as u8]),
        (Protocol::CloudIIIS, Setting::Sidetone(on)) => cloud3s(false, 0x0d, &[on as u8]),
        (Protocol::CloudIIIS, Setting::AutoOff(min)) => {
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
        Protocol::CloudIIIS => cloud3s(true, 0x4d, &[]),
        _ => Vec::new(),
    }
}

/// Reports that ask for everything the headset can tell us, except its colour.
pub fn ask_all(p: Protocol) -> Vec<Report> {
    match p {
        Protocol::CloudII => [1u8, 2, 3, 26].iter().flat_map(|c| cloud2(*c, 0)).collect(),
        Protocol::CloudIII => {
            [130u8, 137, 138, 134, 132, 136, 133].iter().flat_map(|c| cloud3(*c, 0)).collect()
        }
        Protocol::CloudIIIS => {
            [0x02u8, 0x06, 0x48, 0x04, 0x16, 0x4b, 0x14].iter().flat_map(|c| cloud3s(true, *c, &[])).collect()
        }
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
        (Protocol::CloudIII, [0x66, cmd, v, rest @ ..]) => match cmd {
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
            136 => vec![SidetoneVolume(*v)],
            _ => vec![],
        },
        // An answer to a question; FF means the headset is not reachable.
        (Protocol::CloudIIIS, [0x0c, _, _, _, _, cmd, v, rest @ ..]) if *v != 0xff => match cmd {
            0x02 => vec![Linked(*v == 2)],
            0x04 => vec![MicMuted(on(*v))],
            0x06 => vec![Battery((*v).min(100))],
            0x14 => vec![VoicePrompts(on(*v))],
            0x16 => vec![Sidetone(on(*v))],
            0x48 => vec![Charging(on(*v))],
            0x4d => vec![Colour(*v)],
            0x4b => rest
                .first()
                .map(|lo| AutoOff((u16::from_be_bytes([*v, *lo]) / 60).min(255) as u8))
                .into_iter()
                .collect(),
            _ => vec![],
        },
        // Something changed on the headset itself.
        (Protocol::CloudIIIS, [0x0d, _, _, _, kind, v, ..]) => match kind {
            1 => vec![Battery((*v).min(100))],
            3 => vec![MicMuted(on(*v))],
            5 => vec![Sidetone(on(*v))],
            10 => vec![Charging(on(*v))],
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
mod tests {
    use super::*;

    #[test]
    fn cloud_iii_s_tells_its_shell_colour() {
        let p = Protocol::CloudIIIS;
        let ask = ask_colour(p);
        assert_eq!(ask.len(), 1);
        assert_eq!(ask[0].bytes[..7], [0x0c, 2, 3, 1, 0, 0x4d, 0]);
        // As answered by a black and red headset.
        assert_eq!(decode(p, &[0x0c, 2, 3, 1, 0, 0x4d, 2, 0]), [Reading::Colour(2)]);
        // The dongle's answer while the headset is off.
        assert!(decode(p, &[0x0c, 2, 3, 1, 0, 0x4d, 0xff, 0]).is_empty());
        assert!(ask_colour(Protocol::CloudIII).is_empty());
    }

    #[test]
    fn framing() {
        let r = set(Protocol::CloudII, Setting::AutoOff(20));
        assert_eq!(r[0].kind, ReportKind::Prime);
        assert_eq!(r[1].bytes.len(), 62);
        assert_eq!(&r[1].bytes[..17], &[6, 0, 2, 0, 0x9a, 0, 0, 0x68, 0x4a, 0x8e, 0x0a, 0, 0, 0, 0xbb, 24, 20]);
        assert_eq!(&set(Protocol::CloudIII, Setting::MicMuted(true))[0].bytes[..3], &[0x66, 3, 1]);
        assert_eq!(&set(Protocol::CloudAlpha, Setting::MicMuted(true))[0].bytes[..4], &[0x21, 0xbb, 21, 1]);
        assert!(set(Protocol::CloudFlight, Setting::MicMuted(true)).is_empty());
    }

    #[test]
    fn declared_abilities_match_the_encoders() {
        for p in [Protocol::CloudII, Protocol::CloudIII, Protocol::CloudIIIS, Protocol::CloudAlpha, Protocol::CloudFlight] {
            let a = abilities(p);
            let has = |s| !set(p, s).is_empty();
            assert_eq!(a.mute, has(Setting::MicMuted(true)));
            assert_eq!(a.sidetone, has(Setting::Sidetone(true)));
            assert_eq!(a.sidetone_volume, has(Setting::SidetoneVolume(1)));
            assert_eq!(a.auto_off, has(Setting::AutoOff(1)));
            assert_eq!(a.voice_prompts, has(Setting::VoicePrompts(true)));
            assert_eq!(a.equalizer, has(Setting::Band { band: 0, gain: 0 }));
        }
    }

    #[test]
    fn cloud_iii_s() {
        use Reading::*;
        const P: Protocol = Protocol::CloudIIIS;
        let sent = |s| set(P, s)[0].bytes[..9].to_vec();
        assert_eq!(sent(Setting::MicMuted(true)), [0x0c, 2, 3, 0, 0, 0x01, 1, 0, 0]);
        assert_eq!(sent(Setting::AutoOff(20)), [0x0c, 2, 3, 0, 0, 0x4a, 0x04, 0xb0, 0]);
        assert_eq!(sent(Setting::Band { band: 9, gain: 600 }), [0x0c, 2, 3, 0, 0, 0x5f, 9, 0x02, 0x58]);
        assert_eq!(sent(Setting::Band { band: 0, gain: -350 }), [0x0c, 2, 3, 0, 0, 0x5f, 0, 0xfe, 0xa2]);
        assert!(set(P, Setting::Band { band: 10, gain: 0 }).is_empty());
        assert_eq!(ask_all(P)[1].bytes[..7], [0x0c, 2, 3, 1, 0, 0x06, 0]);
        assert_eq!(decode(P, &[0x0c, 2, 3, 1, 0, 0x06, 85, 0]), [Battery(85)]);
        assert_eq!(decode(P, &[0x0c, 2, 3, 1, 0, 0x06, 0xff, 0]), []);
        assert_eq!(decode(P, &[0x0c, 2, 3, 1, 0, 0x4b, 0x04, 0xb0]), [AutoOff(20)]);
        assert_eq!(decode(P, &[0x0d, 0, 0, 0, 12, 1]), [Linked(true)]);
        assert_eq!(decode(P, &[0x05, 0x02]), [MicMuted(true)]);
        for r in ask_all(P) {
            assert_eq!(Some(r.bytes[0]), P.command_report());
        }
    }

    #[test]
    fn only_moved_bands_are_sent() {
        let flat = CURVES[0].1;
        assert_eq!(curve_changes(None, &flat).len(), 10);
        assert!(curve_changes(Some(&flat), &flat).is_empty());
        let mut c = flat;
        c[3] = -99.0;
        assert_eq!(curve_changes(Some(&flat), &c), [Setting::Band { band: 3, gain: -800 }]);
        assert_eq!((curve_name(&flat), curve_name(&c)), ("Flat", "Custom"));
        for (name, c) in CURVES {
            assert!(c.iter().all(|g| g.abs() <= GAIN_MAX && g % GAIN_STEP == 0.0), "{name}");
        }
    }

    #[test]
    fn readings() {
        use Reading::*;
        assert_eq!(decode(Protocol::CloudII, &[11, 0, 187, 2, 0, 0, 0, 64]), [Battery(64)]);
        assert_eq!(decode(Protocol::CloudIII, &[0x66, 137, 15, 1, 80]), [Battery(80)]);
        assert_eq!(decode(Protocol::CloudIII, &[0x66, 137, 0, 0, 80]), []);
        assert_eq!(decode(Protocol::CloudAlpha, &[0x21, 0xbb, 36, 2]), [Linked(true)]);
        let flight = |mv: u16| decode(Protocol::CloudFlight, &[&[0x21, 0xff, 5][..], &mv.to_be_bytes()].concat());
        assert_eq!(flight(3784)[2], Battery(50));
        assert_eq!(flight(3000)[2], Battery(5));
        assert_eq!(flight(4200), [Linked(true), Charging(true)]);
    }

    #[test]
    fn short_or_odd_input_never_panics() {
        for p in [Protocol::CloudII, Protocol::CloudIII, Protocol::CloudIIIS, Protocol::CloudAlpha, Protocol::CloudFlight] {
            for len in 0..10 {
                for b in 0..=255u8 {
                    decode(p, &vec![b; len]);
                }
            }
        }
    }
}
