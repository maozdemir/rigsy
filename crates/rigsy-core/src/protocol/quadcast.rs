//! QuadCast 2 S audio and notifications.

use serde::{Deserialize, Serialize};

use super::{headset::{Reading, Setting}, Report};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum PolarPattern {
    Bidirectional = 0,
    Cardioid = 1,
    Omnidirectional = 2,
    Stereo = 3,
}

impl PolarPattern {
    pub const OPTIONS: [(Self, &'static str); 4] = [
        (Self::Cardioid, "Cardioid"),
        (Self::Bidirectional, "Bidirectional"),
        (Self::Omnidirectional, "Omnidirectional"),
        (Self::Stereo, "Stereo"),
    ];
}

pub const BALANCE_CENTRE: u8 = 3;

fn packet(cmd: u8, value: u8) -> Report {
    let mut bytes = vec![0; 64];
    bytes[..3].copy_from_slice(&[0x77, cmd, value]);
    Report::output(bytes)
}

pub(crate) fn questions() -> Vec<Report> {
    [0x85, 0x86, 0x8a, 0x8c].map(|cmd| packet(cmd, 0)).into()
}

pub(crate) fn set(setting: Setting) -> Option<Report> {
    Some(match setting {
        Setting::Polar(pattern) => packet(5, pattern as u8),
        Setting::MicMuted(muted) => packet(6, muted as u8),
        // The midpoint is known. The ends of the range are unconfirmed.
        Setting::MonitorBalance(BALANCE_CENTRE) => packet(0x0a, BALANCE_CENTRE),
        _ => return None,
    })
}

pub(crate) fn decode(bytes: &[u8]) -> Option<Reading> {
    Some(match bytes {
        [0x77, 5 | 0x85, value, ..] => Reading::Polar(match value {
            0 => PolarPattern::Bidirectional,
            1 => PolarPattern::Cardioid,
            2 => PolarPattern::Omnidirectional,
            3 => PolarPattern::Stereo,
            _ => return None,
        }),
        [0x77, 6 | 0x86, v @ 0..=1, ..] => Reading::MicMuted(*v == 1),
        [0x77, 0x0a | 0x8a, v, ..] => Reading::MonitorBalance(*v),
        [0x77, 0x8c, v, ..] => Reading::BalanceStatus(*v),
        _ => return None,
    })
}
