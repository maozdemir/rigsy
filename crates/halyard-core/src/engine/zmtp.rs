//! The ZMTP sockets used by the local NGENUITY services.

use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

const LIMIT: usize = 1024 * 1024;
const MORE: u8 = 1;
const LONG: u8 = 2;
const COMMAND: u8 = 4;
const SIGNATURE: [u8; 10] = [255, 0, 0, 0, 0, 0, 0, 0, 1, 127];

#[derive(Clone, Copy)]
pub enum Socket {
    Req,
    Sub,
}

pub struct Connection {
    stream: TcpStream,
    socket: Socket,
    minor: u8,
    timeout: Duration,
    usable: bool,
}

impl Connection {
    pub fn connect(addr: SocketAddr, socket: Socket, timeout: Duration) -> io::Result<Self> {
        Self::connect_checked(addr, socket, timeout, &mut || Ok(()))
    }

    pub(super) fn connect_checked(
        addr: SocketAddr,
        socket: Socket,
        timeout: Duration,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Self> {
        let mut wait = Deadline::new(timeout, check);
        let stream = loop {
            match TcpStream::connect_timeout(&addr, wait.remaining()?) {
                Ok(stream) => break stream,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) => {}
                Err(e) => return Err(e),
            }
        };
        stream.set_nodelay(true)?;
        let mut c = Self {
            stream,
            socket,
            minor: 0,
            timeout,
            usable: true,
        };
        c.handshake(&mut wait)?;
        Ok(c)
    }

    fn handshake(&mut self, until: &mut Deadline<'_>) -> io::Result<()> {
        // Exchange the greeting in stages for peers that negotiate the version.
        self.write(&SIGNATURE, until)?;
        let mut signature = [0; 10];
        self.read(&mut signature, until)?;
        if signature[0] != 255 || signature[9] & 1 == 0 {
            return Err(invalid("Invalid ZMTP signature."));
        }
        self.write(&[3], until)?;
        let mut major = [0];
        self.read(&mut major, until)?;
        if major != [3] {
            return Err(invalid("Expected ZMTP 3."));
        }
        let mut greeting = [0; 53];
        greeting[0] = 1;
        greeting[1..5].copy_from_slice(b"NULL");
        self.write(&greeting, until)?;
        self.read(&mut greeting, until)?;
        if &greeting[1..21] != b"NULL\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0" {
            return Err(invalid("The peer did not offer ZMTP NULL."));
        }
        self.minor = greeting[0];
        let mut ready = b"\x05READY\x0bSocket-Type\0\0\0\x03".to_vec();
        ready.extend_from_slice(match self.socket {
            Socket::Req => b"REQ",
            Socket::Sub => b"SUB",
        });
        self.send(COMMAND, &ready, until)?;
        let (flags, frame) = self.frame(until)?;
        let (name, body) = command(&frame)?;
        if flags != COMMAND {
            return Err(invalid("Expected a ZMTP greeting command."));
        }
        if name == b"ERROR" {
            return Err(peer_error(body));
        }
        if name != b"READY" || !self.compatible(body)? {
            return Err(invalid("The ZMTP peer socket type did not match."));
        }
        Ok(())
    }

    fn compatible(&self, mut metadata: &[u8]) -> io::Result<bool> {
        let mut found = false;
        let bad = || invalid("Invalid ZMTP socket metadata.");
        while !metadata.is_empty() {
            let (n, rest) = metadata.split_first().ok_or_else(bad)?;
            let (key, rest) = rest.split_at_checked(usize::from(*n)).ok_or_else(bad)?;
            let (len, rest) = rest.split_at_checked(4).ok_or_else(bad)?;
            let len = u32::from_be_bytes(len.try_into().map_err(|_| bad())?) as usize;
            let (value, rest) = rest.split_at_checked(len).ok_or_else(bad)?;
            if key.eq_ignore_ascii_case(b"Socket-Type") {
                found = match self.socket {
                    Socket::Req => value == b"REP",
                    Socket::Sub => value == b"PUB" || value == b"XPUB",
                };
            }
            metadata = rest;
        }
        Ok(found)
    }

    pub fn request(&mut self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        self.request_checked(bytes, self.timeout, &mut || Ok(()))
    }

    pub(super) fn request_checked(
        &mut self,
        bytes: &[u8],
        timeout: Duration,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Vec<u8>> {
        self.request_tracked(bytes, timeout, check, || {})
    }

    pub(super) fn request_tracked(
        &mut self,
        bytes: &[u8],
        timeout: Duration,
        check: &mut dyn FnMut() -> io::Result<()>,
        start: impl FnOnce(),
    ) -> io::Result<Vec<u8>> {
        if !self.usable || !matches!(self.socket, Socket::Req) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Reconnect the request socket.",
            ));
        }
        let until = &mut Deadline::new(timeout, check);
        until.remaining()?;
        self.usable = false;
        self.send(MORE, &[], until)?;
        self.send_tracked(0, bytes, until, start)?;
        let (flags, delimiter) = self.data(until)?;
        if flags != MORE || !delimiter.is_empty() {
            return Err(invalid("Invalid sound engine reply envelope."));
        }
        let reply = self.single(until)?;
        self.usable = true;
        Ok(reply)
    }

    pub fn subscribe(&mut self, topic: &[u8]) -> io::Result<()> {
        self.subscribe_checked(topic, &mut || Ok(()))
    }

    pub(super) fn subscribe_checked(
        &mut self,
        topic: &[u8],
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        let mut frame = if self.minor == 0 {
            vec![1]
        } else {
            b"\x09SUBSCRIBE".to_vec()
        };
        frame.extend_from_slice(topic);
        self.send(
            if self.minor == 0 { 0 } else { COMMAND },
            &frame,
            &mut Deadline::new(self.timeout, check),
        )
    }

    pub fn publication(&mut self) -> io::Result<Vec<u8>> {
        self.single(&mut Deadline::new(self.timeout, &mut || Ok(())))
    }

    pub fn poll_publication(&mut self) -> io::Result<Option<Vec<u8>>> {
        self.poll_checked(&mut || Ok(()))
    }

    pub(super) fn poll_checked(
        &mut self,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Option<Vec<u8>>> {
        check()?;
        self.stream
            .set_read_timeout(Some(Duration::from_millis(20)))?;
        match self.stream.peek(&mut [0]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Sound engine closed its socket.",
                ))
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(None)
            }
            Err(e) => return Err(e),
        }
        let until = &mut Deadline::new(self.timeout, check);
        match self.frame(until)? {
            (COMMAND, bytes) => {
                self.handle_command(&bytes, until)?;
                Ok(None)
            }
            (0, bytes) => Ok(Some(bytes)),
            _ => Err(invalid("Unexpected multipart sound engine message.")),
        }
    }

    fn single(&mut self, until: &mut Deadline<'_>) -> io::Result<Vec<u8>> {
        let (flags, bytes) = self.data(until)?;
        if flags != 0 {
            return Err(invalid("Unexpected multipart sound engine message."));
        }
        Ok(bytes)
    }

    fn data(&mut self, until: &mut Deadline<'_>) -> io::Result<(u8, Vec<u8>)> {
        loop {
            let (flags, bytes) = self.frame(until)?;
            if flags & COMMAND == 0 {
                return Ok((flags, bytes));
            }
            self.handle_command(&bytes, until)?;
        }
    }

    fn handle_command(&mut self, bytes: &[u8], until: &mut Deadline<'_>) -> io::Result<()> {
        match command(bytes)? {
            (b"ERROR", body) => Err(peer_error(body)),
            (b"PING", body) if (2..=18).contains(&body.len()) => {
                let mut pong = b"\x04PONG".to_vec();
                pong.extend_from_slice(&body[2..]);
                self.send(COMMAND, &pong, until)
            }
            (b"PING", _) => Err(invalid("Invalid ZMTP PING.")),
            _ => Ok(()),
        }
    }

    fn frame(&mut self, until: &mut Deadline<'_>) -> io::Result<(u8, Vec<u8>)> {
        let mut header = [0; 2];
        self.read(&mut header, until)?;
        let flags = header[0];
        if flags & !7 != 0 || flags & (MORE | COMMAND) == (MORE | COMMAND) {
            return Err(invalid("Invalid ZMTP frame flags."));
        }
        let len = if flags & LONG != 0 {
            let mut size = [0; 8];
            size[0] = header[1];
            self.read(&mut size[1..], until)?;
            u64::from_be_bytes(size)
        } else {
            u64::from(header[1])
        };
        if len > LIMIT as u64 {
            return Err(invalid("ZMTP frame exceeds 1 MiB."));
        }
        let mut bytes = vec![0; len as usize];
        self.read(&mut bytes, until)?;
        Ok((flags & !LONG, bytes))
    }

    fn send(&mut self, flags: u8, bytes: &[u8], until: &mut Deadline<'_>) -> io::Result<()> {
        self.send_tracked(flags, bytes, until, || {})
    }

    fn send_tracked(
        &mut self,
        flags: u8,
        bytes: &[u8],
        until: &mut Deadline<'_>,
        start: impl FnOnce(),
    ) -> io::Result<()> {
        if bytes.len() > LIMIT {
            return Err(invalid("ZMTP frame exceeds 1 MiB."));
        }
        if let Ok(len) = u8::try_from(bytes.len()) {
            self.write_tracked(&[flags, len], until, start)?;
        } else {
            let mut header = [flags | LONG; 9];
            header[1..].copy_from_slice(&(bytes.len() as u64).to_be_bytes());
            self.write_tracked(&header, until, start)?;
        }
        self.write(bytes, until)
    }

    fn read(&mut self, mut buf: &mut [u8], until: &mut Deadline<'_>) -> io::Result<()> {
        while !buf.is_empty() {
            self.stream.set_read_timeout(Some(until.remaining()?))?;
            match self.stream.read(buf) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "Sound engine closed its socket.",
                    ))
                }
                Ok(n) => buf = &mut buf[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                    ) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn write(&mut self, buf: &[u8], until: &mut Deadline<'_>) -> io::Result<()> {
        self.write_tracked(buf, until, || {})
    }

    fn write_tracked(
        &mut self,
        mut buf: &[u8],
        until: &mut Deadline<'_>,
        start: impl FnOnce(),
    ) -> io::Result<()> {
        let mut start = Some(start);
        while !buf.is_empty() {
            self.stream.set_write_timeout(Some(until.remaining()?))?;
            if let Some(start) = start.take() {
                start();
            }
            match self.stream.write(buf) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)),
                Ok(n) => buf = &buf[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                    ) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

struct Deadline<'a> {
    until: Instant,
    check: &'a mut dyn FnMut() -> io::Result<()>,
}

impl<'a> Deadline<'a> {
    fn new(timeout: Duration, check: &'a mut dyn FnMut() -> io::Result<()>) -> Self {
        Self {
            until: Instant::now() + timeout,
            check,
        }
    }

    fn remaining(&mut self) -> io::Result<Duration> {
        (self.check)()?;
        self.until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            // Wake before the deadline to check shutdown and the owned process.
            .map(|d| d.min(Duration::from_millis(50)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Timed out waiting for the ZMTP peer."))
    }
}

fn command(frame: &[u8]) -> io::Result<(&[u8], &[u8])> {
    let (&len, rest) = frame
        .split_first()
        .ok_or_else(|| invalid("Empty ZMTP command."))?;
    rest.split_at_checked(usize::from(len))
        .ok_or_else(|| invalid("Invalid ZMTP command name."))
}

fn peer_error(body: &[u8]) -> io::Error {
    let reason = body
        .split_first()
        .and_then(|(&len, bytes)| bytes.get(..usize::from(len)));
    invalid(format!(
        "ZMTP error: {}",
        String::from_utf8_lossy(reason.unwrap_or_default())
    ))
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
