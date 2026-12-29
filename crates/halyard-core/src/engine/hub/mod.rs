//! A short request-only session with the installed Communication Hub.

#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
mod wire;

use self::wire::{Message, Reply};
use super::zmtp::Connection;
use crate::headset_eq::Job;
#[cfg(windows)]
use std::thread;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    io,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_millis(1500);
const IN_USE: &str = "Close NGENUITY to change the headset equaliser.";
const NO_MATCH: &str = "The headset hub did not find a Cloud III S Wireless.";

#[cfg(windows)]
pub(crate) fn apply(usb: (u16, u16), gains: [f32; 10], job: &Job<'_>) -> Result<(), String> {
    // Other workers check ownership before handling commands or polling. Give
    // their current HID batch time to finish and their handles time to close.
    for _ in 0..20 {
        check(&|| (job.cancelled)() || (job.superseded)()).map_err(|e| e.to_string())?;
        thread::sleep(Duration::from_millis(25));
    }
    run(&mut windows::Host, usb, gains, job, &SystemClock)
}

trait Clock {
    fn now(&self) -> Instant;
    fn sleep(&self, duration: Duration);
}

#[cfg(windows)]
struct SystemClock;

#[cfg(windows)]
impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

trait Host {
    fn in_use(&mut self) -> Result<bool, String>;
    fn launch(&mut self, cancelled: &dyn Fn() -> bool) -> Result<impl Session, String>;
}

trait Session {
    fn exchange(
        &mut self,
        msg: Message,
        cancelled: &dyn Fn() -> bool,
        start: impl FnOnce(),
    ) -> Result<Reply, String>;
}

fn exchange(
    req: &mut Connection,
    msg: Message,
    check: &mut dyn FnMut() -> io::Result<()>,
    start: impl FnOnce(),
) -> Result<Reply, String> {
    let bytes = req
        .request_tracked(&msg.encode(), TIMEOUT, check, start)
        .map_err(|e| format!("Headset hub connection failed. {e}"))?;
    msg.decode(&bytes)
}

fn check(cancelled: &dyn Fn() -> bool) -> io::Result<()> {
    if cancelled() {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "The headset equaliser job was cancelled.",
        ));
    }
    Ok(())
}

fn run(
    host: &mut impl Host,
    usb: (u16, u16),
    gains: [f32; 10],
    job: &Job<'_>,
    clock: &impl Clock,
) -> Result<(), String> {
    let stop_discovery = || (job.cancelled)() || (job.superseded)();
    let check = || check(&stop_discovery).map_err(|e| e.to_string());
    check()?;
    if host.in_use()? {
        return Err(IN_USE.into());
    }
    check()?;
    let mut session = host.launch(&stop_discovery)?;
    session.exchange(Message::Greeting, &stop_discovery, || {})?;
    let deadline = clock.now() + Duration::from_secs(10);
    let expired = || clock.now() >= deadline;
    let deadline_interrupted = Cell::new(false);
    let should_stop = || {
        if stop_discovery() {
            return true;
        }
        let elapsed = expired();
        deadline_interrupted.set(elapsed);
        elapsed
    };
    let mut query = |message| {
        check()?;
        if expired() {
            return Err(NO_MATCH.into());
        }
        session.exchange(message, &should_stop, || {}).map_err(|e| {
            if deadline_interrupted.get() {
                NO_MATCH.into()
            } else {
                e
            }
        })
    };
    // Each ID is queried once, with one extra chance after a hub error.
    let mut attempts = HashMap::new();
    let id = loop {
        let Reply::Devices(ids) = query(Message::DeviceList)? else {
            return Err("The headset hub did not return a device list.".into());
        };
        let mut found = None;
        let mut seen = HashSet::new();
        for id in ids.into_iter().filter(|&id| id != 0 && seen.insert(id)) {
            let remaining = attempts.entry(id).or_insert(2);
            if *remaining == 0 {
                continue;
            }
            *remaining -= 1;
            match query(Message::DeviceInformation(id))? {
                Reply::DeviceUnavailable => {}
                Reply::Device { vendor, products } => {
                    *remaining = 0;
                    if vendor == Some(usb.0)
                        && products.contains(&Some(usb.1))
                        && found.replace(id).is_some()
                    {
                        return Err(
                            "The headset hub found multiple Cloud III S Wireless devices.".into(),
                        );
                    }
                }
                _ => return Err("The headset hub did not return device information.".into()),
            }
        }
        if expired() {
            return Err(NO_MATCH.into());
        }
        if let Some(id) = found {
            break id;
        }
        clock
            .sleep(Duration::from_millis(100).min(deadline.saturating_duration_since(clock.now())));
    };
    check()?;
    // Once the write starts, collect its acknowledgement even if the profile
    // changes. The next job needs to know what is actually saved.
    match session.exchange(
        Message::OnboardEqConfiguration(id, gains),
        job.cancelled,
        || job.write_started(),
    )? {
        Reply::Okay => Ok(()),
        _ => Err("The headset hub did not acknowledge the equaliser.".into()),
    }
}
