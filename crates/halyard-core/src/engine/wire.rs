//! FlatBuffers envelopes for the audio commands Halyard uses.

use flatbuffers::{FlatBufferBuilder, TableFinishedWIPOffset, WIPOffset};

pub const TOPIC: &[u8] = b"\x0d\x01\0";
pub const GREETING: &[u8] = b"\x77\x01\x24";

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Version,
    Start,
    Stop,
    PlaybackMode,
    Output(String),
    ChatOutput(String),
    Input(String),
    Spatial(bool),
    ChatSpatial(bool),
    Room(String),
    EqEnabled(bool),
    Eq([f32; 10]),
    MicModule(bool),
    MicSuppression(bool),
    MicLevel(String),
    Width(f32, f32),
    Bass(f32),
    Distance(f32),
}

impl Request {
    pub fn action(&self) -> u8 {
        self.codes().0
    }

    fn codes(&self) -> (u8, u8) {
        match self {
            Self::Version => (1, 0),
            Self::Start => (2, 1),
            Self::Stop => (3, 0),
            Self::PlaybackMode => (10, 1),
            Self::Output(_) => (13, 2),
            Self::ChatOutput(_) => (15, 2),
            Self::Input(_) => (20, 2),
            Self::Spatial(_) => (23, 1),
            Self::ChatSpatial(_) => (25, 1),
            Self::Room(_) => (27, 3),
            Self::EqEnabled(_) => (29, 1),
            Self::Eq(_) => (31, 4),
            Self::MicModule(_) => (37, 5),
            Self::MicSuppression(_) => (39, 6),
            Self::MicLevel(_) => (43, 8),
            Self::Width(..) => (55, 12),
            Self::Bass(_) => (65, 16),
            Self::Distance(_) => (93, 21),
        }
    }

    fn payload(&self, b: &mut FlatBufferBuilder<'_>) -> Option<Offset> {
        use Request::*;
        Some(match self {
            Version | Stop => return None,
            Start => boolean(b, true),
            PlaybackMode => boolean(b, false),
            Spatial(v) | ChatSpatial(v) | EqEnabled(v) | MicSuppression(v) => boolean(b, *v),
            Output(s) | ChatOutput(s) | Input(s) | Room(s) | MicLevel(s) => string(b, s),
            Bass(x) | Distance(x) => table(b, |b| b.push_slot(4, *x, 0.0)),
            Width(front, rear) => table(b, |b| {
                b.push_slot(4, *front, 0.0);
                b.push_slot(6, *rear, 0.0);
            }),
            Eq(gains) => {
                let gains = b.create_vector(gains);
                table(b, |b| {
                    b.push_slot(4, 10i32, 0);
                    b.push_slot_always(6, gains);
                })
            }
            MicModule(on) => {
                let states =
                    b.create_vector(&[*on, false, false, false, false, false, false, false]);
                table(b, |b| b.push_slot_always(4, states))
            }
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Request(Request),
    Response(u8, Reply),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Okay,
    Error(String),
    Version(String),
    IdleNotice { old: u8, new: u8 },
    Other(u8),
}

pub(super) type Offset = WIPOffset<TableFinishedWIPOffset>;

pub(super) fn table(b: &mut FlatBufferBuilder<'_>, fields: impl FnOnce(&mut FlatBufferBuilder<'_>)) -> Offset {
    let start = b.start_table();
    fields(b);
    b.end_table(start)
}

fn boolean(b: &mut FlatBufferBuilder<'_>, value: bool) -> Offset {
    table(b, |b| b.push_slot(4, value, false))
}

fn string(b: &mut FlatBufferBuilder<'_>, value: &str) -> Offset {
    let value = b.create_string(value);
    table(b, |b| b.push_slot_always(4, value))
}

pub fn encode(message: &Message) -> Vec<u8> {
    let mut b = FlatBufferBuilder::new();
    let (kind, action, tag, payload) = match message {
        Message::Request(req) => {
            let (action, tag) = req.codes();
            (1u8, action, tag, req.payload(&mut b))
        }
        Message::Response(action, reply) => {
            let (tag, payload) = match reply {
                Reply::Okay => (1, Some(table(&mut b, |_| {}))),
                Reply::Error(s) => (2, Some(string(&mut b, s))),
                Reply::Version(s) => (3, Some(string(&mut b, s))),
                Reply::IdleNotice { old, new } => {
                    let states = table(&mut b, |b| {
                        b.push_slot(4, *old, 0);
                        b.push_slot(6, *new, 0);
                    });
                    (
                        32,
                        Some(table(&mut b, |b| {
                            b.push_slot(4, 1u8, 0);
                            b.push_slot(6, 1u8, 0);
                            b.push_slot_always(8, states);
                        })),
                    )
                }
                Reply::Other(tag) => (*tag, None),
            };
            (2, *action, tag, payload)
        }
    };
    let content = table(&mut b, |b| {
        b.push_slot(4, action, 0);
        b.push_slot(6, tag, 0);
        if let Some(payload) = payload {
            b.push_slot_always(8, payload);
        }
        if kind == 1 {
            b.push_slot(10, 1u8, 0); // Reply on REQ.
        }
    });
    let root = table(&mut b, |b| {
        b.push_slot(4, kind, 0);
        b.push_slot_always(6, content);
    });
    b.finish(root, None);
    b.finished_data().to_vec()
}

#[derive(Clone, Copy, Debug, thiserror::Error)]
#[error("Invalid sound engine message.")]
pub struct Invalid;

pub fn decode(bytes: &[u8]) -> Result<Message, Invalid> {
    let root = Table::root(bytes)?;
    let content = root.child(1)?;
    let action = content.byte(0)?;
    let tag = content.byte(1)?;
    match root.byte(0)? {
        1 if content.byte(3)? == 1 => Ok(Message::Request(decode_request(action, tag, content)?)),
        2 => {
            let reply = match tag {
                1 => {
                    let _ = content.child(2)?.text(0)?;
                    Reply::Okay
                }
                2 => Reply::Error(
                    content
                        .child(2)?
                        .text(0)?
                        .unwrap_or("Sound engine rejected the command.")
                        .into(),
                ),
                3 => Reply::Version(content.child(2)?.text(0)?.ok_or(Invalid)?.into()),
                32 => {
                    let notice = content.child(2)?;
                    if notice.byte(0)? == 1 && notice.byte(1)? == 1 {
                        let states = notice.child(2)?;
                        Reply::IdleNotice {
                            old: states.byte(0)?,
                            new: states.byte(1)?,
                        }
                    } else {
                        Reply::Other(tag)
                    }
                }
                _ => Reply::Other(tag),
            };
            Ok(Message::Response(action, reply))
        }
        _ => Err(Invalid),
    }
}

pub fn notification(bytes: &[u8]) -> Result<Reply, Invalid> {
    match decode(bytes.strip_prefix(TOPIC).ok_or(Invalid)?)? {
        Message::Response(_, reply) => Ok(reply),
        _ => Err(Invalid),
    }
}

fn decode_request(action: u8, tag: u8, outer: Table<'_>) -> Result<Request, Invalid> {
    use Request::*;
    if tag == 0 {
        return match action {
            1 => Ok(Version),
            3 => Ok(Stop),
            _ => Err(Invalid),
        };
    }
    let p = outer.child(2)?;
    let text = || p.text(0)?.map(str::to_owned).ok_or(Invalid);
    let enabled = || Ok(p.byte(0)? != 0);
    match (action, tag) {
        (2, 1) if enabled()? => Ok(Start),
        (10, 1) if !enabled()? => Ok(PlaybackMode),
        (13, 2) => Ok(Output(text()?)),
        (15, 2) => Ok(ChatOutput(text()?)),
        (20, 2) => Ok(Input(text()?)),
        (23, 1) => Ok(Spatial(enabled()?)),
        (25, 1) => Ok(ChatSpatial(enabled()?)),
        (27, 3) => Ok(Room(text()?)),
        (29, 1) => Ok(EqEnabled(enabled()?)),
        (31, 4) => {
            if p.scalar::<4>(0)? != 10i32.to_le_bytes() {
                return Err(Invalid);
            }
            let mut gains = [0.0; 10];
            let (bands, _) = p.vector(1, 10, 4)?.as_chunks::<4>();
            for (gain, bytes) in gains.iter_mut().zip(bands) {
                *gain = f32::from_le_bytes(*bytes);
            }
            Ok(Eq(gains))
        }
        (37, 5) => Ok(MicModule(p.vector(0, 8, 1)?[0] != 0)),
        (39, 6) => Ok(MicSuppression(enabled()?)),
        (43, 8) => Ok(MicLevel(text()?)),
        (55, 12) => Ok(Width(p.float(0)?, p.float(1)?)),
        (65, 16) => Ok(Bass(p.float(0)?)),
        (93, 21) => Ok(Distance(p.float(0)?)),
        _ => Err(Invalid),
    }
}

// The reader checks both the enclosing table's extent and the buffer extent.
// Vtables may be shared and can sit on either side of their table.
#[derive(Clone, Copy)]
pub(super) struct Table<'a> {
    bytes: &'a [u8],
    object: usize,
    size: usize,
    vtable: &'a [u8],
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn offset(bytes: &[u8], at: usize) -> Option<usize> {
    let distance = u32::from_le_bytes(array(bytes, at)?) as usize;
    (distance >= 4).then_some(())?;
    at.checked_add(distance)
}

impl<'a> Table<'a> {
    pub(super) fn root(bytes: &'a [u8]) -> Result<Self, Invalid> {
        Self::at(bytes, offset(bytes, 0).ok_or(Invalid)?).ok_or(Invalid)
    }

    fn at(bytes: &'a [u8], object: usize) -> Option<Self> {
        let delta = i32::from_le_bytes(array(bytes, object)?);
        let vstart = if delta >= 0 {
            object.checked_sub(delta as usize)?
        } else {
            object.checked_add(delta.unsigned_abs() as usize)?
        };
        let vlen = usize::from(u16::from_le_bytes(array(bytes, vstart)?));
        let vtable = bytes.get(vstart..vstart.checked_add(vlen)?)?;
        let size = usize::from(u16::from_le_bytes(array(vtable, 2)?));
        if delta == 0
            || vlen < 4
            || vlen % 2 != 0
            || size < 4
            || object.checked_add(size)? > bytes.len()
        {
            return None;
        }
        Some(Self {
            bytes,
            object,
            size,
            vtable,
        })
    }

    pub(super) fn field(&self, index: usize, len: usize) -> Result<Option<usize>, Invalid> {
        let pos = 4 + index * 2;
        let rel = array::<2>(self.vtable, pos).map_or(0, u16::from_le_bytes) as usize;
        if rel == 0 {
            return Ok(None);
        }
        if rel < 4 || rel + len > self.size {
            return Err(Invalid);
        }
        Ok(Some(self.object + rel))
    }

    pub(super) fn scalar<const N: usize>(&self, index: usize) -> Result<[u8; N], Invalid> {
        match self.field(index, N)? {
            Some(at) => array(self.bytes, at).ok_or(Invalid),
            None => Ok([0; N]),
        }
    }

    pub(super) fn byte(&self, index: usize) -> Result<u8, Invalid> {
        Ok(self.scalar::<1>(index)?[0])
    }

    pub(super) fn float(&self, index: usize) -> Result<f32, Invalid> {
        Ok(f32::from_le_bytes(self.scalar(index)?))
    }

    fn indirect(&self, index: usize) -> Result<Option<usize>, Invalid> {
        self.field(index, 4)?
            .map(|at| offset(self.bytes, at).ok_or(Invalid))
            .transpose()
    }

    pub(super) fn child(&self, index: usize) -> Result<Self, Invalid> {
        Self::at(self.bytes, self.indirect(index)?.ok_or(Invalid)?).ok_or(Invalid)
    }

    pub(super) fn text(&self, index: usize) -> Result<Option<&'a str>, Invalid> {
        let Some(at) = self.indirect(index)? else {
            return Ok(None);
        };
        let len = u32::from_le_bytes(array(self.bytes, at).ok_or(Invalid)?) as usize;
        let start = at + 4;
        let end = start.checked_add(len).ok_or(Invalid)?;
        if self.bytes.get(end) != Some(&0) {
            return Err(Invalid);
        }
        Ok(Some(
            std::str::from_utf8(&self.bytes[start..end]).map_err(|_| Invalid)?,
        ))
    }

    fn vector(&self, index: usize, count: usize, size: usize) -> Result<&'a [u8], Invalid> {
        let bytes = self.vector_bytes(index, size)?.ok_or(Invalid)?;
        (bytes.len() == count.checked_mul(size).ok_or(Invalid)?).then_some(bytes).ok_or(Invalid)
    }

    pub(super) fn vector_bytes(&self, index: usize, size: usize) -> Result<Option<&'a [u8]>, Invalid> {
        let Some(at) = self.indirect(index)? else { return Ok(None) };
        let count = u32::from_le_bytes(array(self.bytes, at).ok_or(Invalid)?) as usize;
        let start = at.checked_add(4).ok_or(Invalid)?;
        let end = start.checked_add(count.checked_mul(size).ok_or(Invalid)?).ok_or(Invalid)?;
        Ok(Some(self.bytes.get(start..end).ok_or(Invalid)?))
    }

    #[cfg(test)]
    pub(super) fn tables(&self, index: usize) -> Result<Vec<Self>, Invalid> {
        let at = self.indirect(index)?.ok_or(Invalid)? + 4;
        let count = self.vector_bytes(index, 4)?.ok_or(Invalid)?.len() / 4;
        (0..count).map(|i| {
            Self::at(self.bytes, offset(self.bytes, at + i * 4).ok_or(Invalid)?).ok_or(Invalid)
        }).collect()
    }
}
