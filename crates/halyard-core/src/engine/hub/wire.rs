use flatbuffers::FlatBufferBuilder;

use super::super::wire::{table, Invalid, Table, GREETING};
use crate::headset_eq::FREQUENCIES;

// The only outbound Communication Hub messages.
#[derive(Clone, Copy)]
pub(super) enum Message {
    Greeting,
    DeviceList,
    DeviceInformation(u64),
    OnboardEqConfiguration(u64, [f32; 10]),
}

#[derive(Debug, PartialEq)]
pub(super) enum Reply {
    Okay,
    Devices(Vec<u64>),
    DeviceUnavailable,
    Device {
        vendor: Option<u16>,
        products: [Option<u16>; 2],
    },
}

impl Message {
    fn codes(self) -> (u64, u8, u8) {
        match self {
            Self::Greeting => (0, 0, 0),
            Self::DeviceList => (0, 2, 1),
            Self::DeviceInformation(id) => (id, 1, 1),
            Self::OnboardEqConfiguration(id, _) => (id, 1, 60),
        }
    }

    pub(super) fn encode(self) -> Vec<u8> {
        if let Self::Greeting = self {
            return GREETING.to_vec();
        }
        let mut b = FlatBufferBuilder::new();
        let (id, action, tag) = self.codes();
        let payload = if let Self::OnboardEqConfiguration(_, gains) = self {
            let bands = std::array::from_fn::<_, 10, _>(|i| {
                table(&mut b, |b| {
                    b.push_slot(4, gains[i], 0.0);
                    b.push_slot(6, FREQUENCIES[i], 0);
                    b.push_slot(8, 0u8, 0); // EQFilterType.NotSupported
                })
            });
            let bands = b.create_vector(&bands);
            table(&mut b, |b| b.push_slot_always(12, bands))
        } else {
            table(&mut b, |_| {})
        };
        let wrapper = table(&mut b, |b| {
            b.push_slot(4, tag, 0);
            b.push_slot_always(6, payload);
        });
        let root = table(&mut b, |b| {
            b.push_slot(4, id, 0);
            b.push_slot(6, action, 0);
            b.push_slot_always(8, wrapper);
        });
        b.finish(root, None);
        b.finished_data().to_vec()
    }

    pub(super) fn decode(self, bytes: &[u8]) -> Result<Reply, String> {
        if let Self::Greeting = self {
            return (bytes == GREETING)
                .then_some(Reply::Okay)
                .ok_or_else(|| "The headset hub did not echo its greeting.".into());
        }
        let invalid = |_: Invalid| "Invalid headset hub reply.".to_string();
        let root = Table::root(bytes).map_err(invalid)?;
        if let Some(why) = root.text(3).map_err(invalid)? {
            if matches!(self, Self::DeviceInformation(_)) {
                return Ok(Reply::DeviceUnavailable);
            }
            if !why.is_empty() {
                return Err(why.into());
            }
        }
        self.decode_payload(root).map_err(invalid)
    }

    fn decode_payload(self, root: Table<'_>) -> Result<Reply, Invalid> {
        let (id, action, tag) = self.codes();
        let base = u64::from_le_bytes(root.scalar(0)?);
        let kind = root.byte(1)?;
        if matches!(self, Self::OnboardEqConfiguration(..)) && kind == 0 {
            return ((base == 0 || base == id) && root.field(2, 4)?.is_none())
                .then_some(Reply::Okay)
                .ok_or(Invalid);
        }
        if base != id || kind != action {
            return Err(Invalid);
        }
        let wrapper = root.child(2)?;
        if wrapper.byte(0)? != tag {
            return Err(Invalid);
        }
        let data = wrapper.child(1)?;
        match self {
            Self::DeviceList => {
                let bytes = data.vector_bytes(0, 8)?.unwrap_or_default();
                let (ids, _) = bytes.as_chunks::<8>();
                Ok(Reply::Devices(
                    ids.iter().copied().map(u64::from_le_bytes).collect(),
                ))
            }
            Self::DeviceInformation(_) => {
                let hex = |i| {
                    Ok::<_, Invalid>(data.text(i)?.and_then(|s| {
                        let digits = s
                            .strip_prefix("0x")
                            .or_else(|| s.strip_prefix("0X"))
                            .unwrap_or(s);
                        u16::from_str_radix(digits, 16).ok()
                    }))
                };
                Ok(Reply::Device {
                    vendor: hex(8)?,
                    products: [hex(11)?, hex(12)?],
                })
            }
            Self::OnboardEqConfiguration(..) => Ok(Reply::Okay),
            Self::Greeting => Err(Invalid),
        }
    }
}
