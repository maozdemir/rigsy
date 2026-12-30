use crate::lifecycle::{
    claim_instance, close_action, CloseAction, CloseRequest, InstanceWait, Launch, TrayWatchdog,
};
use crate::startup::{run_command, Startup, StartupRegistry};
use rigsy_core::profile::{OnClose, Settings};
use std::{
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Registry {
    choice: Option<(&'static str, bool)>,
    disabled: bool,
    reads: usize,
    writes: Vec<bool>,
}

impl StartupRegistry for Registry {
    fn install_dir(&mut self) -> io::Result<Option<PathBuf>> {
        self.reads += 1;
        Ok(Some(PathBuf::from("installed")))
    }
    fn installer_choice(&mut self) -> io::Result<Option<(String, bool)>> {
        Ok(self.choice.map(|(stamp, enabled)| (stamp.into(), enabled)))
    }
    fn windows_disabled(&mut self) -> io::Result<bool> {
        Ok(self.disabled)
    }
    fn set_run(&mut self, _: &Path, enabled: bool, explicit: bool) -> io::Result<()> {
        self.writes.push(enabled);
        if explicit {
            self.disabled = false;
        }
        Ok(())
    }
}

#[test]
fn startup_decision_table() {
    for saved in [None, Some(true), Some(false)] {
        for stamp in [None, Some("old"), Some("new")] {
            for yes in [true, false] {
                for installed in [true, false] {
                    for disabled in [true, false] {
                        let mut settings = Settings {
                            launch_at_startup: saved,
                            installer_choice_seen: Some("old".into()),
                            ..Settings::default()
                        };
                        let exe = Path::new(if installed {
                            "installed/rigsy.exe"
                        } else {
                            "copy/rigsy.exe"
                        });
                        let mut registry = Registry {
                            choice: stamp.map(|stamp| (stamp, yes)),
                            disabled,
                            reads: 0,
                            writes: Vec::new(),
                        };
                        let state = Startup::load(&mut registry, Some(exe), &mut settings).unwrap();
                        let fresh = stamp == Some("new");
                        let wanted = if fresh { yes } else { saved.unwrap_or(true) };
                        assert_eq!(state.available(), installed);
                        assert_eq!(state.enabled(), installed && wanted && !disabled);
                        assert_eq!(state.disabled_by_windows(), installed && disabled);
                        assert_eq!(
                            state.notice,
                            installed && !disabled && !fresh && saved.is_none()
                        );
                        assert_eq!(
                            settings.launch_at_startup,
                            if installed { Some(wanted) } else { saved }
                        );
                        assert_eq!(
                            settings.installer_choice_seen.as_deref(),
                            Some(if installed && fresh { "new" } else { "old" })
                        );
                        let writes = if installed && !disabled {
                            vec![wanted]
                        } else {
                            vec![]
                        };
                        assert_eq!(registry.writes, writes);
                    }
                }
            }
        }
    }
}

#[test]
fn explicit_change_can_enable_startup_in_windows() {
    let mut registry = Registry {
        choice: None,
        disabled: true,
        reads: 0,
        writes: Vec::new(),
    };
    let mut settings = Settings::default();
    let mut startup = Startup::load(
        &mut registry,
        Some(Path::new("installed/rigsy.exe")),
        &mut settings,
    )
    .unwrap();
    startup.set(&mut registry, &mut settings, true).unwrap();
    assert!(startup.enabled());
    assert!(!registry.disabled);
    assert_eq!(registry.writes, [true]);
}

#[test]
fn quotes_executable_even_with_spaces_and_unicode() {
    assert_eq!(
        run_command(Path::new(r"C:\Program Files\Rígsy\rigsy-gui.exe")),
        OsStr::new(r#""C:\Program Files\Rígsy\rigsy-gui.exe" --tray"#)
    );
}

#[test]
fn first_close_and_remembered_answers() {
    let mut choice = Settings::default().on_close;
    assert_eq!(
        close_action(CloseRequest::Window, choice, true),
        CloseAction::Ask
    );
    choice = OnClose::Tray;
    assert_eq!(
        close_action(CloseRequest::Window, choice, true),
        CloseAction::Hide
    );
    assert_eq!(
        close_action(CloseRequest::Window, choice, false),
        CloseAction::Ask
    );
    choice = OnClose::Quit;
    assert_eq!(
        close_action(CloseRequest::Window, choice, true),
        CloseAction::Quit
    );
    for choice in [OnClose::Ask, OnClose::Tray, OnClose::Quit] {
        assert_eq!(
            close_action(CloseRequest::Quit, choice, true),
            CloseAction::Quit
        );
    }
}

#[test]
fn second_copy_waits_for_open_or_takeover() {
    use std::cell::Cell;
    use InstanceWait::{Acquired, Opened, Pending};

    let signal = Cell::new(false);
    let signal_open = || {
        signal.set(true);
        Ok(())
    };
    assert_eq!(
        claim_instance(
            || Ok::<_, io::Error>(true),
            signal_open,
            |_| unreachable!(),
        )
        .unwrap(),
        Acquired
    );
    assert!(!signal.get());

    for (responses, phases, expected) in [
        ([Opened, Pending], &[750][..], Opened),
        ([Acquired, Pending], &[750][..], Acquired),
        ([Pending, Opened], &[750, 5000][..], Opened),
        ([Pending, Acquired], &[750, 5000][..], Acquired),
        ([Pending, Pending], &[750, 5000][..], Pending),
    ] {
        let mut waits = Vec::new();
        let mut responses = responses.into_iter();
        signal.set(false);
        let result = claim_instance(
            || Ok::<_, io::Error>(false),
            signal_open,
            |timeout| {
                assert!(signal.get());
                waits.push(timeout);
                Ok(responses.next().unwrap())
            },
        )
        .unwrap();
        assert_eq!(waits, phases);
        assert_eq!(result, expected);
    }
}

#[test]
fn hidden_tray_is_checked_every_ten_seconds_and_recovers_after_three_misses() {
    let mut watchdog = TrayWatchdog::default();
    let start = Instant::now();
    let mut check = |hidden, seconds, exists| {
        watchdog.should_show(hidden, start + Duration::from_secs(seconds), || {
            Option::<bool>::expect(exists, "unexpected tray probe")
        })
    };
    for (time, exists) in [
        (0, None),
        (9, None),
        (10, Some(false)),
        (20, Some(false)),
        (30, Some(true)),
        (40, Some(false)),
        (50, Some(false)),
    ] {
        assert!(!check(true, time, exists));
    }
    assert!(!check(false, 55, None));
    assert!(!check(true, 60, None));
    assert!(!check(true, 70, Some(false)));
    assert!(!check(true, 80, Some(false)));
    assert!(check(true, 90, Some(false)));
}

#[test]
fn demo_and_custom_settings_skip_integration() {
    for args in [
        &["--demo", "--tray"][..],
        &["--config", "sandbox", "--tray"][..],
    ] {
        let launch = Launch::parse(args.iter().map(OsStr::new).map(OsStr::to_os_string))
            .unwrap()
            .unwrap();
        assert!(!launch.integrates());
        assert!(!launch.starts_in_tray());
        let mut registry = Registry {
            choice: Some(("new", true)),
            disabled: false,
            reads: 0,
            writes: Vec::new(),
        };
        let mut settings = Settings::default();
        let exe = launch
            .integrates()
            .then(|| Path::new("installed/rigsy.exe"));
        assert!(!Startup::load(&mut registry, exe, &mut settings)
            .unwrap()
            .available());
        assert_eq!(registry.reads, 0);
        assert!(registry.writes.is_empty());
        assert_eq!(settings, Settings::default());
    }
}
