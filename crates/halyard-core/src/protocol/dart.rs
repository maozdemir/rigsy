//! Pulsefire Dart: DPI stages, polling rate, buttons, macros, on-board effects.
//!
//! All messages are 64 bytes behind a zero report ID. Offsets in comments count
//! from the message, not the report. Changes are live until [`save`] commits
//! them to the mouse's memory.

use serde::{Deserialize, Serialize};

use super::Report;
use crate::{keys, Rgb};

pub const DPI_MIN: u16 = 50;
pub const DPI_MAX: u16 = 16_000;
pub const DPI_STEP: u16 = 50;
pub const STAGES: usize = 5;

fn msg(head: &[u8]) -> Report {
    let mut b = vec![0u8; 65];
    b[1..1 + head.len()].copy_from_slice(head);
    Report::output(b).settle(2)
}

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    pub enabled: bool,
    pub dpi: u16,
    pub color: Rgb,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PollRate {
    #[serde(rename = "125")]
    Hz125,
    #[serde(rename = "250")]
    Hz250,
    #[serde(rename = "500")]
    Hz500,
    #[default]
    #[serde(rename = "1000")]
    Hz1000,
}

impl PollRate {
    pub const ALL: [PollRate; 4] =
        [PollRate::Hz125, PollRate::Hz250, PollRate::Hz500, PollRate::Hz1000];

    pub fn hz(self) -> u16 {
        [125, 250, 500, 1000][self as usize]
    }

    pub fn from_hz(hz: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.hz() == hz)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Button {
    Left,
    Right,
    Middle,
    Forward,
    Back,
    Dpi,
}

impl Button {
    pub const ALL: [Button; 6] =
        [Button::Left, Button::Right, Button::Middle, Button::Forward, Button::Back, Button::Dpi];

    pub fn label(self) -> &'static str {
        ["Left button", "Right button", "Wheel click", "Forward button", "Back button", "DPI button"]
            [self as usize]
    }

    /// Left and right can be remapped but do not hold macros.
    pub fn takes_macro(self) -> bool {
        !matches!(self, Button::Left | Button::Right)
    }

    pub fn default_binding(self) -> Binding {
        match self {
            Button::Left => Binding::Click(Click::Left),
            Button::Right => Binding::Click(Click::Right),
            Button::Middle => Binding::Click(Click::Middle),
            Button::Forward => Binding::Click(Click::Forward),
            Button::Back => Binding::Click(Click::Back),
            Button::Dpi => Binding::NextDpi,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Click {
    Left,
    Right,
    Middle,
    Forward,
    Back,
}

impl Click {
    pub const ALL: [Click; 5] =
        [Click::Left, Click::Right, Click::Middle, Click::Forward, Click::Back];

    pub fn label(self) -> &'static str {
        ["Left click", "Right click", "Middle click", "Forward", "Back"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Media {
    PlayPause,
    Stop,
    Previous,
    Next,
    Mute,
    VolumeDown,
    VolumeUp,
}

impl Media {
    pub const ALL: [Media; 7] = [
        Media::PlayPause, Media::Stop, Media::Previous, Media::Next, Media::Mute,
        Media::VolumeDown, Media::VolumeUp,
    ];

    pub fn label(self) -> &'static str {
        ["Play or pause", "Stop", "Previous track", "Next track", "Mute", "Volume down", "Volume up"]
            [self as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Binding {
    Click(Click),
    /// USB HID keyboard usage.
    Key(u8),
    Media(Media),
    /// Name of a macro in the same profile.
    Macro(String),
    NextDpi,
    Disabled,
}

impl Binding {
    pub fn label(&self) -> String {
        match self {
            Binding::Click(c) => c.label().into(),
            Binding::Key(k) => format!("{} key", keys::name(*k)),
            Binding::Media(m) => m.label().into(),
            Binding::Macro(name) => format!("Macro: {name}"),
            Binding::NextDpi => "Next DPI stage".into(),
            Binding::Disabled => "Disabled".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Buttons {
    pub left: Binding,
    pub right: Binding,
    pub middle: Binding,
    pub forward: Binding,
    pub back: Binding,
    pub dpi: Binding,
}

impl Default for Buttons {
    fn default() -> Self {
        Buttons {
            left: Button::Left.default_binding(),
            right: Button::Right.default_binding(),
            middle: Button::Middle.default_binding(),
            forward: Button::Forward.default_binding(),
            back: Button::Back.default_binding(),
            dpi: Button::Dpi.default_binding(),
        }
    }
}

impl Buttons {
    pub fn get(&self, b: Button) -> &Binding {
        match b {
            Button::Left => &self.left,
            Button::Right => &self.right,
            Button::Middle => &self.middle,
            Button::Forward => &self.forward,
            Button::Back => &self.back,
            Button::Dpi => &self.dpi,
        }
    }

    pub fn get_mut(&mut self, b: Button) -> &mut Binding {
        match b {
            Button::Left => &mut self.left,
            Button::Right => &mut self.right,
            Button::Middle => &mut self.middle,
            Button::Forward => &mut self.forward,
            Button::Back => &mut self.back,
            Button::Dpi => &mut self.dpi,
        }
    }

    /// Without a left click anywhere the user could not click their way back.
    pub fn has_left_click(&self) -> bool {
        Button::ALL.iter().any(|b| *self.get(*b) == Binding::Click(Click::Left))
    }
}

// ------------------------------------------------------------------ macros

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Repeat {
    #[default]
    Once,
    /// Press to start, press again to stop.
    Toggle,
    WhileHeld,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Step {
    /// Press a combination, hold it, let go, wait.
    Keys { #[serde(default)] modifiers: u8, keys: Vec<u8>, hold_ms: u32, wait_ms: u32 },
    Click { button: Click, hold_ms: u32, wait_ms: u32 },
    /// Positive notches scroll up.
    Scroll { notches: i8, wait_ms: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub name: String,
    #[serde(default)]
    pub repeat: Repeat,
    #[serde(default)]
    pub steps: Vec<Step>,
}

/// The delay field counts 2 ms units in 16 bits.
pub const MAX_DELAY_MS: u32 = 131_070;
/// The event count is a single byte.
pub const MAX_EVENTS: usize = 255;

fn delay(ms: u32) -> [u8; 2] {
    ((ms.min(MAX_DELAY_MS) / 2) as u16).to_le_bytes()
}

impl Macro {
    /// Encodes the steps as snapshots of what is held down, each followed by a
    /// delay. Keyboard events are 10 bytes, mouse events 5.
    fn events(&self) -> Vec<Vec<u8>> {
        let key = |mods: u8, keys: &[u8], ms| {
            let mut e = vec![0x1a, mods, 0, 0, 0, 0, 0, 0];
            for (slot, k) in e[2..7].iter_mut().zip(keys) {
                *slot = *k;
            }
            e.extend(delay(ms));
            e
        };
        let mouse = |buttons: u8, wheel: i8, ms| {
            let mut e = vec![0x25, buttons, wheel as u8];
            e.extend(delay(ms));
            e
        };
        let mut out = Vec::new();
        for step in &self.steps {
            match step {
                Step::Keys { modifiers, keys, hold_ms, wait_ms } => {
                    out.push(key(*modifiers, keys, *hold_ms));
                    out.push(key(0, &[], *wait_ms));
                }
                Step::Click { button, hold_ms, wait_ms } => {
                    out.push(mouse(1 << *button as u8, 0, *hold_ms));
                    out.push(mouse(0, 0, *wait_ms));
                }
                Step::Scroll { notches, wait_ms } => {
                    let n = notches.unsigned_abs().max(1);
                    for i in 0..n {
                        out.push(mouse(0, notches.signum(), if i + 1 == n { *wait_ms } else { 20 }));
                    }
                }
            }
        }
        out
    }

    pub fn event_count(&self) -> usize {
        self.events().len()
    }

    /// Why this macro cannot be stored on the mouse, if it cannot.
    pub fn problem(&self) -> Option<String> {
        if self.steps.is_empty() {
            return Some("Add at least one step.".into());
        }
        let n = self.event_count();
        if n > MAX_EVENTS {
            return Some(format!(
                "Too long for the mouse: {n} events, and it stores {MAX_EVENTS}. Remove some steps."
            ));
        }
        let crowded = self.steps.iter().any(|s| matches!(s, Step::Keys { keys, .. } if keys.len() > 5));
        crowded.then(|| "The mouse can hold at most five keys at once.".into())
    }
}

/// Uploads a macro to one button. The data goes first, then the summary.
fn macro_reports(button: Button, m: &Macro) -> Vec<Report> {
    let events = m.events();
    let mut out = Vec::new();
    for (n, chunk) in events.chunks(6).enumerate() {
        // Bytes 2-3, big-endian: index of the first event in the top ten bits,
        // number of events in the low six. Matches every capture available.
        let header = ((n * 6) << 6 | chunk.len()) as u16;
        let mut b = vec![0xd6, button as u8];
        b.extend(header.to_be_bytes());
        b.extend(chunk.concat());
        out.push(msg(&b));
    }
    let repeat = match m.repeat {
        Repeat::Once => 0,
        Repeat::Toggle => 2,
        Repeat::WhileHeld => 3,
    };
    out.push(msg(&[0xd5, button as u8, 0, 5, events.len() as u8, 0, repeat]));
    out
}

// ---------------------------------------------------------------- encoders

pub fn poll_rate(rate: PollRate) -> Report {
    msg(&[0xd0, 0, 0, 1, rate as u8])
}

/// Battery percentage at which the mouse starts to warn.
pub fn low_battery_warning(percent: u8) -> Report {
    msg(&[0xd1, 0, 0, 1, percent.clamp(5, 25)])
}

pub fn dpi_stages(stages: &[Stage; STAGES]) -> Vec<Report> {
    let mask = stages.iter().enumerate().fold(0u8, |m, (i, s)| m | (s.enabled as u8) << i);
    let mut out = vec![msg(&[0xd3, 1, 0, 1, mask])];
    for (i, s) in stages.iter().enumerate() {
        let units = (s.dpi.clamp(DPI_MIN, DPI_MAX) / DPI_STEP).to_le_bytes();
        out.push(msg(&[0xd3, 2, i as u8, 2, units[0], units[1]]));
        out.push(msg(&[0xd3, 3, i as u8, 3, s.color.0, s.color.1, s.color.2]));
    }
    out
}

pub fn select_stage(stage: usize) -> Report {
    msg(&[0xd3, 0, 0, 1, stage.min(STAGES - 1) as u8])
}

pub fn bind(button: Button, binding: &Binding, macros: &[Macro]) -> Vec<Report> {
    let b = button as u8;
    // The trailing byte is the physical button's own bit in every capture,
    // and zero for the DPI button and for macros.
    let bit = if button == Button::Dpi { 0 } else { 1 << b };
    let simple = |kind, code| vec![msg(&[0xd4, b, kind, 2, code, bit])];
    match binding {
        Binding::Disabled => simple(0, 0),
        Binding::Click(c) => simple(1, *c as u8 + 1),
        Binding::Key(usage) => simple(2, *usage),
        Binding::Media(m) => simple(3, *m as u8),
        Binding::NextDpi => simple(7, 8),
        Binding::Macro(name) => match macros.iter().find(|m| m.name == *name) {
            Some(m) if button.takes_macro() && m.problem().is_none() => {
                let mut out = vec![msg(&[0xd4, b, 4, 2, b, 0])];
                out.extend(macro_reports(button, m));
                out
            }
            _ => simple(0, 0),
        },
    }
}

/// Live colours: slot 0 is the logo, slot 1 the wheel.
pub fn live_colors(slots: &[Rgb]) -> Vec<Report> {
    [0x00u8, 0x10]
        .iter()
        .zip(slots)
        .map(|(led, c)| msg(&[0xd2, *led, 0, 8, c.0, c.1, c.2, c.0, c.1, c.2, 100, 0]))
        .collect()
}

/// Effects the mouse can run by itself, without Halyard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnboardEffect {
    Static,
    Cycle,
    Breathing,
    /// Lights on click, then fades.
    ClickFade,
}

impl OnboardEffect {
    pub const ALL: [OnboardEffect; 4] = [
        OnboardEffect::Static, OnboardEffect::Cycle, OnboardEffect::Breathing, OnboardEffect::ClickFade,
    ];

    pub fn label(self) -> &'static str {
        ["Steady", "Colour cycle", "Breathing", "Fade on click"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnboardLighting {
    pub effect: OnboardEffect,
    pub color: Rgb,
    /// Percent.
    pub brightness: u8,
    /// Percent, higher is faster.
    pub speed: u8,
}

impl Default for OnboardLighting {
    fn default() -> Self {
        OnboardLighting {
            effect: OnboardEffect::Static,
            color: Rgb(0, 214, 170),
            brightness: 100,
            speed: 50,
        }
    }
}

pub fn onboard_lighting(l: &OnboardLighting) -> Report {
    let mode = match l.effect {
        OnboardEffect::Static => 0x00,
        OnboardEffect::Cycle => 0x12,
        OnboardEffect::Breathing => 0x20,
        OnboardEffect::ClickFade => 0x30,
    };
    // The mouse counts speed as a delay, so 0 is fastest.
    let slow = if l.effect == OnboardEffect::Static { 0 } else { 100 - l.speed.min(100) };
    let c = l.color;
    msg(&[0xd2, 0x20, mode, 8, c.0, c.1, c.2, c.0, c.1, c.2, l.brightness.min(100), slow])
}

/// Commits everything currently applied to the mouse's own memory.
pub fn save() -> Report {
    msg(&[0xde, 0xff]).settle(50)
}

pub fn ask_info() -> Report {
    msg(&[0x50])
}
pub fn ask_stored_settings() -> Report {
    msg(&[0x50, 0x03])
}
pub fn ask_battery() -> Report {
    msg(&[0x51])
}
pub fn ask_link() -> Report {
    msg(&[0x46])
}

// ---------------------------------------------------------------- decoder

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Firmware(String),
    Battery { percent: u8, charging: bool },
    /// Over the dongle, whether the mouse itself is awake and in range.
    Linked(bool),
    Stages([(u16, Rgb); STAGES]),
    /// The user pressed the DPI button; this stage is now active.
    ActiveStage(u8),
}

pub fn decode(m: &[u8]) -> Option<Reply> {
    match *m {
        [0x50, 0x00, _, 0x1d, ..] if m.len() >= 12 => {
            Some(Reply::Firmware(format!("{}.{}.{}.{}", m[11], m[10], m[9], m[8])))
        }
        [0x50, 0x03, _, len, ..] if len >= 0x1e && m.len() >= 34 => {
            Some(Reply::Stages(std::array::from_fn(|i| {
                let units = u16::from_le_bytes([m[9 + i * 2], m[10 + i * 2]]);
                let c = &m[19 + i * 3..22 + i * 3];
                (units.saturating_mul(DPI_STEP), Rgb(c[0], c[1], c[2]))
            })))
        }
        [0x51, _, _, len, percent, charging, ..] if len >= 2 => {
            Some(Reply::Battery { percent: percent.min(100), charging: charging == 1 })
        }
        [0x46, _, _, 1, linked, ..] => Some(Reply::Linked(linked == 1)),
        [0xff, 0x03, stage, ..] if (stage as usize) < STAGES => Some(Reply::ActiveStage(stage)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Message bytes of a report, trailing zeros removed.
    fn hex(r: &Report) -> String {
        assert_eq!((r.bytes.len(), r.bytes[0]), (65, 0));
        let s: String = r.bytes[1..].iter().map(|b| format!("{b:02x}")).collect();
        s.trim_end_matches("00").to_string()
    }

    fn all(r: Vec<Report>) -> Vec<String> {
        r.iter().map(hex).collect()
    }

    // The expected strings below are traffic captured from a real Pulsefire
    // Dart (CC0 captures by santeri3700), not output from this encoder.

    #[test]
    fn default_buttons_match_the_capture() {
        let b = Buttons::default();
        let got: Vec<_> =
            Button::ALL.iter().flat_map(|x| all(bind(*x, b.get(*x), &[]))).collect();
        assert_eq!(
            got,
            ["d40001020101", "d40101020202", "d40201020304", "d40301020408", "d40401020510", "d405070208"]
        );
    }

    #[test]
    fn middle_button_bindings_match_the_capture() {
        let m = |b| hex(&bind(Button::Middle, &b, &[])[0]);
        assert_eq!(m(Binding::Disabled), "d40200020004");
        assert_eq!(m(Binding::Key(0x28)), "d40202022804");
        assert_eq!(m(Binding::Media(Media::VolumeUp)), "d40203020604");
        assert_eq!(m(Binding::NextDpi), "d40207020804");
    }

    #[test]
    fn dpi_stages_match_the_capture() {
        let s = |dpi, color| Stage { enabled: true, dpi, color };
        let stages = [
            s(800, Rgb(0, 255, 0)), s(1000, Rgb(255, 0x90, 0)), s(1500, Rgb(255, 0, 0)),
            s(3000, Rgb(0, 0x68, 255)), s(16000, Rgb(255, 0, 0x9e)),
        ];
        let got = all(dpi_stages(&stages));
        for want in [
            "d30100011f", "d302000210", "d302010214", "d30202021e", "d30203023c", "d30204024001",
            "d303000300ff", "d3030103ff90", "d3030203ff", "d30303030068ff", "d3030403ff009e",
        ] {
            assert!(got.iter().any(|g| g == want), "{want} not in {got:?}");
        }
        assert_eq!(hex(&live_colors(&[Rgb(0, 0, 255), Rgb(0, 0, 255)])[1]), "d21000080000ff0000ff64");
    }

    fn tap(usage: u8) -> Step {
        Step::Keys { modifiers: 0, keys: vec![usage], hold_ms: 510, wait_ms: 510 }
    }

    #[test]
    fn keyboard_macro_matches_the_capture() {
        // "1234567", 14 events over three packets, on the back button.
        let m = Macro { name: "x".into(), repeat: Repeat::Once, steps: (0x1e..=0x24).map(tap).collect() };
        let got = all(bind(Button::Back, &Binding::Macro("x".into()), &[m]));
        let ev = |k: u8| format!("1a00{k:02x}0000000000ff00{}", "1a00000000000000ff00");
        let packet = |head: &str, ks: &[u8]| {
            let s = head.to_string() + &ks.iter().map(|k| ev(*k)).collect::<String>();
            s.trim_end_matches("00").to_string()
        };
        assert_eq!(
            got,
            [
                "d404040204".to_string(),
                packet("d6040006", &[0x1e, 0x1f, 0x20]),
                packet("d6040186", &[0x21, 0x22, 0x23]),
                packet("d6040302", &[0x24]),
                "d50400050e".to_string(),
            ]
        );
    }

    #[test]
    fn mouse_macro_matches_the_capture() {
        let click = |button| Step::Click { button, hold_ms: 510, wait_ms: 510 };
        let m = Macro {
            name: "x".into(),
            repeat: Repeat::Once,
            steps: vec![click(Click::Left), click(Click::Right), click(Click::Middle)],
        };
        let got = all(bind(Button::Back, &Binding::Macro("x".into()), &[m]));
        assert_eq!(got[1], "d6040006250100ff00250000ff00250200ff00250000ff00250400ff00250000ff");
        // A single wheel notch down is encoded as -1.
        let m = Macro { name: "s".into(), repeat: Repeat::Once, steps: vec![Step::Scroll { notches: -1, wait_ms: 510 }] };
        assert_eq!(m.events()[0], [0x25, 0x00, 0xff, 0xff, 0x00]);
    }

    #[test]
    fn long_macro_sequence_numbers_match_the_capture() {
        let m = Macro { name: "x".into(), repeat: Repeat::Once, steps: vec![tap(4); 32] };
        let heads: Vec<_> = macro_reports(Button::Back, &m)
            .iter()
            .map(|r| (r.bytes[1], r.bytes[3], r.bytes[4]))
            .collect();
        let want = [
            (0, 0x06), (1, 0x86), (3, 0x06), (4, 0x86), (6, 0x06), (7, 0x86), (9, 0x06),
            (0x0a, 0x86), (0x0c, 0x06), (0x0d, 0x86), (0x0f, 0x04),
        ];
        assert_eq!(heads[..11], want.map(|(a, b)| (0xd6, a, b)));
        assert_eq!(heads[11], (0xd5, 0, 5));
    }

    #[test]
    fn replies_from_the_capture_decode() {
        let bytes = |s: &str| {
            let mut v: Vec<u8> = s.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
            v.resize(64, 0);
            v
        };
        assert_eq!(
            decode(&bytes("50 00 00 1d e2 16 51 09 08 00 01 01 48 79")),
            Some(Reply::Firmware("1.1.0.8".into()))
        );
        assert_eq!(
            decode(&bytes("51 00 00 03 62 01 0f 66 10 00 40")),
            Some(Reply::Battery { percent: 98, charging: true })
        );
        let Some(Reply::Stages(s)) = decode(&bytes(
            "50 03 00 31 00 00 05 10 00 10 00 14 00 1e 00 3c 00 40 01 00 ff 00 ff 90 00 ff 00 00 00 68 ff ff 00 9e",
        )) else {
            panic!("stages")
        };
        assert_eq!(s.map(|x| x.0), [800, 1000, 1500, 3000, 16000]);
        assert_eq!(s[4].1, Rgb(255, 0, 0x9e));
        for len in 0..40 {
            for first in 0..=255u8 {
                decode(&vec![first; len]);
            }
        }
    }

    #[test]
    fn unusable_macros_are_refused() {
        let m = Macro { name: "x".into(), repeat: Repeat::Once, steps: vec![tap(4); 200] };
        assert!(m.problem().unwrap().contains("400 events"));
        assert_eq!(all(bind(Button::Back, &Binding::Macro("x".into()), &[m])), ["d40400020010"]);
    }
}
