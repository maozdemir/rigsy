//! Manual, read-only HID++ probe for the G502 X LIGHTSPEED or its receiver.

use std::{
    error::Error,
    fmt::Debug,
    io::{self, Write},
};

use hidapi::{HidApi, HidDevice};
use rigsy_core::{
    protocol::{
        declares_output,
        hidpp::{Error as HidppError, Options, ReportSize, Session, Target},
        Report, ReportKind,
    },
    transport::{Transport, TransportError},
};

struct ProbeTransport(HidDevice);

impl Transport for ProbeTransport {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        if report.kind != ReportKind::Output {
            return Err(TransportError("expected an output report".into()));
        }
        let mut out = io::stdout().lock();
        writeln!(out, "Read request {:02x?}", report.bytes)
            .and_then(|()| out.flush())
            .map_err(|error| TransportError(error.to_string()))?;
        if self.0.write(&report.bytes)? < report.bytes.len() {
            return Err(TransportError("short HID output write".into()));
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let mut bytes = [0; 256];
        let len = self.0.read_timeout(&mut bytes, 0)?;
        let data = bytes
            .get(..len)
            .ok_or_else(|| TransportError("invalid HID input length".into()))?;
        // Windows can pad a short report to the collection's maximum length.
        let data = if cfg!(windows)
            && data.len() == 20
            && data[0] == 0x10
            && data[7..].iter().all(|&byte| byte == 0)
        {
            &data[..7]
        } else {
            data
        };
        Ok((!data.is_empty()).then(|| data.to_vec()))
    }
}

fn show<T: Debug>(label: &str, result: Result<T, HidppError>) -> Result<Option<T>, HidppError> {
    match result {
        Ok(value) => {
            println!("{label} {value:?}");
            Ok(Some(value))
        }
        Err(error @ (HidppError::UnsupportedFeature(_) | HidppError::UnsupportedBattery)) => {
            eprintln!("{label} unavailable ({error})");
            Ok(None)
        }
        // After a timeout a late reply could match the next request's header.
        Err(error) => Err(error),
    }
}

fn read_device(session: &mut Session<'_>) -> Result<(), HidppError> {
    for feature in session.features()? {
        println!(
            "Feature index {:02x} ID {:04x} flags {:02x}",
            feature.index, feature.id, feature.flags
        );
    }
    show("Name", session.name())?;
    show("Battery", session.battery())?;
    if let Some(count) = show("DPI sensor count", session.sensor_count())? {
        for sensor in 0..count {
            show(&format!("Sensor {sensor} DPI"), session.dpi(sensor))?;
            show(
                &format!("Sensor {sensor} DPI choices"),
                session.dpi_list(sensor),
            )?;
        }
    }
    show("Report interval (ms)", session.report_rate())?;
    show("Report interval mask", session.report_rate_mask())?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let api = HidApi::new()?;
    for info in api.device_list().filter(|info| {
        info.vendor_id() == 0x046d
            && matches!(info.product_id(), 0xc098 | 0xc547)
            && matches!(info.usage_page(), 0xff00 | 0xff43)
    }) {
        let result = info.open_device(&api);
        let device = match result {
            Ok(device) => device,
            Err(error) => {
                eprintln!("Cannot open {:?} ({error})", info.path());
                continue;
            }
        };
        let mut descriptor = [0; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        let len = match device.get_report_descriptor(&mut descriptor) {
            Ok(len) => len,
            Err(error) => {
                eprintln!("Cannot read descriptor at {:?} ({error})", info.path());
                continue;
            }
        };
        let Some(report_size) = [ReportSize::Long, ReportSize::Short]
            .into_iter()
            .find(|size| declares_output(&descriptor[..len], size.report_id()))
        else {
            continue;
        };
        let targets: Vec<_> = if info.product_id() == 0xc098 {
            vec![Target::Cable, Target::CableIndexZero]
        } else {
            (1..=6).map(Target::ReceiverSlot).collect()
        };
        let mut io = ProbeTransport(device);
        for target in targets {
            println!("Endpoint {:?} target {target:?}", info.path());
            let mut session = Session::new(
                &mut io,
                target,
                Options {
                    report_size,
                    ..Options::default()
                },
            )?;
            match session.version() {
                Ok(version) if version.major >= 2 => {
                    println!("HID++ {}.{}", version.major, version.minor);
                    read_device(&mut session)?;
                    return Ok(());
                }
                Ok(version) => eprintln!("Unsupported HID++ {}.{}", version.major, version.minor),
                Err(error) => eprintln!("Ping failed ({error})"),
            }
        }
    }
    Err("no supported Logitech HID++ 2.0 endpoint answered".into())
}
