//! Finds devices and runs one worker thread for each.
//!
//! Workers are declarative: they are handed the configuration a device should
//! have, work out what changed since last time, and send only that.

use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, RwLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use hidapi::{DeviceInfo, HidApi};

use crate::{
    catalog::{self, Iface, Model},
    effects::Lighting,
    profile::{DeviceConfig, HeadsetPrefs, LivePointer, Profile},
    protocol::{
        dart::{self, Button, Macro, STAGES},
        headset::{self, Reading, Setting},
        declares_output, lighting, universal::{self, AudioBlock, AudioField}, Protocol, Report,
    },
    sim::{Sim, DEMO_MODELS},
    transport::{Hid, Transport, TransportError},
    Rgb, ShellColour,
};

const FRAME: Duration = Duration::from_millis(33);
/// Live lighting costs battery, so wireless mice get fewer frames.
const FRAME_WIRELESS: Duration = Duration::from_millis(66);
const KEEPALIVE: Duration = Duration::from_millis(60);
const ASK_EVERY: Duration = Duration::from_secs(10);
const RESCAN_EVERY: Duration = Duration::from_secs(3);


enum Cmd {
    #[cfg(test)]
    Configure(Box<DeviceConfig>, Vec<Macro>),
    Scoped(Box<scoped::Plan>),
    Restore(Sender<()>),
    Headset(Setting),
    SaveOnboard,
    RetryLivePointer(LivePointer),
    Stop,
}

pub struct Device {
    /// Key for this device in profiles: the model slug, with `#2` and so on
    /// when there are several of the same model.
    pub id: String,
    pub model: &'static Model,
    pub simulated: bool,
    name: Option<String>,
    path: String,
    status: Arc<RwLock<Status>>,
    tx: Mutex<Sender<Cmd>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Device {
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(self.model.name)
    }

    pub fn status(&self) -> Status {
        self.status.read().unwrap().clone()
    }

    fn send(&self, c: Cmd) {
        // A closed channel means the device just went away; the scanner will
        // notice, so there is nothing to report here.
        let _ = self.tx.lock().unwrap().send(c);
    }

    pub fn set_headset(&self, s: Setting) {
        self.send(Cmd::Headset(s));
    }

    /// Send a value the user selected again after the live setting drifted.
    pub fn retry_live_pointer(&self, values: LivePointer) {
        if self.model.has_live_pointer() {
            self.send(Cmd::RetryLivePointer(values));
        }
    }

    /// Writes pointer, button and on-board lighting settings to the mouse.
    pub fn save_onboard(&self) {
        self.send(Cmd::SaveOnboard);
    }

    fn alive(&self) -> bool {
        self.status.read().unwrap().audio_write_locked || self.worker_running()
    }

    fn worker_running(&self) -> bool {
        self.worker.lock().unwrap().as_ref().is_some_and(|w| !w.is_finished())
    }

    fn stop(&self) {
        self.send(Cmd::Stop);
        if let Some(w) = self.worker.lock().unwrap().take() {
            let _ = w.join();
        }
    }

    fn spawn(id: String, model: &'static Model, path: String, link: Result<Box<dyn Transport>, String>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel();
        let simulated = path.starts_with("sim:");
        let (status, worker) = match link {
            Ok(io) => {
                let link = if matches!(model.protocol, Protocol::Universal(device) if device.wireless()) {
                    Link::Asleep
                } else {
                    Link::Ready
                };
                let status = Arc::new(RwLock::new(Status::new(link)));
                let w = Worker::new(model, io, status.clone());
                (status, Some(thread::spawn(move || w.run(rx))))
            }
            // Stay in the list so the problem is visible, until unplugged.
            Err(why) => (
                Arc::new(RwLock::new(Status::new(Link::Blocked(why)))),
                Some(thread::spawn(move || while !matches!(rx.recv(), Ok(Cmd::Stop) | Err(_)) {})),
            ),
        };
        Arc::new(Device {
            id,
            model,
            simulated,
            name: None,
            path,
            status,
            tx: Mutex::new(tx),
            worker: Mutex::new(worker),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Usb,
    /// Simulated devices only; never touches the bus.
    Demo,
}

/// A HyperX-branded device that is not in the catalogue.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unrecognised {
    pub vid: u16,
    pub pid: u16,
    pub name: String,
}

#[derive(Default)]
struct Shared {
    devices: Mutex<Vec<Arc<Device>>>,
    unrecognised: Mutex<Vec<Unrecognised>>,
    problem: Mutex<Option<String>>,
    selection: Mutex<scoped::Selection>,
    closing: AtomicBool,
    scanned: AtomicBool,
    pending_endpoints: AtomicUsize,
}

pub struct Manager {
    shared: Arc<Shared>,
    stop: Sender<()>,
    scanner: Option<JoinHandle<()>>,
    #[cfg(windows)]
    session: Option<session::Window>,
}

impl Manager {
    pub fn start(source: Source) -> Self {
        let shared = Arc::new(Shared::default());
        let (stop, stopped) = mpsc::channel();
        let s = shared.clone();
        let scanner = thread::spawn(move || {
            let mut api = None;
            let mut known = Speaks::new();
            let mut endpoints = HashMap::new();
            let mut demo = None;
            loop {
                match source {
                    Source::Demo => {
                        scan_demo(&s);
                        demo.get_or_insert_with(|| logitech::Endpoint::spawn(
                            &s, "sim:g502".into(), Box::new(crate::sim::G502::default()), true,
                        ));
                    }
                    Source::Usb => {
                        if let Err(e) = scan_usb(&s, &mut api, &mut known, &mut endpoints) {
                            *s.problem.lock().unwrap() = Some(e.to_string());
                        }
                    }
                }
                s.scanned.store(true, Ordering::Release);
                if stopped.recv_timeout(RESCAN_EVERY) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        });
        Manager {
            shared, stop, scanner: Some(scanner),
            #[cfg(windows)]
            session: None,
        }
    }

    /// Whether the first scan has finished.
    pub fn ready(&self) -> bool {
        self.shared.scanned.load(Ordering::Acquire)
            && self.shared.pending_endpoints.load(Ordering::Acquire) == 0
    }

    /// Waits for the first scan, and for devices to answer their first query.
    pub fn settle(&self) {
        while !self.ready() {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(100));
        let until = Instant::now() + Duration::from_secs(3);
        let quiet = |d: &Arc<Device>| {
            let s = d.status();
            let wireless = d.model.is_headset() && d.model.protocol != Protocol::CloudIIIWired
                || d.model.slug.contains("wireless");
            match s.link {
                Link::Asleep => !s.awaiting_link,
                Link::Ready => !wireless || s.battery.is_some(),
                Link::Blocked(_) | Link::Failed(_) => true,
            }
        };
        while Instant::now() < until && !self.devices().iter().all(quiet) {
            thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn devices(&self) -> Vec<Arc<Device>> {
        self.shared.devices.lock().unwrap().clone()
    }

    pub fn unrecognised(&self) -> Vec<Unrecognised> {
        self.shared.unrecognised.lock().unwrap().clone()
    }

    /// A problem with USB access as a whole.
    pub fn problem(&self) -> Option<String> {
        self.shared.problem.lock().unwrap().clone()
    }

    /// Makes `profile` current for every device, now and when plugged in later.
    pub fn apply(&self, profile: &Profile) {
        self.apply_scoped(profile, profile);
    }

    /// Apply a resolved app profile with the Everywhere profile it inherits.
    pub fn apply_scoped(&self, everywhere: &Profile, desired: &Profile) {
        let devices = self.shared.devices.lock().unwrap();
        if self.shared.closing.load(Ordering::Acquire) {
            return;
        }
        let mut selection = self.shared.selection.lock().unwrap();
        if selection.profiles.as_ref().is_some_and(|(base, want)|
            base.devices == everywhere.devices && base.macros == everywhere.macros
                && want.devices == desired.devices && want.macros == desired.macros)
        {
            return;
        }
        selection.profiles = Some((everywhere.clone(), desired.clone()));
        for device in devices.iter() {
            selection.send(device);
        }
    }

    /// Shows a lighting setup without making it part of the profile.
    pub fn preview(&self, id: &str, lighting: Lighting) {
        let profiles = self.shared.selection.lock().unwrap().profiles.clone();
        let (base, mut desired) = profiles.unwrap_or_default();
        desired.devices.entry(id.into()).or_default().lighting = Some(lighting.clone());
        let mut base = base;
        // A preview outside app switching also becomes the current lighting.
        base.devices.entry(id.into()).or_default().lighting = Some(lighting);
        self.apply_scoped(&base, &desired);
    }

    /// Listen for Windows sign-out when running in a GUI application.
    #[cfg(windows)]
    pub fn watch_session_end(&mut self) -> std::io::Result<()> {
        if self.session.is_none() {
            self.session = Some(session::Window::start(Arc::downgrade(&self.shared))?);
        }
        Ok(())
    }

    /// Restore connected devices before stopping, with one deadline for the
    /// scanner and all workers together.
    pub fn shutdown(&mut self) {
        let Some(scanner) = self.scanner.take() else { return };
        let until = Instant::now() + Duration::from_secs(2);
        let devices = restore_devices(&self.shared, until);
        let _ = self.stop.send(());
        for device in &devices {
            device.send(Cmd::Stop);
        }
        while Instant::now() < until
            && (!scanner.is_finished() || devices.iter().any(|device| {
                !device.status.read().unwrap().audio_write_locked && device.worker_running()
            }))
        {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

fn restore_devices(shared: &Shared, until: Instant) -> Vec<Arc<Device>> {
    let devices = {
        let devices = shared.devices.lock().unwrap();
        shared.closing.store(true, Ordering::Release);
        let mut selection = shared.selection.lock().unwrap();
        if let Some((base, desired)) = &mut selection.profiles {
            desired.clone_from(base);
        }
        devices.clone()
    };
    let pending: Vec<_> = devices.iter()
        .filter(|device| !device.status.read().unwrap().audio_write_locked)
        .map(|device| {
            let (done, result) = mpsc::channel();
            device.send(Cmd::Restore(done));
            result
        }).collect();
    for result in pending {
        let _ = result.recv_timeout(until.saturating_duration_since(Instant::now()));
    }
    devices
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
fn configure(d: &Device, p: &Profile) {
    let c = p.devices.get(&d.id).cloned().unwrap_or_default();
    d.send(Cmd::Configure(Box::new(c), p.macros.clone()));
}

fn add(shared: &Shared, model: &'static Model, path: String, link: Result<Box<dyn Transport>, String>) {
    let mut devices = shared.devices.lock().unwrap();
    let id = (1..)
        .map(|n| if n == 1 { model.slug.to_string() } else { format!("{}#{n}", model.slug) })
        .find(|id| !devices.iter().any(|d| d.id == *id))
        .expect("unbounded range");
    let device = Device::spawn(id, model, path, link);
    shared.selection.lock().unwrap().send(&device);
    devices.push(device);
    devices.sort_by_key(|d| catalog::MODELS.iter().position(|m| m.slug == d.model.slug));
}

mod logitech;
mod scan;
mod scoped;
mod worker;
#[cfg(test)]
mod tests;

pub use logitech::LivePointerStatus;
use scan::{scan_demo, scan_usb, Speaks};
use worker::Worker;

mod status;
pub use status::{BatteryDetails, Link, Status};

#[cfg(windows)]
mod session;
