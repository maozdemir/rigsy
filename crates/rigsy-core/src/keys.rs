//! Names for USB HID keyboard usages (usage page 0x07) and modifier bits.

pub const KEYS: &[(&str, u8)] = &[
    ("A", 0x04), ("B", 0x05), ("C", 0x06), ("D", 0x07), ("E", 0x08), ("F", 0x09), ("G", 0x0a),
    ("H", 0x0b), ("I", 0x0c), ("J", 0x0d), ("K", 0x0e), ("L", 0x0f), ("M", 0x10), ("N", 0x11),
    ("O", 0x12), ("P", 0x13), ("Q", 0x14), ("R", 0x15), ("S", 0x16), ("T", 0x17), ("U", 0x18),
    ("V", 0x19), ("W", 0x1a), ("X", 0x1b), ("Y", 0x1c), ("Z", 0x1d),
    ("1", 0x1e), ("2", 0x1f), ("3", 0x20), ("4", 0x21), ("5", 0x22), ("6", 0x23), ("7", 0x24),
    ("8", 0x25), ("9", 0x26), ("0", 0x27),
    ("Enter", 0x28), ("Escape", 0x29), ("Backspace", 0x2a), ("Tab", 0x2b), ("Space", 0x2c),
    ("Minus", 0x2d), ("Equals", 0x2e), ("Left bracket", 0x2f), ("Right bracket", 0x30),
    ("Backslash", 0x31), ("Semicolon", 0x33), ("Quote", 0x34), ("Backtick", 0x35),
    ("Comma", 0x36), ("Period", 0x37), ("Slash", 0x38), ("Caps Lock", 0x39),
    ("F1", 0x3a), ("F2", 0x3b), ("F3", 0x3c), ("F4", 0x3d), ("F5", 0x3e), ("F6", 0x3f),
    ("F7", 0x40), ("F8", 0x41), ("F9", 0x42), ("F10", 0x43), ("F11", 0x44), ("F12", 0x45),
    ("Print Screen", 0x46), ("Scroll Lock", 0x47), ("Pause", 0x48), ("Insert", 0x49),
    ("Home", 0x4a), ("Page Up", 0x4b), ("Delete", 0x4c), ("End", 0x4d), ("Page Down", 0x4e),
    ("Right", 0x4f), ("Left", 0x50), ("Down", 0x51), ("Up", 0x52), ("Num Lock", 0x53),
    ("Num /", 0x54), ("Num *", 0x55), ("Num -", 0x56), ("Num +", 0x57), ("Num Enter", 0x58),
    ("Num 1", 0x59), ("Num 2", 0x5a), ("Num 3", 0x5b), ("Num 4", 0x5c), ("Num 5", 0x5d),
    ("Num 6", 0x5e), ("Num 7", 0x5f), ("Num 8", 0x60), ("Num 9", 0x61), ("Num 0", 0x62),
    ("Num .", 0x63), ("Menu", 0x65),
    ("F13", 0x68), ("F14", 0x69), ("F15", 0x6a), ("F16", 0x6b), ("F17", 0x6c), ("F18", 0x6d),
    ("F19", 0x6e), ("F20", 0x6f), ("F21", 0x70), ("F22", 0x71), ("F23", 0x72), ("F24", 0x73),
    ("Left Ctrl", 0xe0), ("Left Shift", 0xe1), ("Left Alt", 0xe2), ("Left Win", 0xe3),
    ("Right Ctrl", 0xe4), ("Right Shift", 0xe5), ("Right Alt", 0xe6), ("Right Win", 0xe7),
];

pub fn name(usage: u8) -> &'static str {
    KEYS.iter().find(|(_, u)| *u == usage).map_or("Unknown key", |(n, _)| n)
}

pub fn usage(name: &str) -> Option<u8> {
    KEYS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|(_, u)| *u)
}

/// Bits of the HID modifier byte, in the order people say them.
pub const MODIFIERS: &[(&str, u8)] = &[("Ctrl", 0x01), ("Shift", 0x02), ("Alt", 0x04), ("Win", 0x08)];

/// "Ctrl + Shift + T"
pub fn combo(modifiers: u8, keys: &[u8]) -> String {
    let mut parts: Vec<&str> =
        MODIFIERS.iter().filter(|(_, bit)| modifiers & bit != 0).map(|(n, _)| *n).collect();
    parts.extend(keys.iter().map(|k| name(*k)));
    if parts.is_empty() {
        "nothing".into()
    } else {
        parts.join(" + ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups_round_trip() {
        for (n, u) in KEYS {
            assert_eq!(usage(n), Some(*u));
            assert_eq!(name(*u), *n);
        }
        assert_eq!(combo(0x03, &[0x17]), "Ctrl + Shift + T");
    }
}
