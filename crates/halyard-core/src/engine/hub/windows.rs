use std::{
    fs, io,
    net::Ipv4Addr,
    thread,
    time::{Duration, Instant},
};

use super::{check, Message, Reply, Session, IN_USE, TIMEOUT};
use crate::engine::{
    find,
    process::{self, Listener, OwnedChild},
    zmtp::{Connection, Socket},
};

const NOT_INSTALLED: &str = "Install NGENUITY to change the headset equaliser.";
const EXE: &str = "ngenuity3-srv-communication-hub.exe";
const PORTS: std::ops::RangeInclusive<u16> = 6890..=6898;
pub(super) struct Host;

fn occupied(ours: Option<u32>, listeners: &[Listener]) -> Result<bool, String> {
    let hub = |name: &str| {
        let name = name.to_ascii_lowercase();
        name.starts_with("ngenuity") && name.contains("hub")
    };
    let other_hub = process::process_exists(ours, hub)
        .map_err(|e| format!("Can't check for a running NGENUITY hub. {e}"))?;
    if other_hub {
        return Ok(true);
    }
    if listeners
        .iter()
        .any(|l| PORTS.contains(&l.port) && Some(l.pid) != ours)
    {
        return Err("A port required by the headset hub is already in use.".into());
    }
    Ok(false)
}

impl super::Host for Host {
    fn in_use(&mut self) -> Result<bool, String> {
        occupied(None, &process::listeners()?)
    }

    fn launch(&mut self, cancelled: &dyn Fn() -> bool) -> Result<impl Session, String> {
        let exe = find::service(EXE, cancelled);
        check(cancelled).map_err(|e| e.to_string())?;
        let exe = exe.ok_or(NOT_INSTALLED)?;
        let dir = directories::ProjectDirs::from("", "", "halyard")
            .ok_or("Can't find Halyard's local data folder.")?
            .data_local_dir()
            .join("hub");
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Can't create the headset hub data folder. {e}"))?;
        let env = process::environment(&dir);
        if self.in_use()? {
            return Err(IN_USE.into());
        }
        check(cancelled).map_err(|e| e.to_string())?;
        let child = HubChild(
            process::start(&exe, "server", Some(&env))
                .map_err(|e| format!("Can't launch the headset hub. {e}"))?,
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut alive = || child.check(cancelled);
        let (req, port) = loop {
            alive().map_err(|e| e.to_string())?;
            let listeners = process::listeners()?;
            if occupied(Some(child.0.pid), &listeners)? {
                return Err(IN_USE.into());
            }
            if let Some(port) = child.port(&listeners) {
                let addr = (Ipv4Addr::LOCALHOST, port).into();
                let req = Connection::connect_checked(addr, Socket::Req, TIMEOUT, &mut alive)
                    .map_err(|e| format!("Headset hub connection failed. {e}"))?;
                break (req, port);
            }
            if Instant::now() >= deadline {
                return Err("The headset hub did not open a request socket.".into());
            }
            thread::sleep(Duration::from_millis(50));
        };
        Ok(Running { req, child, port })
    }
}

// Drop the socket before giving the child a short window to exit.
struct Running {
    req: Connection,
    child: HubChild,
    port: u16,
}

impl Session for Running {
    fn exchange(
        &mut self,
        msg: Message,
        cancelled: &dyn Fn() -> bool,
        start: impl FnOnce(),
    ) -> Result<Reply, String> {
        check(cancelled).map_err(|e| e.to_string())?;
        let listeners = process::listeners()?;
        if occupied(Some(self.child.0.pid), &listeners)? {
            return Err(IN_USE.into());
        }
        if !listeners
            .iter()
            .any(|l| self.child.owns(l) && l.port == self.port)
        {
            return Err("The headset hub closed its request socket.".into());
        }
        super::exchange(
            &mut self.req,
            msg,
            &mut || self.child.check(cancelled),
            start,
        )
    }
}

struct HubChild(OwnedChild);

impl HubChild {
    fn check(&self, cancelled: &dyn Fn() -> bool) -> io::Result<()> {
        check(cancelled)?;
        if self.0.has_exited()? {
            return Err(io::Error::other("The headset hub exited during the job."));
        }
        Ok(())
    }

    fn port(&self, listeners: &[Listener]) -> Option<u16> {
        listeners.iter().find(|l| self.owns(l)).map(|l| l.port)
    }

    fn owns(&self, listener: &Listener) -> bool {
        listener.ipv4_loopback && listener.pid == self.0.pid && PORTS.contains(&listener.port)
    }
}

impl Drop for HubChild {
    fn drop(&mut self) {
        self.0.close(|| 250, || 1000);
    }
}
