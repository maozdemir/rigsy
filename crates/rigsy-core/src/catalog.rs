//! Supported models: USB identity, which interface to open, and what they can do.

use crate::{
    layout::{Layout, LayoutId},
    protocol::Protocol,
};

pub const VID_KINGSTON: u16 = 0x0951;
pub const VID_HP: u16 = 0x03f0;

/// Narrows a USB device down to the HID interface that takes commands. Rules
/// are tried in order; the first that matches anything wins.
#[derive(Clone, Copy, Debug)]
pub struct Iface {
    pub number: Option<i32>,
    pub usage_page: Option<u16>,
}

const fn nr(number: i32) -> Iface {
    Iface { number: Some(number), usage_page: None }
}
const fn page(number: i32, usage_page: u16) -> Iface {
    Iface { number: Some(number), usage_page: Some(usage_page) }
}
const ANY: Iface = Iface { number: None, usage_page: None };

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

    pub fn is_headset(&self) -> bool {
        self.kind == Kind::Headset
    }
}

pub static MODELS: &[Model] = &[
    // Keyboards
    Model {
        slug: "alloy-origins",
        name: "Alloy Origins",
        kind: Kind::Keyboard,
        usb_ids: &[(VID_KINGSTON, 0x16e5), (VID_HP, 0x0591)],
        ifaces: &[page(3, 0xff90), nr(3), nr(0)],
        protocol: Protocol::Stream { packets: 9, announce: Some(9) },
        layout: LayoutId::Origins,
    },
    Model {
        slug: "alloy-origins-core",
        name: "Alloy Origins Core",
        kind: Kind::Keyboard,
        usb_ids: &[(VID_KINGSTON, 0x16e6), (VID_HP, 0x098f)],
        ifaces: &[nr(2)],
        protocol: Protocol::OriginsCore,
        layout: LayoutId::OriginsCore,
    },
    Model {
        slug: "alloy-origins-60",
        name: "Alloy Origins 60",
        kind: Kind::Keyboard,
        usb_ids: &[(VID_KINGSTON, 0x1734), (VID_HP, 0x0c8e)],
        ifaces: &[nr(3), nr(0)],
        protocol: Protocol::Stream { packets: 5, announce: Some(5) },
        layout: LayoutId::Origins60,
    },
    Model {
        slug: "alloy-origins-65",
        name: "Alloy Origins 65",
        kind: Kind::Keyboard,
        usb_ids: &[(VID_HP, 0x038f)],
        ifaces: &[nr(3), nr(0)],
        protocol: Protocol::Stream { packets: 5, announce: Some(5) },
        layout: LayoutId::Origins65,
    },
    Model {
        slug: "alloy-elite-2",
        name: "Alloy Elite 2",
        kind: Kind::Keyboard,
        usb_ids: &[(VID_KINGSTON, 0x1711), (VID_HP, 0x058f)],
        ifaces: &[page(3, 0xff90), nr(3), nr(0)],
        protocol: Protocol::Stream { packets: 9, announce: None },
        layout: LayoutId::Elite2,
    },
    // Mice
    Model {
        slug: "pulsefire-dart",
        name: "Pulsefire Dart",
        kind: Kind::Mouse,
        usb_ids: &[(VID_KINGSTON, 0x16e2), (VID_HP, 0x088e)],
        ifaces: &[page(1, 0xff13), nr(1)],
        protocol: Protocol::Dart,
        layout: LayoutId::MouseLogoWheel,
    },
    Model {
        slug: "pulsefire-dart-wireless",
        name: "Pulsefire Dart (wireless)",
        kind: Kind::Mouse,
        usb_ids: &[(VID_KINGSTON, 0x16e1), (VID_HP, 0x068e)],
        ifaces: &[page(2, 0xff00), nr(2)],
        protocol: Protocol::Dart,
        layout: LayoutId::MouseLogoWheel,
    },
    Model {
        slug: "pulsefire-haste",
        name: "Pulsefire Haste",
        kind: Kind::Mouse,
        usb_ids: &[(VID_KINGSTON, 0x1727), (VID_HP, 0x0f8f)],
        ifaces: &[page(3, 0xff90), nr(3), nr(0), nr(1)],
        protocol: Protocol::Haste,
        layout: LayoutId::MouseWheel,
    },
    Model {
        slug: "pulsefire-surge",
        name: "Pulsefire Surge",
        kind: Kind::Mouse,
        usb_ids: &[(VID_KINGSTON, 0x16d3), (VID_HP, 0x0490)],
        ifaces: &[page(1, 0xff01)],
        protocol: Protocol::Surge,
        layout: LayoutId::MouseSurge,
    },
    Model {
        slug: "pulsefire-fps-pro",
        name: "Pulsefire FPS Pro",
        kind: Kind::Mouse,
        usb_ids: &[(VID_KINGSTON, 0x16d7)],
        ifaces: &[page(1, 0xff01)],
        protocol: Protocol::LegacyMouse,
        layout: LayoutId::MouseLogo,
    },
    Model {
        slug: "pulsefire-core",
        name: "Pulsefire Core",
        kind: Kind::Mouse,
        usb_ids: &[(VID_KINGSTON, 0x16de), (VID_HP, 0x0d8f)],
        ifaces: &[page(1, 0xff01)],
        protocol: Protocol::LegacyMouse,
        layout: LayoutId::MouseLogo,
    },
    Model {
        slug: "pulsefire-raid",
        name: "Pulsefire Raid",
        kind: Kind::Mouse,
        usb_ids: &[(VID_KINGSTON, 0x16e4)],
        ifaces: &[page(1, 0xff01)],
        protocol: Protocol::LegacyMouse,
        layout: LayoutId::MouseLogoWheel,
    },
    // Headsets
    Model {
        slug: "cloud-ii-wireless",
        name: "Cloud II Wireless",
        kind: Kind::Headset,
        usb_ids: &[(VID_KINGSTON, 0x1718)],
        ifaces: &[ANY],
        protocol: Protocol::CloudII,
        layout: LayoutId::Headset,
    },
    Model {
        slug: "cloud-flight-s",
        name: "Cloud Flight S",
        kind: Kind::Headset,
        usb_ids: &[(VID_KINGSTON, 0x16ea), (VID_KINGSTON, 0x16eb)],
        ifaces: &[ANY],
        protocol: Protocol::CloudII,
        layout: LayoutId::Headset,
    },
    Model {
        slug: "cloud-iii",
        name: "Cloud III",
        kind: Kind::Headset,
        usb_ids: &[],
        ifaces: &[ANY],
        protocol: Protocol::DisplayOnly,
        layout: LayoutId::Headset,
    },
    Model {
        slug: "cloud-iii-wireless",
        name: "Cloud III Wireless",
        kind: Kind::Headset,
        usb_ids: &[(VID_HP, 0x05b7), (VID_HP, 0x0c9d)],
        ifaces: &[ANY],
        protocol: Protocol::CloudIII,
        layout: LayoutId::Headset,
    },
    Model {
        slug: "cloud-iii-s-wireless",
        name: "Cloud III S Wireless",
        kind: Kind::Headset,
        usb_ids: &[(VID_HP, 0x06be), (VID_HP, 0x02cc)],
        ifaces: &[ANY],
        protocol: Protocol::CloudIIIS,
        layout: LayoutId::Headset,
    },
    Model {
        slug: "cloud-alpha-wireless",
        name: "Cloud Alpha Wireless",
        kind: Kind::Headset,
        usb_ids: &[(VID_HP, 0x1743), (VID_HP, 0x1765), (VID_HP, 0x098d)],
        ifaces: &[ANY],
        protocol: Protocol::CloudAlpha,
        layout: LayoutId::Headset,
    },
    Model {
        slug: "cloud-flight",
        name: "Cloud Flight",
        kind: Kind::Headset,
        usb_ids: &[(VID_KINGSTON, 0x16c4), (VID_KINGSTON, 0x1723), (VID_KINGSTON, 0x1749), (VID_HP, 0x0e90)],
        ifaces: &[ANY],
        protocol: Protocol::CloudFlight,
        layout: LayoutId::Headset,
    },
    // Microphones
    Model {
        slug: "quadcast-s",
        name: "QuadCast S",
        kind: Kind::Microphone,
        usb_ids: &[
            (VID_KINGSTON, 0x171f), (VID_HP, 0x0f8b), (VID_HP, 0x068c), (VID_HP, 0x0294),
            (VID_HP, 0x028c), (VID_HP, 0x048c), (VID_HP, 0x0d8b),
        ],
        ifaces: &[nr(0)],
        protocol: Protocol::Microphone,
        layout: LayoutId::Microphone,
    },
    Model {
        slug: "duocast",
        name: "DuoCast",
        kind: Kind::Microphone,
        usb_ids: &[(VID_HP, 0x098c)],
        ifaces: &[nr(0)],
        protocol: Protocol::Microphone,
        layout: LayoutId::Microphone,
    },
    // Mats
    Model {
        slug: "pulsefire-mat-rgb",
        name: "Pulsefire Mat RGB",
        kind: Kind::Mat,
        usb_ids: &[(VID_KINGSTON, 0x1741)],
        ifaces: &[page(1, 0xff90), nr(1), nr(0)],
        protocol: Protocol::Stream { packets: 2, announce: Some(2) },
        layout: LayoutId::MatTwoZone,
    },
    Model {
        slug: "fury-ultra",
        name: "Fury Ultra",
        kind: Kind::Mat,
        usb_ids: &[(VID_KINGSTON, 0x1705)],
        ifaces: &[nr(0)],
        protocol: Protocol::Stream { packets: 2, announce: Some(2) },
        layout: LayoutId::MatTwenty,
    },
];

pub fn by_usb(vid: u16, pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.usb_ids.contains(&(vid, pid)))
}

pub fn by_slug(slug: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.slug == slug)
}

/// The wired Cloud III can be shown from its USB product name alone.
pub(crate) fn by_display_name(vid: u16, product: &str) -> Option<&'static Model> {
    if matches!(vid, VID_HP | VID_KINGSTON) && product.trim().eq_ignore_ascii_case("HyperX Cloud III") {
        by_slug("cloud-iii")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn wired_cloud_iii_is_display_only() {
        let model = by_display_name(VID_HP, "HyperX Cloud III").unwrap();
        assert_eq!(model.slug, "cloud-iii");
        assert_eq!(model.protocol, Protocol::DisplayOnly);
        assert!(by_display_name(VID_HP, "HyperX Cloud III Wireless").is_none());
        assert!(by_display_name(0, "HyperX Cloud III").is_none());
        assert!(crate::protocol::headset::ask_all(model.protocol).is_empty());
    }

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
