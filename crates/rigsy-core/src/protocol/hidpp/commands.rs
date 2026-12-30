//! Feature IDs, function numbers and payload layouts.

use thiserror::Error;

pub(super) const ROOT: u16 = 0;
pub(super) const FEATURE_SET: u16 = 0x0001;
pub(super) const DEVICE_NAME: u16 = 0x0005;
pub(super) const BATTERY_LEVEL: u16 = 0x1000;
pub(super) const BATTERY_VOLTAGE: u16 = 0x1001;
pub(super) const UNIFIED_BATTERY: u16 = 0x1004;
pub(super) const ADJUSTABLE_DPI: u16 = 0x2201;
pub(super) const REPORT_RATE: u16 = 0x8060;
const ONBOARD_PROFILES: u16 = 0x8100;

#[derive(Clone, Copy)]
pub(super) struct Command {
    pub(super) feature: u16,
    pub(super) function: u8,
}

impl Command {
    const fn new(feature: u16, function: u8) -> Self {
        Self { feature, function }
    }
}

pub(super) const LOOKUP: Command = Command::new(ROOT, 0);
pub(super) const PING: Command = Command::new(ROOT, 1);
pub(super) const FEATURE_COUNT: Command = Command::new(FEATURE_SET, 0);
pub(super) const FEATURE_AT: Command = Command::new(FEATURE_SET, 1);
pub(super) const NAME_LENGTH: Command = Command::new(DEVICE_NAME, 0);
pub(super) const NAME_CHUNK: Command = Command::new(DEVICE_NAME, 1);
pub(super) const DEVICE_TYPE: Command = Command::new(DEVICE_NAME, 2);
pub(super) const BATTERY_READS: [Command; 3] = [
    Command::new(UNIFIED_BATTERY, 1),
    Command::new(BATTERY_LEVEL, 0),
    Command::new(BATTERY_VOLTAGE, 0),
];
pub(super) const SENSOR_COUNT: Command = Command::new(ADJUSTABLE_DPI, 0);
pub(super) const DPI_LIST: Command = Command::new(ADJUSTABLE_DPI, 1);
pub(super) const GET_DPI: Command = Command::new(ADJUSTABLE_DPI, 2);
pub(super) const SET_DPI: Command = Command::new(ADJUSTABLE_DPI, 3);
pub(super) const RATE_LIST: Command = Command::new(REPORT_RATE, 0);
pub(super) const GET_RATE: Command = Command::new(REPORT_RATE, 1);
pub(super) const SET_RATE: Command = Command::new(REPORT_RATE, 2);
pub(super) const GET_MODE: Command = Command::new(ONBOARD_PROFILES, 2);

/// Only these feature/function pairs may reach the wire. Root lookup is
/// restricted to the features used by these builders and the read-only probe.
pub(super) fn allowed(command: Command, parameters: &[u8]) -> bool {
    match (command.feature, command.function) {
        (ROOT, 0) => matches!(parameters, [hi, lo] if matches!(
            u16::from_be_bytes([*hi, *lo]),
            ROOT | FEATURE_SET | DEVICE_NAME | BATTERY_LEVEL | BATTERY_VOLTAGE
                | UNIFIED_BATTERY | ADJUSTABLE_DPI | REPORT_RATE | ONBOARD_PROFILES
        )),
        (ROOT, 1) | (FEATURE_SET, 0..=1) | (DEVICE_NAME, 0..=2)
        | (BATTERY_LEVEL | BATTERY_VOLTAGE, 0) | (UNIFIED_BATTERY, 1)
        | (ADJUSTABLE_DPI, 0..=3) | (REPORT_RATE, 0..=2) | (ONBOARD_PROFILES, 2) => true,
        _ => false,
    }
}

pub(super) fn is_write(command: Command) -> bool {
    matches!((command.feature, command.function), (ADJUSTABLE_DPI, 3) | (REPORT_RATE, 2))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u8,
    pub minor: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureIndex {
    pub index: u8,
    pub flags: u8,
    pub version: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Feature {
    pub index: u8,
    pub id: u16,
    pub flags: u8,
}

/// Values as reported by the device. Flags and status depend on the feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Battery {
    Unified {
        percent: u8,
        level: u8,
        status: u8,
        external_power: u8,
    },
    Level {
        percent: u8,
        next_percent: u8,
        status: u8,
    },
    Voltage {
        millivolts: u16,
        flags: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dpi {
    pub current: u16,
    pub default: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiValue {
    Single(u16),
    Range { min: u16, max: u16, step: u16 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DpiList {
    pub values: Vec<DpiValue>,
}

impl DpiList {
    pub fn supports(&self, dpi: u16) -> bool {
        self.values.iter().any(|value| match *value {
            DpiValue::Single(value) => dpi == value,
            DpiValue::Range { min, max, step } => {
                step != 0 && (min..=max).contains(&dpi) && (dpi - min).is_multiple_of(step)
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("invalid HID++ reply payload")]
pub(super) struct InvalidPayload;

pub(super) fn first(data: &[u8]) -> Result<u8, InvalidPayload> {
    data.first().copied().ok_or(InvalidPayload)
}

pub(super) fn version(data: &[u8], cookie: u8) -> Result<Version, InvalidPayload> {
    match data {
        [major, minor, echo, ..] if *echo == cookie => Ok(Version {
            major: *major,
            minor: *minor,
        }),
        _ => Err(InvalidPayload),
    }
}

pub(super) fn lookup(data: &[u8]) -> Result<FeatureIndex, InvalidPayload> {
    let &[index, flags, version, ..] = data else {
        return Err(InvalidPayload);
    };
    Ok(FeatureIndex {
        index,
        flags,
        version,
    })
}

pub(super) fn feature(index: u8, data: &[u8]) -> Result<Feature, InvalidPayload> {
    let &[high, low, flags, ..] = data else {
        return Err(InvalidPayload);
    };
    Ok(Feature {
        index,
        id: u16::from_be_bytes([high, low]),
        flags,
    })
}

pub(super) fn name_chunk(data: &[u8], remaining: usize) -> Result<&[u8], InvalidPayload> {
    // getDeviceName returns a long report for a full 16-byte chunk. A short
    // reply can carry the final three bytes or fewer.
    data.get(..remaining.min(16)).ok_or(InvalidPayload)
}

pub(super) fn battery(id: u16, data: &[u8]) -> Result<Battery, InvalidPayload> {
    match (id, data) {
        (UNIFIED_BATTERY, &[percent, level, status, external_power, ..]) => Ok(Battery::Unified {
            percent,
            level,
            status,
            external_power,
        }),
        (BATTERY_LEVEL, &[percent, next_percent, status, ..]) => Ok(Battery::Level {
            percent,
            next_percent,
            status,
        }),
        (BATTERY_VOLTAGE, &[high, low, flags, ..]) => Ok(Battery::Voltage {
            millivolts: u16::from_be_bytes([high, low]),
            flags,
        }),
        _ => Err(InvalidPayload),
    }
}

pub(super) fn dpi(sensor: u8, data: &[u8]) -> Result<Dpi, InvalidPayload> {
    match data {
        &[echo, a, b, c, d, ..] if echo == sensor => Ok(Dpi {
            current: u16::from_be_bytes([a, b]),
            default: u16::from_be_bytes([c, d]),
        }),
        _ => Err(InvalidPayload),
    }
}

pub(super) fn dpi_list(sensor: u8, data: &[u8]) -> Result<DpiList, InvalidPayload> {
    const STEP_FLAG: u16 = 0xe000;
    let [echo, words @ ..] = data else {
        return Err(InvalidPayload);
    };
    let (words, tail) = words.as_chunks::<2>();
    // A full long reply leaves one padding byte after the last complete word.
    if *echo != sensor || !matches!(tail, [] | [0]) {
        return Err(InvalidPayload);
    }
    let mut words = words.iter().copied().map(u16::from_be_bytes).peekable();
    let mut values = Vec::new();
    while let Some(min) = words.next().filter(|&value| value != 0) {
        if min >= STEP_FLAG {
            return Err(InvalidPayload);
        }
        if let Some(marker) = words.next_if(|&value| value >= STEP_FLAG) {
            let step = marker - STEP_FLAG;
            let max = words
                .next()
                .filter(|max| (min..STEP_FLAG).contains(max))
                .ok_or(InvalidPayload)?;
            if step == 0 {
                return Err(InvalidPayload);
            }
            values.push(DpiValue::Range { min, max, step });
        } else {
            values.push(DpiValue::Single(min));
        }
    }
    if values.is_empty() {
        return Err(InvalidPayload);
    }
    Ok(DpiList { values })
}

pub(super) fn set_dpi_reply(
    data: &[u8],
    sensor: u8,
    dpi: u16,
    version: u8,
) -> Result<(), InvalidPayload> {
    match *data {
        [echo, high, low, ..] if echo == sensor && u16::from_be_bytes([high, low]) == dpi => Ok(()),
        [echo, 0, 0, ..] if version == 0 && (echo == 0 || echo == sensor) => Ok(()),
        _ => Err(InvalidPayload),
    }
}
