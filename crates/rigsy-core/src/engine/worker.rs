use std::{collections::BTreeMap, fs};

use super::output::{Direction, Restored, ROLE_COUNT};
use super::*;
use crate::profile::{eq_active, MicCleanup};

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

    pub(super) fn run(&mut self, prefs: &mpsc::Receiver<SoundPrefs>) {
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

    pub(super) fn drain(&mut self, mut latest: SoundPrefs, prefs: &mpsc::Receiver<SoundPrefs>) {
        while check_shutdown(&self.shutdown).is_ok() {
            match prefs.try_recv() {
                Ok(next) => latest = next,
                Err(_) => return self.set(latest),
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

    fn start_inner(&mut self) -> Result<Option<String>, String> {
        let Some(restored) = self.recover_defaults() else {
            self.state(State::InUse, Some(OWNERSHIP_POLL));
            return Ok(None);
        };
        self.endpoints = self.launcher.endpoints()?;
        self.status.spatial_output = Some(self.endpoints.spatial);
        let Some(output) = self.endpoints.output.clone() else {
            self.state(State::Waiting, Some(HEADSET_POLL));
            return Ok(None);
        };
        if self.launcher.in_use()? {
            self.state(State::InUse, Some(OWNERSHIP_POLL));
            return Ok(None);
        }
        self.state(State::Starting, None);
        check_shutdown(&self.shutdown).map_err(|e| e.to_string())?;
        if let Some(path) = self.launcher.audio_journal() {
            output::remember(&path, self.launcher.default_audio()?, restored)?;
        }
        self.restore_at = None;
        check_shutdown(&self.shutdown).map_err(|e| e.to_string())?;
        let mut child = self.launcher.launch()?;
        let result = child.connect(&self.shutdown);
        self.child = Some(child);
        self.transport = Some(result?);
        if self
            .child
            .as_ref()
            .ok_or("Sound engine did not start.")?
            .competing()?
        {
            return Err("Another process is using the sound engine.".into());
        }
        self.required(Request::Start)?;
        self.ownership_at = Some((self.clock)() + OWNERSHIP_POLL);
        self.required(Request::PlaybackMode)?;
        self.assign_output(output)?;
        self.apply_settings()?;
        self.version().map(Some)
    }

    fn required(&mut self, request: Request) -> Result<(), String> {
        match self.call(request)? {
            Reply::Okay => Ok(()),
            Reply::Error(reason) => Err(reason),
            _ => Err("Sound engine did not confirm the command.".into()),
        }
    }

    fn assign_output(&mut self, name: String) -> Result<(), String> {
        self.required(Request::Output(name.clone()))?;
        self.required(Request::ChatOutput(name))
    }

    fn call(&mut self, request: Request) -> Result<Reply, String> {
        let timeout = match request {
            Request::Start
            | Request::PlaybackMode
            | Request::Output(_)
            | Request::ChatOutput(_)
            | Request::Input(_) => DEVICE_TIMEOUT,
            _ => TIMEOUT,
        };
        check_child(&self.shutdown, &mut self.child).map_err(|e| e.to_string())?;
        let mut grace_until = None;
        let mut check = || {
            // Let an in-flight exchange complete so the REQ socket can carry Stop.
            let now = Instant::now();
            if self.shutdown.load(Ordering::Acquire)
                && now >= *grace_until.get_or_insert(now + Duration::from_millis(300))
            {
                check_shutdown(&self.shutdown)?;
            }
            check_process(&mut self.child)
        };
        self.transport
            .as_mut()
            .ok_or("Sound engine is disconnected.")?
            .call(
                request,
                Wait {
                    timeout,
                    check: &mut check,
                },
            )
    }

    fn version(&mut self) -> Result<String, String> {
        match self.call(Request::Version)? {
            Reply::Version(version) => Ok(version),
            Reply::Error(reason) => Err(reason),
            _ => Err("Sound engine did not report its version.".into()),
        }
    }

    fn setting(&mut self, request: Request, name: &str) -> Result<bool, String> {
        let action = request.action();
        if let Some((last, rejection)) = self.settings.get(&action) {
            if *last == request {
                return Ok(rejection.is_none());
            }
        }
        let rejection = match self.call(request.clone())? {
            Reply::Okay => None,
            Reply::Error(_) => Some(Arc::from(format!("The engine refused the {name} setting."))),
            _ => return Err("Sound engine did not confirm the setting.".into()),
        };
        let applied = rejection.is_none();
        self.settings.insert(action, (request, rejection));
        Ok(applied)
    }

    fn apply_settings(&mut self) -> Result<(), String> {
        let mic_requested = self.desired.mic_active();
        self.status.mic_waiting = mic_requested && self.endpoints.input.is_none();
        let mut mic_ready = false;
        if mic_requested {
            if let Some(name) = self.endpoints.input.clone() {
                self.take_microphone();
                mic_ready = self.setting(Request::Input(name), "microphone device")?;
            }
        }
        for (request, name) in settings(&self.desired, mic_ready) {
            self.setting(request, name)?;
        }
        if !mic_ready {
            self.settings
                .remove(&Request::MicLevel(String::new()).action());
        }
        if !mic_requested && self.mic_taken {
            self.release_microphone();
        }
        self.status.rejected_settings = self
            .settings
            .values()
            .filter(|(request, _)| mic_requested || !matches!(request, Request::Input(_)))
            .filter_map(|(_, rejection)| rejection.clone())
            .collect();
        self.publish();
        Ok(())
    }

    /// Remembers the microphone in use now; it may have changed since the engine started.
    fn take_microphone(&mut self) {
        if self.status.output_warning == Some(MIC_WARNING) {
            self.status.output_warning = None;
        }
        if std::mem::replace(&mut self.mic_taken, true) {
            return;
        }
        if let (Some(path), Ok(audio)) =
            (self.launcher.audio_journal(), self.launcher.default_audio())
        {
            // On failure the microphones saved at the start still apply.
            let _ = output::refresh_inputs(&path, audio);
        }
    }

    /// The engine keeps its own microphone as the default after clean-up is turned off.
    fn release_microphone(&mut self) {
        let Some(path) = self.launcher.audio_journal() else {
            return;
        };
        let restored = self
            .launcher
            .default_audio()
            .is_ok_and(|audio| output::restore_inputs(&path, audio));
        self.status.output_warning = (!restored).then_some(MIC_WARNING);
        self.mic_taken = !restored;
        // Assign the microphone again if clean-up is turned back on.
        self.settings.remove(&Request::Input(String::new()).action());
    }

    fn stop(&mut self) -> bool {
        if let Some(mut transport) = self.transport.take() {
            let shutting_down = check_shutdown(&self.shutdown).is_err();
            let timeout = if shutting_down {
                Duration::from_millis(500)
            } else {
                STOP_TIMEOUT
            };
            let mut check = || {
                if shutting_down {
                    Ok(())
                } else {
                    check_shutdown(&self.shutdown)
                }
            };
            let _ = transport.call(
                Request::Stop,
                Wait {
                    timeout,
                    check: &mut check,
                },
            );
        }
        if let Some(mut child) = self.child.take() {
            child.finish(&self.shutdown);
        }
        let waiting_for_engine = self.recover_defaults().is_none();
        self.settings.clear();
        self.mic_taken = false;
        self.status.rejected_settings.clear();
        self.status.mic_waiting = false;
        self.healthy_since = None;
        self.stop_at = None;
        self.ownership_at = None;
        self.publish();
        waiting_for_engine
    }

    // Keep the journal while an engine might still own the Windows defaults.
    // A successful role can be refreshed at the next start. None means wait for ownership.
    fn recover_defaults(&mut self) -> Option<Restored> {
        self.restore_at = None;
        let journal = self.launcher.audio_journal();
        if self.migrate_journal {
            if let Some(path) = &journal {
                // While Halyard runs its engine, it still needs the file itself.
                if self.legacy_journal(path).is_some()
                    && !matches!(self.launcher.in_use(), Ok(false))
                {
                    self.restore_at = Some((self.clock)() + OWNERSHIP_POLL);
                    return None;
                }
                if self.move_legacy_journal(path).is_err() {
                    self.restore_at = Some((self.clock)() + OWNERSHIP_POLL);
                    self.status.output_warning = Some("Can't move the saved Windows sound defaults.");
                    self.publish();
                    return None;
                }
                self.status.output_warning = None;
            }
            self.migrate_journal = false;
        }
        let recovered = match journal {
            Some(path) if !matches!(path.try_exists(), Ok(false)) => {
                self.restore_at = Some((self.clock)() + OWNERSHIP_POLL);
                if matches!(self.launcher.in_use(), Ok(false)) {
                    let (restored, warning) = match self.launcher.default_audio() {
                        Ok(audio) => {
                            let restored = output::restore(&path, audio);
                            let [render, capture] = Direction::ALL.map(|direction| {
                                restored[direction as usize].contains(&false)
                                    && !output::no_virtual_defaults(audio, direction)
                            });
                            let warning = match (render, capture) {
                                (true, true) => Some(AUDIO_WARNING),
                                (true, false) => Some(OUTPUT_WARNING),
                                (false, true) => Some(MIC_WARNING),
                                (false, false) => None,
                            };
                            (restored, warning)
                        }
                        Err(_) => (
                            [[false; ROLE_COUNT]; Direction::ALL.len()],
                            Some(AUDIO_WARNING),
                        ),
                    };
                    let removed = restored.iter().flatten().all(|&ok| ok)
                        && match fs::remove_file(path) {
                            Ok(()) => true,
                            Err(e) => e.kind() == io::ErrorKind::NotFound,
                        };
                    if removed {
                        self.restore_at = None;
                    }
                    self.status.output_warning = warning;
                    Some(restored)
                } else {
                    None
                }
            }
            _ => {
                self.status.output_warning = None;
                Some([[true; ROLE_COUNT]; Direction::ALL.len()])
            }
        };
        self.publish();
        recovered
    }

    /// The file an earlier Halyard left behind, unless there is a newer one.
    fn legacy_journal(&self, path: &std::path::Path) -> Option<PathBuf> {
        self.launcher
            .legacy_audio_journal()
            .filter(|old| !path.exists() && old.exists())
    }

    fn move_legacy_journal(&self, path: &std::path::Path) -> io::Result<()> {
        let Some(old) = self.launcher.legacy_audio_journal() else {
            return Ok(());
        };
        if !path.try_exists()? && old.try_exists()? {
            fs::create_dir_all(path.parent().expect("journal has a parent directory"))?;
            if let Err(e) = fs::rename(&old, path) {
                // A second worker may have moved the same journal first.
                if old.try_exists()? {
                    return Err(e);
                }
            }
        }
        Ok(())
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

fn check_child(shutdown: &AtomicBool, child: &mut Option<Box<dyn Child>>) -> io::Result<()> {
    check_shutdown(shutdown)?;
    check_process(child)
}

fn check_process(child: &mut Option<Box<dyn Child>>) -> io::Result<()> {
    if child
        .as_mut()
        .ok_or_else(|| io::Error::other("Sound engine did not start."))?
        .exited()
        .map_err(io::Error::other)?
    {
        return Err(io::Error::other("Sound engine exited."));
    }
    Ok(())
}

fn settings(prefs: &SoundPrefs, mic_ready: bool) -> Vec<(Request, &'static str)> {
    let on = prefs.surround == Some(true);
    let eq = prefs.eq.unwrap_or_default();
    let level = prefs.mic_cleanup.unwrap_or(MicCleanup::Off);
    let mut out = vec![
        (Request::Spatial(on), "surround"),
        (Request::ChatSpatial(on), "chat surround"),
    ];
    if let Some(room) = prefs.room {
        out.push((Request::Room(room.label().into()), "room"));
    }
    if let Some(distance) = prefs.distance {
        out.push((Request::Distance(distance), "distance"));
    }
    if let Some((front, rear)) = prefs.width {
        out.push((Request::Width(front, rear), "width"));
    }
    out.extend([
        (Request::Bass(prefs.bass.unwrap_or_default()), "bass"),
        (Request::EqEnabled(eq_active(eq)), "EQ enable"),
        (Request::Eq(eq), "EQ gains"),
        (Request::MicModule(mic_ready), "microphone module"),
        (Request::MicSuppression(mic_ready), "mic clean-up"),
    ]);
    if mic_ready {
        out.push((
            Request::MicLevel(level.label().into()),
            "mic clean-up level",
        ));
    }
    out
}
