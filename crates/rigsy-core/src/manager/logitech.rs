//! One HID++ owner per USB endpoint. Each slot has its own cache and profile.
use super::*;
use crate::protocol::hidpp::{
    Battery, Cache, DpiList, Error, Options, ReportSize, Session, Target,
};

mod reading;
mod usb;
use reading::{change_dpi, change_rate, identify, read_battery, read_live};
pub(super) use usb::scan;

const DISCOVERY: Duration = Duration::from_secs(30);
const LIVE: Duration = Duration::from_secs(15);
const BATTERY: Duration = Duration::from_secs(60);
const OTHER_APP: &str = "Another app may be controlling this mouse";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivePointerStatus {
    pub dpi: Option<u16>,
    pub choices: Option<DpiList>,
    pub interval_ms: Option<u8>,
    pub rate_mask: u8,
    pub onboard: Option<bool>,
    pub dpi_notice: Option<&'static str>,
    pub rate_notice: Option<&'static str>,
    /// Increases after each completed profile change, including a refusal.
    pub changes: u64,
}

impl LivePointerStatus {
    pub fn intervals(&self) -> impl Iterator<Item = u8> + use<> {
        let mask = self.rate_mask;
        (1..=8).filter(move |ms| mask & (1 << (ms - 1)) != 0)
    }
}

pub(super) struct Endpoint {
    stop: Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl Endpoint {
    pub(super) fn spawn(
        shared: &Arc<Shared>,
        path: String,
        io: Box<dyn Transport>,
        receiver: bool,
    ) -> Self {
        let (stop, stopped) = mpsc::channel();
        let shared = shared.clone();
        shared.pending_endpoints.fetch_add(1, Ordering::Release);
        let worker = thread::spawn(move || {
            let mut io = Input {
                io,
                events: [None; 6],
                receiver,
            };
            let targets = if receiver {
                (1..=6).map(Target::ReceiverSlot).collect()
            } else {
                vec![Target::Cable]
            };
            let mut slots: Vec<_> = targets.into_iter().map(Slot::new).collect();
            for slot in &mut slots {
                slot.discover(&shared, &path, &mut io);
            }
            shared.pending_endpoints.fetch_sub(1, Ordering::Release);
            let mut scan_at = Instant::now() + DISCOVERY;
            while stopped.recv_timeout(FRAME) == Err(RecvTimeoutError::Timeout) {
                if io.drain().is_err() {
                    break;
                }
                let now = Instant::now();
                let sweep = now >= scan_at;
                if sweep {
                    scan_at = now + DISCOVERY;
                }
                for (index, slot) in slots.iter_mut().enumerate() {
                    let event = io.events[index];
                    if event == Some(false) {
                        slot.sleep();
                    }
                    if event.is_some() && now >= slot.retry_at {
                        io.events[index] = None;
                        slot.discover(&shared, &path, &mut io);
                    } else if sweep && !slot.ready() {
                        slot.discover(&shared, &path, &mut io);
                    }
                    slot.tick(&mut io, now);
                }
            }
            for slot in slots {
                if let Some((device, _)) = slot.client {
                    remove(&shared, &device);
                }
            }
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }

    fn alive(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Input {
    io: Box<dyn Transport>,
    events: [Option<bool>; 6],
    receiver: bool,
}

impl Input {
    fn drain(&mut self) -> Result<(), TransportError> {
        for _ in 0..32 {
            if self.poll()?.is_none() {
                break;
            }
        }
        Ok(())
    }
}

impl Transport for Input {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        self.io.send(report)
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let bytes = self.io.poll()?;
        // Receiver device-connection notification (HID++ 1.0 sub-ID 41).
        // Bit 6 of the flags means the wireless link is down.
        if let (true, Some([0x10, slot @ 1..=6, 0x41, _, flags, ..])) =
            (self.receiver, bytes.as_deref())
        {
            self.events[usize::from(*slot - 1)] = Some(flags & 0x40 == 0);
        }
        Ok(bytes)
    }
}

struct Slot {
    target: Target,
    cache: Cache,
    client: Option<(Arc<Device>, Receiver<Cmd>)>,
    desired: LivePointer,
    scope: slot_scope::Scope,
    reapply: bool,
    retry_at: Instant,
    live_at: Instant,
    battery_at: Instant,
}

impl Slot {
    fn new(target: Target) -> Self {
        let now = Instant::now();
        Self {
            target,
            cache: Cache::default(),
            client: None,
            desired: LivePointer::default(),
            scope: slot_scope::Scope::default(),
            reapply: false,
            retry_at: now,
            live_at: now,
            battery_at: now,
        }
    }

    fn run<T>(&mut self, io: &mut dyn Transport, act: impl FnOnce(&mut Session<'_>) -> T) -> T {
        self.cache.run(
            io,
            self.target,
            Options {
                report_size: ReportSize::Long,
                ..Options::default()
            },
            act,
        )
    }

    fn ready(&self) -> bool {
        self.client
            .as_ref()
            .is_some_and(|(d, _)| d.status.read().unwrap().link == Link::Ready)
    }

    fn sleep(&mut self) {
        if let Some((device, _)) = &self.client {
            device.status.write().unwrap().link = Link::Asleep;
        }
        self.cache.forget_features();
    }

    fn discover(&mut self, shared: &Shared, path: &str, io: &mut dyn Transport) {
        self.retry_at = Instant::now() + Duration::from_secs(1);
        self.cache.forget_features();
        let mut version = self.run(io, |s| s.version());
        if self.target == Target::Cable && matches!(version, Err(Error::Timeout)) {
            self.target = Target::CableIndexZero;
            version = self.run(io, |s| s.version());
            if version.is_err() {
                self.target = Target::Cable;
            }
        }
        if !version.is_ok_and(|v| v.major >= 2) {
            self.sleep();
            return;
        }
        let (name, model, mut status) = match self.run(io, identify) {
            Ok(Some(found)) => found,
            Err(Error::Timeout | Error::ReceiverUnavailable | Error::Transport(_)) => {
                self.sleep();
                return;
            }
            _ => {
                if let Some((device, _)) = self.client.take() {
                    remove(shared, &device);
                }
                return;
            }
        };
        let mut devices = shared.devices.lock().unwrap();
        if let Some((device, _)) = &self.client {
            if devices.iter().any(|d| Arc::ptr_eq(d, device)) && device.name() == name {
                let was = device.status();
                status.live_pointer.changes = was.live_pointer.changes;
                self.reapply |= was.link != Link::Ready;
                *device.status.write().unwrap() = status;
                self.live_at = Instant::now() + LIVE;
                self.battery_at = Instant::now() + BATTERY;
                return;
            }
            devices.retain(|d| !Arc::ptr_eq(d, device));
        }
        self.client = publish(shared, &mut devices, path, model, name, status);
        self.desired = LivePointer::default();
        self.scope = slot_scope::Scope::default();
        self.reapply = false;
        self.live_at = Instant::now() + LIVE;
        self.battery_at = Instant::now() + BATTERY;
    }

    fn tick(&mut self, io: &mut dyn Transport, now: Instant) {
        let Some((device, rx)) = &self.client else {
            return;
        };
        let device = device.clone();
        let mut desired = self.desired;
        let mut retry = LivePointer::default();
        for cmd in rx.try_iter() {
            match cmd {
                #[cfg(test)]
                Cmd::Configure(config, _) => desired = config.live_pointer.unwrap_or_default(),
                Cmd::Scoped(plan) => self.scope.accept(plan),
                Cmd::Restore(done) => self.scope.restore(done),
                Cmd::RetryLivePointer(values) => {
                    retry.dpi = values.dpi.or(retry.dpi);
                    retry.interval_ms = values.interval_ms.or(retry.interval_ms);
                }
                _ => {}
            }
        }
        if !self.ready() {
            self.desired = desired;
            self.scope.finish();
            return;
        }
        let mut status = device.status();
        desired = self.scope.resolve(&status, self.reapply).unwrap_or(desired);
        let before = std::mem::replace(&mut self.desired, desired);
        if device.model.has_live_pointer() {
            let reapply = std::mem::take(&mut self.reapply);
            if desired.dpi.is_none() {
                status.live_pointer.dpi_notice = None;
            }
            if desired.interval_ms.is_none() {
                status.live_pointer.rate_notice = None;
            }
            let mut changed = false;
            if let Some(dpi) = desired
                .dpi
                .filter(|_| reapply || desired.dpi != before.dpi || retry.dpi == desired.dpi)
            {
                self.run(io, |s| change_dpi(s, dpi, &mut status));
                changed = true;
            }
            if let Some(ms) = desired.interval_ms.filter(|_| {
                status.link == Link::Ready
                    && (reapply
                        || desired.interval_ms != before.interval_ms
                        || retry.interval_ms == desired.interval_ms)
            }) {
                self.run(io, |s| change_rate(s, ms, &mut status));
                changed = true;
            }
            status.live_pointer.changes += u64::from(changed);
            if !changed && now >= self.live_at {
                self.live_at = now + LIVE;
                let _ = self.run(io, |s| read_live(s, &mut status));
            }
        }
        if status.link == Link::Ready && now >= self.battery_at {
            self.battery_at = now + BATTERY;
            let _ = self.run(io, |s| read_battery(s, &mut status));
        }
        self.scope.confirm(desired, &status);
        self.scope.finish();
        *device.status.write().unwrap() = status;
    }
}

mod slot_scope;

fn publish(
    shared: &Shared,
    devices: &mut Vec<Arc<Device>>,
    path: &str,
    model: &'static Model,
    name: String,
    status: Status,
) -> Option<(Arc<Device>, Receiver<Cmd>)> {
    let id = if model.has_live_pointer() {
        if devices
            .iter()
            .any(|d| d.id == model.slug && d.status().link == Link::Ready)
        {
            return None;
        }
        devices.retain(|d| d.id != model.slug);
        model.slug.to_string()
    } else {
        (1..)
            .map(|i| format!("{}#{i}", model.slug))
            .find(|id| devices.iter().all(|d| d.id != *id))
            .unwrap()
    };
    let (tx, rx) = mpsc::channel();
    let device = Arc::new(Device {
        id,
        model,
        name: Some(name),
        simulated: path.starts_with("sim:"),
        path: path.into(),
        status: Arc::new(RwLock::new(status)),
        tx: Mutex::new(tx),
        worker: Mutex::new(None),
    });
    shared.selection.lock().unwrap().send(&device);
    devices.push(device.clone());
    Some((device, rx))
}

fn remove(shared: &Shared, device: &Arc<Device>) {
    shared
        .devices
        .lock()
        .unwrap()
        .retain(|d| !Arc::ptr_eq(d, device));
}

#[cfg(test)]
mod tests;
