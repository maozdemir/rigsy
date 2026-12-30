//! Supported models: USB identity, which interface to open, and what they can do.

use crate::{
    layout::{Layout, LayoutId},
    protocol::Protocol,
};

pub const VID_KINGSTON: u16 = 0x0951;
pub const VID_HP: u16 = 0x03f0;
pub const VID_LOGITECH: u16 = 0x046d;
pub(crate) const LIGHTSPEED_RECEIVER: u16 = 0xc547;
pub const G502_X: &str = "g502-x-lightspeed";

/// Narrows a USB device down to the HID interface that takes commands. Rules
/// are tried in order; the first that matches anything wins.
#[derive(Clone, Copy, Debug)]
pub struct Iface {
    pub number: Option<i32>,
    pub usage_page: Option<u16>,
    pub usage: Option<u16>,
}

const fn nr(number: i32) -> Iface {
    Iface { number: Some(number), usage_page: None, usage: None }
}
const fn page(number: i32, usage_page: u16) -> Iface {
    Iface { number: Some(number), usage_page: Some(usage_page), usage: None }
}
const fn collection(usage_page: u16, usage: u16) -> Iface {
    Iface { number: None, usage_page: Some(usage_page), usage: Some(usage) }
}
const ANY: Iface = Iface { number: None, usage_page: None, usage: None };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    Mouse,
    Headset,
    Microphone,
    Mat,
}

#[derive(Debug)]
pub struct Model {
    /// Stable identifier used in profiles and on the command line.
    pub slug: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub usb_ids: &'static [(u16, u16)],
    pub ifaces: &'static [Iface],
    pub protocol: Protocol,
    pub layout: LayoutId,
    pub tested: bool,
}

impl Model {
    pub fn layout(&self) -> &'static Layout {
        self.layout.get()
    }

    pub fn has_lights(&self) -> bool {
        !self.layout().leds.is_empty()
    }

    /// DPI stages, polling rate, buttons, macros and on-board memory.
    pub fn has_pointer_settings(&self) -> bool {
        self.protocol == Protocol::Dart
    }

    pub fn has_live_pointer(&self) -> bool {
        self.protocol == Protocol::Hidpp && self.slug == G502_X
    }

    pub fn has_logitech_battery(&self) -> bool {
        self.protocol == Protocol::Hidpp
    }

    pub fn has_audio(&self) -> bool {
        self.is_headset() || matches!(self.protocol, Protocol::Universal(_) | Protocol::QuadCast2S)
    }

    pub fn is_headset(&self) -> bool {
        self.kind == Kind::Headset
    }

    /// Show the hardware warning for newly supported audio and Logitech devices.
    pub fn hardware_untested(&self) -> bool {
        !self.tested && (self.has_logitech_battery() && !self.has_live_pointer()
            || matches!(
            self.protocol,
            Protocol::CloudIII0fcc | Protocol::CloudIIIWired | Protocol::Stinger3
                | Protocol::Universal(_) | Protocol::QuadCast2S
        ))
    }
}

mod models;
pub use models::MODELS;
pub(crate) const OTHER_HIDPP_MOUSE: Model = Model {
    slug: "logitech-mouse",
    name: "Logitech mouse",
    kind: Kind::Mouse,
    usb_ids: &[],
    ifaces: &[],
    protocol: Protocol::Hidpp,
    layout: LayoutId::PlainMouse,
    tested: false,
};

pub fn by_usb(vid: u16, pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.usb_ids.contains(&(vid, pid)))
}

/// Separate light collections identified for existing audio models.
pub fn unmanaged_light(vid: u16, pid: u16) -> Option<Iface> {
    match (vid, pid) {
        (VID_HP, 0x01c8 | 0x0bc0) => Some(collection(0xff00, 1)),
        (VID_HP, 0x02b5) => Some(collection(0xff13, 0xff00)),
        _ => None,
    }
}

pub fn by_slug(slug: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.slug == slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_and_slugs_are_unique() {
        let mut ids = HashSet::new();
        let mut slugs = HashSet::new();
        for m in MODELS {
            assert!(slugs.insert(m.slug), "{}", m.slug);
            for id in m.usb_ids {
                assert!(ids.insert(*id), "{id:04x?} listed twice");
            }
        }
    }
}
