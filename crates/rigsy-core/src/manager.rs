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
        Arc, Mutex, RwLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use hidapi::{DeviceInfo, HidApi};

use crate::{
    catalog::{self, Iface, Model},
    effects::Lighting,
    profile::{DeviceConfig, HeadsetPrefs, Profile},
    protocol::{
        dart::{self, Button, Macro, STAGES},
        headset::{self, Reading, Setting},
        declares_output, lighting, Protocol, Report,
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
    /// DPI stages read back from the mouse's memory.
    pub stored_stages: Option<[(u16, Rgb); STAGES]>,
    pub active_stage: Option<u8>,
    /// Counts completed saves to on-board memory.
    pub saves: u32,
    /// The colours showing now, in layout order; empty while Rigsy is not
    /// controlling the lights.
    pub frame: Vec<Rgb>,
}

impl Status {
    fn new(link: Link) -> Self {
        Status {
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

    /// Writes pointer, button and on-board lighting settings to the mouse.
    pub fn save_onboard(&self) {
        self.send(Cmd::SaveOnboard);
    }

    fn alive(&self) -> bool {
        self.model.protocol == Protocol::DisplayOnly
            || self.worker.lock().unwrap().as_ref().is_some_and(|w| !w.is_finished())
    }

    fn stop(&self) {
        self.send(Cmd::Stop);
        if let Some(w) = self.worker.lock().unwrap().take() {
            let _ = w.join();
        }
    }

    fn spawn(id: String, model: &'static Model, path: String, link: Result<Option<Box<dyn Transport>>, String>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel();
        let simulated = path.starts_with("sim:");
        let (status, worker) = match link {
            Ok(Some(io)) => {
                let status = Arc::new(RwLock::new(Status::new(Link::Ready)));
                let w = Worker::new(model, io, status.clone());
                (status, Some(thread::spawn(move || w.run(rx))))
            }
            Ok(None) => (Arc::new(RwLock::new(Status::new(Link::Ready))), None),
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
            path,
            status,
            tx: Mutex::new(tx),
            worker: Mutex::new(worker),
        })
    }
}

// ------------------------------------------------------------------ worker

struct Worker {
    model: &'static Model,
    io: Box<dyn Transport>,
    status: Arc<RwLock<Status>>,
    config: DeviceConfig,
    macros: Vec<Macro>,
    epoch: Instant,
    last_sent: Vec<Rgb>,
    last_frame_at: Option<Instant>,
    /// The device was off and is back; it may have missed or lost settings.
    woke: bool,
}

impl Worker {
    fn new(model: &'static Model, io: Box<dyn Transport>, status: Arc<RwLock<Status>>) -> Self {
        Worker {
            model,
            io,
            status,
            config: DeviceConfig::default(),
            macros: Vec::new(),
            epoch: Instant::now(),
            last_sent: Vec::new(),
            last_frame_at: None,
            woke: false,
        }
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        if let Err(e) = self.serve(rx) {
            self.status.write().unwrap().link = Link::Failed(e.to_string());
        }
    }

    fn serve(&mut self, rx: Receiver<Cmd>) -> Result<(), TransportError> {
        let frame_time = match self.model.protocol {
            Protocol::Dart if self.model.slug.contains("wireless") => FRAME_WIRELESS,
            _ => FRAME,
        };
        if self.model.protocol == Protocol::Dart {
            self.send(vec![dart::ask_info(), dart::ask_stored_settings(), dart::ask_link()])?;
        }
        let mut next_ask = Instant::now();
        let mut next_frame = Instant::now();
        loop {
            let wait = next_frame.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(Cmd::Configure(c, m)) => {
                    // Sliders produce a burst of these; only the newest counts.
                    let (mut c, mut m, mut after) = (c, m, None);
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Cmd::Configure(c2, m2) => (c, m) = (c2, m2),
                            other => {
                                after = Some(other);
                                break;
                            }
                        }
                    }
                    self.configure(*c, m)?;
                    match after {
                        Some(Cmd::Stop) => return Ok(()),
                        Some(cmd) => self.act(cmd)?,
                        None => {}
                    }
                }
                Ok(cmd) => self.act(cmd)?,
                Err(RecvTimeoutError::Timeout) => {
                    next_frame = Instant::now() + frame_time;
                    self.light()?;
                    self.listen()?;
                    if std::mem::take(&mut self.woke) {
                        self.resend()?;
                    }
                    if Instant::now() >= next_ask {
                        next_ask = Instant::now() + ASK_EVERY;
                        let ask = if self.model.protocol == Protocol::Dart {
                            vec![dart::ask_battery(), dart::ask_link()]
                        } else {
                            headset_questions(self.model.protocol, self.status.read().unwrap().shell_colour)
                        };
                        self.send(ask)?;
                    }
                }
            }
        }
    }

    fn send(&mut self, reports: Vec<Report>) -> Result<(), TransportError> {
        for r in reports {
            self.io.send(&r)?;
            if r.settle_ms > 0 {
                thread::sleep(Duration::from_millis(r.settle_ms));
            }
        }
        Ok(())
    }

    fn act(&mut self, cmd: Cmd) -> Result<(), TransportError> {
        match cmd {
            Cmd::Headset(s) => {
                self.send(headset::set(self.model.protocol, s))?;
                // Show the change at once; the next poll corrects it if needed.
                self.note(match s {
                    Setting::MicMuted(v) => Reading::MicMuted(v),
                    Setting::Sidetone(v) => Reading::Sidetone(v),
                    Setting::SidetoneVolume(v) => Reading::SidetoneVolume(v),
                    Setting::AutoOff(v) => Reading::AutoOff(v),
                    Setting::VoicePrompts(v) => Reading::VoicePrompts(v),
                    // Never reported back, so there is nothing to show.
                    Setting::Band { .. } => return Ok(()),
                });
            }
            Cmd::SaveOnboard if self.model.has_pointer_settings() => {
                let mut out = vec![dart::onboard_lighting(&self.config.onboard.unwrap_or_default())];
                out.extend(self.pointer_reports(None));
                out.push(dart::save());
                self.send(out)?;
                // Back to live colours on the next tick.
                self.last_sent.clear();
                self.status.write().unwrap().saves += 1;
            }
            _ => {}
        }
        Ok(())
    }

    /// Reports for pointer and button settings that differ from `old`.
    fn pointer_reports(&self, old: Option<(&DeviceConfig, &[Macro])>) -> Vec<Report> {
        let mut out = Vec::new();
        if let Some(p) = &self.config.pointer {
            let was = old.and_then(|(c, _)| c.pointer.as_ref());
            if was.map(|w| w.poll_rate) != Some(p.poll_rate) {
                out.push(dart::poll_rate(p.poll_rate));
            }
            if was.map(|w| w.low_battery_warning) != Some(p.low_battery_warning) {
                out.push(dart::low_battery_warning(p.low_battery_warning));
            }
            if was.map(|w| w.stages) != Some(p.stages) {
                out.extend(dart::dpi_stages(&p.stages));
                out.push(dart::select_stage(p.active_stage));
            } else if was.map(|w| w.active_stage) != Some(p.active_stage) {
                out.push(dart::select_stage(p.active_stage));
            }
        }
        if let Some(b) = self.config.buttons.as_ref().filter(|b| b.has_left_click()) {
            let was = old.and_then(|(c, m)| c.buttons.as_ref().map(|b| (b, m)));
            for button in Button::ALL {
                let new = dart::bind(button, b.get(button), &self.macros);
                let same = was.is_some_and(|(b, m)| dart::bind(button, b.get(button), m) == new);
                if !same {
                    out.extend(new);
                }
            }
        }
        out
    }

    fn configure(&mut self, config: DeviceConfig, macros: Vec<Macro>) -> Result<(), TransportError> {
        let old = std::mem::replace(&mut self.config, config);
        let old_macros = std::mem::replace(&mut self.macros, macros);
        if self.model.has_pointer_settings() {
            let mut out = self.pointer_reports(Some((&old, &old_macros)));
            // Buttons no longer managed go back to what they do out of the box.
            if old.buttons.is_some() && self.config.buttons.is_none() {
                for b in Button::ALL {
                    out.extend(dart::bind(b, &b.default_binding(), &[]));
                }
            }
            if let Some(p) = &self.config.pointer {
                self.status.write().unwrap().active_stage = Some(p.active_stage as u8);
            }
            self.send(out)?;
        }
        if self.model.is_headset() {
            let now = self.config.headset.clone().unwrap_or_default();
            for s in headset_changes(&old.headset.unwrap_or_default(), &now) {
                self.act(Cmd::Headset(s))?;
            }
        }
        if self.config.lighting.is_none() {
            self.last_sent.clear();
            self.status.write().unwrap().frame.clear();
        }
        Ok(())
    }

    /// Sends every setting of the profile again.
    fn resend(&mut self) -> Result<(), TransportError> {
        if self.model.has_pointer_settings() {
            self.send(self.pointer_reports(None))?;
        }
        if self.model.is_headset() {
            let now = self.config.headset.clone().unwrap_or_default();
            for s in headset_changes(&HeadsetPrefs::default(), &now) {
                self.act(Cmd::Headset(s))?;
            }
        }
        Ok(())
    }

    fn light(&mut self) -> Result<(), TransportError> {
        let Some(l) = self.config.lighting.as_ref().filter(|_| self.model.has_lights()) else {
            return Ok(());
        };
        let frame = l.render(self.model.layout(), self.epoch.elapsed().as_secs_f32());
        let stale = self.model.protocol.needs_keepalive()
            && self.last_frame_at.is_none_or(|t| t.elapsed() >= KEEPALIVE);
        if frame != self.last_sent || stale {
            self.send(lighting::frame(self.model.protocol, self.model.layout(), &frame))?;
            self.last_frame_at = Some(Instant::now());
        }
        if frame != self.last_sent {
            self.status.write().unwrap().frame = frame.clone();
            self.last_sent = frame;
        }
        Ok(())
    }

    fn listen(&mut self) -> Result<(), TransportError> {
        // Bounded, so a chatty device cannot stall the lights.
        for _ in 0..32 {
            let Some(m) = self.io.poll()? else { break };
            if self.model.protocol == Protocol::Dart {
                if let Some(r) = dart::decode(&m) {
                    self.note_dart(r);
                }
            } else {
                for r in headset::decode(self.model.protocol, &m) {
                    self.note(r);
                }
            }
        }
        Ok(())
    }

    /// Link state as reported by a dongle.
    fn linked(&mut self, v: bool) {
        let mut s = self.status.write().unwrap();
        self.woke |= v && s.link == Link::Asleep;
        s.link = if v { Link::Ready } else { Link::Asleep };
    }

    fn note(&mut self, r: Reading) {
        if let Reading::Linked(v) = r {
            return self.linked(v);
        }
        let mut s = self.status.write().unwrap();
        match r {
            Reading::Linked(_) => {}
            Reading::Battery(v) => s.battery = Some(v),
            Reading::Colour(v) => s.shell_colour = Some(v.into()),
            Reading::Charging(v) => s.charging = Some(v),
            Reading::MicMuted(v) => s.mic_muted = Some(v),
            Reading::MicAttached(v) => s.mic_attached = Some(v),
            Reading::Sidetone(v) => s.sidetone = Some(v),
            Reading::SidetoneVolume(v) => s.sidetone_volume = Some(v),
            Reading::AutoOff(v) => s.auto_off = Some(v),
            Reading::VoicePrompts(v) => s.voice_prompts = Some(v),
            Reading::Surround(v) => s.surround = Some(v),
        }
    }

    fn note_dart(&mut self, r: dart::Reply) {
        if let dart::Reply::Linked(v) = r {
            return self.linked(v);
        }
        let mut s = self.status.write().unwrap();
        match r {
            dart::Reply::Firmware(v) => s.firmware = Some(v),
            dart::Reply::Battery { percent, charging } => {
                s.battery = Some(percent);
                s.charging = Some(charging);
            }
            dart::Reply::Linked(_) => {}
            dart::Reply::Stages(v) => s.stored_stages = Some(v),
            dart::Reply::ActiveStage(v) => s.active_stage = Some(v),
        }
    }
}

/// The shell colour never changes, so it is asked for only until answered.
fn headset_questions(p: Protocol, colour: Option<ShellColour>) -> Vec<Report> {
    let mut ask = headset::ask_all(p);
    if colour.is_none() {
        ask.extend(headset::ask_colour(p));
    }
    ask
}

fn headset_changes(old: &HeadsetPrefs, new: &HeadsetPrefs) -> Vec<Setting> {
    let mut out = Vec::new();
    if new.sidetone != old.sidetone {
        out.extend(new.sidetone.map(Setting::Sidetone));
    }
    if new.sidetone_volume != old.sidetone_volume {
        out.extend(new.sidetone_volume.map(Setting::SidetoneVolume));
    }
    if new.auto_off != old.auto_off {
        out.extend(new.auto_off.map(Setting::AutoOff));
    }
    if new.voice_prompts != old.voice_prompts {
        out.extend(new.voice_prompts.map(Setting::VoicePrompts));
    }
    if let Some(c) = &new.equalizer {
        out.extend(headset::curve_changes(old.equalizer.as_ref(), c));
    }
    out
}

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
                match source {
                    Source::Demo => scan_demo(&s),
                    Source::Usb => {
                        if let Err(e) = scan_usb(&s, &mut api, &mut known) {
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
            s.link != Link::Ready || !wireless || s.battery.is_some() || d.model.protocol == Protocol::DisplayOnly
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

fn add(shared: &Shared, model: &'static Model, path: String, link: Result<Option<Box<dyn Transport>>, String>) {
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

fn scan_demo(shared: &Shared) {
    if shared.devices.lock().unwrap().is_empty() {
        for slug in DEMO_MODELS {
            let model = catalog::by_slug(slug).expect("demo model is in the catalogue");
            add(shared, model, format!("sim:{slug}"), Ok(Some(Box::new(Sim::new(model.protocol)))));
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

fn scan_usb(shared: &Shared, api: &mut Option<HidApi>, known: &mut Speaks) -> Result<(), hidapi::HidError> {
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
        let model = catalog::by_usb(vid, pid)
            .or_else(|| catalog::by_display_name(vid, d.product_string()?));
        if let Some(m) = model {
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
    let present: Vec<(&'static Model, CString)> = by_model
        .values()
        .flat_map(|(m, found)| pick(m, found, |d| speaks(api, known, m, d)).into_iter().map(|d| (*m, d.path().to_owned())))
        .collect();

    // Drop what was unplugged or stopped answering; blocked devices are tried
    // again each scan, so fixing permissions needs no restart.
    let gone: Vec<Arc<Device>> = {
        let mut devices = shared.devices.lock().unwrap();
        let keep = |d: &Arc<Device>| {
            d.alive()
                && !matches!(d.status().link, Link::Blocked(_))
                && present.iter().any(|(_, p)| p.to_string_lossy() == d.path)
        };
        let (kept, gone) = devices.drain(..).partition(keep);
        *devices = kept;
        gone
    };
    for d in gone {
        d.stop();
    }

    for (model, path) in present {
        let name = path.to_string_lossy().into_owned();
        if shared.devices.lock().unwrap().iter().any(|d| d.path == name) {
            continue;
        }
        let link = if model.protocol == Protocol::DisplayOnly {
            Ok(None)
        } else {
            api.open_path(&path)
                .map(|dev| Some(Box::new(Hid::new(dev)) as Box<dyn Transport>))
                .map_err(|e| e.to_string())
        };
        add(shared, model, name, link);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        effects::Effect,
        profile::Pointer,
        protocol::dart::{Binding, Buttons},
    };

    fn wait(what: &str, mut ok: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !ok() {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn rig(slug: &str) -> (Arc<Device>, Arc<Mutex<Vec<Report>>>) {
        let model = catalog::by_slug(slug).unwrap();
        let sim = Sim::new(model.protocol);
        let log = sim.log();
        (Device::spawn(slug.into(), model, format!("sim:{slug}"), Ok(Some(Box::new(sim)))), log)
    }

    /// First byte of each settings message sent, ignoring queries and colours.
    fn settings(log: &Mutex<Vec<Report>>) -> Vec<u8> {
        let l = log.lock().unwrap();
        l.iter().map(|r| r.bytes[1]).filter(|b| *b >= 0xd0 && *b != 0xd2).collect()
    }

    #[test]
    fn nothing_is_changed_until_asked() {
        let (d, log) = rig("pulsefire-dart-wireless");
        configure(&d, &Profile::new("Empty"));
        wait("battery", || d.status().battery == Some(58));
        assert!(settings(&log).is_empty());
        assert!(d.status().frame.is_empty());
        assert_eq!(d.status().stored_stages.unwrap()[2].0, 1600);
        assert_eq!(d.status().firmware.as_deref(), Some("4.1.0.4"));
        d.stop();
    }

    #[test]
    fn only_differences_are_sent() {
        let (d, log) = rig("pulsefire-dart");
        let mut p = Profile::new("P");
        let mut c = DeviceConfig { pointer: Some(Pointer::default()), ..Default::default() };
        p.devices.insert(d.id.clone(), c.clone());
        configure(&d, &p);
        wait("pointer", || settings(&log).len() == 1 + 1 + 11 + 1);
        log.lock().unwrap().clear();

        c.pointer.as_mut().unwrap().active_stage = 2;
        p.devices.insert(d.id.clone(), c.clone());
        configure(&d, &p);
        wait("stage", || settings(&log) == [0xd3]);
        log.lock().unwrap().clear();

        c.buttons = Some(Buttons { back: Binding::Key(4), ..Default::default() });
        p.devices.insert(d.id.clone(), c.clone());
        configure(&d, &p);
        wait("buttons", || settings(&log) == [0xd4; 6]);
        log.lock().unwrap().clear();

        c.buttons.as_mut().unwrap().back = Binding::Disabled;
        p.devices.insert(d.id.clone(), c);
        configure(&d, &p);
        wait("one button", || settings(&log) == [0xd4]);
        log.lock().unwrap().clear();

        d.save_onboard();
        wait("save", || d.status().saves == 1);
        assert_eq!(settings(&log).iter().filter(|b| **b == 0xde).count(), 1);
        assert_eq!(settings(&log).last(), Some(&0xde));
        d.stop();
    }

    #[test]
    fn lights_stream_and_stop() {
        let (d, log) = rig("alloy-origins-60");
        let mut p = Profile::new("P");
        let c = DeviceConfig {
            lighting: Some(Lighting::single(Effect::Solid { color: Rgb(9, 8, 7) })),
            ..Default::default()
        };
        p.devices.insert(d.id.clone(), c);
        configure(&d, &p);
        wait("keepalive frames", || log.lock().unwrap().len() >= 18);
        assert_eq!(d.status().frame, vec![Rgb(9, 8, 7); 63]);
        configure(&d, &Profile::new("Hands off"));
        wait("release", || d.status().frame.is_empty());
        d.stop();
    }

    #[test]
    fn headset_settings_round_trip() {
        let (d, _) = rig("cloud-alpha-wireless");
        wait("first reading", || d.status().voice_prompts == Some(true));
        assert_eq!(d.status().battery, Some(76));
        d.set_headset(Setting::MicMuted(true));
        wait("mute", || d.status().mic_muted == Some(true));
        let mut p = Profile::new("P");
        let prefs = HeadsetPrefs { auto_off: Some(30), ..Default::default() };
        p.devices.insert(d.id.clone(), DeviceConfig { headset: Some(prefs), ..Default::default() });
        configure(&d, &p);
        wait("auto off", || d.status().auto_off == Some(30));
        d.stop();
    }

    #[test]
    fn shell_colour_is_asked_for_until_answered() {
        let (d, _) = rig("cloud-iii-s-wireless");
        wait("colour", || d.status().shell_colour == Some(ShellColour::BlackRed));
        d.stop();
        let asks = |colour| headset_questions(Protocol::CloudIIIS, colour).iter().any(|r| r.bytes[5] == 0x4d);
        assert!(asks(None));
        assert!(!asks(Some(ShellColour::BlackRed)));
        assert!(!asks(Some(ShellColour::Unknown)));
    }

    #[test]
    fn equaliser_is_sent_by_band_and_again_after_waking() {
        let model = catalog::by_slug("cloud-iii-s-wireless").unwrap();
        let sim = Sim::new(model.protocol);
        let (log, off) = (sim.log(), sim.off_switch());
        let d = Device::spawn("h".into(), model, "sim:h".into(), Ok(Some(Box::new(sim))));
        let bands = || -> Vec<u8> {
            log.lock().unwrap().iter().filter(|r| r.bytes[5] == 0x5f).map(|r| r.bytes[6]).collect()
        };
        wait("first reading", || d.status().battery == Some(85));
        let mut p = Profile::new("P");
        let mut curve = headset::CURVES[1].1;
        let mut set = |curve| {
            let prefs = HeadsetPrefs { equalizer: Some(curve), ..Default::default() };
            p.devices.insert(d.id.clone(), DeviceConfig { headset: Some(prefs), ..Default::default() });
            configure(&d, &p);
        };
        set(curve);
        wait("whole curve", || bands() == (0..10).collect::<Vec<u8>>());
        curve[4] = 3.0;
        set(curve);
        wait("one band", || bands().len() == 11 && bands()[10] == 4);

        off.store(true, Ordering::Relaxed);
        wait("asleep", || d.status().link == Link::Asleep);
        log.lock().unwrap().clear();
        off.store(false, Ordering::Relaxed);
        wait("curve again", || bands() == (0..10).collect::<Vec<u8>>());
        d.stop();
    }

    #[test]
    fn demo_lists_every_simulated_model() {
        let m = Manager::start(Source::Demo);
        m.settle();
        assert_eq!(m.devices().len(), DEMO_MODELS.len());
        assert!(m.devices().iter().all(|d| d.simulated && d.status().link == Link::Ready));
    }
}
