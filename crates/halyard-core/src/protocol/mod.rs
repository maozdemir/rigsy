//! HID report encoders and decoders, one module per protocol family.
//!
//! Nothing here performs I/O: encoders return [`Report`]s, decoders take bytes.
//! See `docs/PROTOCOLS.md` for where each layout is documented.

pub mod dart;
pub mod headset;
pub mod lighting;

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
    CloudII,
    CloudIII,
    CloudAlpha,
    CloudFlight,
}

impl Protocol {
    /// Models that fall back to their stored effect when frames stop coming.
    pub fn needs_keepalive(self) -> bool {
        !matches!(
            self,
            Protocol::Dart
                | Protocol::CloudII
                | Protocol::CloudIII
                | Protocol::CloudAlpha
                | Protocol::CloudFlight
        )
    }
}
