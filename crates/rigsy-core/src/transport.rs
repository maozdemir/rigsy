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
    fn get_feature(&mut self, _id: u8, _len: usize) -> Result<Vec<u8>, TransportError> {
        Err(TransportError("Feature reads are unavailable.".into()))
    }
    /// The next waiting input report, or `None` when there is none.
    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError>;
}

pub struct Hid {
    device: HidDevice,
    /// Some Windows drivers take commands only as feature reports.
    output_as_feature: bool,
    feature_fallback: bool,
}

impl Hid {
    pub fn new(device: HidDevice) -> Self {
        Hid { device, output_as_feature: false, feature_fallback: true }
    }
}

impl Hid {
    pub(crate) fn with_output_only(mut self) -> Self {
        self.feature_fallback = false;
        self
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
                    if self.feature_fallback && cfg!(windows) && self.device.send_feature_report(&r.bytes).is_ok() {
                        self.output_as_feature = true;
                    } else {
                        return Err(e.into());
                    }
                }
            }
        }
        Ok(())
    }

    fn get_feature(&mut self, id: u8, len: usize) -> Result<Vec<u8>, TransportError> {
        let mut bytes = vec![0; len];
        bytes[0] = id;
        let n = self.device.get_feature_report(&mut bytes)?;
        bytes.truncate(n);
        Ok(bytes)
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let mut buf = [0u8; 256];
        let n = self.device.read_timeout(&mut buf, 0)?;
        Ok((n > 0).then(|| buf[..n].to_vec()))
    }
}
