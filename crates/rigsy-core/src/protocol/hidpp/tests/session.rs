use super::*;
use crate::{
    protocol::{Report, ReportKind},
    transport::{Transport, TransportError},
};
use std::{collections::VecDeque, time::Duration};

mod safety;

type Exchange = ([u8; 7], Vec<Vec<u8>>);

struct Fake {
    script: VecDeque<Exchange>,
    pending: VecDeque<Vec<u8>>,
}

impl Fake {
    fn new(script: impl IntoIterator<Item = Exchange>) -> Self {
        let software_id = crate::protocol::hidpp::software_id::get().unwrap();
        Self {
            script: script
                .into_iter()
                .map(|(mut request, mut replies)| {
                    request[3] = (request[3] & 0xf0) | software_id;
                    for reply in &mut replies {
                        let address = if matches!(reply.get(2), Some(0xff | 0x8f)) {
                            4
                        } else {
                            3
                        };
                        if let Some(byte) = reply.get_mut(address).filter(|byte| **byte & 0xf == 8)
                        {
                            *byte = (*byte & 0xf0) | software_id;
                        }
                    }
                    (request, replies)
                })
                .collect(),
            pending: VecDeque::new(),
        }
    }

    fn done(&self) {
        assert!(self.script.is_empty());
        assert!(self.pending.is_empty());
    }
}

impl Transport for Fake {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        let (expected, replies) = self.script.pop_front().expect("unexpected request");
        assert_eq!(report.kind, ReportKind::Output);
        assert_eq!(report.bytes, expected);
        assert!(self.pending.is_empty());
        self.pending.extend(replies);
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        Ok(self.pending.pop_front())
    }
}

fn exchange(request: [u8; 7], reply: impl Into<Vec<u8>>) -> Exchange {
    (request, vec![reply.into()])
}

fn session(io: &mut Fake, target: Target) -> Session<'_> {
    Session::new(io, target, Options::default()).unwrap()
}

fn enumeration(slot: u8, features: &[(u8, u16)]) -> Vec<Exchange> {
    let count = features.iter().map(|&(index, _)| index).max().unwrap();
    let mut script = vec![
        exchange([0x10, slot, 0, 8, 0, 1, 0], [0x10, slot, 0, 8, 1, 0, 0]),
        exchange([0x10, slot, 1, 8, 0, 0, 0], [0x10, slot, 1, 8, count, 0, 0]),
    ];
    for index in 0..=count {
        let id = match index {
            0 | 1 => u16::from(index),
            _ => features
                .iter()
                .find(|&&(i, _)| i == index)
                .map_or(0x2000 + u16::from(index), |&(_, id)| id),
        };
        let [hi, lo] = id.to_be_bytes();
        script.push(exchange(
            [0x10, slot, 1, 0x18, index, 0, 0],
            [0x10, slot, 1, 0x18, hi, lo, 0],
        ));
    }
    script
}

#[test]
fn a_busy_live_write_is_sent_only_once() {
    let mut io = Fake::new(enumeration(1, &[(11, 0x8060)]).into_iter().chain([
        exchange([0x10, 1, 0, 8, 0x80, 0x60, 0], [0x10, 1, 0, 8, 11, 0, 0]),
        exchange([0x10, 1, 11, 8, 0, 0, 0], [0x10, 1, 11, 8, 139, 0, 0]),
        exchange(
            [0x10, 1, 11, 0x28, 2, 0, 0],
            [0x10, 1, 0xff, 11, 0x28, 8, 0],
        ),
    ]));
    let error = session(&mut io, Target::ReceiverSlot(1))
        .set_report_rate(2)
        .unwrap_err();
    assert!(matches!(error, Error::Device(DeviceError::Feature(8))));
    io.done();
}

#[test]
fn reads_protocol_features_name_and_unified_battery() {
    let mut io = Fake::new([
        (
            [0x10, 0xff, 0, 0x18, 0, 0, 1],
            vec![
                vec![0x10, 0xff, 0, 0x18, 2, 0, 0],
                vec![0x10, 0xff, 0, 0x18, 2, 1, 1],
            ],
        ),
        exchange([0x10, 0xff, 0, 8, 0, 1, 0], [0x10, 0xff, 0, 8, 1, 0, 0]),
        exchange([0x10, 0xff, 1, 8, 0, 0, 0], [0x10, 0xff, 1, 8, 3, 0, 0]),
        exchange(
            [0x10, 0xff, 1, 0x18, 0, 0, 0],
            [0x10, 0xff, 1, 0x18, 0, 0, 0],
        ),
        exchange(
            [0x10, 0xff, 1, 0x18, 1, 0, 0],
            [0x10, 0xff, 1, 0x18, 0, 1, 0],
        ),
        exchange(
            [0x10, 0xff, 1, 0x18, 2, 0, 0],
            [0x10, 0xff, 1, 0x18, 0, 5, 0],
        ),
        exchange(
            [0x10, 0xff, 1, 0x18, 3, 0, 0],
            [0x10, 0xff, 1, 0x18, 0x10, 4, 0x80],
        ),
        exchange([0x10, 0xff, 0, 8, 0, 5, 0], [0x10, 0xff, 0, 8, 2, 0, 0]),
        exchange([0x10, 0xff, 2, 8, 0, 0, 0], [0x10, 0xff, 2, 8, 17, 0, 0]),
        exchange(
            [0x10, 0xff, 2, 0x18, 0, 0, 0],
            [
                0x11, 0xff, 2, 0x18, b'G', b'5', b'0', b'2', b' ', b'X', b' ', b'L', b'I', b'G',
                b'H', b'T', b'S', b'P', b'E', b'E',
            ],
        ),
        exchange(
            [0x10, 0xff, 2, 0x18, 16, 0, 0],
            [0x10, 0xff, 2, 0x18, b'D', 0, 0],
        ),
        exchange(
            [0x10, 0xff, 0, 8, 0x10, 4, 0],
            [0x10, 0xff, 0, 8, 3, 0x80, 1],
        ),
        exchange(
            [0x10, 0xff, 3, 0x18, 0, 0, 0],
            [
                0x11, 0xff, 3, 0x18, 70, 4, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        ),
    ]);
    let mut s = session(&mut io, Target::Cable);
    assert_eq!(s.version().unwrap(), Version { major: 2, minor: 1 });
    let features = s.features().unwrap();
    assert_eq!(
        features.iter().map(|f| f.id).collect::<Vec<_>>(),
        [0, 1, 5, 0x1004]
    );
    assert_eq!(s.name().unwrap(), "G502 X LIGHTSPEED");
    assert_eq!(
        s.battery().unwrap(),
        Battery::Unified {
            percent: 70,
            level: 4,
            status: 1,
            external_power: 1
        }
    );
    io.done();
}

#[test]
fn busy_retry_ignores_notifications_and_checks_live_dpi_and_rate_choices() {
    let dpi_choices = [
        0x11, 2, 3, 0x18, 0, 0, 100, 0xe0, 50, 0x64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let mut io = Fake::new(
        enumeration(2, &[(3, 0x2201), (9, 0x8060)])
            .into_iter()
            .chain([
                exchange([0x10, 2, 0, 8, 0x22, 1, 0], [0x10, 2, 0, 8, 3, 0, 0]),
                (
                    [0x10, 2, 3, 8, 0, 0, 0],
                    vec![
                        vec![0x10, 1, 3, 8, 99, 0, 0],
                        vec![0x10, 2, 3, 0, 99, 0, 0],
                        vec![0x11, 2],
                        vec![0x10, 2, 0xff, 3, 8, 8, 0],
                    ],
                ),
                exchange([0x10, 2, 3, 8, 0, 0, 0], [0x10, 2, 3, 8, 1, 0, 0]),
                exchange(
                    [0x10, 2, 3, 0x28, 0, 0, 0],
                    [
                        0x11, 2, 3, 0x28, 0, 0x03, 0x20, 0x03, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                        0,
                    ],
                ),
                exchange([0x10, 2, 3, 0x18, 0, 0, 0], dpi_choices),
                exchange([0x10, 2, 3, 0x18, 0, 0, 0], dpi_choices),
                exchange(
                    [0x10, 2, 3, 0x38, 0, 0x06, 0x40],
                    [0x10, 2, 3, 0x38, 0, 0, 0],
                ),
                exchange([0x10, 2, 0, 8, 0x80, 0x60, 0], [0x10, 2, 0, 8, 9, 0, 1]),
                exchange([0x10, 2, 9, 0x18, 0, 0, 0], [0x10, 2, 9, 0x18, 1, 0, 0]),
                exchange([0x10, 2, 9, 8, 0, 0, 0], [0x10, 2, 9, 8, 0x0b, 0, 0]),
                exchange([0x10, 2, 9, 0x28, 2, 0, 0], [0x10, 2, 9, 0x28, 0, 0, 0]),
                exchange([0x10, 2, 9, 8, 0, 0, 0], [0x10, 2, 9, 8, 0x0b, 0, 0]),
            ]),
    );
    let mut s = session(&mut io, Target::ReceiverSlot(2));
    assert_eq!(s.sensor_count().unwrap(), 1);
    assert_eq!(s.dpi(0).unwrap().current, 800);
    assert!(matches!(s.set_dpi(0, 1599), Err(Error::UnsupportedValue)));
    s.set_dpi(0, 1600).unwrap();
    assert_eq!(s.report_rate().unwrap(), 1);
    s.set_report_rate(2).unwrap();
    assert!(matches!(s.set_report_rate(8), Err(Error::UnsupportedValue)));
    io.done();
}

#[test]
fn receiver_unavailable_clears_the_index_and_allows_a_later_read() {
    let mut first = enumeration(2, &[(5, 0x1000)]);
    first.extend([
        exchange([0x10, 2, 0, 8, 0x10, 4, 0], [0x10, 2, 0, 8, 0, 0, 0]),
        exchange([0x10, 2, 0, 8, 0x10, 0, 0], [0x10, 2, 0, 8, 5, 0, 0]),
        exchange([0x10, 2, 5, 8, 0, 0, 0], [0x10, 2, 5, 8, 50, 20, 0]),
        exchange([0x10, 2, 5, 8, 0, 0, 0], [0x10, 2, 0x8f, 5, 8, 8, 0]),
        exchange([0x10, 2, 0, 0x18, 0, 0, 1], [0x10, 2, 0, 0x18, 4, 2, 1]),
    ]);
    first.extend(enumeration(2, &[(6, 0x1000)]));
    first.extend([
        exchange([0x10, 2, 0, 8, 0x10, 4, 0], [0x10, 2, 0, 8, 0, 0, 0]),
        exchange([0x10, 2, 0, 8, 0x10, 0, 0], [0x10, 2, 0, 8, 6, 0, 0]),
        exchange([0x10, 2, 6, 8, 0, 0, 0], [0x10, 2, 6, 8, 45, 20, 0]),
    ]);
    let mut io = Fake::new(first);
    let mut s = session(&mut io, Target::ReceiverSlot(2));
    assert!(matches!(
        s.battery().unwrap(),
        Battery::Level { percent: 50, .. }
    ));
    assert!(matches!(s.battery(), Err(Error::ReceiverUnavailable)));
    assert!(matches!(
        s.battery().unwrap(),
        Battery::Level { percent: 45, .. }
    ));
    io.done();
}

#[test]
fn timeout_and_retry_limit_are_distinct() {
    let request = [0x10, 0xff, 0, 0x18, 0, 0, 1];
    let busy = [0x10, 0xff, 0xff, 0, 0x18, 8, 0];
    let mut io = Fake::new([exchange(request, busy), exchange(request, busy)]);
    let options = Options {
        busy_retries: 1,
        ..Options::default()
    };
    let mut s = Session::new(&mut io, Target::Cable, options).unwrap();
    assert!(matches!(
        s.version(),
        Err(Error::Device(DeviceError::Feature(8)))
    ));
    io.done();

    let options = Options {
        timeout: Duration::from_millis(5),
        ..Options::default()
    };
    let mut io = Fake::new([(request, vec![])]);
    let mut s = Session::new(&mut io, Target::Cable, options).unwrap();
    assert!(matches!(s.version(), Err(Error::Timeout)));
    io.done();

    let mut io = Fake::new([([0x10, 2, 0, 0x18, 0, 0, 1], vec![])]);
    let mut s = Session::new(&mut io, Target::ReceiverSlot(2), options).unwrap();
    assert!(matches!(s.version(), Err(Error::ReceiverUnavailable)));
    io.done();
}
