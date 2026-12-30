//! Linux: rules that let the logged-in user open supported devices.

use std::fmt::Write;

use crate::catalog::MODELS;

/// `uaccess` grants the person at the seat, not every account on the machine.
pub fn rules() -> String {
    let mut out = String::from(
        "# Rigsy: access to supported peripherals for the logged-in user.\n\
         # Must sort before 73-seat-late.rules, which acts on the uaccess tag.\n",
    );
    for m in MODELS.iter().filter(|m| !m.usb_ids.is_empty()) {
        let _ = writeln!(out, "\n# {}", m.name);
        for (vid, pid) in m.usb_ids {
            let _ = writeln!(
                out,
                "KERNEL==\"hidraw*\", ATTRS{{idVendor}}==\"{vid:04x}\", ATTRS{{idProduct}}==\"{pid:04x}\", TAG+=\"uaccess\""
            );
        }
    }
    let _ = writeln!(
        out,
        "\n# Logitech LIGHTSPEED receiver\nKERNEL==\"hidraw*\", ATTRS{{idVendor}}==\"{:04x}\", ATTRS{{idProduct}}==\"{:04x}\", TAG+=\"uaccess\"",
        crate::catalog::VID_LOGITECH,
        crate::catalog::LIGHTSPEED_RECEIVER,
    );
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn shipped_rules_are_current() {
        let shipped = include_str!("../../../packaging/70-rigsy.rules");
        assert_eq!(shipped, super::rules(), "run: rigsy udev-rules > packaging/70-rigsy.rules");
    }
}
