//! One HID++ owner per USB endpoint. Each slot has its own cache and profile.
use super::*;
use crate::protocol::hidpp::{
    Battery, Cache, DpiList, Error, Options, ReportSize, Session, Target,
};

mod reading;
mod slot;
mod slot_scope;
mod usb;
use reading::{change_dpi, change_rate, identify, read_battery, read_live};
use slot::Slot;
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
                disconnected: [false; 6],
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
                    if std::mem::take(&mut io.disconnected[index]) {
                        slot.sleep();
                    }
                    if event == Some(false) {
                        io.events[index] = None;
                    } else if (event == Some(true) && now >= slot.retry_at)
                        || slot.retry_discovery(now)
                        || (sweep && !slot.ready())
                    {
                        io.events[index] = None;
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
    disconnected: [bool; 6],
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
        if let [_, slot @ 1..=6, ..] = report.bytes.as_slice() {
            if self.disconnected[usize::from(*slot - 1)] {
                return Err(TransportError("receiver slot disconnected".into()));
            }
        }
        self.io.send(report)
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        let bytes = self.io.poll()?;
        // Receiver device-connection notification (HID++ 1.0 sub-ID 41).
        // Bit 6 of the flags means the wireless link is down.
        if let (true, Some([0x10, slot @ 1..=6, 0x41, _, flags, ..])) =
            (self.receiver, bytes.as_deref())
        {
            let index = usize::from(*slot - 1);
            let connected = flags & 0x40 == 0;
            self.events[index] = Some(connected);
            self.disconnected[index] |= !connected;
        }
        Ok(bytes)
    }
}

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
