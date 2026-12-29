//! One debounced equaliser write at a time on the headset's USB worker.

use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

pub const FREQUENCIES: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const DEBOUNCE: Duration = Duration::from_secs(1);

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
    Saved,
    Failed(String),
}

pub(crate) struct Control {
    #[cfg(windows)]
    pub(crate) usb: (u16, u16),
    pending: Arc<Mutex<Pending>>,
    shutdown: Arc<AtomicBool>,
    stopped: AtomicBool,
    scan_gate: Arc<Mutex<()>>,
}

impl Control {
    pub(crate) fn new(
        _usb: (u16, u16),
        shutdown: Arc<AtomicBool>,
        scan_gate: Arc<Mutex<()>>,
        pending: Arc<Mutex<Pending>>,
    ) -> Self {
        Self {
            #[cfg(windows)]
            usb: _usb,
            pending,
            shutdown,
            stopped: AtomicBool::default(),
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
        (state.status(), state.last_saved)
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.stopped.load(Ordering::Acquire) || self.shutdown.load(Ordering::Acquire)
    }

    pub(crate) fn run_due(
        &self,
        now: Instant,
        job: impl FnOnce([f32; 10], &dyn Fn() -> bool, &dyn Fn() -> bool) -> Result<(), String>,
    ) -> bool {
        if self.cancelled() || !self.pending.lock().unwrap().due(now) {
            return false;
        }
        // The scanner can open HID collections to read descriptors. Keep those
        // probes, and any other hub job, outside this worker's USB pause.
        let Ok(_gate) = self.scan_gate.try_lock() else {
            return false;
        };
        let Some(work) = self.pending.lock().unwrap().begin(now) else {
            return false;
        };
        let result = catch_unwind(AssertUnwindSafe(|| {
            validate(work.gains)?;
            if self.cancelled() {
                return Err("The headset equaliser job was cancelled.".into());
            }
            let superseded = || self.pending.lock().unwrap().revision != work.revision;
            job(work.gains, &|| self.cancelled(), &superseded)
        }))
        .unwrap_or_else(|_| Err("The headset equaliser job stopped unexpectedly.".into()));
        self.pending.lock().unwrap().complete(work, result);
        true
    }
}

#[derive(Default)]
pub(crate) struct Pending {
    desired: Option<[f32; 10]>,
    last_saved: Option<[f32; 10]>,
    since: Option<Instant>,
    error: Option<String>,
    running: bool,
    revision: u64,
}

struct Work {
    gains: [f32; 10],
    revision: u64,
}

impl Pending {
    fn set(&mut self, desired: Option<[f32; 10]>, now: Instant) {
        if desired != self.desired {
            self.desired = desired;
            self.since = desired.map(|_| now);
            self.error = None;
            self.revision += 1;
        }
    }

    fn retry(&mut self, now: Instant) {
        if self.error.take().is_some() {
            self.since = Some(now);
        }
    }

    fn due(&self, now: Instant) -> bool {
        self.desired != self.last_saved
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
        self.running = true;
        Some(Work {
            gains,
            revision: self.revision,
        })
    }

    fn complete(&mut self, work: Work, result: Result<(), String>) {
        self.running = false;
        match result {
            Ok(()) => self.last_saved = Some(work.gains),
            Err(why) if work.revision == self.revision => self.error = Some(why),
            Err(_) => {}
        }
    }

    fn status(&self) -> Status {
        if self.desired.is_none() {
            Status::Unset
        } else if self.running {
            Status::Applying
        } else if self.desired == self.last_saved {
            Status::Saved
        } else if let Some(why) = &self.error {
            Status::Failed(why.clone())
        } else {
            Status::Applying
        }
    }
}
