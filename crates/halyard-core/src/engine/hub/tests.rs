use std::{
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

impl Session for FakeSession {
    fn exchange(&mut self, msg: Message, _: &dyn Fn() -> bool) -> Result<Reply, String> {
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
        msg.decode(&self.replies.pop_front().expect("unexpected message"))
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
        (
            false,
            vec![hello, list_reply(), other, {
                let mut reply = info_reply();
                let i = reply.windows(4).position(|s| s == b"03F0").unwrap();
                reply[i] = b'1';
                reply
            }],
            Err(NO_MATCH),
            &[
                "check", "launch", "greeting", "list", "info 7", "info 42", "close",
            ][..],
        ),
        (true, vec![], Err(IN_USE), &["check"][..]),
    ] {
        let mut host = Fake {
            busy,
            replies: replies.into(),
            events: Default::default(),
        };
        let result = run(&mut host, (0x03f0, 0x02cc), gains(), &|| false, &|| false);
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
    assert!(run(&mut host, (0x03f0, 0x02cc), gains(), &|| true, &|| false).is_err());
    assert!(host.events.lock().unwrap().is_empty());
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
    assert!(run(&mut host, (0x03f0, 0x02cc), gains(), &|| false, &superseded).is_err());
    assert_eq!(
        *events.lock().unwrap(),
        ["check", "launch", "greeting", "list", "info 7", "info 42", "close"]
    );
}

#[test]
fn greeting_and_list_over_an_ephemeral_rep_socket() {
    let (addr, server) = peer(|mut stream| {
        handshake(&mut stream, b"REP", b"REQ", 1);
        for reply in [vec![0x77, 1, 0x24], list_reply()] {
            assert_eq!(read(&mut stream, 2), [1, 0]);
            let header = read(&mut stream, 2);
            assert_eq!(header[0], 0);
            let msg = read(&mut stream, header[1].into());
            if reply.len() == 3 {
                assert_eq!(msg, reply);
            } else {
                let (id, action, tag, _) = shape(&msg);
                assert_eq!((id, action, tag), (0, 2, 1));
            }
            stream.write_all(&[1, 0, 0, reply.len() as u8]).unwrap();
            stream.write_all(&reply).unwrap();
        }
    });
    let mut req = Connection::connect(addr, Socket::Req, TIMEOUT).unwrap();
    assert_eq!(
        exchange(&mut req, Message::Greeting, &mut || Ok(())).unwrap(),
        Reply::Okay
    );
    assert_eq!(
        exchange(&mut req, Message::DeviceList, &mut || Ok(())).unwrap(),
        Reply::Devices(vec![7, 42])
    );
    server.join().unwrap();
}
