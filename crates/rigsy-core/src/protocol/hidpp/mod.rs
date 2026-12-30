//! Logitech HID++ 2.0 reports and sessions.

mod commands;
mod frame;
mod session;
mod software_id;

pub use commands::{Battery, Dpi, DpiList, DpiValue, Feature, FeatureIndex, Version};
pub use frame::{DeviceError, ReportSize, RequestError};
use frame::{Reply, Request};
pub(crate) use session::Cache;
pub use session::{Error, Options, Session, Target};

#[cfg(test)]
mod tests;
