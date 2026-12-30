use eframe::egui;
use rigsy_core::updater::{self, Http, Release, RUNNING};
use std::{
    io,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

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
        let (request, requests) = mpsc::channel();
        let (send, result) = mpsc::channel();
        let _ = thread::Builder::new().name("update-check".into()).spawn(move || {
            let mut enabled = enabled;
            let mut next = Instant::now() + delay;
            loop {
                let request = if enabled {
                    requests.recv_timeout(next.saturating_duration_since(Instant::now()))
                } else {
                    requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                let manual = match request {
                    Ok(Request::Enable(value)) => {
                        enabled = value;
                        continue;
                    }
                    Ok(Request::Manual) => true,
                    Err(RecvTimeoutError::Timeout) => false,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                next = Instant::now() + DAY;
                if send.send((manual, updater::check(&http, RUNNING))).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { request, result }
    }
}
