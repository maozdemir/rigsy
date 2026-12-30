use crate::{
    protocol::Report,
    transport::{Transport, TransportError},
};

const FEATURES: &[u16] = &[
    0x0000, 0x0001, 0x0003, 0x0005, 0x1d4b, 0x0020, 0x1004, 0x2201, 0x2121, 0x8100, 0x8110, 0x8060,
    0x1500, 0x1802, 0x1803, 0x1806, 0x1811, 0x1805, 0x1830, 0x1875, 0x1861, 0x1890, 0x18a1, 0x1801,
    0x1e00, 0x1e22, 0x1eb0, 0x18b1, 0x18c0,
];

pub(crate) struct G502 {
    pub(crate) dpi: u16,
    pub(crate) mode: u8,
    pub(crate) rate: u8,
    reply: Option<Vec<u8>>,
}

impl Default for G502 {
    fn default() -> Self {
        // Mode was not part of the hardware capture. Demo uses host mode.
        Self {
            dpi: 1200,
            mode: 2,
            rate: 2,
            reply: None,
        }
    }
}

impl Transport for G502 {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        let [0x11, slot, index, address, params @ ..] = report.bytes.as_slice() else {
            return Err(TransportError("expected long HID++ request".into()));
        };
        if !matches!(slot, 0xff | 0 | 1) {
            // A receiver can return an unknown-device error for an empty slot.
            self.reply = Some(vec![0x10, *slot, 0x8f, *index, *address, 8, 0]);
            return Ok(());
        }
        let mut reply = vec![0; 20];
        reply[..4].copy_from_slice(&report.bytes[..4]);
        let data = &mut reply[4..];
        let unsupported = || TransportError("unexpected G502 HID++ request".into());
        let id = FEATURES.get(usize::from(*index)).ok_or_else(unsupported)?;
        match (id, address >> 4) {
            (0, 0) => {
                let id = u16::from_be_bytes([params[0], params[1]]);
                data[0] = FEATURES.iter().position(|f| *f == id).unwrap_or(0) as u8;
            }
            (0, 1) => data[..3].copy_from_slice(&[4, 2, params[2]]),
            (1, 0) => data[0] = (FEATURES.len() - 1) as u8,
            (1, 1) => {
                let id = FEATURES
                    .get(usize::from(params[0]))
                    .ok_or_else(unsupported)?;
                data[..2].copy_from_slice(&id.to_be_bytes());
            }
            (5, 0) => data[0] = 17,
            (5, 1) => {
                let chunk = b"G502 X LIGHTSPEED"
                    .get(usize::from(params[0])..)
                    .ok_or_else(unsupported)?;
                let len = chunk.len().min(data.len());
                data[..len].copy_from_slice(&chunk[..len]);
            }
            (5, 2) => data[0] = 3,
            (0x1004, 1) => data[..4].copy_from_slice(&[62, 4, 0, 0]),
            (0x2201, 0) => data[0] = 1,
            (0x2201, 1) => data[..7].copy_from_slice(&[0, 0, 100, 0xe0, 50, 0x64, 0]),
            (0x2201, 2) => {
                data[1..3].copy_from_slice(&self.dpi.to_be_bytes());
                data[3..5].copy_from_slice(&1600u16.to_be_bytes());
            }
            (0x2201, 3) if self.mode == 2 => {
                self.dpi = u16::from_be_bytes([params[1], params[2]]);
                data[..3].copy_from_slice(&params[..3]);
            }
            (0x2201, 3) => {
                reply = vec![0x10, *slot, 0xff, *index, *address, 2, 0];
            }
            (0x8060, 0) => data[0] = 139,
            (0x8060, 1) => data[0] = self.rate,
            (0x8060, 2) => self.rate = params[0],
            (0x8100, 2) => data[0] = self.mode,
            _ => return Err(unsupported()),
        }
        self.reply = Some(reply);
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        Ok(self.reply.take())
    }
}
