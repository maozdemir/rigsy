use std::{fs, io::ErrorKind};

use rigsy_core::{
    pictures::{read_picture, PictureColour},
    profile::{Settings, Store},
};

const NAME: &str = "/Assets/Headsets/Cloud3SWireless/Black.png";
const LONG_NAME: &str = concat!(
    "/Assets/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.png"
);
const TABLES: usize = 0x2c0;
const STRINGS: usize = 0x340;
const RESOURCE: usize = 0x390;
const INDEX: usize = RESOURCE + 8;

fn put16(b: &mut [u8], at: usize, value: u16) {
    b[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(b: &mut [u8], at: usize, value: u32) {
    b[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put(b: &mut [u8], at: usize, value: &[u8]) {
    b[at..at + value.len()].copy_from_slice(value);
}

fn assembly(pe32_plus: bool, wide_strings: bool) -> Vec<u8> {
    let mut b = vec![0; 0x600];
    put(&mut b, 0, b"MZ");
    put32(&mut b, 0x3c, 0x80);
    put(&mut b, 0x80, b"PE\0\0");
    put16(&mut b, 0x86, 1);
    let directories = if pe32_plus { 112 } else { 96 };
    let optional_size = directories + 16 * 8;
    put16(&mut b, 0x94, optional_size as u16);
    let optional = 0x98;
    put16(&mut b, optional, if pe32_plus { 0x20b } else { 0x10b });
    put32(&mut b, optional + directories - 4, 16);
    put32(&mut b, optional + directories + 14 * 8, 0x2000);
    put32(&mut b, optional + directories + 14 * 8 + 4, 72);
    let section = optional + optional_size;
    put32(&mut b, section + 8, 0x400);
    put32(&mut b, section + 12, 0x2000);
    put32(&mut b, section + 16, 0x400);
    put32(&mut b, section + 20, 0x200);

    // CLI header, then metadata with a tables stream and a string heap.
    put32(&mut b, 0x200, 72);
    put32(&mut b, 0x208, 0x2080);
    put32(&mut b, 0x20c, 0x100);
    put32(&mut b, 0x218, 0x2180);
    put32(&mut b, 0x21c, 0x280);
    put(&mut b, 0x280, b"BSJB");
    put16(&mut b, 0x284, 1);
    put16(&mut b, 0x286, 1);
    put32(&mut b, 0x28c, 12);
    put(&mut b, 0x290, b"v4.0.30319\0");
    put16(&mut b, 0x29e, 2);
    put32(&mut b, 0x2a0, 0x40);
    put32(&mut b, 0x2a4, 0x80);
    put(&mut b, 0x2a8, if wide_strings { b"#-\0" } else { b"#~\0" });
    put32(&mut b, 0x2ac, 0xc0);
    put32(&mut b, 0x2b0, 0x40);
    put(&mut b, 0x2b4, b"#Strings\0");
    put(&mut b, STRINGS, b"\0Other\0!AvaloniaResources\0");

    b[TABLES + 4] = 2;
    b[TABLES + 6] = u8::from(wide_strings);
    b[TABLES + 7] = 1;
    // One Module row, one Assembly row, then two ManifestResource rows.
    b[TABLES + 8] = 1;
    b[TABLES + 12] = 1;
    b[TABLES + 13] = 1;
    put32(&mut b, TABLES + 24, 1);
    put32(&mut b, TABLES + 28, 1);
    put32(&mut b, TABLES + 32, 2);
    let first = TABLES + 36 + if wide_strings { 12 + 26 } else { 10 + 22 };
    put16(&mut b, first + 8, 1);
    let second = first + if wide_strings { 14 } else { 12 };
    put32(&mut b, second, 16);
    put16(&mut b, second + 8, 7);

    let mut index = Vec::new();
    index.extend(2i32.to_le_bytes());
    index.extend(2i32.to_le_bytes());
    for (name, offset) in [(LONG_NAME, 0i32), (NAME, 3)] {
        if name.len() >= 128 {
            index.push((name.len() as u8 & 127) | 128);
            index.push((name.len() >> 7) as u8);
        } else {
            index.push(name.len() as u8);
        }
        index.extend(name.as_bytes());
        index.extend(offset.to_le_bytes());
        index.extend(3i32.to_le_bytes());
    }
    put32(&mut b, RESOURCE, (4 + index.len() + 6) as u32);
    put32(&mut b, RESOURCE + 4, index.len() as u32);
    put(&mut b, INDEX, &index);
    put(&mut b, INDEX + index.len(), b"onetwo");
    b
}

#[test]
fn reads_one_named_resource_in_both_pe_formats() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let file = dir.path().join("synthetic.bin");
    for (pe32_plus, wide_strings) in [(false, false), (true, true)] {
        fs::write(&file, assembly(pe32_plus, wide_strings)).unwrap();
        assert_eq!(read_picture(&file, NAME).unwrap(), b"two");
        assert_eq!(read_picture(&file, LONG_NAME).unwrap(), b"one");
        assert_eq!(
            read_picture(&file, "/missing").unwrap_err().kind(),
            ErrorKind::NotFound
        );
    }
}

#[test]
fn invalid_ranges_and_indexes_are_rejected() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let file = dir.path().join("synthetic.bin");
    let good = assembly(false, false);
    for (at, value) in [
        (0x3c, u32::MAX),
        (0x218, 0x2400),
        (0x2a0, 0xf0),
        (TABLES + 32, u32::MAX),
        (TABLES + 88, 65535), // ManifestResource name outside #Strings.
        (RESOURCE, u32::MAX),
        (RESOURCE + 4, 0x1000_0000),
        (INDEX, 1),
        (INDEX + 4, u32::MAX),
        (INDEX + 8, u32::MAX),
        (INDEX + 10 + LONG_NAME.len(), u32::MAX),
        (INDEX + 14 + LONG_NAME.len(), 16 * 1024 * 1024 + 1),
    ] {
        let mut broken = good.clone();
        put32(&mut broken, at, value);
        fs::write(&file, broken).unwrap();
        assert_eq!(
            read_picture(&file, LONG_NAME).unwrap_err().kind(),
            ErrorKind::InvalidData,
            "{at:#x}"
        );
    }
    for end in [0, 0x98, INDEX, good.len() - 1] {
        fs::write(&file, &good[..end]).unwrap();
        assert!(read_picture(&file, NAME).is_err(), "{end:#x}");
    }
}

#[test]
fn pictures_are_off_in_old_settings() {
    let settings: Settings = toml::from_str("active = 'Old'\nfollow_apps = true\n").unwrap();
    assert_eq!(settings.active, "Old");
    assert!(settings.follow_apps);
    assert!(settings.picture_colours.is_empty());
    let encoded: toml::Table = toml::from_str(&toml::to_string(&settings).unwrap()).unwrap();
    assert_eq!(
        encoded
            .get("device_pictures")
            .and_then(toml::Value::as_bool),
        Some(false)
    );
}

#[test]
fn device_choices_are_saved_separately_from_profiles() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let store = Store::open(dir.path().to_path_buf());
    let mut settings = store.settings();
    assert!(!settings.device_pictures);
    settings.device_pictures = true;
    settings
        .picture_colours
        .insert("cloud-iii-s-wireless".into(), PictureColour::White);
    settings
        .picture_colours
        .insert("cloud-iii-s-wireless#2".into(), PictureColour::Red);
    store.save_settings(&settings).unwrap();
    assert_eq!(store.settings(), settings);
    settings.active = "Another profile".into();
    store.save_settings(&settings).unwrap();
    assert_eq!(store.settings(), settings);
}
