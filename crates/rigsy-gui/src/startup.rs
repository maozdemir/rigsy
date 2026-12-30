use rigsy_core::profile::Settings;
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

pub trait StartupRegistry {
    fn install_dir(&mut self) -> io::Result<Option<PathBuf>>;
    fn same_dir(&self, left: &Path, right: &Path) -> bool {
        left == right
    }
    fn installer_choice(&mut self) -> io::Result<Option<(String, bool)>>;
    fn windows_disabled(&mut self) -> io::Result<bool>;
    fn set_run(&mut self, exe: &Path, enabled: bool, explicit: bool) -> io::Result<()>;
}

#[derive(Default)]
pub struct Startup {
    exe: Option<PathBuf>,
    wanted: bool,
    disabled: bool,
    pub notice: bool,
}

impl Startup {
    pub fn load(
        registry: &mut impl StartupRegistry,
        exe: Option<&Path>,
        settings: &mut Settings,
    ) -> io::Result<Self> {
        let Some(exe) = exe else {
            return Ok(Self::default());
        };
        let Some(dir) = registry.install_dir()? else {
            return Ok(Self::default());
        };
        if !exe
            .parent()
            .is_some_and(|parent| registry.same_dir(parent, &dir))
        {
            return Ok(Self::default());
        }
        let fresh = registry
            .installer_choice()?
            .filter(|(stamp, _)| settings.installer_choice_seen.as_ref() != Some(stamp));
        // Only a first install asks, so a new answer is always the latest one.
        let wanted = fresh
            .as_ref()
            .map(|(_, choice)| *choice)
            .or(settings.launch_at_startup)
            .unwrap_or(true);
        let disabled = registry.windows_disabled()?;
        let notice = !disabled && fresh.is_none() && settings.launch_at_startup.is_none();
        if !disabled {
            registry.set_run(exe, wanted, false)?;
        }
        if let Some((stamp, _)) = fresh {
            settings.installer_choice_seen = Some(stamp);
        }
        settings.launch_at_startup = Some(wanted);
        Ok(Self {
            exe: Some(exe.to_owned()),
            wanted,
            disabled,
            notice,
        })
    }

    pub fn available(&self) -> bool {
        self.exe.is_some()
    }

    pub fn enabled(&self) -> bool {
        self.wanted && !self.disabled
    }

    pub fn disabled_by_windows(&self) -> bool {
        self.disabled
    }

    #[cfg(windows)]
    pub fn refresh(&mut self, registry: &mut impl StartupRegistry) {
        if self.available() {
            if let Ok(disabled) = registry.windows_disabled() {
                self.disabled = disabled;
                self.notice &= !disabled;
            }
        }
    }

    pub fn set(
        &mut self,
        registry: &mut impl StartupRegistry,
        settings: &mut Settings,
        enabled: bool,
    ) -> io::Result<()> {
        if let Some(exe) = &self.exe {
            registry.set_run(exe, enabled, true)?;
            settings.launch_at_startup = Some(enabled);
            self.wanted = enabled;
            self.disabled = false;
            self.notice = false;
        }
        Ok(())
    }
}

pub fn run_command(exe: &Path) -> OsString {
    let mut command = OsString::from("\"");
    command.push(exe.as_os_str());
    command.push("\" --tray");
    command
}
