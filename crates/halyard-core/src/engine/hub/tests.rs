use std::{
    cell::Cell,
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use super::*;
use crate::engine::zmtp::Socket;
use crate::engine::{
    protocol_tests::{handshake, peer, read},
    wire::Table,
};
use std::io::Write;

fn hex(text: &str) -> Vec<u8> {
    text.split_whitespace()
        .map(|s| u8::from_str_radix(s, 16).unwrap())
        .collect()
}

fn gains() -> [f32; 10] {
    [-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0]
}

fn list_reply() -> Vec<u8> {
    hex(include_str!("fixtures/list_reply.hex"))
}
fn info_reply() -> Vec<u8> {
    hex(include_str!("fixtures/info_reply.hex"))
}
fn ack() -> Vec<u8> {
    hex(include_str!("fixtures/ack.hex"))
}
fn error() -> Vec<u8> {
    hex(include_str!("fixtures/error.hex"))
}

fn devices(ids: &[u64]) -> Vec<u8> {
    use super::super::wire::table;
    let mut b = flatbuffers::FlatBufferBuilder::new();
    let ids = b.create_vector(ids);
    let data = table(&mut b, |b| b.push_slot_always(4, ids));
    let wrapper = table(&mut b, |b| {
        b.push_slot(4, 1u8, 0);
        b.push_slot_always(6, data);
    });
    let root = table(&mut b, |b| {
        b.push_slot(6, 2u8, 0);
        b.push_slot_always(8, wrapper);
    });
    b.finish(root, None);
    b.finished_data().to_vec()
}

fn information(id: u64, vendor: &str, primary: &str, wireless: &str) -> Vec<u8> {
    information_reply(id, vendor, primary, wireless, None)
}

fn information_reply(
    id: u64, vendor: &str, primary: &str, wireless: &str, error: Option<&str>,
) -> Vec<u8> {
    use super::super::wire::table;
    let mut b = flatbuffers::FlatBufferBuilder::new();
    let vendor = b.create_string(vendor);
    let primary = b.create_string(primary);
    let wireless = b.create_string(wireless);
    let error = error.map(|s| b.create_string(s));
    let data = table(&mut b, |b| {
        b.push_slot_always(20, vendor);
        b.push_slot_always(26, primary);
        b.push_slot_always(28, wireless);
    });
    let wrapper = table(&mut b, |b| {
        b.push_slot(4, 1u8, 0);
        b.push_slot_always(6, data);
    });
    let root = table(&mut b, |b| {
        b.push_slot(4, id, 0);
        b.push_slot(6, 1u8, 0);
        b.push_slot_always(8, wrapper);
        if let Some(error) = error {
            b.push_slot_always(10, error);
        }
    });
    b.finish(root, None);
    b.finished_data().to_vec()
}

#[test]
fn empty_error_is_success_in_device_information() {
    let reply = information_reply(42, "03f0", "02cc", "ffff", Some(""));
    assert_eq!(
        Message::DeviceInformation(42).decode(&reply),
        Ok(Reply::Device {
            vendor: Some(0x03f0),
            products: [Some(0x02cc), Some(0xffff)],
        })
    );
}

#[test]
fn accepts_prefixed_mixed_case_and_zero_padded_ids() {
    let bytes = information(42, "0X000003f0", "0x000002Cc", "0000FfFf");
    assert_eq!(
        Message::DeviceInformation(42).decode(&bytes).unwrap(),
        Reply::Device {
            vendor: Some(0x03f0),
            products: [Some(0x02cc), Some(0xffff)]
        }
    );
}

fn shape(bytes: &[u8]) -> (u64, u8, u8, Table<'_>) {
    let root = Table::root(bytes).unwrap();
    assert!(root.text(3).unwrap().is_none());
    let wrapper = root.child(2).unwrap();
    (
        u64::from_le_bytes(root.scalar(0).unwrap()),
        root.byte(1).unwrap(),
        wrapper.byte(0).unwrap(),
        wrapper.child(1).unwrap(),
    )
}

fn bands(table: Table<'_>) -> Vec<(u16, f32, u8)> {
    for i in 0..4 {
        assert_eq!(table.field(i, 1).unwrap(), None);
    }
    table
        .tables(4)
        .unwrap()
        .into_iter()
        .map(|t| {
            (
                u16::from_le_bytes(t.scalar(1).unwrap()),
                t.float(0).unwrap(),
                t.byte(2).unwrap(),
            )
        })
        .collect()
}

#[test]
fn fixed_request_fixtures_and_closed_tags() {
    let cases = [
        (
            Message::DeviceList,
            include_str!("fixtures/list_request.hex"),
            (0, 2, 1),
        ),
        (
            Message::DeviceInformation(42),
            include_str!("fixtures/info_request.hex"),
            (42, 1, 1),
        ),
        (
            Message::OnboardEqConfiguration(42, gains()),
            include_str!("fixtures/eq_request.hex"),
            (42, 1, 60),
        ),
    ];
    for (message, fixture, expected) in cases {
        // Exhaustive on the outbound enum: a new variant requires review here.
        match message {
            Message::Greeting => unreachable!(),
            Message::DeviceList
            | Message::DeviceInformation(_)
            | Message::OnboardEqConfiguration(..) => {}
        }
        let actual = message.encode();
        let fixture = hex(fixture);
        let (id, action, tag, payload) = shape(&actual);
        let (want_id, want_action, want_tag, want_payload) = shape(&fixture);
        assert_eq!((id, action, tag), expected);
        assert_eq!((id, action, tag), (want_id, want_action, want_tag));
        if tag == 60 {
            assert_eq!(bands(payload), bands(want_payload));
        } else {
            assert_eq!(payload.field(0, 4).unwrap(), None);
        }
    }
    assert_eq!(Message::Greeting.encode(), [0x77, 1, 0x24]);
}

#[test]
fn fixed_reply_fixtures_and_corruptions() {
    assert_eq!(
        Message::DeviceList.decode(&list_reply()).unwrap(),
        Reply::Devices(vec![7, 42])
    );
    assert_eq!(
        Message::DeviceInformation(42)
            .decode(&info_reply())
            .unwrap(),
        Reply::Device {
            vendor: Some(0x03f0),
            products: [Some(0xffff), Some(0x02cc)]
        }
    );
    let eq = Message::OnboardEqConfiguration(42, gains());
    assert_eq!(eq.decode(&ack()).unwrap(), Reply::Okay);
    assert_eq!(eq.decode(&error()).unwrap_err(), "Headset rejected EQ");
    for (message, bytes) in [
        (Message::DeviceList, list_reply()),
        (Message::DeviceInformation(42), info_reply()),
        (eq, error()),
    ] {
        for end in 0..bytes.len() {
            assert!(message.decode(&bytes[..end]).is_err());
        }
        let mut corrupt = bytes.clone();
        corrupt[..4].fill(255);
        assert!(message.decode(&corrupt).is_err());
        for at in 0..bytes.len() {
            let mut corrupt = bytes.clone();
            corrupt[at] ^= 255;
            let _ = message.decode(&corrupt);
        }
    }
}

struct Fake {
    busy: bool,
    events: Arc<Mutex<Vec<&'static str>>>,
    replies: VecDeque<Vec<u8>>,
}

impl Host for Fake {
    fn in_use(&mut self) -> Result<bool, String> {
        self.events.lock().unwrap().push("check");
        Ok(self.busy)
    }
    fn launch(&mut self, _: &dyn Fn() -> bool) -> Result<impl Session, String> {
        self.events.lock().unwrap().push("launch");
        Ok(FakeSession {
            events: self.events.clone(),
            replies: std::mem::take(&mut self.replies),
        })
    }
}

struct FakeSession {
    events: Arc<Mutex<Vec<&'static str>>>,
    replies: VecDeque<Vec<u8>>,
}

struct FakeClock(Cell<Instant>);

impl Default for FakeClock {
    fn default() -> Self {
        Self(Cell::new(Instant::now()))
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        self.0.get()
    }

    fn sleep(&self, duration: Duration) {
        self.0.set(self.now() + duration);
    }
}

impl Session for FakeSession {
    fn exchange(
        &mut self,
        msg: Message,
        cancelled: &dyn Fn() -> bool,
        start: impl FnOnce(),
    ) -> Result<Reply, String> {
        check(cancelled).map_err(|e| e.to_string())?;
        let event = match msg {
            Message::Greeting => "greeting",
            Message::DeviceList => "list",
            Message::DeviceInformation(7) => "info 7",
            Message::DeviceInformation(42) => "info 42",
            Message::DeviceInformation(_) => panic!("unexpected base ID"),
            Message::OnboardEqConfiguration(id, sent) => {
                assert_eq!((id, sent), (42, gains()));
                "EQ"
            }
        };
        self.events.lock().unwrap().push(event);
        let reply = self.replies.pop_front().expect("unexpected message");
        if reply.is_empty() {
            return Err("fake transport failure".into());
        }
        start();
        msg.decode(&reply)
    }
}
impl Drop for FakeSession {
    fn drop(&mut self) {
        self.events.lock().unwrap().push("close");
    }
}

#[test]
fn fake_job_order_retry_and_errors() {
    let hello = vec![0x77, 1, 0x24];
    let mut empty = list_reply();
    let n = empty.len();
    empty[n - 20] = 0;
    let mut other = info_reply();
    other[32..40].copy_from_slice(&7u64.to_le_bytes());
    let v = other.windows(4).position(|s| s == b"02cc").unwrap();
    other[v..v + 4].copy_from_slice(b"06be");
    for (busy, replies, want, events) in [
        (
            false,
            vec![
                hello.clone(),
                empty,
                list_reply(),
                other.clone(),
                info_reply(),
                ack(),
            ],
            Ok(()),
            &[
                "check", "launch", "greeting", "list", "list", "info 7", "info 42", "EQ", "close",
            ][..],
        ),
        (
            false,
            vec![
                hello.clone(),
                list_reply(),
                other.clone(),
                info_reply(),
                error(),
            ],
            Err("Headset rejected EQ"),
            &[
                "check", "launch", "greeting", "list", "info 7", "info 42", "EQ", "close",
            ][..],
        ),
        (true, vec![], Err(IN_USE), &["check"][..]),
    ] {
        let mut host = Fake {
            busy,
            replies: replies.into(),
            events: Default::default(),
        };
        let context = Job::new(&|| false, &|| false);
        let result = run(
            &mut host,
            (0x03f0, 0x02cc),
            gains(),
            &context,
            &FakeClock::default(),
        );
        assert_eq!(
            result.as_ref().map_err(String::as_str),
            want.as_ref().map_err(|e| *e)
        );
        assert_eq!(*host.events.lock().unwrap(), events);
    }
}

#[test]
fn a_cancelled_job_never_checks_or_launches_the_hub() {
    let mut host = Fake {
        busy: false,
        events: Default::default(),
        replies: VecDeque::new(),
    };
    assert!(run(
        &mut host,
        (0x03f0, 0x02cc),
        gains(),
        &Job::new(&|| true, &|| false),
        &FakeClock::default()
    )
    .is_err());
    assert!(host.events.lock().unwrap().is_empty());
}

fn discover(replies: Vec<Vec<u8>>) -> (Result<(), String>, Vec<&'static str>) {
    let mut host = Fake {
        busy: false,
        events: Default::default(),
        replies: std::iter::once(Message::Greeting.encode())
            .chain(replies)
            .collect(),
    };
    let result = run(
        &mut host,
        (0x03f0, 0x02cc),
        gains(),
        &Job::new(&|| false, &|| false),
        &FakeClock::default(),
    );
    let events = host.events.lock().unwrap().clone();
    (result, events)
}

#[test]
fn polls_past_unrelated_devices_and_uses_the_primary_product_id() {
    let (result, events) = discover(vec![
        devices(&[7]),
        information(7, "03f0", "ffff", "ffff"),
        devices(&[7, 42]),
        information(42, "03f0", "02cc", "ffff"),
        ack(),
    ]);
    assert_eq!(result, Ok(()));
    assert_eq!(
        &events[3..],
        ["list", "info 7", "list", "info 42", "EQ", "close"]
    );
}

#[test]
fn info_error_skips_one_id_and_allows_one_retry() {
    let (result, events) = discover(vec![
        devices(&[7, 42, 42]),
        error(),
        error(),
        devices(&[7, 42]),
        error(),
        info_reply(),
        ack(),
    ]);
    assert_eq!(result, Ok(()));
    assert_eq!(
        &events[3..],
        ["list", "info 7", "info 42", "list", "info 7", "info 42", "EQ", "close"]
    );
}

#[test]
fn several_matching_ids_are_refused() {
    let (result, events) = discover(vec![
        list_reply(),
        information(7, "03f0", "02cc", "ffff"),
        info_reply(),
    ]);
    assert_eq!(
        result.unwrap_err(),
        "The headset hub found multiple Cloud III S Wireless devices."
    );
    assert!(!events.contains(&"EQ"));
}

#[test]
fn the_discovery_deadline_covers_lists_and_information_retries() {
    let mut host = Fake {
        busy: false,
        events: Default::default(),
        replies: std::iter::once(Message::Greeting.encode())
            .chain((0..100).flat_map(|poll| {
                [Some(devices(&[7, 7])), (poll < 2).then(error)]
                    .into_iter()
                    .flatten()
            }))
            .collect(),
    };
    let clock = FakeClock::default();
    let start = clock.now();
    let result = run(
        &mut host,
        (0x03f0, 0x02cc),
        gains(),
        &Job::new(&|| false, &|| false),
        &clock,
    );
    assert_eq!(result.unwrap_err(), NO_MATCH);
    assert_eq!(clock.now() - start, Duration::from_secs(10));
    let events = host.events.lock().unwrap();
    assert_eq!(events.iter().filter(|&&event| event == "list").count(), 100);
    assert_eq!(events.iter().filter(|&&event| event == "info 7").count(), 2);
}

#[test]
fn malformed_info_and_transport_failure_are_fatal() {
    for (bytes, expected) in [
        (vec![0], "Invalid headset hub reply."),
        (vec![], "fake transport failure"),
    ] {
        let (result, events) = discover(vec![devices(&[7, 42]), bytes]);
        assert_eq!(result.unwrap_err(), expected);
        assert_eq!(&events[3..], ["list", "info 7", "close"]);
    }
}

#[test]
fn a_profile_change_during_discovery_skips_the_write() {
    let mut other = info_reply();
    other[32..40].copy_from_slice(&7u64.to_le_bytes());
    let i = other.windows(4).position(|s| s == b"03F0").unwrap();
    other[i] = b'1';
    let mut host = Fake {
        busy: false,
        events: Default::default(),
        replies: [
            Message::Greeting.encode(),
            list_reply(),
            other,
            info_reply(),
        ]
        .into(),
    };
    let events = host.events.clone();
    let superseded = || events.lock().unwrap().last() == Some(&"info 42");
    assert!(run(
        &mut host,
        (0x03f0, 0x02cc),
        gains(),
        &Job::new(&|| false, &superseded),
        &FakeClock::default()
    )
    .is_err());
    assert_eq!(
        *events.lock().unwrap(),
        ["check", "launch", "greeting", "list", "info 7", "info 42", "close"]
    );
}

#[test]
fn greeting_list_and_long_eq_frame_over_an_ephemeral_rep_socket() {
    let (addr, server) = peer(|mut stream| {
        handshake(&mut stream, b"REP", b"REQ", 1);
        for (index, reply) in [vec![0x77, 1, 0x24], list_reply(), ack()]
            .into_iter()
            .enumerate()
        {
            assert_eq!(read(&mut stream, 2), [1, 0]);
            if index == 2 {
                assert_eq!(read(&mut stream, 1), [2]);
                let len = u64::from_be_bytes(read(&mut stream, 8).try_into().unwrap());
                assert!(len > 255);
                let msg = read(&mut stream, len as usize);
                let (id, action, tag, payload) = shape(&msg);
                assert_eq!((id, action, tag), (42, 1, 60));
                assert_eq!(
                    bands(payload),
                    bands(shape(&hex(include_str!("fixtures/eq_request.hex"))).3)
                );
            } else {
                let header = read(&mut stream, 2);
                assert_eq!(header[0], 0);
                let msg = read(&mut stream, header[1].into());
                if index == 0 {
                    assert_eq!(msg, reply);
                } else {
                    let (id, action, tag, _) = shape(&msg);
                    assert_eq!((id, action, tag), (0, 2, 1));
                }
            }
            stream.write_all(&[1, 0, 0, reply.len() as u8]).unwrap();
            stream.write_all(&reply).unwrap();
        }
    });
    let mut req = Connection::connect(addr, Socket::Req, TIMEOUT).unwrap();
    assert_eq!(
        exchange(&mut req, Message::Greeting, &mut || Ok(()), || {}).unwrap(),
        Reply::Okay
    );
    assert_eq!(
        exchange(&mut req, Message::DeviceList, &mut || Ok(()), || {}).unwrap(),
        Reply::Devices(vec![7, 42])
    );
    let eq_started = Cell::new(false);
    assert_eq!(
        exchange(
            &mut req,
            Message::OnboardEqConfiguration(42, gains()),
            &mut || Ok(()),
            || eq_started.set(true)
        )
        .unwrap(),
        Reply::Okay
    );
    assert!(eq_started.get());
    server.join().unwrap();
}
