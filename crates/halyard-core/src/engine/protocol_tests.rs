use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
};

use super::wire::{decode, encode, Message, Reply};
use super::zmtp::{Connection, Socket};
use super::*;

pub(super) fn read(stream: &mut TcpStream, size: usize) -> Vec<u8> {
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).unwrap();
    bytes
}

pub(super) fn peer(serve: impl FnOnce(TcpStream) + Send + 'static) -> (std::net::SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    assert!(addr.port() >= 32768);
    (
        addr,
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream.set_nodelay(true).unwrap();
            serve(stream);
        }),
    )
}

pub(super) fn handshake(stream: &mut TcpStream, remote: &[u8; 3], local: &[u8; 3], minor: u8) {
    let signature = [255, 0, 0, 0, 0, 0, 0, 0, 1, 127];
    assert_eq!(read(stream, 10), signature);
    stream.write_all(&signature).unwrap();
    assert_eq!(read(stream, 1), [3]);
    stream.write_all(&[3]).unwrap();
    assert_eq!(&read(stream, 53)[..5], b"\x01NULL");
    let mut greeting = [0; 53];
    greeting[0] = minor;
    greeting[1..5].copy_from_slice(b"NULL");
    stream.write_all(&greeting[..9]).unwrap();
    thread::sleep(Duration::from_millis(10));
    stream.write_all(&greeting[9..]).unwrap();
    assert_eq!(read(stream, 2), [4, 25]);
    let ready = read(stream, 25);
    assert_eq!(&ready[..22], b"\x05READY\x0bSocket-Type\0\0\0\x03");
    assert_eq!(&ready[22..], local);
    stream
        .write_all(b"\x04\x19\x05READY\x0bSocket-Type\0\0\0\x03")
        .unwrap();
    stream.write_all(remote).unwrap();
}

#[test]
fn req_handshake_split_frames_and_ping() {
    let (addr, server) = peer(|mut stream| {
        handshake(&mut stream, b"REP", b"REQ", 1);
        assert_eq!(read(&mut stream, 2), [1, 0]);
        assert_eq!(read(&mut stream, 9), [2, 0, 0, 0, 0, 0, 0, 1, 0]);
        assert_eq!(read(&mut stream, 256), [42; 256]);
        stream.write_all(b"\x04\x09\x04PING\0\0hi").unwrap();
        assert_eq!(read(&mut stream, 9), b"\x04\x07\x04PONGhi");
        stream.write_all(&[1]).unwrap();
        thread::sleep(Duration::from_millis(10));
        stream.write_all(&[0, 0, 3, 0x77]).unwrap();
        stream.write_all(&[1, 0x24]).unwrap();
    });
    let mut req = Connection::connect(addr, Socket::Req, Duration::from_secs(2)).unwrap();
    assert_eq!(req.request(&[42; 256]).unwrap(), [0x77, 1, 0x24]);
    server.join().unwrap();
}

#[test]
fn sub_handshake_subscribes_to_audio_topic() {
    for minor in [0, 1] {
        let (addr, server) = peer(move |mut stream| {
            handshake(&mut stream, b"PUB", b"SUB", minor);
            if minor == 0 {
                assert_eq!(read(&mut stream, 6), b"\0\x04\x01\x0d\x01\0");
            } else {
                assert_eq!(read(&mut stream, 15), b"\x04\x0d\x09SUBSCRIBE\x0d\x01\0");
            }
            stream.write_all(b"\0\x04\x0d\x01\0x").unwrap();
        });
        let mut sub = Connection::connect(addr, Socket::Sub, Duration::from_secs(2)).unwrap();
        sub.subscribe(wire::TOPIC).unwrap();
        assert_eq!(sub.publication().unwrap(), b"\x0d\x01\0x");
        server.join().unwrap();
    }
}

#[test]
fn oversize_error_and_timeout_poison_req() {
    for frame in [
        vec![2, 0, 0, 0, 0, 0, 16, 0, 1],
        b"\x04\x0a\x05ERROR\x03bad".to_vec(),
        vec![],
    ] {
        let (addr, server) = peer(move |mut stream| {
            handshake(&mut stream, b"REP", b"REQ", 0);
            assert_eq!(read(&mut stream, 5), [1, 0, 0, 1, 42]);
            stream.write_all(&frame).unwrap();
            if frame.is_empty() {
                thread::sleep(Duration::from_millis(400));
            }
        });
        let mut req = Connection::connect(addr, Socket::Req, Duration::from_millis(250)).unwrap();
        assert!(req.request(&[42]).is_err());
        assert_eq!(
            req.request(&[42]).unwrap_err().kind(),
            std::io::ErrorKind::NotConnected
        );
        server.join().unwrap();
    }
}

#[test]
fn round_trips_and_corruption() {
    let messages = [
        Message::Request(Request::Start),
        Message::Request(Request::Stop),
        Message::Request(Request::Version),
        Message::Request(Request::Output("Speakers".into())),
        Message::Request(Request::ChatOutput("Chat".into())),
        Message::Request(Request::Input("Microphone".into())),
        Message::Request(Request::PlaybackMode),
        Message::Request(Request::Spatial(true)),
        Message::Request(Request::ChatSpatial(false)),
        Message::Request(Request::Room("Near Field".into())),
        Message::Request(Request::Distance(0.4)),
        Message::Request(Request::Width(0.6, 0.8)),
        Message::Request(Request::Bass(2.0)),
        Message::Request(Request::EqEnabled(true)),
        Message::Request(Request::Eq([1.0; 10])),
        Message::Request(Request::MicModule(true)),
        Message::Request(Request::MicSuppression(true)),
        Message::Request(Request::MicLevel("High".into())),
        Message::Response(1, Reply::Version("v0.6.6".into())),
        Message::Response(2, Reply::Okay),
        Message::Response(2, Reply::Error("failed".into())),
        Message::Response(114, Reply::IdleNotice { old: 1, new: 2 }),
    ];
    let mut random = 12345u32;
    for message in messages {
        let bytes = encode(&message);
        assert_eq!(decode(&bytes).unwrap(), message);
        for len in 0..bytes.len() {
            let _ = decode(&bytes[..len]);
        }
        for _ in 0..256 {
            let mut corrupt = bytes.clone();
            random = random.wrapping_mul(1664525).wrapping_add(1013904223);
            corrupt[random as usize % bytes.len()] ^= (random >> 16) as u8;
            let _ = decode(&corrupt);
        }
    }
    let mut published = wire::TOPIC.to_vec();
    published.extend(encode(&Message::Response(
        114,
        Reply::IdleNotice { old: 1, new: 2 },
    )));
    assert_eq!(
        wire::notification(&published).unwrap(),
        Reply::IdleNotice { old: 1, new: 2 }
    );
    assert!(wire::notification(&published[1..]).is_err());
}

// Hand-laid FlatBuffers tables. Each row is a root, vtable, or object.
const VERSION_REQUEST: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 12, 0, 8, 0, 4, 0,
    0, 0, 0, 0, 5, 0, 12, 0, 0, 0, 1, 1, 0, 0,
];
const PLAYBACK_REQUEST: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 12, 0, 12, 0, 4, 0,
    5, 0, 8, 0, 6, 0, 12, 0, 0, 0, 10, 1, 1, 0, 8, 0, 0, 0, 4, 0, 4, 0, 4, 0, 0, 0,
];
const GENERIC_OKAY: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 2, 0, 0, 0, 16, 0, 0, 0, 10, 0, 12, 0, 0, 0,
    5, 0, 8, 0, 0, 0, 12, 0, 0, 0, 0, 1, 0, 0, 8, 0, 0, 0, 4, 0, 4, 0, 4, 0, 0, 0,
];

const EQ_REQUEST: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 12, 0, 12, 0, 4, 0,
    5, 0, 8, 0, 6, 0, 12, 0, 0, 0, 31, 4, 1, 0, 12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0,
    10, 0, 0, 0, 4, 0, 0, 0, 10, 0, 0, 0, 0, 0, 0, 192, 0, 0, 128, 191, 0, 0, 0, 0, 0, 0, 0, 63, 0,
    0, 128, 63, 0, 0, 0, 64, 0, 0, 64, 64, 0, 0, 128, 64, 0, 0, 160, 64, 0, 0, 192, 64,
];
const WIDTH_REQUEST: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 12, 0, 12, 0, 4, 0,
    5, 0, 8, 0, 6, 0, 12, 0, 0, 0, 55, 12, 1, 0, 12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0,
    0, 0, 128, 62, 0, 0, 64, 63,
];
const MIC_MODULE_REQUEST: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 12, 0, 12, 0, 4, 0,
    5, 0, 8, 0, 6, 0, 12, 0, 0, 0, 37, 5, 1, 0, 12, 0, 0, 0, 0, 0, 6, 0, 8, 0, 4, 0, 6, 0, 0, 0, 4,
    0, 0, 0, 8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
];
const BASS_REQUEST: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 12, 0, 12, 0, 4, 0,
    5, 0, 8, 0, 6, 0, 12, 0, 0, 0, 65, 16, 1, 0, 12, 0, 0, 0, 0, 0, 6, 0, 8, 0, 4, 0, 6, 0, 0, 0,
    0, 0, 32, 192,
];
const ROOM_REQUEST: &[u8] = &[
    12, 0, 0, 0, 8, 0, 12, 0, 4, 0, 8, 0, 8, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 12, 0, 12, 0, 4, 0,
    5, 0, 8, 0, 6, 0, 12, 0, 0, 0, 27, 3, 1, 0, 12, 0, 0, 0, 0, 0, 6, 0, 8, 0, 4, 0, 6, 0, 0, 0, 4,
    0, 0, 0, 11, 0, 0, 0, 77, 105, 100, 45, 70, 105, 101, 108, 100, 32, 66, 0,
];

// Follow the raw table offsets so the fixtures and encoder can use different layouts.
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn indirect(bytes: &[u8], at: usize) -> usize {
    at + u32_at(bytes, at) as usize
}

fn field(bytes: &[u8], table: usize, index: usize) -> usize {
    let distance = i32::from_le_bytes(bytes[table..table + 4].try_into().unwrap());
    let entry = table.checked_add_signed(-(distance as isize)).unwrap() + 4 + index * 2;
    let offset = u16::from_le_bytes(bytes[entry..entry + 2].try_into().unwrap());
    assert_ne!(offset, 0);
    table + usize::from(offset)
}

#[test]
fn fixed_setting_requests_match_wire_fields() {
    let eq = Request::Eq([-2.0, -1.0, 0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    for (fixture, request, action, tag) in [
        (EQ_REQUEST, eq, 31, 4),
        (WIDTH_REQUEST, Request::Width(0.25, 0.75), 55, 12),
        (MIC_MODULE_REQUEST, Request::MicModule(true), 37, 5),
        (BASS_REQUEST, Request::Bass(-2.5), 65, 16),
        (ROOM_REQUEST, Request::Room("Mid-Field B".into()), 27, 3),
    ] {
        let message = Message::Request(request);
        assert_eq!(decode(fixture).unwrap(), message);
        let encoded = encode(&message);
        for bytes in [fixture, encoded.as_slice()] {
            let root = indirect(bytes, 0);
            let request = indirect(bytes, field(bytes, root, 1));
            assert_eq!(bytes[field(bytes, request, 0)], action);
            assert_eq!(bytes[field(bytes, request, 1)], tag);
            let payload = indirect(bytes, field(bytes, request, 2));
            let first = field(bytes, payload, 0);
            match &message {
                Message::Request(Request::Eq(gains)) => {
                    assert_eq!(u32_at(bytes, first), 10);
                    let vector = indirect(bytes, field(bytes, payload, 1));
                    assert_eq!(u32_at(bytes, vector), 10);
                    for (i, gain) in gains.iter().enumerate() {
                        assert_eq!(u32_at(bytes, vector + 4 + 4 * i), gain.to_bits());
                    }
                }
                Message::Request(Request::Width(front, rear)) => {
                    assert_eq!(u32_at(bytes, first), front.to_bits());
                    assert_eq!(u32_at(bytes, field(bytes, payload, 1)), rear.to_bits());
                }
                Message::Request(Request::MicModule(true)) => {
                    let vector = indirect(bytes, first);
                    assert_eq!(u32_at(bytes, vector), 8);
                    assert_eq!(&bytes[vector + 4..vector + 12], &[1, 0, 0, 0, 0, 0, 0, 0]);
                }
                Message::Request(Request::Bass(bass)) => {
                    assert_eq!(u32_at(bytes, first), bass.to_bits());
                }
                Message::Request(Request::Room(room)) => {
                    let string = indirect(bytes, first);
                    assert_eq!(u32_at(bytes, string) as usize, room.len());
                    assert_eq!(&bytes[string + 4..string + 4 + room.len()], room.as_bytes());
                }
                _ => unreachable!(),
            }
        }
    }
}

#[test]
fn independent_wire_fixtures() {
    assert_eq!(
        decode(VERSION_REQUEST).unwrap(),
        Message::Request(Request::Version)
    );
    assert_eq!(
        decode(PLAYBACK_REQUEST).unwrap(),
        Message::Request(Request::PlaybackMode)
    );
    assert_eq!(
        decode(GENERIC_OKAY).unwrap(),
        Message::Response(0, Reply::Okay)
    );
    let mut async_request = PLAYBACK_REQUEST.to_vec();
    async_request[42] = 0;
    assert!(decode(&async_request).is_err());
}

fn reply_frame(stream: &mut TcpStream, bytes: &[u8]) {
    stream
        .write_all(&[1, 0, 0, bytes.len().try_into().unwrap()])
        .unwrap();
    stream.write_all(bytes).unwrap();
}

#[test]
fn link_matches_reply_action_and_accepts_generic_acknowledgements() {
    let (req, req_server) = peer(|mut stream| {
        handshake(&mut stream, b"REP", b"REQ", 0);
        assert_eq!(read(&mut stream, 7), b"\x01\0\0\x03\x77\x01\x24");
        reply_frame(&mut stream, wire::GREETING);
        let cases = [
            (Request::Start, encode(&Message::Response(2, Reply::Okay))),
            (Request::PlaybackMode, GENERIC_OKAY.to_vec()),
            (Request::Stop, encode(&Message::Response(2, Reply::Okay))),
            (
                Request::Version,
                encode(&Message::Response(0, Reply::Version("wrong".into()))),
            ),
        ];
        for (expected, reply) in cases {
            let header = read(&mut stream, 4);
            assert_eq!(&header[..3], &[1, 0, 0]);
            assert_eq!(
                decode(&read(&mut stream, header[3].into())).unwrap(),
                Message::Request(expected)
            );
            reply_frame(&mut stream, &reply);
        }
    });
    let (sub, sub_server) = peer(|mut stream| {
        handshake(&mut stream, b"PUB", b"SUB", 0);
        assert_eq!(read(&mut stream, 6), b"\0\x04\x01\x0d\x01\0");
    });
    let mut link = link::Link::connect(req, sub, &mut || Ok(())).unwrap();
    let mut call = |request| {
        link.call(
            request,
            Wait {
                timeout: TIMEOUT,
                check: &mut || Ok(()),
            },
        )
    };
    assert_eq!(call(Request::Start).unwrap(), Reply::Okay);
    assert_eq!(call(Request::PlaybackMode).unwrap(), Reply::Okay);
    assert!(call(Request::Stop).is_err());
    assert!(call(Request::Version).is_err());
    req_server.join().unwrap();
    sub_server.join().unwrap();
}

#[test]
fn checked_request_cancels_while_waiting_for_a_long_reply() {
    let (addr, server) = peer(|mut stream| {
        handshake(&mut stream, b"REP", b"REQ", 0);
        assert_eq!(read(&mut stream, 5), [1, 0, 0, 1, 42]);
        // The peer stays connected with no reply, even after the first read slice.
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    });
    let mut req = Connection::connect(addr, Socket::Req, TIMEOUT).unwrap();
    let started = Instant::now();
    let error = req
        .request_checked(&[42], Duration::from_secs(15), &mut || {
            if started.elapsed() >= Duration::from_millis(100) {
                Err(std::io::Error::other("worker stopped"))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert_eq!(error.to_string(), "worker stopped");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(
        req.request(&[42]).unwrap_err().kind(),
        std::io::ErrorKind::NotConnected
    );
    drop(req);
    server.join().unwrap();
}
