use super::*;
use crate::headset_eq::{HUB_POLL, HubLock, IdleHubLock, Job};

enum EqualizerTick {
    Continue,
    Paused,
    Resumed,
    Stop,
}

pub(super) struct Worker {
    model: &'static Model,
    io: Box<dyn Transport>,
    status: Arc<RwLock<Status>>,
    config: DeviceConfig,
    macros: Vec<Macro>,
    epoch: Instant,
    last_sent: Vec<Rgb>,
    last_frame_at: Option<Instant>,
    next_hub_check: Instant,
    busy_checks: u8,
    paused: bool,
}

/// Another Halyard's idle check holds the lock for microseconds, a job for
/// seconds. A second look tells them apart, even when two workers check in step.
fn acquire<L: HubLock>(lock: &L) -> Result<Option<L::Lease<'_>>, String> {
    if let Some(lease) = lock.try_acquire()? {
        return Ok(Some(lease));
    }
    thread::sleep(Duration::from_millis(5));
    lock.try_acquire()
}

impl Worker {
    pub(super) fn new(
        model: &'static Model,
        io: Box<dyn Transport>,
        status: Arc<RwLock<Status>>,
    ) -> Self {
        Worker {
            model,
            io,
            status,
            config: DeviceConfig::default(),
            macros: Vec::new(),
            epoch: Instant::now(),
            last_sent: Vec::new(),
            last_frame_at: None,
            next_hub_check: Instant::now(),
            busy_checks: 0,
            paused: false,
        }
    }

    pub(super) fn run(
        mut self,
        rx: Receiver<Cmd>,
        eq: Option<&headset_eq::Control>,
        simulated: bool,
    ) {
        let result = match eq {
            #[cfg(windows)]
            Some(eq) if !simulated => match headset_eq::WindowsHubLock::new() {
                Ok(lock) => self.serve(rx, Some(eq), &lock, |gains, job| {
                    crate::engine::hub::apply(eq.usb, gains, job)
                }),
                Err(why) => {
                    eq.disable(why);
                    self.serve(rx, Some(eq), &IdleHubLock, |_, _| unreachable!())
                }
            },
            _ => self.serve(rx, eq, &IdleHubLock, |_, _| {
                if simulated {
                    Ok(())
                } else {
                    Err("The headset equaliser is available on Windows.".into())
                }
            }),
        };
        if let Err(e) = result {
            if let Some(eq) = eq {
                eq.set_link_confirmed(false);
            }
            self.status.write().unwrap().link = Link::Failed(e.to_string());
        }
    }

    fn equalizer_tick(
        &mut self,
        eq: &headset_eq::Control,
        lock: &impl HubLock,
        rx: &Receiver<Cmd>,
        job: &mut impl FnMut([f32; 10], &Job<'_>) -> Result<(), String>,
    ) -> Result<EqualizerTick, TransportError> {
        let now = Instant::now();
        if eq.shutdown_deadline().is_some_and(|until| now >= until) {
            return Ok(EqualizerTick::Stop);
        }
        let outcome = self.check_hub(eq, lock, now, job)?;
        if let Some(deadline) = eq.shutdown_deadline() {
            while !self.paused && Instant::now() < deadline {
                let Ok(cmd) = rx.try_recv() else { break };
                if !self.handle_command(cmd, rx)? {
                    break;
                }
            }
            return Ok(EqualizerTick::Stop);
        }
        Ok(outcome)
    }

    fn check_hub(
        &mut self,
        eq: &headset_eq::Control,
        lock: &impl HubLock,
        now: Instant,
        job: &mut impl FnMut([f32; 10], &Job<'_>) -> Result<(), String>,
    ) -> Result<EqualizerTick, TransportError> {
        let disabled = eq.disabled();
        let pending = !disabled && eq.link_confirmed() && eq.due(now);
        let due = pending && !self.paused;
        let check = now >= self.next_hub_check;
        let unchanged = if self.paused {
            EqualizerTick::Paused
        } else {
            EqualizerTick::Continue
        };
        if !(due || check && !disabled || self.paused && disabled) {
            return Ok(unchanged);
        }
        let Some(_gate) = eq.try_scan_gate() else {
            return Ok(unchanged);
        };
        if check {
            self.next_hub_check = now + HUB_POLL;
        }
        if !eq.disabled() {
            match acquire(lock) {
                Ok(Some(lease)) => {
                    // Keep ownership only if this is a job, releasing idle probes here.
                    let lease = due.then_some(lease);
                    eq.hub_acquired();
                    self.busy_checks = 0;
                    if due {
                        self.listen(Some(eq))?;
                        if eq.link_confirmed() {
                            eq.run_due(now, |gains, context| {
                                self.io.pause();
                                self.paused = true;
                                job(gains, context)
                            });
                        }
                    }
                    drop(lease);
                }
                Ok(None) => {
                    if check {
                        self.busy_checks = (self.busy_checks + 1).min(2);
                        if self.busy_checks == 2 && !self.paused {
                            self.io.pause();
                            self.paused = true;
                        }
                    }
                    if pending {
                        eq.wait_for_hub(now);
                    }
                    return Ok(if self.paused {
                        EqualizerTick::Paused
                    } else {
                        EqualizerTick::Continue
                    });
                }
                Err(why) => eq.disable(why),
            }
        }
        if self.paused {
            self.io.resume()?;
            self.paused = false;
            // Reopening requires a fresh reading before the next EQ write.
            eq.set_link_confirmed(false);
            return Ok(EqualizerTick::Resumed);
        }
        Ok(EqualizerTick::Continue)
    }

    pub(super) fn serve(
        &mut self,
        rx: Receiver<Cmd>,
        eq: Option<&headset_eq::Control>,
        lock: &impl HubLock,
        mut job: impl FnMut([f32; 10], &Job<'_>) -> Result<(), String>,
    ) -> Result<(), TransportError> {
        let frame_time = match self.model.protocol {
            Protocol::Dart if self.model.slug.contains("wireless") => FRAME_WIRELESS,
            _ => FRAME,
        };
        if self.model.protocol == Protocol::Dart {
            self.send(vec![
                dart::ask_info(),
                dart::ask_stored_settings(),
                dart::ask_link(),
            ])?;
        }
        let mut next_ask = Instant::now();
        let mut next_frame = Instant::now();
        loop {
            if let Some(eq) = eq {
                match self.equalizer_tick(eq, lock, &rx, &mut job)? {
                    EqualizerTick::Continue => {}
                    EqualizerTick::Paused => {
                        thread::sleep(frame_time);
                        continue;
                    }
                    EqualizerTick::Resumed => next_ask = Instant::now(),
                    EqualizerTick::Stop => return Ok(()),
                }
            }
            let wait = next_frame.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(cmd) => {
                    if !self.handle_command(cmd, &rx)? {
                        return Ok(());
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    next_frame = Instant::now() + frame_time;
                    self.light()?;
                    self.listen(eq)?;
                    if Instant::now() >= next_ask {
                        next_ask = Instant::now() + ASK_EVERY;
                        let ask = if self.model.protocol == Protocol::Dart {
                            vec![dart::ask_battery(), dart::ask_link()]
                        } else {
                            headset::ask_all(self.model.protocol)
                        };
                        self.send(ask)?;
                    }
                }
            }
        }
    }

    fn handle_command(&mut self, cmd: Cmd, rx: &Receiver<Cmd>) -> Result<bool, TransportError> {
        let cmd = if let Cmd::Configure(mut config, mut macros) = cmd {
            // Sliders produce a burst of these; only the newest counts.
            let next = loop {
                match rx.try_recv() {
                    Ok(Cmd::Configure(c, m)) => (config, macros) = (c, m),
                    other => break other.ok(),
                }
            };
            self.configure(*config, macros)?;
            next
        } else {
            Some(cmd)
        };
        match cmd {
            Some(Cmd::Stop) => Ok(false),
            Some(cmd) => {
                self.act(cmd)?;
                Ok(true)
            }
            None => Ok(true),
        }
    }

    fn send(&mut self, reports: Vec<Report>) -> Result<(), TransportError> {
        for r in reports {
            self.io.send(&r)?;
            if r.settle_ms > 0 {
                thread::sleep(Duration::from_millis(r.settle_ms));
            }
        }
        Ok(())
    }

    fn act(&mut self, cmd: Cmd) -> Result<(), TransportError> {
        match cmd {
            Cmd::Headset(s) => {
                self.send(headset::set(self.model.protocol, s))?;
                // Show the change at once; the next poll corrects it if needed.
                self.note(match s {
                    Setting::MicMuted(v) => Reading::MicMuted(v),
                    Setting::Sidetone(v) => Reading::Sidetone(v),
                    Setting::SidetoneVolume(v) => Reading::SidetoneVolume(v),
                    Setting::AutoOff(v) => Reading::AutoOff(v),
                    Setting::VoicePrompts(v) => Reading::VoicePrompts(v),
                });
            }
            Cmd::SaveOnboard if self.model.has_pointer_settings() => {
                let mut out = vec![dart::onboard_lighting(
                    &self.config.onboard.unwrap_or_default(),
                )];
                out.extend(self.pointer_reports(None));
                out.push(dart::save());
                self.send(out)?;
                // Back to live colours on the next tick.
                self.last_sent.clear();
                self.status.write().unwrap().saves += 1;
            }
            _ => {}
        }
        Ok(())
    }

    /// Reports for pointer and button settings that differ from `old`.
    fn pointer_reports(&self, old: Option<(&DeviceConfig, &[Macro])>) -> Vec<Report> {
        let mut out = Vec::new();
        if let Some(p) = &self.config.pointer {
            let was = old.and_then(|(c, _)| c.pointer.as_ref());
            if was.map(|w| w.poll_rate) != Some(p.poll_rate) {
                out.push(dart::poll_rate(p.poll_rate));
            }
            if was.map(|w| w.low_battery_warning) != Some(p.low_battery_warning) {
                out.push(dart::low_battery_warning(p.low_battery_warning));
            }
            if was.map(|w| w.stages) != Some(p.stages) {
                out.extend(dart::dpi_stages(&p.stages));
                out.push(dart::select_stage(p.active_stage));
            } else if was.map(|w| w.active_stage) != Some(p.active_stage) {
                out.push(dart::select_stage(p.active_stage));
            }
        }
        if let Some(b) = self.config.buttons.as_ref().filter(|b| b.has_left_click()) {
            let was = old.and_then(|(c, m)| c.buttons.as_ref().map(|b| (b, m)));
            for button in Button::ALL {
                let new = dart::bind(button, b.get(button), &self.macros);
                let same = was.is_some_and(|(b, m)| dart::bind(button, b.get(button), m) == new);
                if !same {
                    out.extend(new);
                }
            }
        }
        out
    }

    fn configure(
        &mut self,
        config: DeviceConfig,
        macros: Vec<Macro>,
    ) -> Result<(), TransportError> {
        let old = std::mem::replace(&mut self.config, config);
        let old_macros = std::mem::replace(&mut self.macros, macros);
        if self.model.has_pointer_settings() {
            let mut out = self.pointer_reports(Some((&old, &old_macros)));
            // Buttons no longer managed go back to what they do out of the box.
            if old.buttons.is_some() && self.config.buttons.is_none() {
                for b in Button::ALL {
                    out.extend(dart::bind(b, &b.default_binding(), &[]));
                }
            }
            if let Some(p) = &self.config.pointer {
                self.status.write().unwrap().active_stage = Some(p.active_stage as u8);
            }
            self.send(out)?;
        }
        if self.model.is_headset() {
            let now = self.config.headset.clone().unwrap_or_default();
            for s in headset_changes(&old.headset.unwrap_or_default(), &now) {
                self.act(Cmd::Headset(s))?;
            }
        }
        if self.config.lighting.is_none() {
            self.last_sent.clear();
            self.status.write().unwrap().frame.clear();
        }
        Ok(())
    }

    fn light(&mut self) -> Result<(), TransportError> {
        let Some(l) = self
            .config
            .lighting
            .as_ref()
            .filter(|_| self.model.has_lights())
        else {
            return Ok(());
        };
        let frame = l.render(self.model.layout(), self.epoch.elapsed().as_secs_f32());
        let stale = self.model.protocol.needs_keepalive()
            && self.last_frame_at.is_none_or(|t| t.elapsed() >= KEEPALIVE);
        if frame != self.last_sent || stale {
            self.send(lighting::frame(
                self.model.protocol,
                self.model.layout(),
                &frame,
            ))?;
            self.last_frame_at = Some(Instant::now());
        }
        if frame != self.last_sent {
            self.status.write().unwrap().frame = frame.clone();
            self.last_sent = frame;
        }
        Ok(())
    }

    fn listen(&mut self, eq: Option<&headset_eq::Control>) -> Result<(), TransportError> {
        // Bounded, so a chatty device cannot stall the lights.
        for _ in 0..32 {
            let Some(m) = self.io.poll()? else { break };
            if self.model.protocol == Protocol::Dart {
                if let Some(r) = dart::decode(&m) {
                    self.note_dart(r);
                }
            } else {
                for r in headset::decode(self.model.protocol, &m) {
                    if let (Some(eq), Reading::Linked(linked)) = (eq, r) {
                        eq.set_link_confirmed(linked);
                    }
                    self.note(r);
                }
            }
        }
        Ok(())
    }

    fn note(&self, r: Reading) {
        let mut s = self.status.write().unwrap();
        match r {
            Reading::Linked(v) => s.link = if v { Link::Ready } else { Link::Asleep },
            Reading::Battery(v) => s.battery = Some(v),
            Reading::Charging(v) => s.charging = Some(v),
            Reading::MicMuted(v) => s.mic_muted = Some(v),
            Reading::MicAttached(v) => s.mic_attached = Some(v),
            Reading::Sidetone(v) => s.sidetone = Some(v),
            Reading::SidetoneVolume(v) => s.sidetone_volume = Some(v),
            Reading::AutoOff(v) => s.auto_off = Some(v),
            Reading::VoicePrompts(v) => s.voice_prompts = Some(v),
            Reading::Surround(v) => s.surround = Some(v),
        }
    }

    fn note_dart(&self, r: dart::Reply) {
        let mut s = self.status.write().unwrap();
        match r {
            dart::Reply::Firmware(v) => s.firmware = Some(v),
            dart::Reply::Battery { percent, charging } => {
                s.battery = Some(percent);
                s.charging = Some(charging);
            }
            dart::Reply::Linked(v) => s.link = if v { Link::Ready } else { Link::Asleep },
            dart::Reply::Stages(v) => s.stored_stages = Some(v),
            dart::Reply::ActiveStage(v) => s.active_stage = Some(v),
        }
    }
}

fn headset_changes(old: &HeadsetPrefs, new: &HeadsetPrefs) -> Vec<Setting> {
    let mut out = Vec::new();
    if new.sidetone != old.sidetone {
        out.extend(new.sidetone.map(Setting::Sidetone));
    }
    if new.sidetone_volume != old.sidetone_volume {
        out.extend(new.sidetone_volume.map(Setting::SidetoneVolume));
    }
    if new.auto_off != old.auto_off {
        out.extend(new.auto_off.map(Setting::AutoOff));
    }
    if new.voice_prompts != old.voice_prompts {
        out.extend(new.voice_prompts.map(Setting::VoicePrompts));
    }
    out
}
