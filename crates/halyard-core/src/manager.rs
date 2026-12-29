//! Finds devices and runs one worker thread for each.
//!
//! Workers are declarative: they are handed the configuration a device should
//! have, work out what changed since last time, and send only that.

use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, OnceLock, RwLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use hidapi::{DeviceInfo, HidApi};

use crate::{
    catalog::{self, Iface, Model},
    effects::Lighting,
    headset_eq,
    profile::{DeviceConfig, HeadsetPrefs, Profile},
    protocol::{
        dart::{self, Button, Macro, STAGES},
        headset::{self, Reading, Setting},
        declares_output, lighting, Protocol, Report,
    },
    sim::{Sim, DEMO_MODELS},
    transport::{Hid, Transport, TransportError},
    Rgb,
};

#[cfg(test)]
mod equalizer_tests;
#[cfg(test)]
mod tests;
mod worker;
use worker::Worker;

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
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    pub mic_muted: Option<bool>,
    pub mic_attached: Option<bool>,
    pub sidetone: Option<bool>,
    pub sidetone_volume: Option<u8>,
    pub auto_off: Option<u8>,
    pub voice_prompts: Option<bool>,
    pub surround: Option<bool>,
    pub firmware: Option<String>,
    /// DPI stages read back from the mouse's memory.
    pub stored_stages: Option<[(u16, Rgb); STAGES]>,
    pub active_stage: Option<u8>,
    /// Counts completed saves to on-board memory.
    pub saves: u32,
    /// The colours showing now, in layout order; empty while Halyard is not
    /// controlling the lights.
    pub frame: Vec<Rgb>,
}

impl Status {
    fn new(link: Link) -> Self {
        Status {
            link,
            battery: None,
            charging: None,
            mic_muted: None,
            mic_attached: None,
            sidetone: None,
            sidetone_volume: None,
            auto_off: None,
            voice_prompts: None,
            surround: None,
            firmware: None,
            stored_stages: None,
            active_stage: None,
            saves: 0,
            frame: Vec::new(),
        }
    }
}

enum Cmd {
    Configure(Box<DeviceConfig>, Vec<Macro>),
    Headset(Setting),
    SaveOnboard,
    Stop,
}

pub struct Device {
    /// Key for this device in profiles: the model slug, with `#2` and so on
    /// when there are several of the same model.
    pub id: String,
    pub model: &'static Model,
    pub simulated: bool,
    path: String,
    status: Arc<RwLock<Status>>,
    equalizer: Option<Arc<headset_eq::Control>>,
    tx: Mutex<Sender<Cmd>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Device {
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

    /// The pending write status and the last value accepted by the hub.
    pub fn headset_equalizer(&self) -> Option<(headset_eq::Status, Option<[f32; 10]>)> {
        self.equalizer.as_deref().map(headset_eq::Control::snapshot)
    }

    pub fn set_headset_equalizer(&self, gains: Option<[f32; 10]>) {
        if let Some(eq) = &self.equalizer {
            eq.set(gains);
        }
    }

    pub fn retry_headset_equalizer(&self) {
        if let Some(eq) = &self.equalizer {
            eq.retry();
        }
    }

    /// Writes pointer, button and on-board lighting settings to the mouse.
    pub fn save_onboard(&self) {
        self.send(Cmd::SaveOnboard);
    }

    fn alive(&self) -> bool {
        self.worker.lock().unwrap().as_ref().is_some_and(|w| !w.is_finished())
    }

    fn stop(&self) {
        if let Some(eq) = &self.equalizer {
            eq.stop();
        }
        self.send(Cmd::Stop);
        if let Some(w) = self.worker.lock().unwrap().take() {
            let _ = w.join();
        }
    }

    fn spawn(
        id: String, model: &'static Model, path: String, link: Result<Box<dyn Transport>, String>,
        equalizer: Option<Arc<headset_eq::Control>>,
    ) -> Arc<Self> {
        let (tx, rx) = mpsc::channel();
        let simulated = path.starts_with("sim:");
        let (status, worker) = match link {
            Ok(io) => {
                let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
                let w = Worker::new(model, io, status.clone());
                let eq = equalizer.clone();
                (status, thread::spawn(move || w.run(rx, eq.as_deref(), simulated)))
            }
            // Stay in the list so the problem is visible, until unplugged.
            Err(why) => (
                Arc::new(RwLock::new(Status::new(Link::Blocked(why)))),
                thread::spawn(move || while !matches!(rx.recv(), Ok(Cmd::Stop) | Err(_)) {}),
            ),
        };
        Arc::new(Device {
            id,
            model,
            simulated,
            path,
            status,
            equalizer,
            tx: Mutex::new(tx),
            worker: Mutex::new(Some(worker)),
        })
    }
}

// ------------------------------------------------------------------ worker

// ----------------------------------------------------------------- manager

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
    shutdown: Arc<OnceLock<Instant>>,
    scan_gate: Arc<Mutex<()>>,
    equalizers: Mutex<HashMap<String, Arc<Mutex<headset_eq::Pending>>>>,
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
            loop {
                if s.shutdown.get().is_some() {
                    return;
                }
                let mut interval = RESCAN_EVERY;
                match source {
                    Source::Demo => scan_demo(&s),
                    Source::Usb => match scan_usb(&s, &mut api, &mut known) {
                        Ok(false) => interval = FRAME,
                        Ok(true) => {}
                        Err(e) => {
                            *s.problem.lock().unwrap() = Some(e.to_string());
                        }
                    },
                }
                if interval == RESCAN_EVERY {
                    s.scanned.store(true, Ordering::Release);
                }
                if stopped.recv_timeout(interval) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        });
        Manager { shared, stop, scanner: Some(scanner) }
    }

    /// Whether the first scan has finished.
    pub fn ready(&self) -> bool {
        self.shared.scanned.load(Ordering::Acquire)
    }

    /// Waits for the first scan, and for devices to answer their first query.
    pub fn settle(&self) {
        while !self.ready() {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(100));
        let until = Instant::now() + Duration::from_millis(1200);
        let quiet = |d: &Arc<Device>| {
            let s = d.status();
            let wireless = d.model.is_headset() || d.model.slug.contains("wireless");
            s.link != Link::Ready || !wireless || s.battery.is_some()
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

    /// Cancels hub work and wakes the scanner before waiting on other workers.
    pub fn begin_shutdown(&self) {
        let _ = self.shared.shutdown.set(Instant::now());
        let _ = self.stop.send(());
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.begin_shutdown();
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
    d.set_headset_equalizer(c.headset.as_ref().and_then(|h| h.equalizer));
    d.send(Cmd::Configure(Box::new(c), p.macros.clone()));
}

fn add(shared: &Shared, model: &'static Model, path: String, usb: (u16, u16), link: Result<Box<dyn Transport>, String>) {
    let mut devices = shared.devices.lock().unwrap();
    let id = (1..)
        .map(|n| if n == 1 { model.slug.to_string() } else { format!("{}#{n}", model.slug) })
        .find(|id| !devices.iter().any(|d| d.id == *id))
        .expect("unbounded range");
    let eq = (model.slug == crate::engine::DEVICE && (cfg!(windows) || path.starts_with("sim:")))
        .then(|| {
            let pending = shared.equalizers.lock().unwrap().entry(path.clone()).or_default().clone();
            Arc::new(headset_eq::Control::new(usb, shared.shutdown.clone(), shared.scan_gate.clone(), pending))
        });
    let device = Device::spawn(id, model, path, link, eq);
    configure(&device, &shared.profile.lock().unwrap());
    devices.push(device);
    devices.sort_by_key(|d| catalog::MODELS.iter().position(|m| m.slug == d.model.slug));
}

fn scan_demo(shared: &Shared) {
    if shared.devices.lock().unwrap().is_empty() {
        for slug in DEMO_MODELS {
            let model = catalog::by_slug(slug).expect("demo model is in the catalogue");
            add(shared, model, format!("sim:{slug}"), model.usb_ids[0], Ok(Box::new(Sim::new(model.protocol))));
        }
    }
}

fn matches(rule: &Iface, d: &DeviceInfo) -> bool {
    rule.number.is_none_or(|n| n == d.interface_number())
        && rule.usage_page.is_none_or(|u| u == d.usage_page())
}

/// Which paths take a model's commands. Windows gives each HID collection a path
/// of its own and refuses reports sent to the wrong one, so the descriptor has
/// to say. Remembered, because finding out means opening the device.
type Speaks = HashMap<CString, bool>;

fn speaks(api: &HidApi, known: &mut Speaks, model: &Model, d: &DeviceInfo) -> bool {
    let Some(id) = model.protocol.command_report() else {
        return false;
    };
    if let Some(yes) = known.get(d.path()) {
        return *yes;
    }
    let mut buf = [0u8; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
    let Ok(n) = d.open_device(api).and_then(|dev| dev.get_report_descriptor(&mut buf)) else {
        return false;
    };
    let yes = declares_output(&buf[..n], id);
    known.insert(d.path().to_owned(), yes);
    yes
}

/// Picks the paths to open for one model: every interface that satisfies the
/// first rule that matches anything.
fn pick<'a>(
    model: &Model,
    found: &[&'a DeviceInfo],
    mut speaks: impl FnMut(&DeviceInfo) -> bool,
) -> Vec<&'a DeviceInfo> {
    for rule in model.ifaces {
        let mut hits: Vec<&DeviceInfo> = found.iter().copied().filter(|d| matches(rule, d)).collect();
        if hits.is_empty() {
            continue;
        }
        if rule.number.is_none() {
            // Nothing pins the interface down: prefer the one that declares the
            // command report, then a vendor-defined one; keep one per unit.
            hits.sort_by_cached_key(|d| (!speaks(d), d.usage_page() < 0xff00, d.interface_number()));
            let mut seen = HashSet::new();
            hits.retain(|d| seen.insert((d.product_id(), d.serial_number().map(str::to_owned))));
        }
        // One path can be listed once per top-level collection.
        let mut seen = HashSet::new();
        hits.retain(|d| seen.insert(d.path().to_owned()));
        return hits;
    }
    Vec::new()
}

fn scan_usb(shared: &Shared, api: &mut Option<HidApi>, known: &mut Speaks) -> Result<bool, TransportError> {
    let Ok(scan) = shared.scan_gate.try_lock() else { return Ok(false) };
    let api = match api {
        Some(a) => {
            a.refresh_devices()?;
            a
        }
        None => api.insert(HidApi::new()?),
    };
    *shared.problem.lock().unwrap() = None;

    let mut by_model: HashMap<&'static str, (&'static Model, Vec<&DeviceInfo>)> = HashMap::new();
    let mut unknown = HashSet::new();
    for d in api.device_list() {
        let (vid, pid) = (d.vendor_id(), d.product_id());
        if let Some(m) = catalog::by_usb(vid, pid) {
            by_model.entry(m.slug).or_insert_with(|| (m, Vec::new())).1.push(d);
        } else if d.product_string().is_some_and(|n| n.to_lowercase().contains("hyperx")) {
            let name = d.product_string().unwrap_or_default().trim().to_string();
            unknown.insert(Unrecognised { vid, pid, name });
        }
    }
    let mut unknown: Vec<_> = unknown.into_iter().collect();
    unknown.sort_by(|a, b| a.name.cmp(&b.name));
    *shared.unrecognised.lock().unwrap() = unknown;

    known.retain(|path, _| api.device_list().any(|d| d.path() == path.as_c_str()));
    #[cfg(windows)]
    let hub = by_model.contains_key(crate::engine::DEVICE).then(headset_eq::WindowsHubLock::new);
    #[cfg(windows)]
    let mut hub_error = None;
    #[cfg(windows)]
    let mut headset_busy_now = || {
        let Some(hub) = &hub else { return false };
        let busy = hub.as_ref().map_err(Clone::clone).and_then(|lock| {
            headset_eq::HubLock::try_acquire(lock).map(|lease| lease.is_none())
        });
        match busy {
            Ok(busy) => busy,
            Err(why) => {
                hub_error = Some(why);
                false
            }
        }
    };
    #[cfg(windows)]
    let headset_busy = headset_busy_now();
    #[cfg(not(windows))]
    let headset_busy = false;
    let present: Vec<_> = by_model
        .values()
        .filter(|(m, _)| !headset_busy || m.slug != crate::engine::DEVICE)
        .flat_map(|(m, found)| pick(m, found, |d| speaks(api, known, m, d)).into_iter()
            .map(|d| (*m, d.path().to_owned(), (d.vendor_id(), d.product_id()))))
        .collect();

    // Drop what was unplugged or stopped answering; blocked devices are tried
    // again each scan, so fixing permissions needs no restart.
    let gone: Vec<Arc<Device>> = {
        let mut devices = shared.devices.lock().unwrap();
        let keep = |d: &Arc<Device>| {
            d.alive()
                && !matches!(d.status().link, Link::Blocked(_))
                && (present.iter().any(|(_, p, _)| p.to_string_lossy() == d.path)
                    || (headset_busy && d.model.slug == crate::engine::DEVICE
                        && by_model[d.model.slug].1.iter().any(|info| info.path().to_string_lossy() == d.path)))
        };
        let (kept, gone) = devices.drain(..).partition(keep);
        *devices = kept;
        gone
    };
    for (model, path, usb) in present {
        let name = path.to_string_lossy().into_owned();
        if shared.devices.lock().unwrap().iter().any(|d| d.path == name) {
            continue;
        }
        #[cfg(windows)]
        if model.slug == crate::engine::DEVICE && headset_busy_now() {
            continue;
        }
        let link = api.open_path(&path).map(|dev| {
            #[cfg(windows)]
            if model.slug == crate::engine::DEVICE {
                return Box::new(crate::transport::PausableHid::with_opener(Some(Hid::new(dev)), move || {
                    let api = HidApi::new()?;
                    Ok(Hid::new(api.open_path(&path)?))
                })) as Box<dyn Transport>;
            }
            Box::new(Hid::new(dev)) as Box<dyn Transport>
        }).map_err(|e| e.to_string());
        add(shared, model, name, usb, link);
    }
    #[cfg(windows)]
    if let Some(why) = hub_error {
        for d in shared.devices.lock().unwrap().iter() {
            if let Some(eq) = &d.equalizer {
                eq.disable(why.clone());
            }
        }
    }
    drop(scan);
    for d in gone {
        d.stop();
    }
    Ok(true)
}
