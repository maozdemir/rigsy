//! Universal audio reports. All commands here address the device itself.

use super::{headset::{Reading, Setting}, Report};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Alpha2,
    Flight2,
    SoloCast2,
    SoloCast2Pro,
    FlipCast,
}

impl DeviceKind {
    pub fn wireless(self) -> bool {
        matches!(self, Self::Alpha2 | Self::Flight2)
    }
}

fn packet(prefix: &[u8]) -> Report {
    let mut bytes = vec![0; 64];
    bytes[..prefix.len()].copy_from_slice(prefix);
    Report::output(bytes)
}

pub(crate) fn ask_status() -> Report {
    packet(&[0x10, 1])
}

pub(crate) fn ask_link() -> Report {
    packet(&[0x52, 1])
}

pub(crate) fn ask_audio() -> Report {
    packet(&[0x60, 2])
}

pub(crate) fn auto_off(minutes: u8) -> Option<Report> {
    if !matches!(minutes, 0 | 10 | 20 | 30) {
        return None;
    }
    let [lo, mid, hi, _] = (u32::from(minutes) * 60).to_le_bytes();
    Some(packet(&[0x54, 1, 1, 0, lo, mid, hi]))
}

pub(crate) fn questions(device: DeviceKind) -> Vec<Report> {
    let mut out = Vec::new();
    if device.wireless() {
        out.extend([ask_link(), packet(&[0x50, 2]), packet(&[0x54, 2, 1])]);
    }
    out.push(ask_audio());
    out
}

/// Fields in the full audio answer, with offsets measured from the report ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum AudioField {
    MicMute = 4,
    MicLevel = 5,
    Polar = 6,
    Filters = 7,
    Sidetone = 8,
    SidetoneLevel = 9,
    BalanceOn = 10,
    Balance = 11,
    ChatMix = 12,
    PlaybackUnmuted = 13,
    PlaybackLevel = 14,
    PlaybackEq = 15,
    MicEq = 16,
    ReverseMuteLight = 27,
}

impl AudioField {
    fn feature(self) -> (usize, u8) {
        use AudioField::*;
        match self {
            MicMute | MicLevel => (2, 1),
            Polar => (2, 2),
            Filters => (2, 4),
            Sidetone | SidetoneLevel => (2, 8),
            BalanceOn | Balance => (2, 0x10),
            ChatMix => (2, 0x20),
            PlaybackUnmuted | PlaybackLevel => (2, 0x40),
            MicEq => (2, 0x80),
            PlaybackEq => (3, 1),
            ReverseMuteLight => (3, 2),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioBlock([u8; 28], bool);

impl AudioBlock {
    fn parse(bytes: &[u8]) -> Option<Self> {
        Some(Self(bytes.get(..28)?.try_into().ok()?, bytes.len() == 64))
    }

    pub fn value(&self, field: AudioField) -> Option<u8> {
        let (index, bit) = field.feature();
        (self.0[index] & bit != 0).then(|| self.0[field as usize])
    }

    pub fn can_set_filters(&self) -> bool {
        self.checked() && self.value(AudioField::Filters).is_some()
    }

    fn checked(&self) -> bool {
        use AudioField::*;
        // Any of these features would require copying an unconfirmed read
        // offset, including mic/sidetone levels on otherwise simple headsets.
        self.1 && self.0[2] & !0x04 == 0
            && self.0[3] & !0x02 == 0
            && self.value(Filters).is_none_or(|value| value <= 3)
            && self.value(ReverseMuteLight).is_none_or(|value| value <= 1)
    }

    pub(crate) fn note(&mut self, field: AudioField, value: u8) {
        self.0[field as usize] = value;
    }
}

/// A fresh, checked reply in the worker's read/change/write/read transaction.
pub(crate) struct CheckedAudio(AudioBlock);

impl CheckedAudio {
    pub(crate) fn parse(reply: &[u8]) -> Option<Self> {
        if reply.len() != 64 || !reply.starts_with(&[0x61, 2]) {
            return None;
        }
        let block = AudioBlock::parse(reply)?;
        block.checked().then_some(Self(block))
    }

    pub(crate) fn change(&self, setting: Setting, explicit: bool) -> Option<Report> {
        use AudioField::*;
        let Setting::Filters(value @ 0..=3) = setting else { return None };
        let current = self.0.value(Filters)?;
        if current == value && !explicit {
            return None;
        }
        let fields = [
            MicMute, MicLevel, Polar, Filters, Sidetone, SidetoneLevel, BalanceOn,
            Balance, ChatMix, PlaybackUnmuted, PlaybackLevel, PlaybackEq, MicEq,
            ReverseMuteLight,
        ];
        let mut payload = [0; 16];
        payload[..2].copy_from_slice(&[0x60, 1]);
        for (dst, field) in payload[2..].iter_mut().zip(fields) {
            *dst = if field == Filters { value } else { self.0.value(field).unwrap_or(0) };
        }
        Some(packet(&payload))
    }

    pub(crate) fn verified(&self, setting: Setting, answer: &Self) -> bool {
        let Setting::Filters(value) = setting else { return false };
        let mut expected = self.0;
        expected.note(AudioField::Filters, value);
        expected == answer.0
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Vec<Reading> {
    use Reading::*;
    match bytes {
        [0x11, 1, ..] if bytes.len() >= 0x3c => {
            // Bytes 02-1E identify the unit. They are never copied or reported.
            let word = |offset| u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
            vec![
                Colour(bytes[0x33]),
                UniversalStatus {
                    firmware: word(0x2b),
                    secondary_firmware: (word(0x2d) != 0).then(|| word(0x2f)),
                    features: u32::from_le_bytes(bytes[0x38..0x3c].try_into().unwrap()),
                },
            ]
        }
        [0x51, 2, percent @ 0..=100, charging @ 0..=3, t0, t1, v0, v1, _, _, low, ..] => vec![
            Battery(*percent),
            Charging(*charging == 1),
            BatteryDetails {
                charging: *charging,
                temperature: i16::from_le_bytes([*t0, *t1]),
                voltage: u16::from_le_bytes([*v0, *v1]),
                low_threshold: *low,
            },
        ],
        [0x53, 1, state, ..] => vec![Linked(*state == 1)],
        [0x55, 2, lo, mid, hi, ..] => {
            let seconds = u32::from_le_bytes([*lo, *mid, *hi, 0]);
            if matches!(seconds, 0 | 600 | 1200 | 1800) {
                vec![AutoOff((seconds / 60) as u8)]
            } else {
                vec![AutoOffSeconds(seconds)]
            }
        }
        [0x61, 2, ..] => AudioBlock::parse(bytes).map(Audio).into_iter().collect(),
        [0xfb, kind, value, ..] => notification(*kind, *value).into_iter().collect(),
        _ => vec![],
    }
}

fn notification(kind: u8, value: u8) -> Option<Reading> {
    use AudioField as F;
    use Reading::*;
    Some(match kind {
        0x02 => DeviceProfile(value),
        0x09 if value <= 3 => Charging(value == 1),
        0x0a => Linked(value == 1),
        0x0b => LowBattery,
        0x0d if value <= 1 => AudioValue(F::MicMute, value),
        0x0e => RefreshAudio,
        0x0f => MicAttached(value == 1),
        0x10 => AudioValue(F::MicLevel, value),
        0x13 if value <= 100 => Battery(value),
        0x16 => AudioValue(F::Balance, value),
        0x17 => AudioValue(F::ChatMix, value),
        0x18 if value <= 1 => AudioValue(F::PlaybackUnmuted, 1 - value),
        0x19 => AudioValue(F::PlaybackLevel, value),
        0x1a => AudioValue(F::PlaybackEq, value),
        0x1d => AudioValue(F::SidetoneLevel, value),
        0x25 if value <= 4 => AudioValue(F::Polar, value),
        _ => return None,
    })
}
