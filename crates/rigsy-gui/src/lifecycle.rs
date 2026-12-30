use std::{ffi::OsString, path::PathBuf};

const USAGE: &str = "Usage: rigsy-gui [--demo] [--config DIR] [--tray]

  --demo        Show simulated devices instead of real ones
  --config DIR  Keep profiles and settings in DIR
  --tray        Start in the Windows notification area";

pub struct Launch {
    pub demo: bool,
    pub config: Option<PathBuf>,
    /// Demo only, for photographing pages: `settings` or `cloud-iii-s-wireless/audio`.
    pub page: Option<String>,
    #[cfg(any(windows, test))]
    tray: bool,
}

impl Launch {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> anyhow::Result<Option<Self>> {
        let mut launch = Self {
            demo: false,
            config: None,
            page: None,
            #[cfg(any(windows, test))]
            tray: false,
        };
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--demo") => launch.demo = true,
                Some("--config") => {
                    launch.config = Some(PathBuf::from(
                        args.next()
                            .ok_or_else(|| anyhow::anyhow!("--config needs a folder"))?,
                    ));
                }
                Some("--page") => {
                    launch.page = args.next().and_then(|page| page.into_string().ok());
                }
                Some("--tray") => {
                    #[cfg(any(windows, test))]
                    {
                        launch.tray = true;
                    }
                }
                Some("--help" | "-h") => {
                    println!("{USAGE}");
                    return Ok(None);
                }
                _ => anyhow::bail!("unknown option {}\n\n{USAGE}", arg.to_string_lossy()),
            }
        }
        Ok(Some(launch))
    }

    #[cfg(any(windows, test))]
    pub fn integrates(&self) -> bool {
        !self.demo && self.config.is_none()
    }

    #[cfg(any(windows, test))]
    pub fn starts_in_tray(&self) -> bool {
        self.tray && self.integrates()
    }
}

#[cfg(any(windows, test))]
pub use decisions::*;

#[cfg(any(windows, test))]
mod decisions {
    use rigsy_core::profile::OnClose;
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy)]
    pub enum CloseRequest {
        Window,
        Quit,
    }

    #[derive(Debug, PartialEq, Eq)]
    pub enum CloseAction {
        Ask,
        Hide,
        Quit,
    }

    pub fn close_action(request: CloseRequest, setting: OnClose, tray_ready: bool) -> CloseAction {
        match (request, setting, tray_ready) {
            (CloseRequest::Quit, _, _) | (_, OnClose::Quit, _) => CloseAction::Quit,
            (CloseRequest::Window, OnClose::Tray, true) => CloseAction::Hide,
            _ => CloseAction::Ask,
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    pub enum InstanceWait {
        Acquired,
        Opened,
        Pending,
    }

    pub fn claim_instance<E>(
        try_mutex: impl FnOnce() -> Result<bool, E>,
        signal_open: impl FnOnce() -> Result<(), E>,
        mut wait_for_response: impl FnMut(u32) -> Result<InstanceWait, E>,
    ) -> Result<InstanceWait, E> {
        if try_mutex()? {
            return Ok(InstanceWait::Acquired);
        }
        signal_open()?;
        match wait_for_response(750)? {
            InstanceWait::Pending => wait_for_response(5000),
            response => Ok(response),
        }
    }

    #[derive(Default)]
    pub struct TrayWatchdog {
        next_check: Option<Instant>,
        misses: u8,
    }

    impl TrayWatchdog {
        pub fn should_show(
            &mut self,
            hidden: bool,
            now: Instant,
            exists: impl FnOnce() -> bool,
        ) -> bool {
            if !hidden {
                *self = Self::default();
                return false;
            }
            let interval = Duration::from_secs(10);
            let deadline = self.next_check.get_or_insert_with(|| now + interval);
            if now < *deadline {
                return false;
            }
            *deadline = now + interval;
            self.misses = if exists() { 0 } else { self.misses + 1 };
            if self.misses == 3 {
                *self = Self::default();
                return true;
            }
            false
        }
    }
}
