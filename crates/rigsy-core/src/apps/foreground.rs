use std::time::{Duration, Instant};

use super::{AppInfo, Foreground};

#[cfg(windows)]
mod windows;

pub struct ForegroundEvent {
    pub at: Duration,
    pub foreground: Foreground,
}

/// Foreground events use elapsed time from the instant passed to `watch_foreground`.
pub trait ForegroundSource: Send {
    fn available(&self) -> bool;
    fn drain(&mut self) -> Vec<ForegroundEvent>;
    fn suggestions(&self) -> Vec<AppInfo>;
    fn recent(&self) -> Vec<AppInfo> {
        self.suggestions()
    }
    fn running(&self) -> Vec<AppInfo> {
        self.suggestions()
    }
}

pub fn suggestible(exe: &str) -> bool {
    !matches!(exe,
        "rigsy.exe" | "rigsy-gui.exe" | "explorer.exe" | "dwm.exe"
            | "applicationframehost.exe" | "shellexperiencehost.exe" | "shellhost.exe"
            | "startmenuexperiencehost.exe" | "textinputhost.exe" | "searchhost.exe"
            | "searchapp.exe" | "lockapp.exe" | "sndvol.exe" | "taskhostw.exe"
            | "runtimebroker.exe" | "systemsettings.exe" | "gamebar.exe"
            | "gamebarftserver.exe" | "gamebarpresencewriter.exe")
}

pub fn watch_foreground(start: Instant) -> Box<dyn ForegroundSource> {
    #[cfg(windows)]
    if let Ok(watch) = windows::Watch::start(start) {
        return Box::new(watch);
    }
    let _ = start;
    Box::new(Unavailable)
}

struct Unavailable;

impl ForegroundSource for Unavailable {
    fn available(&self) -> bool {
        false
    }
    fn drain(&mut self) -> Vec<ForegroundEvent> {
        Vec::new()
    }
    fn suggestions(&self) -> Vec<AppInfo> {
        Vec::new()
    }
}
