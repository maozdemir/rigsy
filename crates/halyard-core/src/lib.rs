//! Everything Halyard knows about hardware, with no user interface attached.
//!
//! * [`catalog`] lists the supported models and how to find them on the bus.
//! * [`protocol`] turns settings into HID reports, and reports into readings.
//! * [`effects`] renders lighting layers to a frame of LED colours.
//! * [`profile`] is what gets saved to disk.
//! * [`manager`] ties them together with one worker thread per device.

pub mod autoswitch;
pub mod catalog;
pub mod color;
pub mod effects;
pub mod engine;
pub mod headset_eq;
pub mod keys;
pub mod layout;
pub mod manager;
pub mod profile;
pub mod protocol;
pub mod sim;
pub mod transport;
pub mod udev;

pub use color::Rgb;
