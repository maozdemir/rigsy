use super::*;

mod session;

#[test]
fn frames_pad_and_match_independently_of_report_size() {
    let request = Request::new(2, 4, 1, 8).unwrap();
    assert_eq!(
        request.encode(ReportSize::Short, &[1, 2]).unwrap().bytes,
        [0x10, 2, 4, 0x18, 1, 2, 0]
    );
    let long = [
        0x11, 2, 4, 0x18, 0x12, 0x34, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    assert_eq!(
        request
            .encode(ReportSize::Long, &[0x12, 0x34])
            .unwrap()
            .bytes,
        long
    );
    assert!(matches!(request.reply(&long), Some(Reply::Data(p)) if p[0..2] == [0x12, 0x34]));
    for n in 0..long.len() {
        assert_eq!(request.reply(&long[..n]), None);
    }
    for (byte, replacement) in [(0, 0x12), (1, 3), (2, 5), (3, 0x28), (3, 0x10), (3, 0x19)] {
        let mut other = long;
        other[byte] = replacement;
        assert_eq!(request.reply(&other), None);
    }
    assert_eq!(request.reply(&[&long[..], &[0]].concat()), None);
    assert!(Request::new(2, 4, 16, 8).is_err());
    assert!(Request::new(2, 4, 1, 0).is_err());
    assert!(Request::new(2, 4, 1, 16).is_err());
    assert!(request.encode(ReportSize::Short, &[0; 4]).is_err());
    assert!(request.encode(ReportSize::Long, &[0; 17]).is_err());
}

#[test]
fn errors_echo_the_original_request_header() {
    let request = Request::new(2, 4, 1, 8).unwrap();
    assert_eq!(
        request.reply(&[0x10, 2, 0xff, 4, 0x18, 8, 0]),
        Some(Reply::Error(DeviceError::Feature(8)))
    );
    assert_eq!(
        request.reply(&[0x10, 2, 0x8f, 4, 0x18, 8, 0]),
        Some(Reply::Error(DeviceError::Register(8)))
    );
    assert_eq!(request.reply(&[0x10, 2, 0xff, 4, 0x19, 8, 0]), None);
    assert_eq!(request.reply(&[0x10, 3, 0x8f, 4, 0x18, 8, 0]), None);
}

#[test]
fn decoders_check_short_and_malformed_payloads() {
    use super::commands as c;

    assert_eq!(
        c::version(&[2, 1, 0x2a], 0x2a),
        Ok(Version { major: 2, minor: 1 })
    );
    assert!(c::version(&[2, 1, 0x29], 0x2a).is_err());
    assert_eq!(
        c::lookup(&[9, 0x80, 2]),
        Ok(FeatureIndex {
            index: 9,
            flags: 0x80,
            version: 2
        })
    );
    assert_eq!(
        c::feature(9, &[0x22, 1, 0x80]),
        Ok(Feature {
            index: 9,
            id: 0x2201,
            flags: 0x80
        })
    );
    assert_eq!(
        c::battery(c::UNIFIED_BATTERY, &[70, 4, 1, 1]),
        Ok(Battery::Unified {
            percent: 70,
            level: 4,
            status: 1,
            external_power: 1
        })
    );
    assert_eq!(
        c::battery(c::BATTERY_LEVEL, &[30, 20, 0]),
        Ok(Battery::Level {
            percent: 30,
            next_percent: 20,
            status: 0
        })
    );
    assert_eq!(
        c::battery(c::BATTERY_VOLTAGE, &[0x10, 0x68, 0x80]),
        Ok(Battery::Voltage {
            millivolts: 4200,
            flags: 0x80
        })
    );
    assert_eq!(
        c::dpi(1, &[1, 0x06, 0x40, 0x03, 0x20]),
        Ok(Dpi {
            current: 1600,
            default: 800
        })
    );
    assert!(c::dpi(0, &[1, 0x06, 0x40, 0x03, 0x20]).is_err());
    let dpi_list = c::dpi_list(1, &[1, 0, 100, 0xe0, 50, 0x64, 0, 0, 0]).unwrap();
    assert!(dpi_list.supports(1600));
    assert!(!dpi_list.supports(1599));
    assert!(!dpi_list.supports(0));
    assert!(c::dpi_list(0, &[0, 0xe0, 50, 0, 100]).is_err());
    assert!(c::dpi_list(0, &[0, 0, 100, 0xe0, 50]).is_err());
    assert_eq!(
        c::dpi_list(0, &[0, 0, 100, 0x01, 0x90]).unwrap().values,
        [DpiValue::Single(100), DpiValue::Single(400)]
    );
    assert_eq!(c::name_chunk(b"mouse\0", 5).unwrap(), b"mouse");
    assert!(c::name_chunk(b"mo", 5).is_err());
    for data in [&[][..], &[1], &[1, 2]] {
        assert!(c::version(data, 0).is_err());
        assert!(c::lookup(data).is_err());
        assert!(c::feature(1, data).is_err());
        assert!(c::dpi(1, data).is_err());
        assert!(c::dpi_list(1, data).is_err());
        assert!(c::battery(c::BATTERY_LEVEL, data).is_err());
        assert!(c::battery(c::BATTERY_VOLTAGE, data).is_err());
    }
    assert!(c::battery(c::UNIFIED_BATTERY, &[1, 2, 3]).is_err());
}

#[test]
fn command_allow_list_is_exact() {
    use super::commands::{allowed, is_write, Command};
    let pairs = [
        (0, 0), (0, 1), (1, 0), (1, 1), (5, 0), (5, 1), (5, 2),
        (0x1000, 0), (0x1001, 0), (0x1004, 1), (0x2201, 0), (0x2201, 1),
        (0x2201, 2), (0x2201, 3), (0x8060, 0), (0x8060, 1), (0x8060, 2), (0x8100, 2),
    ];
    for feature in 0..=u16::MAX {
        for function in 0..16 {
            let cmd = Command { feature, function };
            assert_eq!(allowed(cmd, &[0, 5]), pairs.contains(&(feature, function)));
            assert_eq!(is_write(cmd), [(0x2201, 3), (0x8060, 2)].contains(&(feature, function)));
        }
        assert_eq!(allowed(Command { feature: 0, function: 0 }, &feature.to_be_bytes()),
            [0, 1, 5, 0x1000, 0x1001, 0x1004, 0x2201, 0x8060, 0x8100].contains(&feature));
    }
}
