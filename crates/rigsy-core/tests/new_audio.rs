use rigsy_core::{
    catalog::{by_usb, MODELS, VID_HP},
    protocol::{
        lighting,
        quadcast::PolarPattern,
        Protocol,
        headset::{ask_all, ask_colour, decode, set, Reading, Setting},
        ReportKind,
    },
};

fn protocol(pid: u16) -> rigsy_core::protocol::Protocol {
    by_usb(VID_HP, pid).expect("catalogued audio interface").protocol
}

#[test]
fn stinger_only_uses_its_own_commands() {
    for pid in [0x01c6, 0x0dc5, 0x03c6] {
        let p = protocol(pid);
        assert_eq!(by_usb(VID_HP, pid).unwrap().ifaces[0].usage_page, Some(0x01c0));
        let queries: Vec<_> = ask_all(p).iter().map(|r| r.bytes[5]).collect();
        assert_eq!(queries, [2, 6, 4, 0x16, 0x4b]);
        assert_eq!(&set(p, Setting::AutoOff(30))[0].bytes[..8], &[12, 2, 3, 0, 0, 0x4a, 7, 8]);
        assert!(set(p, Setting::AutoOff(60)).is_empty());
        assert!(set(p, Setting::MicMuted(true)).is_empty());
        assert!(set(p, Setting::SidetoneVolume(8)).is_empty());
        assert!(set(p, Setting::VoicePrompts(true)).is_empty());
        assert_eq!(decode(p, &[12, 2, 3, 1, 0, 2, 0xff]), [Reading::Linked(false)]);
        assert_eq!(decode(p, &[12, 2, 3, 1, 0, 4, 1]), [Reading::MicMuted(true)]);
        assert_eq!(decode(p, &[13, 0, 0, 0, 9, 0]), [Reading::MicAttached(false)]);
    }
}

#[test]
fn wired_cloud_iii_uses_feature_reports() {
    for pid in [0x03cc, 0x089d] {
        let p = protocol(pid);
        for (reports, cmd) in [(ask_all(p), 6), (ask_colour(p), 4)] {
            assert_eq!(reports[0].kind, ReportKind::Feature);
            assert_eq!(reports[0].settle_ms, 10);
            assert_eq!(reports[0].bytes.len(), 64);
            assert_eq!(&reports[0].bytes[..3], &[0x20, cmd, 0]);
        }
        assert_eq!(&set(p, Setting::Sidetone(true))[0].bytes[..3], &[0x20, 0x86, 1]);
        assert_eq!(decode(p, &[0x20, 6, 1]), [Reading::Sidetone(true)]);
        assert_eq!(decode(p, &[0x20, 4, 5]), [Reading::Colour(5)]);
        assert!(set(p, Setting::SidetoneVolume(210)).is_empty());
    }
}

#[test]
fn universal_reading_uses_audio_interfaces_only() {
    for (pid, page) in [(0x08be, 0xff13), (0x0ac1, 0xff90), (0x0cc1, 0xff90),
                        (0x0fbf, 0xff90), (0x02c8, 0xff90), (0x09c0, 0xff90)] {
        let p = protocol(pid);
        assert_eq!(by_usb(VID_HP, pid).unwrap().ifaces[0].usage_page, Some(page));
        let status = ask_colour(p);
        assert_eq!(&status[0].bytes[..2], &[0x10, 1]);
        assert!(ask_all(p).iter().any(|r| r.bytes.starts_with(&[0x60, 2])));
        let mut answer = [0; 64];
        answer[..2].copy_from_slice(&[0x11, 1]);
        answer[2..31].fill(b'S');
        answer[0x2b..0x2d].copy_from_slice(&[0x34, 0x12]);
        answer[0x33] = 9;
        let reading = decode(p, &answer);
        answer[2..31].fill(b'T');
        assert_eq!(decode(p, &answer), reading);
        assert!(reading.contains(&Reading::Colour(9)));
        assert_eq!(decode(p, &[0x51, 2, 85, 1, 0, 0, 0, 0, 0, 0, 10])[0], Reading::Battery(85));
        assert_eq!(decode(p, &[0x55, 2, 0xb0, 4, 0]), [Reading::AutoOff(20)]);
        assert_eq!(decode(p, &[0xfb, 0x0a, 0]), [Reading::Linked(false)]);
    }
    for pid in [0x01c8, 0x0bc0, 0x02b5] {
        assert!(by_usb(VID_HP, pid).is_none());
    }
}

#[test]
fn quadcast_uses_distinct_polar_codes_and_ignores_filters() {
    for pid in [0x0d84, 0x0fb4] {
        let p = protocol(pid);
        let asks: Vec<_> = ask_all(p).iter().map(|r| r.bytes[1]).collect();
        assert_eq!(asks, [0x85, 0x86, 0x8a, 0x8c]);
        assert_eq!(decode(p, &[0x77, 6, 1]), [Reading::MicMuted(true)]);
        assert!(decode(p, &[0x77, 0x87, 1]).is_empty());
        assert_eq!(&set(p, Setting::MicMuted(false))[0].bytes[..3], &[0x77, 6, 0]);
    }
}

#[test]
fn update_mode_is_outside_the_catalogue() {
    for pid in [0x099d, 0x0eb4, 0x01b5, 0x03b5, 0x08af, 0x0aaf, 0x08b4, 0x01c0, 0x0ac0, 0x0cc0] {
        assert!(MODELS.iter().all(|m| m.usb_ids.iter().all(|&(_, p)| p != pid)));
    }
}

#[test]
fn universal_auto_off_accepts_only_the_confirmed_values() {
    let p = protocol(0x0ac1);
    assert_eq!(&set(p, Setting::AutoOff(10))[0].bytes[..7], &[0x54, 1, 1, 0, 0x58, 2, 0]);
    assert!(set(p, Setting::AutoOff(60)).is_empty());
    assert!(set(protocol(0x0fbf), Setting::AutoOff(10)).is_empty());
    assert!(set(p, Setting::MicMuted(true)).is_empty());
}

#[test]
fn new_audio_builders_only_produce_allowed_reports() {
    for pid in [0x05b7, 0x0c9d, 0x0fcc, 0x01c6, 0x0dc5, 0x03c6, 0x03cc, 0x089d, 0x08be,
                0x0ac1, 0x0cc1, 0x0fbf, 0x02c8, 0x09c0, 0x0d84, 0x0fb4] {
        let model = by_usb(VID_HP, pid).unwrap();
        let p = model.protocol;
        assert!(!model.has_lights());
        assert!(lighting::frame(p, model.layout(), &[]).is_empty());
        let mut reports = ask_all(p);
        reports.extend(ask_colour(p));
        for v in 0..=255 {
            for setting in [
                Setting::MicMuted(v != 0), Setting::VoicePrompts(v != 0), Setting::Sidetone(v != 0),
                Setting::SidetoneVolume(v), Setting::AutoOff(v), Setting::Filters(v),
                Setting::MonitorBalance(v), Setting::Band { band: v, gain: i16::MIN },
            ] {
                reports.extend(set(p, setting));
            }
        }
        for (pattern, _) in PolarPattern::OPTIONS {
            reports.extend(set(p, Setting::Polar(pattern)));
        }
        for report in reports {
            // The Cloud III Wireless keeps the size already in use for it.
            assert_eq!(report.bytes.len(), if matches!(pid, 0x05b7 | 0x0c9d | 0x0fcc) { 62 } else { 64 });
            let b = report.bytes.as_slice();
            assert!(match (p, b) {
                (_, [0x66, 1 | 2 | 3 | 0x82 | 0x84..=0x86 | 0x89 | 0x8a | 0x8f, ..]) => {
                    matches!(pid, 0x05b7 | 0x0c9d | 0x0fcc)
                }
                (_, [0x66, 5 | 0x88, ..]) => matches!(pid, 0x05b7 | 0x0c9d),
                (Protocol::Stinger3, [0x0c, 2, 3, 1, 0, 2 | 4 | 6 | 0x16 | 0x4b | 0x4d, ..]) => true,
                (Protocol::Stinger3, [0x0c, 2, 3, 0, 0, 0x0d | 0x4a, ..]) => true,
                (Protocol::CloudIIIWired, [0x20, 4 | 6 | 0x86, ..]) => report.kind == ReportKind::Feature,
                (Protocol::Universal(_), [0x10 | 0x52, 1, ..] | [0x50 | 0x60, 2, ..]
                    | [0x54, 2, 1, ..] | [0x54, 1, 1, 0, ..]) => true,
                (Protocol::QuadCast2S, [0x77, 5 | 6 | 0x85 | 0x86 | 0x8a | 0x8c, ..]
                    | [0x77, 0x0a, 3, ..]) => true,
                _ => false,
            }, "Unexpected {p:?} report: {b:02X?}");
        }
    }
}

#[test]
fn only_older_cloud_iii_wireless_supports_sidetone_level() {
    for pid in [0x05b7, 0x0c9d, 0x0fcc] {
        let p = protocol(pid);
        let has_level = pid != 0x0fcc;
        assert_eq!(rigsy_core::protocol::headset::abilities(p).sidetone_volume, has_level);
        assert_eq!(!set(p, Setting::SidetoneVolume(8)).is_empty(), has_level);
        assert_eq!(ask_all(p).iter().any(|r| r.bytes.starts_with(&[0x66, 0x88])), has_level);
    }
}

#[test]
fn only_new_audio_hardware_has_the_warning() {
    let new_pids = [0x0fcc, 0x03cc, 0x089d, 0x01c6, 0x0dc5, 0x03c6, 0x08be, 0x0ac1,
        0x0cc1, 0x0fbf, 0x02c8, 0x09c0, 0x0d84, 0x0fb4];
    for m in MODELS {
        for &(vid, pid) in m.usb_ids {
            assert_eq!(m.hardware_untested(), vid == VID_HP && new_pids.contains(&pid), "{pid:04x}");
        }
    }
}

#[test]
fn new_cloud_iii_wireless_has_a_separate_profile_key() {
    let new = by_usb(VID_HP, 0x0fcc).unwrap();
    assert_eq!(new.name, "Cloud III Wireless");
    assert_ne!(new.slug, "cloud-iii-wireless");
    for pid in [0x05b7, 0x0c9d] {
        assert_eq!(by_usb(VID_HP, pid).unwrap().slug, "cloud-iii-wireless");
    }
}
