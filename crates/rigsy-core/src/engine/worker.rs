use std::collections::BTreeMap;

use super::*;
mod defaults;
mod requests;

use requests::check_child;

const RETRY: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
const HEADSET_POLL: Duration = Duration::from_secs(3);
const OWNERSHIP_POLL: Duration = Duration::from_secs(5);
const HEALTHY: Duration = Duration::from_secs(60);
const STOP_DELAY: Duration = Duration::from_secs(1);
/// Choosing the headset has taken 14 s on a real PC.
pub(super) const DEVICE_TIMEOUT: Duration = Duration::from_secs(30);
/// Stopping has taken 1.9 s; cutting it short leaves Windows on a silent output.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN_RESTORE_LIMIT: Duration = Duration::from_millis(500);
const SHUTDOWN_RESTORE_POLL: Duration = Duration::from_millis(50);
const OUTPUT_WARNING: &str = "Choose your headset as the output in Windows sound settings.";
const MIC_WARNING: &str = "Choose your headset as the microphone in Windows sound settings.";
const AUDIO_WARNING: &str =
    "Choose your headset as the output and microphone in Windows sound settings.";

pub(super) struct Worker<L> {
    launcher: L,
    child: Option<Box<dyn Child>>,
    transport: Option<Box<dyn Transport>>,
    shutdown: Arc<AtomicBool>,
    clock: Box<dyn Fn() -> Instant>,
    desired: SoundPrefs,
    endpoints: Endpoints,
    // Each attempted value retains its result until that command's value changes.
    settings: BTreeMap<u8, (Request, Option<Arc<str>>)>,
    pub(super) status: Status,
    pub(super) shared: Option<Arc<Mutex<Status>>>,
    check_at: Option<Instant>,
    stop_at: Option<Instant>,
    ownership_at: Option<Instant>,
    restore_at: Option<Instant>,
    migrate_journal: bool,
    healthy_since: Option<Instant>,
    restarts: usize,
    /// The engine was given the microphone and may have made its own the default.
    mic_taken: bool,
}

impl<L: Launcher> Worker<L> {
    pub(super) fn new(
        launcher: L,
        shutdown: Arc<AtomicBool>,
        clock: impl Fn() -> Instant + 'static,
    ) -> Self {
        let state = match launcher.available() {
            Ok(()) => State::Off,
            Err(why) => State::Unavailable(why.into()),
        };
        let mut worker = Self {
            launcher,
            shutdown,
            clock: Box::new(clock),
            child: None,
            transport: None,
            desired: SoundPrefs::neutral(),
            endpoints: Endpoints::default(),
            settings: BTreeMap::new(),
            status: Status::new(state),
            shared: None,
            check_at: None,
            stop_at: None,
            ownership_at: None,
            restore_at: None,
            migrate_journal: true,
            healthy_since: None,
            restarts: 0,
            mic_taken: false,
        };
        worker.recover_defaults();
        worker
    }

    pub(super) fn run(&mut self, prefs: &mpsc::Receiver<Preference>) {
        self.publish();
        while check_shutdown(&self.shutdown).is_ok() {
            let now = (self.clock)();
            let wait = self
                .check_at
                .into_iter()
                .chain(self.stop_at)
                .chain(self.ownership_at)
                .chain(self.restore_at)
                .min()
                .map_or(Duration::from_secs(3600), |at| {
                    at.saturating_duration_since(now)
                });
            match prefs.recv_timeout(wait) {
                Ok(first) => self.drain(first, prefs),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            self.tick();
        }
        self.shutdown.store(true, Ordering::Release);
        let mut waiting_for_engine = self.stop();
        let deadline = Instant::now() + SHUTDOWN_RESTORE_LIMIT;
        while waiting_for_engine && Instant::now() + SHUTDOWN_RESTORE_POLL < deadline {
            thread::sleep(SHUTDOWN_RESTORE_POLL);
            if Instant::now() >= deadline {
                break;
            }
            waiting_for_engine = self.recover_defaults().is_none();
        }
    }

    pub(super) fn drain(&mut self, mut latest: Preference, prefs: &mpsc::Receiver<Preference>) {
        while check_shutdown(&self.shutdown).is_ok() {
            match latest {
                Preference::Restore(want, done) => {
                    self.set(want);
                    let _ = done.send(());
                    return;
                }
                Preference::Apply(want) => match prefs.try_recv() {
                    Ok(next) => latest = next,
                    Err(_) => return self.set(want),
                },
            }
        }
    }

    fn publish(&self) {
        if let Some(shared) = &self.shared {
            if let Ok(mut status) = shared.lock() {
                *status = self.status.clone();
            }
        }
    }

    fn state(&mut self, state: State, delay: Option<Duration>) {
        self.status.state = state;
        self.check_at = delay.map(|delay| (self.clock)() + delay);
        self.publish();
    }

    pub(super) fn set(&mut self, want: SoundPrefs) {
        if check_shutdown(&self.shutdown).is_err()
            || want.validate().is_err()
            || matches!(self.status.state, State::Unavailable(_))
        {
            return;
        }
        let want = want.effective();
        if want == self.desired {
            return;
        }
        self.desired = want;
        if self.desired.active() {
            self.stop_at = None;
        } else if self.child.is_some() {
            self.stop_at
                .get_or_insert_with(|| (self.clock)() + STOP_DELAY);
        } else {
            self.restarts = 0;
            self.state(State::Off, None);
            return;
        }

        match self.status.state {
            State::Off | State::Failed(_) => {
                self.restarts = 0;
                self.check_at = None;
                self.start();
            }
            State::Running { .. } => {
                if let Err(e) = self.apply_settings() {
                    self.failed(e);
                }
            }
            _ => {}
        }
    }

    fn start(&mut self) {
        if check_shutdown(&self.shutdown).is_err() {
            return;
        }
        if !self.desired.active() {
            self.restarts = 0;
            self.state(State::Off, None);
            return;
        }
        let retry = matches!(self.status.state, State::Failed(_)) && self.check_at.is_some();
        if retry {
            self.restarts += 1;
        }
        let result = self.start_inner();
        match result {
            Ok(Some(version)) => {
                self.healthy_since = Some((self.clock)());
                self.state(
                    State::Running {
                        version: version.into(),
                    },
                    Some(POLL),
                );
            }
            Ok(None) if retry => self.restarts -= 1,
            Ok(None) => {}
            Err(e) => self.failed(e),
        }
    }

    fn failed(&mut self, reason: String) {
        let competing = !self.shutdown.load(Ordering::Acquire)
            && matches!(
                self.child
                    .as_ref()
                    .map_or_else(|| self.launcher.in_use(), |child| child.competing(),),
                Ok(true)
            );
        self.fail_after_ownership_check(reason, competing);
    }

    fn fail_after_ownership_check(&mut self, reason: String, competing: bool) {
        self.stop();
        if check_shutdown(&self.shutdown).is_err() {
            return;
        }
        if competing {
            self.state(State::InUse, Some(OWNERSHIP_POLL));
        } else if self.desired.active() {
            self.state(
                State::Failed(reason.into()),
                RETRY.get(self.restarts).copied(),
            );
        } else {
            self.restarts = 0;
            self.state(State::Off, None);
        }
    }

    pub(super) fn tick(&mut self) {
        if check_shutdown(&self.shutdown).is_err() {
            return;
        }
        let now = (self.clock)();
        if self.restore_at.is_some_and(|at| now >= at) {
            self.recover_defaults();
        }
        if self.stop_at.is_some_and(|at| now >= at) {
            self.stop();
            self.restarts = 0;
            self.state(State::Off, None);
            return;
        }
        if self.ownership_at.is_some_and(|at| now >= at) {
            let ownership = self.child.as_ref().expect("running child").competing();
            match ownership {
                Ok(true) => {
                    self.stop();
                    self.state(State::InUse, Some(OWNERSHIP_POLL));
                    return;
                }
                Ok(false) => self.ownership_at = Some((self.clock)() + OWNERSHIP_POLL),
                Err(e) => {
                    self.fail_after_ownership_check(e, false);
                    return;
                }
            }
        }
        if self.check_at.is_some_and(|at| now >= at) {
            match self.status.state {
                State::Running { .. } => {
                    if let Err(e) = self.health() {
                        self.failed(e);
                    }
                }
                State::InUse => match self.launcher.in_use() {
                    Ok(false) => self.start(),
                    Ok(true) | Err(_) => self.state(State::InUse, Some(OWNERSHIP_POLL)),
                },
                _ => self.start(),
            }
        }
    }

    fn health(&mut self) -> Result<(), String> {
        let endpoints = self.launcher.endpoints()?;
        self.status.spatial_output = Some(endpoints.spatial);
        let Some(output) = endpoints.output.as_ref() else {
            self.stop();
            if self.desired.active() {
                self.state(State::Waiting, Some(HEADSET_POLL));
            } else {
                self.restarts = 0;
                self.state(State::Off, None);
            }
            return Ok(());
        };
        self.version()?;
        let mut check = || check_child(&self.shutdown, &mut self.child);
        self.transport
            .as_mut()
            .ok_or("Sound engine is disconnected.")?
            .poll(&mut check)?;
        if self.endpoints.output.as_ref() != Some(output) {
            self.assign_output(output.clone())?;
        }
        if self.endpoints.input != endpoints.input {
            self.settings
                .remove(&Request::Input(String::new()).action());
        }
        self.endpoints = endpoints;
        self.apply_settings()?;

        let now = (self.clock)();
        if self
            .healthy_since
            .is_some_and(|since| now.duration_since(since) >= HEALTHY)
        {
            self.restarts = 0;
        }
        self.check_at = Some(now + POLL);
        Ok(())
    }
}
