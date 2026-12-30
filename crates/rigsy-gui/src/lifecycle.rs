use std::{ffi::OsString, path::PathBuf};

const USAGE: &str = "Usage: rigsy-gui [--demo] [--config DIR] [--tray]

  --demo        Show simulated devices instead of real ones
  --config DIR  Keep profiles and settings in DIR
  --tray        Start in the Windows notification area";

pub struct Launch {
    pub demo: bool,
    pub config: Option<PathBuf>,
    #[cfg(any(windows, test))]
    tray: bool,
}

impl Launch {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> anyhow::Result<Option<Self>> {
        let mut launch = Self {
            demo: false,
            config: None,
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

    pub fn claim_instance<E>(
        mut wait_for_mutex: impl FnMut(u32) -> Result<bool, E>,
        signal_open: impl FnOnce(),
    ) -> Result<bool, E> {
        if wait_for_mutex(0)? {
            return Ok(true);
        }
        signal_open();
        // Take over if the first copy was already closing. A running or hung
        // first copy keeps ownership.
        wait_for_mutex(750)
    }
}
