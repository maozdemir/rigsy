//! One device and one outstanding request on a transport.

use std::{
    collections::HashMap,
    thread,
    time::{Duration, Instant},
};
use thiserror::Error;

use crate::transport::{Transport, TransportError};

use super::{
    commands as c, software_id, Battery, DeviceError, Dpi, DpiList, FeatureIndex, Reply,
    ReportSize, Request, RequestError, Version,
};

mod discovery;
use discovery::IndexMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The directly addressed USB endpoint used by the reference driver.
    Cable,
    /// Alternate wired index for interfaces that use the wired-device address.
    CableIndexZero,
    /// A peripheral slot on a raw receiver endpoint.
    ReceiverSlot(u8),
}

impl Target {
    fn index(self) -> Result<u8, Error> {
        match self {
            Self::Cable => Ok(0xff),
            Self::CableIndexZero => Ok(0),
            Self::ReceiverSlot(slot @ 1..=254) => Ok(slot),
            Self::ReceiverSlot(_) => Err(Error::InvalidOptions),
        }
    }

    fn is_receiver(self) -> bool {
        matches!(self, Self::ReceiverSlot(_))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub report_size: ReportSize,
    /// How long to wait for a reply to each send.
    pub timeout: Duration,
    /// Extra sends after a matching busy error. Silence never triggers a resend.
    pub busy_retries: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            report_size: ReportSize::Short,
            timeout: Duration::from_millis(250),
            busy_retries: 2,
        }
    }
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid HID++ slot, software ID or timeout")]
    InvalidOptions,
    #[error(transparent)]
    Request(#[from] RequestError),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    Device(#[from] DeviceError),
    #[error("no matching HID++ reply before the timeout")]
    Timeout,
    #[error("receiver slot unavailable (the device may be asleep or absent)")]
    ReceiverUnavailable,
    #[error("HID++ feature {0:#06x} is unavailable")]
    UnsupportedFeature(u16),
    #[error("HID++ Root lookup disagrees with the Feature Set")]
    IndexMismatch,
    #[error("no HID++ software ID is available for this process")]
    SoftwareIdUnavailable,
    #[error("the HID++ device exposes no supported battery feature")]
    UnsupportedBattery,
    #[error("value is outside the device's advertised choices")]
    UnsupportedValue,
    #[error("invalid HID++ reply payload")]
    InvalidReply,
    #[error("HID++ command is outside the allow-list")]
    CommandNotAllowed,
}

impl From<c::InvalidPayload> for Error {
    fn from(_: c::InvalidPayload) -> Self {
        Self::InvalidReply
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    features: HashMap<u16, Option<FeatureIndex>>,
    map: IndexMap,
    ping_cookie: u8,
    needs_ping: bool,
}

impl Cache {
    pub(crate) fn run<T>(
        &mut self,
        io: &mut dyn Transport,
        target: Target,
        options: Options,
        act: impl FnOnce(&mut Session<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut session = Session::new(io, target, options)?;
        session.cache = std::mem::take(self);
        let result = act(&mut session);
        *self = session.cache;
        result
    }

    pub(crate) fn forget_features(&mut self) {
        self.features.clear();
    }

    pub(crate) fn disconnect(&mut self) {
        self.forget_features();
        self.map = IndexMap::default();
        self.needs_ping = true;
    }
}

/// Borrow a non-blocking transport exclusively while using one HID++ device.
/// Start a fresh session if a receiver slot changes hands.
pub struct Session<'a> {
    io: &'a mut dyn Transport,
    target: Target,
    index: u8,
    options: Options,
    software_id: u8,
    cache: Cache,
}

impl<'a> Session<'a> {
    pub fn new(io: &'a mut dyn Transport, target: Target, options: Options) -> Result<Self, Error> {
        if options.timeout.is_zero() {
            return Err(Error::InvalidOptions);
        }
        Ok(Self {
            io,
            target,
            index: target.index()?,
            options,
            software_id: software_id::get().ok_or(Error::SoftwareIdUnavailable)?,
            cache: Cache::default(),
        })
    }

    pub fn version(&mut self) -> Result<Version, Error> {
        self.cache.ping_cookie = self.cache.ping_cookie.wrapping_add(1);
        let cookie = self.cache.ping_cookie;
        match self.execute(0, c::PING, &[0, 0, cookie], |data| {
            data.get(2) == Some(&cookie)
        }) {
            Ok(data) => {
                self.cache.needs_ping = false;
                Ok(c::version(&data, cookie)?)
            }
            Err(Error::Device(DeviceError::Register(1))) if !self.cache.needs_ping => {
                Ok(Version { major: 1, minor: 0 })
            }
            Err(error) => Err(error),
        }
    }

    pub fn name(&mut self) -> Result<String, Error> {
        let len = usize::from(c::first(&self.call(c::NAME_LENGTH, &[])?)?);
        let mut name = Vec::with_capacity(len);
        while name.len() < len {
            let data = self.call(c::NAME_CHUNK, &[name.len() as u8])?;
            name.extend_from_slice(c::name_chunk(&data, len - name.len())?);
        }
        String::from_utf8(name).map_err(|_| Error::InvalidReply)
    }

    pub fn device_type(&mut self) -> Result<u8, Error> {
        Ok(c::first(&self.call(c::DEVICE_TYPE, &[])?)?)
    }

    /// 8100 function 2, byte zero: 1 is on-board, 2 is host mode.
    pub fn onboard_mode(&mut self) -> Result<bool, Error> {
        match c::first(&self.call(c::GET_MODE, &[])?)? {
            1 => Ok(true),
            2 => Ok(false),
            _ => Err(Error::InvalidReply),
        }
    }

    pub fn battery(&mut self) -> Result<Battery, Error> {
        for command in c::BATTERY_READS {
            if let Some(feature) = self.feature_index(command.feature)? {
                let data = self.execute(feature.index, command, &[], |_| true)?;
                return Ok(c::battery(command.feature, &data)?);
            }
        }
        Err(Error::UnsupportedBattery)
    }

    pub fn sensor_count(&mut self) -> Result<u8, Error> {
        Ok(c::first(&self.call(c::SENSOR_COUNT, &[])?)?)
    }

    pub fn dpi_list(&mut self, sensor: u8) -> Result<DpiList, Error> {
        Ok(c::dpi_list(sensor, &self.call(c::DPI_LIST, &[sensor])?)?)
    }

    pub fn dpi(&mut self, sensor: u8) -> Result<Dpi, Error> {
        Ok(c::dpi(sensor, &self.call(c::GET_DPI, &[sensor])?)?)
    }

    /// Set the live sensor DPI after checking the advertised choices.
    pub fn set_dpi(&mut self, sensor: u8, dpi: u16) -> Result<(), Error> {
        if !self.dpi_list(sensor)?.supports(dpi) {
            return Err(Error::UnsupportedValue);
        }
        let [high, low] = dpi.to_be_bytes();
        let feature = self.require_feature(c::ADJUSTABLE_DPI)?;
        let data = self.execute(feature.index, c::SET_DPI, &[sensor, high, low], |_| true)?;
        Ok(c::set_dpi_reply(&data, sensor, dpi, feature.version)?)
    }

    /// Bit zero represents 1 ms, bit one 2 ms, up to bit seven for 8 ms.
    pub fn report_rate_mask(&mut self) -> Result<u8, Error> {
        Ok(c::first(&self.call(c::RATE_LIST, &[])?)?)
    }

    /// Return the current report interval in milliseconds.
    pub fn report_rate(&mut self) -> Result<u8, Error> {
        Ok(c::first(&self.call(c::GET_RATE, &[])?)?)
    }

    /// Set the live report interval in milliseconds if the device advertises it.
    pub fn set_report_rate(&mut self, ms: u8) -> Result<(), Error> {
        if !(1..=8).contains(&ms) || self.report_rate_mask()? & (1 << (ms - 1)) == 0 {
            return Err(Error::UnsupportedValue);
        }
        self.call(c::SET_RATE, &[ms])?;
        Ok(())
    }

    fn require_feature(&mut self, id: u16) -> Result<FeatureIndex, Error> {
        self.feature_index(id)?.ok_or(Error::UnsupportedFeature(id))
    }

    fn call(&mut self, command: c::Command, parameters: &[u8]) -> Result<Vec<u8>, Error> {
        let feature = self.require_feature(command.feature)?;
        self.execute(feature.index, command, parameters, |_| true)
    }

    fn execute(
        &mut self,
        index: u8,
        command: c::Command,
        parameters: &[u8],
        accepts: impl Fn(&[u8]) -> bool,
    ) -> Result<Vec<u8>, Error> {
        if !c::allowed(command, parameters) {
            return Err(Error::CommandNotAllowed);
        }
        if self.cache.needs_ping && (command.feature, command.function) != (c::ROOT, 1) {
            self.version()?;
        }
        let request = Request::new(self.index, index, command.function, self.software_id)?;
        let report = request.encode(self.options.report_size, parameters)?;
        if self.cache.map.index_for(command.feature) != Some(report.bytes[2]) {
            return Err(Error::CommandNotAllowed);
        }
        let recovering =
            self.cache.needs_ping && (command.feature, command.function) == (c::ROOT, 1);
        let result = self.exchange(request, &report, accepts, c::is_write(command), recovering);
        match result {
            Err(Error::ReceiverUnavailable | Error::Device(DeviceError::Feature(6))) => {
                self.cache.disconnect();
            }
            Err(Error::Timeout | Error::Transport(_)) => {
                self.cache.needs_ping = true;
                self.cache.forget_features();
            }
            _ => {}
        }
        if self.target.is_receiver() && matches!(result, Err(Error::Timeout)) {
            return Err(Error::ReceiverUnavailable);
        }
        result
    }

    fn exchange(
        &mut self,
        request: Request,
        report: &crate::protocol::Report,
        accepts: impl Fn(&[u8]) -> bool,
        write: bool,
        recovering: bool,
    ) -> Result<Vec<u8>, Error> {
        let mut retries = if write { 0 } else { self.options.busy_retries };
        loop {
            self.io.send(report)?;
            match self.wait_for_reply(request, &accepts, recovering) {
                Err(Error::Device(DeviceError::Feature(8) | DeviceError::Register(7)))
                    if retries > 0 =>
                {
                    retries -= 1;
                    thread::sleep(Duration::from_millis(5));
                }
                result => return result,
            }
        }
    }

    fn wait_for_reply(
        &mut self,
        request: Request,
        accepts: &impl Fn(&[u8]) -> bool,
        recovering: bool,
    ) -> Result<Vec<u8>, Error> {
        let start = Instant::now();
        while start.elapsed() < self.options.timeout {
            if let Some(bytes) = self.io.poll()? {
                match request.reply(&bytes) {
                    Some(Reply::Data(data)) if accepts(data) => return Ok(data.to_vec()),
                    Some(Reply::Error(_)) if recovering => {}
                    Some(Reply::Error(DeviceError::Register(4 | 8)))
                        if self.target.is_receiver() =>
                    {
                        return Err(Error::ReceiverUnavailable);
                    }
                    Some(Reply::Error(error)) => return Err(error.into()),
                    _ => {}
                }
            } else {
                let remaining = self.options.timeout.saturating_sub(start.elapsed());
                thread::sleep(remaining.min(Duration::from_millis(1)));
            }
        }
        Err(Error::Timeout)
    }
}
