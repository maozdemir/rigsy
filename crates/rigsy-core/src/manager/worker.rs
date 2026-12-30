use super::*;
use std::mem::{discriminant, Discriminant};

mod universal_write;
mod pointer;
mod scope;
#[cfg(test)]
mod regressions;

// Replies carry no request ID. Give earlier polls time to finish after a write.
const HEADSET_REPLY_GUARD: Duration = Duration::from_millis(200);

pub(super) struct Worker {
    model: &'static Model,
    io: Box<dyn Transport>,
    status: Arc<RwLock<Status>>,
    config: DeviceConfig,
    macros: Vec<Macro>,
    plan: Option<Box<scoped::Plan>>,
    epoch: Instant,
    last_sent: Vec<Rgb>,
    last_frame_at: Option<Instant>,
    /// The device was off and is back; it may have missed or lost settings.
    woke: bool,
    waiting_for_headset_status: bool,
    refresh_audio: bool,
    pending_auto_off: Option<u8>,
    audio_reply_unconfirmed: bool,
    headset_written_at: HashMap<Discriminant<Reading>, Instant>,
}

impl Worker {
    pub(super) fn new(model: &'static Model, io: Box<dyn Transport>, status: Arc<RwLock<Status>>) -> Self {
        Worker {
            model,
            io,
            status,
            config: DeviceConfig::default(),
            macros: Vec::new(),
            plan: None,
            epoch: Instant::now(),
            last_sent: Vec::new(),
            last_frame_at: None,
            woke: false,
            waiting_for_headset_status: false,
            refresh_audio: false,
            pending_auto_off: None,
            audio_reply_unconfirmed: false,
            headset_written_at: HashMap::new(),
        }
    }

    pub(super) fn run(mut self, rx: Receiver<Cmd>) {
        if let Err(e) = self.serve(rx) {
            self.status.write().unwrap().link = Link::Failed(e.to_string());
        }
    }

    fn serve(&mut self, rx: Receiver<Cmd>) -> Result<(), TransportError> {
        let frame_time = match self.model.protocol {
            Protocol::Dart if self.model.slug.contains("wireless") => FRAME_WIRELESS,
            _ => FRAME,
        };
        if self.model.protocol == Protocol::Dart {
            self.send(vec![dart::ask_info(), dart::ask_stored_settings(), dart::ask_link()])?;
        }
        let mut next_ask = Instant::now();
        let mut next_frame = Instant::now();
        let mut resend_headset = false;
        // Let the first set of headset queries complete before applying a scope.
        self.waiting_for_headset_status = self.model.is_headset();
        loop {
            let wait = next_frame.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(Cmd::Scoped(mut plan)) => {
                    let mut after = None;
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Cmd::Scoped(new) => plan = new,
                            command => {
                                after = Some(command);
                                break;
                            }
                        }
                    }
                    self.accept(plan)?;
                    match after {
                        Some(Cmd::Stop) => return Ok(()),
                        Some(command) => self.act(command)?,
                        None => {}
                    }
                }
                #[cfg(test)]
                Ok(Cmd::Configure(config, macros)) => self.configure(*config, macros)?,
                Ok(cmd) => self.act(cmd)?,
                Err(RecvTimeoutError::Timeout) => {
                    next_frame = Instant::now() + frame_time;
                    self.light()?;
                    self.listen()?;
                    if self.woke && self.headset_written_at.values().any(|at| at.elapsed() < HEADSET_REPLY_GUARD) {
                        // Let stale replies drain before asking for the wake readings.
                        continue;
                    }
                    if std::mem::take(&mut self.refresh_audio) {
                        self.update_audio()?;
                    }
                    if std::mem::take(&mut self.woke) {
                        self.waiting_for_headset_status = self.model.is_headset();
                        if self.plan.is_some() {
                            self.configure_base(true)?;
                        } else if self.model.is_headset() {
                            resend_headset = true;
                        } else {
                            self.resend()?;
                        }
                        next_ask = Instant::now();
                    } else if Instant::now() < next_ask {
                        self.waiting_for_headset_status = false;
                        if std::mem::take(&mut resend_headset) && self.plan.is_none() {
                            self.resend()?;
                        }
                        if self.status.read().unwrap().link == Link::Ready {
                            if let Some(minutes) = self.pending_auto_off.take() {
                                let setting = Setting::AutoOff(minutes);
                                if self.config.headset.as_ref().and_then(|h| h.auto_off) == Some(minutes)
                                    && !self.headset_matches(setting)
                                {
                                    self.write_headset(setting, false)?;
                                }
                            }
                        }
                    }
                    self.resolve_plan()?;
                    if Instant::now() >= next_ask {
                        next_ask = Instant::now() + ASK_EVERY;
                        let ask = if self.model.protocol == Protocol::Dart {
                            vec![dart::ask_battery(), dart::ask_link()]
                        } else {
                            let status = self.status.read().unwrap();
                            if matches!(self.model.protocol, Protocol::Universal(device) if device.wireless())
                                && status.link != Link::Ready
                            {
                                vec![universal::ask_link()]
                            } else {
                                headset_questions(self.model.protocol, status.shell_colour)
                            }
                        };
                        let (audio, other): (Vec<_>, Vec<_>) = ask.into_iter()
                            .partition(|r| matches!(self.model.protocol, Protocol::Universal(_))
                                && r.bytes.starts_with(&[0x60, 2]));
                        self.send(other)?;
                        if !audio.is_empty() {
                            self.update_audio()?;
                        }
                    }
                }
            }
        }
    }

    fn send(&mut self, reports: Vec<Report>) -> Result<(), TransportError> {
        for r in reports {
            self.io.send(&r)?;
            if r.settle_ms > 0 {
                thread::sleep(Duration::from_millis(r.settle_ms));
            }
            if self.model.protocol == Protocol::CloudIIIWired && r.kind == crate::protocol::ReportKind::Feature {
                let answer = self.io.get_feature(0x20, 64)?;
                if answer.starts_with(&r.bytes[..2]) {
                    for reading in headset::decode(self.model.protocol, &answer) {
                        self.note_headset_reply(reading);
                    }
                }
            }
        }
        Ok(())
    }

    fn act(&mut self, cmd: Cmd) -> Result<(), TransportError> {
        match cmd {
            Cmd::Headset(s) => self.write_headset(s, true)?,
            Cmd::Restore(done) => {
                let result = self.restore();
                let _ = done.send(());
                result?;
            }
            Cmd::SaveOnboard if self.model.has_pointer_settings() => self.save_onboard()?,
            _ => {}
        }
        Ok(())
    }

    fn write_headset(&mut self, s: Setting, explicit: bool) -> Result<(), TransportError> {
        if let Protocol::Universal(device) = self.model.protocol {
            let status = self.status.read().unwrap();
            if status.audio_write_locked || status.link != Link::Ready {
                return Ok(());
            }
            drop(status);
            if device == universal::DeviceKind::SoloCast2 && matches!(s, Setting::Filters(_)) {
                self.apply_audio_setting(s, explicit);
                return Ok(());
            }
        }
        let reports = headset::set(self.model.protocol, s);
        if reports.is_empty() {
            return Ok(());
        }
        self.send(reports)?;
        let reading = match s {
            Setting::MicMuted(v) => Reading::MicMuted(v),
            Setting::Sidetone(v) => Reading::Sidetone(v),
            Setting::SidetoneVolume(v) => Reading::SidetoneVolume(v),
            Setting::AutoOff(v) => Reading::AutoOff(v),
            Setting::VoicePrompts(v) => Reading::VoicePrompts(v),
            Setting::Polar(v) => Reading::Polar(v),
            Setting::MonitorBalance(v) => Reading::MonitorBalance(v),
            Setting::Band { .. } | Setting::Filters(_) => return Ok(()),
        };
        self.headset_written_at.insert(discriminant(&reading), Instant::now());
        // Show the change at once; the next poll corrects it if needed.
        self.note(reading);
        Ok(())
    }

    fn configure(&mut self, config: DeviceConfig, macros: Vec<Macro>) -> Result<(), TransportError> {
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
            if let Some(p) = self.config.pointer.as_ref().filter(|_| self.config.pointer_fields.is_none_or(|f| f.dpi)) {
                self.status.write().unwrap().active_stage = Some(p.active_stage as u8);
            }
            self.send(out)?;
        }
        if self.model.has_audio() {
            let now = self.config.headset.clone().unwrap_or_default();
            let before = old.headset.unwrap_or_default();
            if matches!(self.model.protocol, Protocol::Universal(device) if device.wireless())
                && self.status.read().unwrap().link != Link::Ready
                && before.auto_off != now.auto_off
            {
                self.pending_auto_off = now.auto_off;
            }
            for s in now.changes_from(&before) {
                if !self.headset_matches(s) {
                    self.write_headset(s, false)?;
                }
            }
        }
        self.status.write().unwrap().controlled_lighting.clone_from(&self.config.lighting);
        if self.config.lighting.is_none() {
            self.last_sent.clear();
            self.status.write().unwrap().frame.clear();
        }
        Ok(())
    }

    fn headset_matches(&self, setting: Setting) -> bool {
        let status = self.status.read().unwrap();
        match setting {
            Setting::MicMuted(v) => status.mic_muted == Some(v),
            Setting::Sidetone(v) => status.sidetone == Some(v),
            Setting::SidetoneVolume(v) => status.sidetone_volume == Some(v),
            Setting::AutoOff(v) => {
                status.auto_off == Some(v) || status.auto_off_seconds == Some(u32::from(v) * 60)
            }
            Setting::VoicePrompts(v) => status.voice_prompts == Some(v),
            Setting::Filters(v) => status.audio.as_ref().and_then(|a| a.value(AudioField::Filters)) == Some(v),
            Setting::Polar(v) => status.polar_pattern == Some(v),
            Setting::MonitorBalance(v) => status.monitor_balance == Some(v),
            Setting::Band { .. } => false,
        }
    }

    /// Resends profile settings after a wake without an active scope.
    fn resend(&mut self) -> Result<(), TransportError> {
        if self.model.has_pointer_settings() {
            self.send(self.pointer_reports(None))?;
        }
        if self.model.is_headset() && !matches!(self.model.protocol, Protocol::Universal(_)) {
            let now = self.config.headset.clone().unwrap_or_default();
            for s in now.changes_from(&HeadsetPrefs::default()) {
                if !self.headset_matches(s) {
                    self.write_headset(s, false)?;
                }
            }
        }
        Ok(())
    }

    fn light(&mut self) -> Result<(), TransportError> {
        if self.plan.is_some() && self.status.read().unwrap().link != Link::Ready {
            return Ok(());
        }
        let Some(l) = self.config.lighting.as_ref().filter(|_| self.model.has_lights()) else {
            return Ok(());
        };
        let frame = l.render(self.model.layout(), self.epoch.elapsed().as_secs_f32());
        let stale = self.model.protocol.needs_keepalive()
            && self.last_frame_at.is_none_or(|t| t.elapsed() >= KEEPALIVE);
        if frame != self.last_sent || stale {
            self.send(lighting::frame(self.model.protocol, self.model.layout(), &frame))?;
            self.last_frame_at = Some(Instant::now());
        }
        if frame != self.last_sent {
            self.status.write().unwrap().frame = frame.clone();
            self.last_sent = frame;
        }
        Ok(())
    }

    fn listen(&mut self) -> Result<(), TransportError> {
        // Bounded, so a chatty device cannot stall the lights.
        for _ in 0..32 {
            let Some(m) = self.io.poll()? else { break };
            if self.model.protocol == Protocol::Dart {
                if let Some(r) = dart::decode(&m) {
                    self.note_dart(r);
                }
            } else {
                self.note_audio_input(&m);
            }
        }
        Ok(())
    }

    fn note_audio_input(&mut self, bytes: &[u8]) {
        for reading in headset::decode(self.model.protocol, bytes) {
            self.note_headset_reply(reading);
        }
    }

    fn note_headset_reply(&mut self, reading: Reading) {
        let key = match reading {
            Reading::AutoOffSeconds(_) => discriminant(&Reading::AutoOff(0)),
            _ => discriminant(&reading),
        };
        if self.headset_written_at.get(&key).is_none_or(|at| at.elapsed() >= HEADSET_REPLY_GUARD) {
            self.note(reading);
        }
    }

    /// Link state as reported by a dongle.
    fn linked(&mut self, v: bool) {
        let mut s = self.status.write().unwrap();
        if v && s.link == Link::Asleep {
            self.woke = true;
            if self.model.is_headset() {
                s.mic_muted = None;
                s.mic_attached = None;
                s.sidetone = None;
                s.sidetone_volume = None;
                s.auto_off = None;
                s.auto_off_seconds = None;
                s.voice_prompts = None;
                s.surround = None;
                s.device_profile = None;
                s.audio = None;
                s.polar_pattern = None;
                s.monitor_balance = None;
                s.balance_status = None;
                if let Some(plan) = &self.plan {
                    plan.baseline.lock().unwrap().forget_unowned();
                }
            }
        }
        s.link = if v { Link::Ready } else { Link::Asleep };
        s.awaiting_link = false;
    }

    fn note(&mut self, r: Reading) {
        if let Reading::Linked(v) = r {
            return self.linked(v);
        }
        let mut s = self.status.write().unwrap();
        match r {
            Reading::Linked(_) => {}
            Reading::Battery(v) => {
                s.battery = Some(v);
                if s.battery_details.is_some_and(|d| v > d.low_threshold) {
                    s.low_battery = false;
                }
            }
            Reading::Colour(v) => s.shell_colour = Some(v.into()),
            Reading::Charging(v) => s.charging = Some(v),
            Reading::MicMuted(v) => s.mic_muted = Some(v),
            Reading::MicAttached(v) => s.mic_attached = Some(v),
            Reading::Sidetone(v) => s.sidetone = Some(v),
            Reading::SidetoneVolume(v) => s.sidetone_volume = Some(v),
            Reading::AutoOff(v) => {
                s.auto_off = Some(v);
                s.auto_off_seconds = Some(u32::from(v) * 60);
            }
            Reading::AutoOffSeconds(v) => {
                s.auto_off = None;
                s.auto_off_seconds = Some(v);
            }
            Reading::UniversalStatus { firmware, secondary_firmware, features } => {
                s.firmware = Some(format!("{firmware:04X}"));
                s.secondary_firmware = secondary_firmware;
                s.feature_bits = Some(features);
            }
            Reading::Audio(block) => {
                s.mic_muted = block.value(AudioField::MicMute).map(|v| v == 1);
                s.sidetone = block.value(AudioField::Sidetone).map(|v| v == 1);
                s.sidetone_volume = block.value(AudioField::SidetoneLevel);
                s.audio = Some(block);
            }
            Reading::AudioValue(field, value) => {
                if let Some(audio) = &mut s.audio {
                    audio.note(field, value);
                }
                if field == AudioField::MicMute {
                    s.mic_muted = Some(value == 1);
                }
            }
            Reading::RefreshAudio => self.refresh_audio = true,
            Reading::Polar(v) => s.polar_pattern = Some(v),
            Reading::MonitorBalance(v) => s.monitor_balance = Some(v),
            Reading::BalanceStatus(v) => s.balance_status = Some(v),
            Reading::LowBattery => s.low_battery = true,
            Reading::DeviceProfile(v) => s.device_profile = Some(v),
            Reading::BatteryDetails { charging, temperature, voltage, low_threshold } => {
                s.battery_details = Some(BatteryDetails { charging, temperature, voltage, low_threshold });
            }
            Reading::VoicePrompts(v) => s.voice_prompts = Some(v),
            Reading::Surround(v) => s.surround = Some(v),
        }
    }

    fn note_dart(&mut self, r: dart::Reply) {
        if let dart::Reply::Linked(v) = r {
            return self.linked(v);
        }
        let mut s = self.status.write().unwrap();
        match r {
            dart::Reply::Firmware(v) => s.firmware = Some(v),
            dart::Reply::Battery { percent, charging } => {
                s.battery = Some(percent);
                s.charging = Some(charging);
            }
            dart::Reply::Linked(_) => {}
            dart::Reply::Stages(v) => s.stored_stages = Some(v),
            dart::Reply::ActiveStage(v) => s.active_stage = Some(v),
        }
    }
}

/// The shell colour never changes, so it is asked for only until answered.
pub(super) fn headset_questions(p: Protocol, colour: Option<ShellColour>) -> Vec<Report> {
    let mut ask = headset::ask_all(p);
    if colour.is_none() {
        ask.extend(headset::ask_colour(p));
    }
    ask
}
