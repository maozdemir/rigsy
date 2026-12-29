//! A short request-only session with the installed Communication Hub.

#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
mod wire;

use self::wire::{Message, Reply};
use super::zmtp::Connection;
use std::{
    io, thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_millis(1500);
const IN_USE: &str = "Close NGENUITY to change the headset equaliser.";
const NO_MATCH: &str = "The headset hub did not find a Cloud III S Wireless.";

#[cfg(windows)]
pub(crate) fn apply(
    usb: (u16, u16),
    gains: [f32; 10],
    cancelled: &dyn Fn() -> bool,
    superseded: &dyn Fn() -> bool,
) -> Result<(), String> {
    run(&mut windows::Host, usb, gains, cancelled, superseded)
}

trait Host {
    fn in_use(&mut self) -> Result<bool, String>;
    fn launch(&mut self, cancelled: &dyn Fn() -> bool) -> Result<impl Session, String>;
}

trait Session {
    fn exchange(&mut self, msg: Message, cancelled: &dyn Fn() -> bool) -> Result<Reply, String>;
}

fn exchange(
    req: &mut Connection,
    msg: Message,
    check: &mut dyn FnMut() -> io::Result<()>,
) -> Result<Reply, String> {
    let bytes = req
        .request_checked(&msg.encode(), TIMEOUT, check)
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
    cancelled: &dyn Fn() -> bool,
    superseded: &dyn Fn() -> bool,
) -> Result<(), String> {
    let stop_discovery = || cancelled() || superseded();
    let check = || check(&stop_discovery).map_err(|e| e.to_string());
    check()?;
    if host.in_use()? {
        return Err(IN_USE.into());
    }
    check()?;
    let mut session = host.launch(&stop_discovery)?;
    session.exchange(Message::Greeting, &stop_discovery)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let expired = || Instant::now() >= deadline;
    let ids = loop {
        check()?;
        if expired() {
            return Err(NO_MATCH.into());
        }
        let reply = session
            .exchange(Message::DeviceList, &|| stop_discovery() || expired())
            .map_err(|e| {
                if expired() && !stop_discovery() {
                    NO_MATCH.into()
                } else {
                    e
                }
            })?;
        let Reply::Devices(ids) = reply else {
            return Err("The headset hub did not return a device list.".into());
        };
        if !ids.is_empty() {
            break ids;
        }
        thread::sleep(
            Duration::from_millis(100).min(deadline.saturating_duration_since(Instant::now())),
        );
    };
    let mut found = None;
    for id in ids {
        check()?;
        let Reply::Device { vendor, products } =
            session.exchange(Message::DeviceInformation(id), &stop_discovery)?
        else {
            return Err("The headset hub did not return device information.".into());
        };
        if vendor == Some(usb.0)
            && products.contains(&Some(usb.1))
            && found.replace(id).is_some_and(|old| old != id)
        {
            return Err("The headset hub found multiple Cloud III S Wireless devices.".into());
        }
    }
    check()?;
    let id = found.filter(|id| *id != 0).ok_or(NO_MATCH)?;
    // Once the write starts, collect its acknowledgement even if the profile
    // changes. The next job needs to know what is actually saved.
    match session.exchange(Message::OnboardEqConfiguration(id, gains), cancelled)? {
        Reply::Okay => Ok(()),
        _ => Err("The headset hub did not acknowledge the equaliser.".into()),
    }
}
