//! Pretend hardware, for the demo mode and the tests.
//!
//! A simulated device sits behind the same [`Transport`] trait as real ones and
//! speaks the same bytes, so everything above it runs unchanged.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use crate::{
    protocol::{Protocol, Report, ReportKind},
    transport::{Transport, TransportError},
};

/// Models shown by `--demo`.
pub const DEMO_MODELS: &[&str] = &[
    "alloy-origins", "alloy-origins-60", "pulsefire-dart-wireless", "pulsefire-surge",
    "cloud-alpha-wireless", "quadcast-s",
];

pub struct Sim {
    protocol: Protocol,
    replies: VecDeque<Vec<u8>>,
    /// Headset registers: muted, sidetone, volume, auto-off, prompts.
    muted: u8,
    sidetone: u8,
    volume: u8,
    auto_off: u8,
    prompts: u8,
    log: Arc<Mutex<Vec<Report>>>,
}

impl Sim {
    pub fn new(protocol: Protocol) -> Self {
        Sim {
            protocol,
            replies: VecDeque::new(),
            muted: 0,
            sidetone: 1,
            volume: 8,
            auto_off: 20,
            prompts: 1,
            log: Arc::default(),
        }
    }

    /// Everything sent so far; keeps the most recent 4096 reports.
    pub fn log(&self) -> Arc<Mutex<Vec<Report>>> {
        self.log.clone()
    }

    fn reply(&mut self, bytes: &[u8]) {
        let mut b = bytes.to_vec();
        b.resize(64, 0);
        self.replies.push_back(b);
    }

    fn alpha(&mut self, cmd: u8, value: u8) {
        match cmd {
            16 => self.sidetone = value,
            17 => self.volume = value,
            18 => self.auto_off = value,
            19 => self.prompts = value,
            21 => self.muted = value,
            _ => {}
        }
        let v = match cmd {
            3 => 2,
            5 | 16 => self.sidetone,
            6 | 17 => self.volume,
            7 | 18 => self.auto_off,
            8 => 1,
            9 | 19 => self.prompts,
            10 | 21 => self.muted,
            11 => 76,
            _ => 0,
        };
        self.reply(&[0x21, 0xbb, cmd, v]);
    }

    fn dart(&mut self, m: &[u8]) {
        match (m[0], m[1]) {
            (0x46, _) => self.reply(&[0x46, 0, 0, 1, 1]),
            (0x50, 0) => self.reply(&[0x50, 0, 0, 0x1d, 0xe1, 0x16, 0x51, 0x09, 4, 0, 1, 4]),
            (0x50, 3) => self.reply(&[
                0x50, 3, 0, 0x31, 0, 0, 5, 16, 0, 8, 0, 16, 0, 32, 0, 64, 0, 0x40, 1, 255, 80, 60, 0,
                214, 170, 40, 120, 255, 180, 60, 255, 255, 190, 40,
            ]),
            (0x51, _) => self.reply(&[0x51, 0, 0, 3, 58, 0, 0x0f]),
            _ => {}
        }
    }
}

impl Transport for Sim {
    fn send(&mut self, r: &Report) -> Result<(), TransportError> {
        {
            let mut log = self.log.lock().unwrap();
            if log.len() >= 4096 {
                log.drain(..2048);
            }
            log.push(r.clone());
        }
        if r.kind == ReportKind::Output {
            match self.protocol {
                Protocol::Dart => self.dart(&r.bytes[1..]),
                Protocol::CloudAlpha => self.alpha(r.bytes[2], r.bytes[3]),
                _ => {}
            }
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        Ok(self.replies.pop_front())
    }
}
