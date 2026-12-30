use eframe::egui;
use rigsy_core::updater::{self, Http, Release, RUNNING};
use std::{
    io,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, SystemTime},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);

struct Schedule {
    observed: SystemTime,
    due: SystemTime,
}

impl Schedule {
    fn new(now: SystemTime, delay: Duration) -> Self {
        Self { observed: now, due: now + delay }
    }

    fn wait(&mut self, now: SystemTime) -> Duration {
        if now < self.observed {
            self.due = now;
        }
        self.observed = now;
        self.due.duration_since(now).unwrap_or_default().min(HOUR)
    }
}

pub enum Request {
    Enable(bool),
    Manual,
}

pub struct Checks {
    pub request: Sender<Request>,
    pub result: Receiver<(bool, io::Result<Option<Release>>)>,
}

impl Checks {
    pub fn start(
        http: impl Http + Send + 'static,
        enabled: bool,
        delay: Duration,
        ctx: egui::Context,
    ) -> Self {
        Self::start_with_clock(http, enabled, delay, ctx, SystemTime::now)
    }

    pub(super) fn start_with_clock(
        http: impl Http + Send + 'static,
        enabled: bool,
        delay: Duration,
        ctx: egui::Context,
        now: impl Fn() -> SystemTime + Send + 'static,
    ) -> Self {
        let (request, requests) = mpsc::channel();
        let (send, result) = mpsc::channel();
        let _ = thread::Builder::new().name("update-check".into()).spawn(move || {
            let mut enabled = enabled;
            let mut schedule = Schedule::new(now(), delay);
            loop {
                let mut wait = Duration::ZERO;
                let request = if enabled {
                    wait = schedule.wait(now());
                    requests.recv_timeout(wait)
                } else {
                    requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                let manual = match request {
                    Ok(Request::Enable(value)) => {
                        enabled = value;
                        continue;
                    }
                    Ok(Request::Manual) => true,
                    Err(RecvTimeoutError::Timeout) if wait.is_zero() => false,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                schedule = Schedule::new(now(), DAY);
                if send.send((manual, updater::check(&http, RUNNING))).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { request, result }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_wait_is_sliced_and_handles_sleep_and_clock_reversals() {
        let start = SystemTime::UNIX_EPOCH + DAY;
        let mut schedule = Schedule::new(start, DAY);
        assert_eq!(schedule.wait(start), HOUR);
        assert_eq!(schedule.wait(start + DAY - HOUR / 2), HOUR / 2);
        assert_eq!(schedule.wait(start + DAY + HOUR), Duration::ZERO);

        let mut schedule = Schedule::new(start, DAY);
        assert_eq!(schedule.wait(start + HOUR * 12), HOUR);
        assert_eq!(schedule.wait(start + HOUR * 11), Duration::ZERO);
        assert_eq!(schedule.wait(start + HOUR * 11), Duration::ZERO);
    }
}
