mod checks;

use crate::ui::parts::*;
use checks::{Checks, Request};
use eframe::egui::{self, Ui};
#[cfg(windows)]
use rigsy_core::updater;
use rigsy_core::updater::{Asset, GitHub, Release, Verified, RUNNING};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, TryRecvError},
        Arc,
    },
    time::Duration,
};
#[cfg(windows)]
use std::{sync::mpsc, thread};

struct Transfer {
    cancelled: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
    size: u64,
    result: Receiver<io::Result<Verified>>,
}

impl Drop for Transfer {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub struct Updates {
    checks: Checks,
    checking: bool,
    last_check: Option<&'static str>,
    release: Option<Release>,
    hidden: bool,
    transfer: Option<Transfer>,
    transfer_note: Option<String>,
    retry: bool,
}

impl Updates {
    pub fn new(demo: bool, enabled: bool, ctx: &egui::Context) -> Option<Self> {
        if demo {
            return None;
        }
        #[cfg(windows)]
        let _ = thread::Builder::new().name("update-cleanup".into()).spawn(|| {
            if let Some(dir) = updater::updates_dir() {
                updater::cleanup_after_start(&dir);
            }
        });
        Some(Self::with_checks(Checks::start(GitHub, enabled, Duration::from_secs(4), ctx.clone())))
    }

    fn with_checks(checks: Checks) -> Self {
        Self {
            checks,
            checking: false,
            last_check: None,
            release: None,
            hidden: false,
            transfer: None,
            transfer_note: None,
            retry: false,
        }
    }

    pub fn poll(&mut self) -> Option<Verified> {
        loop {
            match self.checks.result.try_recv() {
                Ok((manual, result)) => self.finish_check(manual, result),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.checking {
                        self.finish_check(true, Err(worker_stopped()));
                    }
                    break;
                }
            }
        }
        if let Some(result) = self.transfer.as_ref().and_then(|task| receive(&task.result)) {
            let task = self.transfer.take().unwrap();
            let cancelled = task.cancelled.load(Ordering::Relaxed);
            match result {
                Ok(file) if !cancelled => return Some(file),
                Err(e) if !(cancelled && e.kind() == io::ErrorKind::Interrupted) => {
                    self.transfer_note = Some(if e.kind() == io::ErrorKind::InvalidData {
                        e.to_string()
                    } else {
                        "Could not download the update.".into()
                    });
                    self.retry = true;
                }
                _ => self.transfer_note = Some("Download cancelled.".into()),
            }
        }
        None
    }

    #[cfg(windows)]
    pub fn available_release(&self) -> Option<&Release> {
        self.release.as_ref()
    }

    fn start_check(&mut self) {
        self.checking = true;
        if self.checks.request.send(Request::Manual).is_err() {
            self.finish_check(true, Err(worker_stopped()));
        }
    }

    fn finish_check(&mut self, manual: bool, result: io::Result<Option<Release>>) {
        if manual {
            self.checking = false;
        }
        let status = match result {
            Ok(release) => {
                let version_changed =
                    self.release.as_ref().map(|r| &r.version) != release.as_ref().map(|r| &r.version);
                let asset_changed = self.release.as_ref().and_then(|r| r.asset.as_ref())
                    != release.as_ref().and_then(|r| r.asset.as_ref());
                if version_changed || (manual && release.is_some()) {
                    self.hidden = false;
                }
                if version_changed || asset_changed {
                    if let Some(task) = &self.transfer {
                        task.cancelled.store(true, Ordering::Relaxed);
                    }
                    self.transfer_note = None;
                    self.retry = false;
                }
                self.release = release;
                match &self.release {
                    Some(release) if cfg!(windows) && release.asset.is_none() => {
                        "An update is available, but can't be installed from here."
                    }
                    Some(_) => "An update is available.",
                    None => "Rigsy is up to date.",
                }
            }
            Err(_) if manual => "Could not check for updates.",
            Err(_) => return,
        };
        self.last_check = Some(status);
    }

    fn check_status(&self) -> Option<&'static str> {
        if self.checking {
            Some("Checking…")
        } else {
            self.last_check
        }
    }

    pub fn settings(&mut self, ui: &mut Ui, enabled: &mut bool, edits: &mut RowEdit) {
        let next = edits.setting(ui, Row {
            description: Some("Checks GitHub for a new version once a day."),
            ..Row::new("Check for updates")
        }, *enabled, |ui, value| switch_value(ui, "Check for updates", value), on_off);
        if next != *enabled {
            *enabled = next;
            let _ = self.checks.request.send(Request::Enable(next));
        }
        let title = format!("Running Rigsy {RUNNING}");
        let reason = if self.checking {
            Some("Checking for updates")
        } else {
            self.transfer.as_ref().map(|_| "An update is downloading")
        };
        let check = setting_row(ui, Row {
            description: self.check_status(),
            disabled_reason: reason,
            ..Row::new(&title)
        }, |ui| button(ui, "Check now").clicked());
        if check {
            self.start_check();
        }
        if let Some(release) = &self.release {
            ui.hyperlink_to("What's new", release.page());
        }
        if let Some(note) = self.transfer_note.as_ref().filter(|_| self.hidden) {
            info_note(ui, Severity::Info, note);
        }
    }

    pub fn banner(&mut self, ui: &mut Ui) {
        if let Some(task) = &self.transfer {
            transfer_banner(ui, task);
            return;
        }
        let Some(release) = self.release.as_ref().filter(|_| !self.hidden) else {
            if let Some(note) = self.transfer_note.as_ref().filter(|_| self.release.is_none()) {
                info_note(ui, Severity::Info, note);
            }
            return;
        };
        let title = format!("Rigsy {} is available", release.version);
        let asset = release.asset.clone();
        let mut download = false;
        let release_page = release.page();
        full_row(ui, &title, |ui| {
            ui.strong(&title);
            if cfg!(windows) && asset.is_none() {
                ui.label("Can't be installed from here.");
            }
            ui.horizontal_wrapped(|ui| {
                if cfg!(windows) && asset.is_some() {
                    let label = if self.retry { "Retry" } else { "Update" };
                    download = ui.add_enabled_ui(!self.checking, |ui| main_button(ui, label)).inner.clicked();
                }
                ui.hyperlink_to("What's new", release_page);
                if button(ui, "Hide").clicked() {
                    self.hidden = true;
                }
            });
            if let Some(note) = &self.transfer_note {
                ui.label(note);
            }
        });
        if let Some(asset) = asset.filter(|_| download) {
            self.start_download(asset, ui.ctx());
        }
    }

    fn start_download(&mut self, asset: Asset, ctx: &egui::Context) {
        #[cfg(windows)]
        {
            let Some(dir) = updater::updates_dir() else {
                self.transfer_note = Some("Could not find the updates folder.".into());
                self.retry = true;
                return;
            };
            let (send, result) = mpsc::channel();
            let cancelled = Arc::new(AtomicBool::new(false));
            let bytes = Arc::new(AtomicU64::new(0));
            let size = asset.size();
            let stop = cancelled.clone();
            let progress = bytes.clone();
            let ctx = ctx.clone();
            let _ = thread::Builder::new().name("update-download".into()).spawn(move || {
                let file = updater::download(&GitHub, &asset, &dir, &stop, |n| {
                    progress.store(n, Ordering::Relaxed);
                });
                let _ = send.send(file);
                ctx.request_repaint();
            });
            self.transfer_note = None;
            self.retry = false;
            self.transfer = Some(Transfer { cancelled, bytes, size, result });
        }
        #[cfg(not(windows))]
        let _ = (asset, ctx);
    }

    pub fn queue_install<T>(&mut self, file: T, saved: bool, pending: &mut Option<T>, ctx: &egui::Context) {
        if saved {
            *pending = Some(file);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.transfer_note = Some("Could not save your changes. Try again after saving.".into());
            self.retry = true;
        }
    }
}

fn transfer_banner(ui: &mut Ui, task: &Transfer) {
    ui.ctx().request_repaint_after(Duration::from_millis(33));
    let cancelled = task.cancelled.load(Ordering::Relaxed);
    let fraction = task.bytes.load(Ordering::Relaxed) as f32 / task.size as f32;
    let status = if cancelled {
        "Cancelling"
    } else if fraction >= 1.0 {
        "Checking the downloaded file"
    } else {
        "Downloading update"
    };
    full_row(ui, status, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::ProgressBar::new(fraction).desired_width(230.0).text(status));
            if ui.add_enabled_ui(!cancelled, |ui| button(ui, "Cancel")).inner.clicked() {
                task.cancelled.store(true, Ordering::Relaxed);
            }
        });
    });
}

fn receive<T>(receiver: &Receiver<io::Result<T>>) -> Option<io::Result<T>> {
    match receiver.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(worker_stopped())),
    }
}

fn worker_stopped() -> io::Error {
    io::Error::other("The update worker stopped.")
}

pub fn install(verified: Verified, relaunch: bool) {
    #[cfg(windows)]
    if let Err(e) = verified.start(&updater::WindowsInstaller { relaunch }) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Rigsy could not start the installer")
            .set_description(format!("Open Rigsy to try again. {e}"))
            .show();
    }
    #[cfg(not(windows))]
    let _ = (verified, relaunch);
}

#[cfg(test)]
mod tests;
