use super::*;

#[test]
fn cloud_iii_s_tells_its_shell_colour() {
    let p = Protocol::CloudIIIS;
    let ask = ask_colour(p);
    assert_eq!(ask.len(), 1);
    assert_eq!(ask[0].bytes[..7], [0x0c, 2, 3, 1, 0, 0x4d, 0]);
    // As answered by a black and red headset.
    assert_eq!(decode(p, &[0x0c, 2, 3, 1, 0, 0x4d, 2, 0]), [Reading::Colour(2)]);
    // The dongle's answer while the headset is off.
    assert!(decode(p, &[0x0c, 2, 3, 1, 0, 0x4d, 0xff, 0]).is_empty());
}

#[test]
fn cloud_iii_wireless_reads_colour_on_the_audio_collection() {
    let model = crate::catalog::by_usb(0x03f0, 0x0fcc).expect("Cloud III Wireless PID");
    assert_eq!(model.ifaces[0].usage_page, Some(0xff13));
    let ask = ask_colour(model.protocol);
    assert_eq!(&ask[0].bytes[..3], &[0x66, 0x8f, 0]);
    assert_eq!(decode(model.protocol, &[0x66, 0x8f, 2]), [Reading::Colour(2)]);
    assert_eq!(decode(model.protocol, &[0x66, 0x8f, 1]), [Reading::Colour(255)]);
    for pid in [0x05b7, 0x0c9d, 0x0fcc] {
        let p = crate::catalog::by_usb(0x03f0, pid).unwrap().protocol;
        assert!(decode(p, &[0x66, 0x8f, 0xff]).is_empty());
    }
}

#[test]
fn framing() {
    let r = set(Protocol::CloudII, Setting::AutoOff(20));
    assert_eq!(r[0].kind, ReportKind::Prime);
    assert_eq!(r[1].bytes.len(), 62);
    assert_eq!(&r[1].bytes[..17], &[6, 0, 2, 0, 0x9a, 0, 0, 0x68, 0x4a, 0x8e, 0x0a, 0, 0, 0, 0xbb, 24, 20]);
    assert_eq!(&set(Protocol::CloudIII, Setting::MicMuted(true))[0].bytes[..3], &[0x66, 3, 1]);
    assert_eq!(&set(Protocol::CloudAlpha, Setting::MicMuted(true))[0].bytes[..4], &[0x21, 0xbb, 21, 1]);
    assert!(set(Protocol::CloudFlight, Setting::MicMuted(true)).is_empty());
}

#[test]
fn declared_abilities_match_the_encoders() {
    for p in [Protocol::CloudII, Protocol::CloudIII, Protocol::CloudIIIS, Protocol::CloudAlpha, Protocol::CloudFlight] {
        let a = abilities(p);
        let has = |s| !set(p, s).is_empty();
        assert_eq!(a.mute, has(Setting::MicMuted(true)));
        assert_eq!(a.sidetone, has(Setting::Sidetone(true)));
        assert_eq!(a.sidetone_volume, has(Setting::SidetoneVolume(1)));
        assert_eq!(a.auto_off, has(Setting::AutoOff(1)));
        assert_eq!(a.voice_prompts, has(Setting::VoicePrompts(true)));
        assert_eq!(a.equalizer, has(Setting::Band { band: 0, gain: 0 }));
    }
}

#[test]
fn cloud_iii_s() {
    use Reading::*;
    const P: Protocol = Protocol::CloudIIIS;
    let sent = |s| set(P, s)[0].bytes[..9].to_vec();
    assert_eq!(sent(Setting::MicMuted(true)), [0x0c, 2, 3, 0, 0, 0x01, 1, 0, 0]);
    assert_eq!(sent(Setting::AutoOff(20)), [0x0c, 2, 3, 0, 0, 0x4a, 0x04, 0xb0, 0]);
    assert_eq!(sent(Setting::Band { band: 9, gain: 600 }), [0x0c, 2, 3, 0, 0, 0x5f, 9, 0x02, 0x58]);
    assert_eq!(sent(Setting::Band { band: 0, gain: -350 }), [0x0c, 2, 3, 0, 0, 0x5f, 0, 0xfe, 0xa2]);
    assert!(set(P, Setting::Band { band: 10, gain: 0 }).is_empty());
    assert_eq!(ask_all(P)[1].bytes[..7], [0x0c, 2, 3, 1, 0, 0x06, 0]);
    assert_eq!(decode(P, &[0x0c, 2, 3, 1, 0, 0x06, 85, 0]), [Battery(85)]);
    assert_eq!(decode(P, &[0x0c, 2, 3, 1, 0, 0x06, 0xff, 0]), []);
    assert_eq!(decode(P, &[0x0c, 2, 3, 1, 0, 0x4b, 0x04, 0xb0]), [AutoOff(20)]);
    assert_eq!(decode(P, &[0x0d, 0, 0, 0, 12, 1]), [Linked(true)]);
    assert_eq!(decode(P, &[0x05, 0x02]), [MicMuted(true)]);
    for r in ask_all(P) {
        assert_eq!(Some(r.bytes[0]), P.command_report());
    }
}

#[test]
fn only_moved_bands_are_sent() {
    let flat = CURVES[0].1;
    assert_eq!(curve_changes(None, &flat).len(), 10);
    assert!(curve_changes(Some(&flat), &flat).is_empty());
    let mut c = flat;
    c[3] = -99.0;
    assert_eq!(curve_changes(Some(&flat), &c), [Setting::Band { band: 3, gain: -800 }]);
    assert_eq!((curve_name(&flat), curve_name(&c)), ("Flat", "Custom"));
    for (name, c) in CURVES {
        assert!(c.iter().all(|g| g.abs() <= GAIN_MAX && g % GAIN_STEP == 0.0), "{name}");
    }
}

#[test]
fn readings() {
    use Reading::*;
    assert_eq!(decode(Protocol::CloudII, &[11, 0, 187, 2, 0, 0, 0, 64]), [Battery(64)]);
    assert_eq!(decode(Protocol::CloudIII, &[0x66, 137, 15, 1, 80]), [Battery(80)]);
    assert_eq!(decode(Protocol::CloudIII, &[0x66, 137, 0, 0, 80]), []);
    assert_eq!(decode(Protocol::CloudAlpha, &[0x21, 0xbb, 36, 2]), [Linked(true)]);
    let flight = |mv: u16| decode(Protocol::CloudFlight, &[&[0x21, 0xff, 5][..], &mv.to_be_bytes()].concat());
    assert_eq!(flight(3784)[2], Battery(50));
    assert_eq!(flight(3000)[2], Battery(5));
    assert_eq!(flight(4200), [Linked(true), Charging(true)]);
}

#[test]
fn short_or_odd_input_never_panics() {
    for p in [Protocol::CloudII, Protocol::CloudIII, Protocol::CloudIIIS, Protocol::CloudAlpha, Protocol::CloudFlight] {
        for len in 0..10 {
            for b in 0..=255u8 {
                decode(p, &vec![b; len]);
            }
        }
    }
}
