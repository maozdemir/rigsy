//! HID report encoders and decoders, one module per protocol family.
//!
//! Nothing here performs I/O: encoders return [`Report`]s, decoders take bytes.
//! See `docs/PROTOCOLS.md` for where each layout is documented.

pub mod dart;
pub mod headset;
pub mod hidpp;
pub mod lighting;
pub mod universal;
pub mod quadcast;

/// One transfer to the device. Byte 0 is always the report ID (0 when the
/// device does not number its reports).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub kind: ReportKind,
    pub bytes: Vec<u8>,
    /// How long the device needs before the next report.
    pub settle_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    /// Interrupt OUT.
    Output,
    /// Control transfer, SET_REPORT(feature).
    Feature,
    /// Control transfer, GET_REPORT(input); the answer is discarded. Some
    /// dongles only accept a command straight after one of these.
    Prime,
}

impl Report {
    pub fn output(bytes: Vec<u8>) -> Self {
        Report { kind: ReportKind::Output, bytes, settle_ms: 0 }
    }

    pub fn feature(bytes: Vec<u8>) -> Self {
        Report { kind: ReportKind::Feature, bytes, settle_ms: 0 }
    }

    pub fn settle(mut self, ms: u64) -> Self {
        self.settle_ms = ms;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// Four-byte `81 RR GG BB` cells in a run of feature reports. `announce`
    /// is the packet count some models want in the opening report.
    Stream { packets: usize, announce: Option<u8> },
    OriginsCore,
    Haste,
    Surge,
    LegacyMouse,
    Microphone,
    Dart,
    Hidpp,
    CloudII,
    CloudIII,
    CloudIII0fcc,
    CloudIIIWired,
    CloudIIIS,
    Stinger3,
    Universal(universal::DeviceKind),
    QuadCast2S,
    CloudAlpha,
    CloudFlight,
}

impl Protocol {
    /// Report ID that carries commands, for the families where a device lists
    /// several collections and only one of them takes commands.
    pub fn command_report(self) -> Option<u8> {
        match self {
            Protocol::Hidpp => Some(0x11),
            Protocol::CloudII => Some(0x06),
            Protocol::CloudIII | Protocol::CloudIII0fcc => Some(0x66),
            Protocol::CloudIIIS | Protocol::Stinger3 => Some(0x0c),
            Protocol::CloudAlpha | Protocol::CloudFlight => Some(0x21),
            _ => None,
        }
    }

    pub(crate) fn single_write_audio(self) -> bool {
        matches!(self, Self::CloudIII0fcc | Self::CloudIIIWired | Self::Stinger3 | Self::Universal(_) | Self::QuadCast2S)
    }

    /// Models that fall back to their stored effect when frames stop coming.
    pub fn needs_keepalive(self) -> bool {
        !matches!(
            self,
            Protocol::Dart
                | Protocol::Hidpp
                | Protocol::CloudII
                | Protocol::CloudIII
                | Protocol::CloudIII0fcc
                | Protocol::CloudIIIWired
                | Protocol::CloudIIIS
                | Protocol::Stinger3
                | Protocol::Universal(_)
                | Protocol::QuadCast2S
                | Protocol::CloudAlpha
                | Protocol::CloudFlight
        )
    }
}

/// Whether a HID report descriptor declares output report `id`.
pub fn declares_output(descriptor: &[u8], id: u8) -> bool {
    const OUTPUT: u8 = 0x90;
    const REPORT_ID: u8 = 0x84;
    const LONG_ITEM: u8 = 0xfe;
    let (mut at, mut current) = (0, 0);
    while let Some(&prefix) = descriptor.get(at) {
        if prefix == LONG_ITEM {
            at += 3 + descriptor.get(at + 1).map_or(0, |n| *n as usize);
            continue;
        }
        match prefix & 0xfc {
            REPORT_ID => current = descriptor.get(at + 1).copied().unwrap_or(0),
            OUTPUT if current == id => return true,
            _ => {}
        }
        at += 1 + [0, 1, 2, 4][(prefix & 3) as usize];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::declares_output;

    #[test]
    fn finds_the_collection_that_takes_commands() {
        // Vendor collection: report 0x0c in and out, then 0x0d in only.
        let d = [
            0x06, 0x13, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x0c, 0x75, 0x08, 0x95, 0x3f, 0x09, 0x02, 0x81, 0x02,
            0x09, 0x02, 0x91, 0x02, 0x85, 0x0d, 0x09, 0x03, 0x81, 0x02, 0xc0,
        ];
        assert!(declares_output(&d, 0x0c));
        assert!(!declares_output(&d, 0x0d));
        // 0x91 as the *data* of another item is not an output report.
        assert!(!declares_output(&[0x85, 0x0c, 0x09, 0x91, 0x81, 0x02], 0x0c));
        for n in 0..d.len() {
            declares_output(&d[..n], 0x0c);
        }
        assert!(!declares_output(&[0xfe], 1));
    }
}
