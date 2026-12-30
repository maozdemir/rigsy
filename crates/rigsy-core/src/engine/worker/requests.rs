use super::*;
use crate::profile::{eq_active, MicCleanup};

impl<L: Launcher> Worker<L> {
    pub(super) fn start_inner(&mut self) -> Result<Option<String>, String> {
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

    pub(super) fn assign_output(&mut self, name: String) -> Result<(), String> {
        self.required(Request::Output(name.clone()))?;
        self.required(Request::ChatOutput(name))
    }

    pub(super) fn call(&mut self, request: Request) -> Result<Reply, String> {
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

    pub(super) fn version(&mut self) -> Result<String, String> {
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

    pub(super) fn apply_settings(&mut self) -> Result<(), String> {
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
}

pub(super) fn check_child(
    shutdown: &AtomicBool,
    child: &mut Option<Box<dyn Child>>,
) -> io::Result<()> {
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
