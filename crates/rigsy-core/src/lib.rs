//! Everything Rigsy knows about hardware, with no user interface attached.
//!
//! * [`catalog`] lists the supported models and how to find them on the bus.
//! * [`protocol`] turns settings into HID reports, and reports into readings.
//! * [`effects`] renders lighting layers to a frame of LED colours.
//! * [`profile`] is what gets saved to disk.
//! * [`manager`] ties them together with one worker thread per device.

// The interface macro uses this absolute path for the windows crate's core re-export.
#[cfg(windows)]
extern crate self as windows_core;
#[cfg(windows)]
use windows::core::{Interface, IUnknown, IUnknownImpl, RuntimeName, GUID};

pub mod apps;
pub mod autoswitch;
pub mod catalog;
pub mod color;
pub mod effects;
pub mod engine;
pub mod keys;
pub mod layout;
pub mod manager;
pub mod pictures;
#[cfg(windows)]
mod process_snapshot;
pub mod profile;
pub mod protocol;
mod shell_colour;
pub mod sim;
pub mod transport;
pub mod udev;
pub mod updater;

pub use color::Rgb;
pub use shell_colour::ShellColour;
