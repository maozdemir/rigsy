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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Open and answering, or at least accepting writes.
    Ready,
    /// The dongle is here but the device itself is off or out of range.
    Asleep,
    /// The operating system will not let us open it.
    Blocked(String),
    Failed(String),
}

/// What is currently known about a device.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub link: Link,
    /// A wireless Universal dongle starts asleep until it reports its link.
    pub awaiting_link: bool,
    pub battery: Option<u8>,
    pub shell_colour: Option<ShellColour>,
    pub charging: Option<bool>,
    pub mic_muted: Option<bool>,
    pub mic_attached: Option<bool>,
    pub sidetone: Option<bool>,
    pub sidetone_volume: Option<u8>,
    pub auto_off: Option<u8>,
    pub voice_prompts: Option<bool>,
    pub surround: Option<bool>,
    pub firmware: Option<String>,
    pub secondary_firmware: Option<u16>,
    pub feature_bits: Option<u32>,
    pub device_profile: Option<u8>,
    pub audio: Option<AudioBlock>,
    pub polar_pattern: Option<crate::protocol::quadcast::PolarPattern>,
    pub monitor_balance: Option<u8>,
    pub balance_status: Option<u8>,
    pub audio_warning: Option<&'static str>,
    pub audio_write_locked: bool,
    pub auto_off_seconds: Option<u32>,
    pub low_battery: bool,
    pub battery_details: Option<BatteryDetails>,
    /// DPI stages read back from the mouse's memory.
    pub stored_stages: Option<[(u16, Rgb); STAGES]>,
    pub active_stage: Option<u8>,
    pub live_pointer: LivePointerStatus,
    /// Counts completed saves to on-board memory.
    pub saves: u32,
    /// The colours showing now, in layout order; empty while Rigsy is not
    /// controlling the lights.
    pub frame: Vec<Rgb>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryDetails {
    pub charging: u8,
    pub temperature: i16,
    pub voltage: u16,
    pub low_threshold: u8,
}

impl Status {
    fn new(link: Link) -> Self {
        Status {
            awaiting_link: link == Link::Asleep,
            link,
            battery: None,
            shell_colour: None,
            charging: None,
            mic_muted: None,
            mic_attached: None,
            sidetone: None,
            sidetone_volume: None,
            auto_off: None,
            voice_prompts: None,
            surround: None,
            firmware: None,
            secondary_firmware: None,
            feature_bits: None,
            device_profile: None,
            audio: None,
            polar_pattern: None,
            monitor_balance: None,
            balance_status: None,
            audio_warning: None,
            audio_write_locked: false,
            auto_off_seconds: None,
            low_battery: false,
            battery_details: None,
            stored_stages: None,
            active_stage: None,
            live_pointer: LivePointerStatus::default(),
            saves: 0,
            frame: Vec::new(),
        }
    }
}

enum Cmd {
    Configure(Box<DeviceConfig>, Vec<Macro>),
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
        self.status.read().unwrap().audio_write_locked
            || self.worker.lock().unwrap().as_ref().is_some_and(|w| !w.is_finished())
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
    profile: Mutex<Profile>,
    scanned: AtomicBool,
    pending_endpoints: AtomicUsize,
}

pub struct Manager {
    shared: Arc<Shared>,
    stop: Sender<()>,
    scanner: Option<JoinHandle<()>>,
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
        Manager { shared, stop, scanner: Some(scanner) }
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
        let devices = self.shared.devices.lock().unwrap();
        *self.shared.profile.lock().unwrap() = profile.clone();
        for d in devices.iter() {
            configure(d, profile);
        }
    }

    /// Shows a lighting setup without making it part of the profile.
    pub fn preview(&self, id: &str, lighting: Lighting) {
        let mut p = self.shared.profile.lock().unwrap().clone();
        p.devices.entry(id.into()).or_default().lighting = Some(lighting);
        self.apply(&p);
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(s) = self.scanner.take() {
            let _ = s.join();
        }
        for d in self.devices() {
            d.stop();
        }
    }
}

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
    configure(&device, &shared.profile.lock().unwrap());
    devices.push(device);
    devices.sort_by_key(|d| catalog::MODELS.iter().position(|m| m.slug == d.model.slug));
}

mod logitech;
mod scan;
mod worker;
#[cfg(test)]
mod tests;

pub use logitech::LivePointerStatus;
use scan::{scan_demo, scan_usb, Speaks};
use worker::Worker;
