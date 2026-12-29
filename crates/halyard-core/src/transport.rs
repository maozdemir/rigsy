//! Moving reports to and from a device.

use hidapi::{HidDevice, HidError};
use thiserror::Error;

use crate::protocol::{Report, ReportKind};

#[derive(Debug, Error)]
#[error("{0}")]
pub struct TransportError(pub String);

impl From<HidError> for TransportError {
    fn from(e: HidError) -> Self {
        TransportError(e.to_string())
    }
}

pub trait Transport: Send {
    fn send(&mut self, r: &Report) -> Result<(), TransportError>;
    /// The next waiting input report, or `None` when there is none.
    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError>;
    fn pause(&mut self) {}
    fn resume(&mut self) -> Result<(), TransportError> {
        Ok(())
    }
}

pub struct Hid {
    device: HidDevice,
    /// Some Windows drivers take commands only as feature reports.
    output_as_feature: bool,
}

impl Hid {
    pub fn new(device: HidDevice) -> Self {
        Hid {
            device,
            output_as_feature: false,
        }
    }
}

impl Transport for Hid {
    fn send(&mut self, r: &Report) -> Result<(), TransportError> {
        match r.kind {
            ReportKind::Feature => self.device.send_feature_report(&r.bytes)?,
            ReportKind::Prime => {
                let mut buf = r.bytes.clone();
                let _ = self.device.get_input_report(&mut buf);
            }
            ReportKind::Output if self.output_as_feature => {
                self.device.send_feature_report(&r.bytes)?
            }
            ReportKind::Output => {
                if let Err(e) = self.device.write(&r.bytes) {
                    if cfg!(windows) && self.device.send_feature_report(&r.bytes).is_ok() {
                        self.output_as_feature = true;
                    } else {
                        return Err(e.into());
                    }
                }
            }
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let mut buf = [0u8; 256];
        let n = self.device.read_timeout(&mut buf, 0)?;
        Ok((n > 0).then(|| buf[..n].to_vec()))
    }
}

#[cfg(windows)]
pub(crate) struct PausableHid {
    path: std::ffi::CString,
    io: Option<Hid>,
}

#[cfg(windows)]
impl PausableHid {
    pub(crate) fn new(device: HidDevice, path: std::ffi::CString) -> Self {
        Self {
            path,
            io: Some(Hid::new(device)),
        }
    }

    fn io(&mut self) -> Result<&mut Hid, TransportError> {
        self.io
            .as_mut()
            .ok_or_else(|| TransportError("The headset USB connection is paused.".into()))
    }
}

#[cfg(windows)]
impl Transport for PausableHid {
    fn send(&mut self, r: &Report) -> Result<(), TransportError> {
        self.io()?.send(r)
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        self.io()?.poll()
    }

    fn pause(&mut self) {
        // Windows HIDAPI can leave an overlapped read pending after a zero
        // timeout. Closing this handle cancels it before the hub can start.
        self.io = None;
    }

    fn resume(&mut self) -> Result<(), TransportError> {
        if self.io.is_none() {
            let api = hidapi::HidApi::new()?;
            self.io = Some(Hid::new(api.open_path(&self.path)?));
        }
        Ok(())
    }
}
