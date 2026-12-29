//! One debounced equaliser write at a time on the headset's USB worker.

use std::{
    cell::Cell,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock,
    },
    time::{Duration, Instant},
};

mod ownership;
#[cfg(windows)]
pub(crate) use ownership::WindowsHubLock;
pub(crate) use ownership::{HubLock, IdleHubLock};

#[cfg(test)]
mod tests;

pub const FREQUENCIES: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const DEBOUNCE: Duration = Duration::from_secs(1);
const HUB_WAIT: Duration = Duration::from_secs(30);
pub(crate) const HUB_POLL: Duration = Duration::from_millis(250);
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(2);
pub const WAKE_MESSAGE: &str = "Turn on the headset to apply this.";

pub(crate) fn validate(gains: [f32; 10]) -> Result<(), String> {
    gains
        .iter()
        .all(|gain| (-8.0..=8.0).contains(gain))
        .then_some(())
        .ok_or_else(|| "Headset EQ gains must be between -8 and 8 dB.".into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Unset,
    Applying,
    WaitingForHeadset,
    Saved,
    Failed(String),
}

pub(crate) struct Control {
    #[cfg(windows)]
    pub(crate) usb: (u16, u16),
    pending: Arc<Mutex<Pending>>,
    shutdown: Arc<OnceLock<Instant>>,
    stopped: OnceLock<Instant>,
    disabled: OnceLock<String>,
    link_confirmed: AtomicBool,
    scan_gate: Arc<Mutex<()>>,
}

impl Control {
    pub(crate) fn new(
        _usb: (u16, u16),
        shutdown: Arc<OnceLock<Instant>>,
        scan_gate: Arc<Mutex<()>>,
        pending: Arc<Mutex<Pending>>,
    ) -> Self {
        Self {
            #[cfg(windows)]
            usb: _usb,
            pending,
            shutdown,
            stopped: OnceLock::new(),
            disabled: OnceLock::new(),
            link_confirmed: AtomicBool::new(false),
            scan_gate,
        }
    }

    pub(crate) fn set(&self, value: Option<[f32; 10]>) {
        self.pending.lock().unwrap().set(value, Instant::now());
    }

    pub(crate) fn retry(&self) {
        self.pending.lock().unwrap().retry(Instant::now());
    }

    pub(crate) fn snapshot(&self) -> (Status, Option<[f32; 10]>) {
        let state = self.pending.lock().unwrap();
        if let Some(why) = self.disabled.get() {
            return (Status::Failed(why.clone()), state.last_saved);
        }
        (state.status(self.link_confirmed()), state.last_saved)
    }

    pub(crate) fn set_link_confirmed(&self, confirmed: bool) {
        self.link_confirmed.store(confirmed, Ordering::Relaxed);
    }

    pub(crate) fn link_confirmed(&self) -> bool {
        self.link_confirmed.load(Ordering::Relaxed)
    }

    pub(crate) fn disable(&self, why: String) {
        let _ = self.disabled.set(format!("Headset equaliser disabled. {why}"));
    }

    pub(crate) fn disabled(&self) -> bool {
        self.disabled.get().is_some()
    }

    pub(crate) fn stop(&self) {
        let _ = self.stopped.set(Instant::now());
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.shutdown_deadline().is_some()
    }

    pub(crate) fn shutdown_deadline(&self) -> Option<Instant> {
        self.stopped
            .get()
            .into_iter()
            .chain(self.shutdown.get())
            .min()
            .map(|start| *start + SHUTDOWN_BUDGET)
    }

    pub(crate) fn try_scan_gate(&self) -> Option<MutexGuard<'_, ()>> {
        self.scan_gate.try_lock().ok()
    }

    pub(crate) fn due(&self, now: Instant) -> bool {
        !self.cancelled() && self.pending.lock().unwrap().due(now)
    }

    pub(crate) fn hub_acquired(&self) {
        self.pending.lock().unwrap().hub_wait = None;
    }

    pub(crate) fn wait_for_hub(&self, now: Instant) {
        self.pending.lock().unwrap().wait_for_hub(now);
    }

    pub(crate) fn run_due(
        &self,
        now: Instant,
        job: impl FnOnce([f32; 10], &Job<'_>) -> Result<(), String>,
    ) -> bool {
        if self.cancelled() {
            return false;
        };
        let Some(work) = self.pending.lock().unwrap().begin(now) else {
            return false;
        };
        let cancelled = || self.cancelled();
        let superseded = || self.pending.lock().unwrap().revision != work.revision;
        let context = Job::new(&cancelled, &superseded);
        let result = catch_unwind(AssertUnwindSafe(|| {
            validate(work.gains)?;
            if self.cancelled() {
                return Err("The headset equaliser job was cancelled.".into());
            }
            job(work.gains, &context)
        }))
        .unwrap_or_else(|_| Err("The headset equaliser job stopped unexpectedly.".into()));
        let started = context.started.get();
        self.pending.lock().unwrap().complete(work, result, started);
        true
    }
}

pub(crate) struct Job<'a> {
    pub(crate) cancelled: &'a dyn Fn() -> bool,
    pub(crate) superseded: &'a dyn Fn() -> bool,
    started: Cell<bool>,
}

impl<'a> Job<'a> {
    pub(crate) fn new(cancelled: &'a dyn Fn() -> bool, superseded: &'a dyn Fn() -> bool) -> Self {
        Self {
            cancelled,
            superseded,
            started: Cell::new(false),
        }
    }

    pub(crate) fn write_started(&self) {
        self.started.set(true);
    }
}

#[derive(Default)]
pub(crate) struct Pending {
    desired: Option<[f32; 10]>,
    last_saved: Option<[f32; 10]>,
    since: Option<Instant>,
    hub_wait: Option<Instant>,
    error: Option<String>,
    running: bool,
    revision: u64,
}

struct Work {
    gains: [f32; 10],
    revision: u64,
}

impl Pending {
    fn awaiting_write(&self) -> bool {
        self.desired != self.last_saved && self.since.is_some()
    }

    fn set(&mut self, desired: Option<[f32; 10]>, now: Instant) {
        if desired != self.desired {
            self.desired = desired;
            self.since = desired.map(|_| now);
            self.error = None;
            self.hub_wait = None;
            self.revision += 1;
        }
    }

    fn retry(&mut self, now: Instant) {
        if self.error.take().is_some() {
            self.since = Some(now);
        }
    }

    fn due(&self, now: Instant) -> bool {
        self.awaiting_write()
            && self
                .since
                .is_some_and(|t| now.saturating_duration_since(t) >= DEBOUNCE)
    }

    fn begin(&mut self, now: Instant) -> Option<Work> {
        if !self.due(now) {
            return None;
        }
        let gains = self.desired?;
        self.since = None;
        self.hub_wait = None;
        self.running = true;
        Some(Work {
            gains,
            revision: self.revision,
        })
    }

    fn wait_for_hub(&mut self, now: Instant) {
        if self.due(now) && now.duration_since(*self.hub_wait.get_or_insert(now)) >= HUB_WAIT {
            self.since = None;
            self.hub_wait = None;
            self.error = Some(
                "Timed out waiting for another Halyard to finish with the headset hub.".into(),
            );
        }
    }

    fn complete(&mut self, work: Work, result: Result<(), String>, started: bool) {
        self.running = false;
        if started && result.is_err() {
            self.last_saved = None;
        }
        match result {
            Ok(()) => self.last_saved = Some(work.gains),
            Err(why) if work.revision == self.revision => self.error = Some(why),
            Err(_) => {}
        }
    }

    fn status(&self, ready: bool) -> Status {
        if self.desired.is_none() {
            Status::Unset
        } else if self.running {
            Status::Applying
        } else if self.desired == self.last_saved {
            Status::Saved
        } else if let Some(why) = &self.error {
            Status::Failed(why.clone())
        } else if !ready {
            Status::WaitingForHeadset
        } else {
            Status::Applying
        }
    }
}
