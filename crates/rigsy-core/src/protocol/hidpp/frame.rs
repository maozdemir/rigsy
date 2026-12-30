use crate::protocol::Report;
use thiserror::Error;

const HIDPP20_ERROR: u8 = 0xff;
const HIDPP10_ERROR: u8 = 0x8f;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportSize {
    Short,
    Long,
}

impl ReportSize {
    pub const fn report_id(self) -> u8 {
        match self {
            Self::Short => 0x10,
            Self::Long => 0x11,
        }
    }

    const fn byte_count(self) -> usize {
        match self {
            Self::Short => 7,
            Self::Long => 20,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum RequestError {
    #[error("invalid HID++ feature index, function or software ID")]
    Header,
    #[error("HID++ parameters do not fit the report")]
    Length,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum DeviceError {
    #[error("HID++ 2.0 feature error {0:#04x}")]
    Feature(u8),
    #[error("HID++ 1.0 register error {0:#04x}")]
    Register(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply<'a> {
    Data(&'a [u8]),
    Error(DeviceError),
}

/// The fields a reply must echo. A zero software ID is reserved for events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    device: u8,
    feature: u8,
    address: u8,
}

impl Request {
    pub fn new(
        device: u8,
        feature: u8,
        function: u8,
        software_id: u8,
    ) -> Result<Self, RequestError> {
        if function > 0x0f
            || !(1..=0x0f).contains(&software_id)
            || matches!(feature, HIDPP20_ERROR | HIDPP10_ERROR)
        {
            return Err(RequestError::Header);
        }
        Ok(Self {
            device,
            feature,
            address: (function << 4) | software_id,
        })
    }

    pub fn encode(self, size: ReportSize, parameters: &[u8]) -> Result<Report, RequestError> {
        let mut bytes = vec![0; size.byte_count()];
        bytes[..4].copy_from_slice(&[size.report_id(), self.device, self.feature, self.address]);
        bytes[4..]
            .get_mut(..parameters.len())
            .ok_or(RequestError::Length)?
            .copy_from_slice(parameters);
        Ok(Report::output(bytes))
    }

    /// Accept either report size, including a short error for a long request.
    pub fn reply(self, bytes: &[u8]) -> Option<Reply<'_>> {
        let [id, device, feature, address, data @ ..] = bytes else {
            return None;
        };
        let size = match *id {
            0x10 => ReportSize::Short,
            0x11 => ReportSize::Long,
            _ => return None,
        };
        if *device != self.device || bytes.len() != size.byte_count() {
            return None;
        }
        match (*feature, *address, data) {
            (HIDPP20_ERROR | HIDPP10_ERROR, original_feature, [original_address, code, ..])
                if original_feature == self.feature && *original_address == self.address =>
            {
                Some(Reply::Error(if *feature == HIDPP20_ERROR {
                    DeviceError::Feature(*code)
                } else {
                    DeviceError::Register(*code)
                }))
            }
            (feature, address, _) if feature == self.feature && address == self.address => {
                Some(Reply::Data(data))
            }
            _ => None,
        }
    }
}
