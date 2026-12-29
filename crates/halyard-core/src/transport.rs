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

#[cfg(any(windows, test))]
pub(crate) struct PausableHid<T, Open> {
    io: Option<T>,
    open: Open,
}

#[cfg(any(windows, test))]
impl<T, Open: FnMut() -> Result<T, TransportError>> PausableHid<T, Open> {
    pub(crate) fn with_opener(io: Option<T>, open: Open) -> Self {
        Self { io, open }
    }

    fn io(&mut self) -> Result<&mut T, TransportError> {
        self.io
            .as_mut()
            .ok_or_else(|| TransportError("The headset USB connection is paused.".into()))
    }
}

#[cfg(any(windows, test))]
impl<T: Transport, Open: FnMut() -> Result<T, TransportError> + Send> Transport
    for PausableHid<T, Open>
{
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
            self.io = Some((self.open)()?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    struct Fake(Arc<AtomicUsize>);

    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl Transport for Fake {
        fn send(&mut self, _: &Report) -> Result<(), TransportError> {
            Ok(())
        }

        fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
            Ok(Some(vec![42]))
        }
    }

    #[test]
    fn pausable_hid_closes_and_reopens_the_handle_with_the_same_opener() {
        let drops = Arc::new(AtomicUsize::new(0));
        let reopened = drops.clone();
        let mut attempts = 0;
        let mut hid = PausableHid::with_opener(Some(Fake(drops.clone())), move || {
            attempts += 1;
            if attempts == 1 {
                return Err(TransportError("fake open failure".into()));
            }
            assert_eq!(attempts, 2);
            Ok(Fake(reopened.clone()))
        });
        assert_eq!(hid.poll().unwrap(), Some(vec![42]));
        hid.pause();
        hid.pause();
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        assert!(hid.poll().is_err());
        assert!(hid.send(&Report::output(vec![0])).is_err());
        assert!(hid.resume().is_err());
        assert!(hid.poll().is_err());
        hid.resume().unwrap();
        hid.resume().unwrap();
        assert_eq!(hid.poll().unwrap(), Some(vec![42]));
        drop(hid);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }
}
