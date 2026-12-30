use super::*;

pub(super) fn identify(
    s: &mut Session<'_>,
) -> Result<Option<(String, &'static Model, Status)>, Error> {
    let name = s.name()?;
    let model = catalog::by_slug(catalog::G502_X).unwrap();
    let model = if name == model.name {
        model
    } else if s.device_type()? == 3 {
        &catalog::OTHER_HIDPP_MOUSE
    } else {
        return Ok(None);
    };
    let mut status = Status::new(Link::Ready);
    read_battery(s, &mut status)?;
    if model.has_live_pointer() {
        if read(s.sensor_count(), &mut status)? == Some(1) {
            status.live_pointer.choices = read(s.dpi_list(0), &mut status)?;
        }
        status.live_pointer.rate_mask = read(s.report_rate_mask(), &mut status)?.unwrap_or(0);
        read_live(s, &mut status)?;
    }
    Ok(Some((name, model, status)))
}

fn read<T>(result: Result<T, Error>, status: &mut Status) -> Result<Option<T>, Error> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e @ (Error::Timeout | Error::ReceiverUnavailable | Error::Transport(_))) => {
            status.link = Link::Asleep;
            Err(e)
        }
        Err(_) => Ok(None),
    }
}

pub(super) fn read_battery(s: &mut Session<'_>, status: &mut Status) -> Result<(), Error> {
    if let Some(battery) = read(s.battery(), status)? {
        (status.battery, status.charging) = match battery {
            Battery::Unified {
                percent, status, ..
            } => (
                Some(percent).filter(|p| *p <= 100),
                Some(matches!(status, 1 | 2)),
            ),
            Battery::Level {
                percent, status, ..
            } => (
                Some(percent).filter(|p| *p <= 100),
                Some(matches!(status, 1 | 2 | 4)),
            ),
            Battery::Voltage { flags, .. } => (None, Some(flags & 0x90 != 0)),
        };
    }
    Ok(())
}

pub(super) fn read_live(s: &mut Session<'_>, status: &mut Status) -> Result<(), Error> {
    status.live_pointer.dpi = read(s.dpi(0), status)?.map(|d| d.current);
    status.live_pointer.interval_ms = read(s.report_rate(), status)?;
    status.live_pointer.onboard = s.onboard_mode().ok();
    Ok(())
}

pub(super) fn change_dpi(s: &mut Session<'_>, dpi: u16, status: &mut Status) {
    let set = s.set_dpi(0, dpi);
    let actual = read(s.dpi(0), status).ok().flatten().map(|d| d.current);
    status.live_pointer.dpi = actual;
    status.live_pointer.dpi_notice = notice(set, actual, dpi, "The mouse refused the DPI change");
}

pub(super) fn change_rate(s: &mut Session<'_>, ms: u8, status: &mut Status) {
    let set = s.set_report_rate(ms);
    let actual = read(s.report_rate(), status).ok().flatten();
    status.live_pointer.interval_ms = actual;
    status.live_pointer.rate_notice =
        notice(set, actual, ms, "The mouse refused the polling rate change");
}

fn notice<T: Eq>(
    set: Result<(), Error>,
    actual: Option<T>,
    requested: T,
    refused: &'static str,
) -> Option<&'static str> {
    match (set, actual) {
        (Err(Error::Device(_) | Error::UnsupportedValue | Error::UnsupportedFeature(_)), _) => {
            Some(refused)
        }
        (_, Some(value)) if value != requested => Some(OTHER_APP),
        (_, None) => Some("The mouse did not confirm the change"),
        _ => None,
    }
}
