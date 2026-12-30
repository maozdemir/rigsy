//! Pretend hardware, for the demo mode and the tests.
//!
//! A simulated device sits behind the same [`Transport`] trait as real ones and
//! speaks the same bytes, so everything above it runs unchanged.

mod logitech;
pub(crate) use logitech::G502;

use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use crate::{
    protocol::{universal::DeviceKind, Protocol, Report, ReportKind},
    transport::{Transport, TransportError},
};

/// Models shown by `--demo`.
pub const DEMO_MODELS: &[&str] = &[
    "alloy-origins", "alloy-origins-60", "pulsefire-dart-wireless", "pulsefire-surge",
    "cloud-alpha-wireless", "cloud-iii-s-wireless", "quadcast-s",
    "cloud-iii-wireless", "cloud-stinger-3-wireless", "cloud-stinger-3-wireless-xbox",
    "cloud-stinger-3-wireless-ps", "cloud-iii", "cloud-alpha-2-wireless", "cloud-flight-2", "cloudx-flight-2",
    "solocast-2", "solocast-2-pro", "flipcast", "quadcast-2-s", crate::catalog::G502_X,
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
    feature_cmd: u8,
    filters: u8,
    polar: u8,
    balance: u8,
    log: Arc<Mutex<Vec<Report>>>,
    /// The headset is switched off; only its dongle answers.
    off: Arc<AtomicBool>,
    announced_off: bool,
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
            feature_cmd: 0,
            filters: 0,
            polar: 1,
            balance: 4,
            log: Arc::default(),
            off: Arc::default(),
            announced_off: false,
        }
    }

    /// Everything sent so far; keeps the most recent 4096 reports.
    pub fn log(&self) -> Arc<Mutex<Vec<Report>>> {
        self.log.clone()
    }

    pub fn off_switch(&self) -> Arc<AtomicBool> {
        self.off.clone()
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

    fn cloud3s(&mut self, m: &[u8]) {
        let (query, cmd, v) = (m[3] == 1, m[5], m[6]);
        if !query {
            match cmd {
                0x01 => self.muted = v,
                0x0b => self.prompts = v,
                0x0d => self.sidetone = v,
                0x4a => self.auto_off = (u16::from_be_bytes([m[6], m[7]]) / 60) as u8,
                _ => {}
            }
            return;
        }
        let secs = (u16::from(self.auto_off) * 60).to_be_bytes();
        let (hi, lo) = match cmd {
            0x02 => (2, 0),
            0x04 => (self.muted, 0),
            0x06 => (85, 0),
            0x14 => (self.prompts, 0),
            0x16 => (self.sidetone, 0),
            0x4b => (secs[0], secs[1]),
            0x4d => (2, 0),
            _ => (0, 0),
        };
        self.reply(&[0x0c, 2, 3, 1, 0, cmd, hi, lo]);
    }

    fn cloud3(&mut self, m: &[u8]) {
        let value = match m[1] {
            1 => { self.sidetone = m[2]; return; }
            2 => { self.auto_off = m[2]; return; }
            3 => { self.muted = m[2]; return; }
            0x82 => 1,
            0x84 => self.sidetone,
            0x85 => self.auto_off,
            0x86 => self.muted,
            0x89 => { self.reply(&[0x66, 0x89, 15, 1, 78]); return; }
            0x8a => 0,
            0x8f => 2,
            _ => return,
        };
        self.reply(&[0x66, m[1], value]);
    }

    fn universal(&mut self, device: DeviceKind, m: &[u8]) {
        match (m[0], m[1]) {
            (0x10, 1) => {
                let mut status = [0; 64];
                status[..2].copy_from_slice(&[0x11, 1]);
                status[0x2b..0x2d].copy_from_slice(&[1, 1]);
                status[0x33] = 1;
                self.reply(&status);
            }
            (0x52, 1) => self.reply(&[0x53, 1, !self.off.load(Ordering::Relaxed) as u8]),
            (0x50, 2) => self.reply(&[0x51, 2, 82, 0, 20, 0, 0x60, 0x0f, 0, 0, 10]),
            (0x54, 1) => {
                self.auto_off = (u32::from_le_bytes([m[4], m[5], m[6], 0]) / 60) as u8;
                self.reply(&[0xff, 1]);
            }
            (0x60, 1) => {
                self.filters = m[5];
                self.reply(&[0xff, 1]);
            }
            (0x54, 2) => {
                let [lo, mid, hi, _] = (u32::from(self.auto_off) * 60).to_le_bytes();
                self.reply(&[0x55, 2, lo, mid, hi]);
            }
            (0x60, 2) => {
                let mut audio = [0; 28];
                audio[..4].copy_from_slice(&[0x61, 2, 0, 0]);
                audio[2] = match device {
                    DeviceKind::Alpha2 => 0x69,
                    DeviceKind::Flight2 => 0x09,
                    DeviceKind::SoloCast2 => 0x04,
                    DeviceKind::SoloCast2Pro => 0x51,
                    DeviceKind::FlipCast => 0x10,
                };
                audio[3] = (device == DeviceKind::Alpha2) as u8;
                audio[4] = self.muted;
                audio[7] = self.filters;
                audio[8] = self.sidetone;
                audio[9] = self.volume;
                audio[10] = 1;
                audio[11] = 3;
                audio[12] = 0x80;
                audio[13] = 1;
                audio[14] = 50;
                self.reply(&audio);
            }
            _ => {}
        }
    }

    fn quadcast(&mut self, m: &[u8]) {
        let value = match m[1] {
            5 => { self.polar = m[2]; self.polar }
            6 => { self.muted = m[2]; self.muted }
            0x0a => { self.balance = m[2]; self.balance }
            0x85 => self.polar,
            0x86 => self.muted,
            0x8a => self.balance,
            0x8c => 1,
            _ => return,
        };
        self.reply(&[0x77, m[1], value]);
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
        if self.protocol == Protocol::CloudIIIWired && r.kind == ReportKind::Feature {
            self.feature_cmd = r.bytes[1];
            if self.feature_cmd == 0x86 {
                self.sidetone = r.bytes[2];
            }
        }
        if r.kind == ReportKind::Output {
            match self.protocol {
                Protocol::Dart => self.dart(&r.bytes[1..]),
                Protocol::CloudAlpha => self.alpha(r.bytes[2], r.bytes[3]),
                Protocol::CloudIIIS | Protocol::Stinger3 => self.cloud3s(&r.bytes),
                Protocol::CloudIII | Protocol::CloudIII0fcc => self.cloud3(&r.bytes),
                Protocol::Universal(device) => self.universal(device, &r.bytes),
                Protocol::QuadCast2S => self.quadcast(&r.bytes),
                _ => {}
            }
        }
        Ok(())
    }

    fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, TransportError> {
        let value = match (self.protocol, id, self.feature_cmd) {
            (Protocol::CloudIIIWired, 0x20, 4) => 2,
            (Protocol::CloudIIIWired, 0x20, 6 | 0x86) => self.sidetone,
            _ => return Err(TransportError("Unexpected feature read.".into())),
        };
        let mut reply = vec![0; len];
        reply[..3].copy_from_slice(&[id, self.feature_cmd, value]);
        Ok(reply)
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let off = self.off.load(Ordering::Relaxed);
        if self.protocol == Protocol::CloudIIIS && off != self.announced_off {
            self.announced_off = off;
            self.reply(&[0x0d, 0, 0, 0, 12, !off as u8]);
        }
        Ok(self.replies.pop_front())
    }
}
