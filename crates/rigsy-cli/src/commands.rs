use super::*;

mod live_pointer;

#[cfg(test)]
#[test]
fn dart_pointer_saves_the_polling_rate_in_the_named_app_scope() {
    let Command::Pointer(args) = Cli::try_parse_from([
        "rigsy", "pointer", "pulsefire-dart", "--poll-rate", "500", "--app", "Game",
    ]).unwrap().command else { panic!("Expected the pointer command") };
    let id = "pulsefire-dart";
    let mut profile = Profile::new("Desktop");
    let scope = rigsy_core::apps::add(&mut profile, "Game", ["game.exe"]).unwrap();
    profile.devices.entry(id.into()).or_default().pointer = Some(profile::Pointer::default());
    edit_dart_profile(&mut profile, id, &args).unwrap();
    assert_eq!(profile.devices[id].pointer.as_ref().unwrap().poll_rate, PollRate::Hz1000);
    let game = rigsy_core::apps::effective(&profile, &scope).unwrap();
    assert_eq!(game.devices[id].pointer.as_ref().unwrap().poll_rate, PollRate::Hz500);
}

pub(super) fn activate(store: &Store, p: &Profile) -> Result<()> {
    let mut s = store.settings();
    s.active = p.name.clone();
    Ok(store.save_settings(&s)?)
}

/// The active profile, or a new one of that name if it was never saved.
pub(super) fn active(store: &Store) -> Result<Profile> {
    let name = store.settings().active;
    match store.load(&name) {
        Err(profile::StoreError::Missing(_)) => Ok(Profile::new(name)),
        other => Ok(other?),
    }
}

/// Gives workers time to send what they were just handed.
pub(super) fn drain(m: &Manager) {
    if !m.devices().is_empty() {
        thread::sleep(Duration::from_millis(400));
    }
}

pub(super) fn find(m: &Manager, id: &str) -> Result<Arc<Device>> {
    let all = m.devices();
    if let Some(d) = all.iter().find(|d| d.id == id) {
        if let Link::Blocked(why) | Link::Failed(why) = d.status().link {
            bail!("{} is connected but cannot be opened: {why}{}", d.model.name, access_hint());
        }
        return Ok(d.clone());
    }
    let ids: Vec<_> = all.iter().map(|d| d.id.as_str()).collect();
    if ids.is_empty() {
        bail!("no supported device is connected");
    }
    bail!("no device \"{id}\"; connected: {}", ids.join(", "))
}

fn access_hint() -> &'static str {
    if cfg!(target_os = "linux") {
        "\nTo allow access: rigsy udev-rules | sudo tee /etc/udev/rules.d/70-rigsy.rules, then replug."
    } else {
        "\nClose other software that controls this device and try again."
    }
}

pub(super) fn list(m: &Manager) {
    let devices = m.devices();
    for d in &devices {
        let s = d.status();
        let state = match &s.link {
            Link::Ready => "ready".into(),
            Link::Asleep => "off or out of range".into(),
            Link::Blocked(e) => format!("no access ({e})"),
            Link::Failed(e) => format!("stopped responding ({e})"),
        };
        let note = if d.model.has_live_pointer() {
            " (Battery and DPI tested on real hardware)"
        } else if d.model.has_logitech_battery() {
            " (Not tested on real hardware)"
        } else {
            ""
        };
        say!("{:<24} {:<26} {state}{note}", d.id, d.name());
    }
    if devices.iter().any(|d| matches!(d.status().link, Link::Blocked(_))) {
        eprintln!("{}", access_hint().trim_start());
    }
    if devices.is_empty() {
        say!("No supported device is connected.");
    }
    for u in m.unrecognised() {
        say!("Not supported yet: {} ({:04x}:{:04x})", u.name, u.vid, u.pid);
    }
    if let Some(p) = m.problem() {
        eprintln!("USB access failed: {p}");
    }
}

pub(super) fn models() {
    for m in catalog::MODELS {
        let mut can = Vec::new();
        if m.has_lights() {
            can.push(format!("lighting ({} LEDs)", m.layout().leds.len()));
        }
        if m.has_pointer_settings() {
            can.push("DPI, polling rate, buttons, macros, on-board memory".into());
        }
        use rigsy_core::protocol::{universal::DeviceKind, Protocol};
        match m.protocol {
            Protocol::CloudIIIWired => can.push("colour, sidetone".into()),
            Protocol::Stinger3 => can.push("battery, mute status, sidetone, auto-off".into()),
            Protocol::CloudIII => can.push("battery, colour, mute, sidetone and level, auto-off".into()),
            Protocol::CloudIII0fcc => can.push("battery, colour, mute, sidetone, auto-off".into()),
            Protocol::Universal(DeviceKind::Alpha2 | DeviceKind::Flight2) => {
                can.push("firmware, colour, battery, audio status, auto-off".into());
            }
            Protocol::Universal(DeviceKind::SoloCast2) => {
                can.push("firmware, colour, filter status, filters when safe".into());
            }
            Protocol::Universal(DeviceKind::SoloCast2Pro | DeviceKind::FlipCast) => {
                can.push("firmware, colour, audio status".into());
            }
            Protocol::QuadCast2S => can.push("mute, polar pattern, centre monitor balance".into()),
            _ if m.is_headset() => {
                can.push("battery".into());
                let a = headset::abilities(m.protocol);
                for (has, what) in [
                    (a.mute, "mute"), (a.sidetone, "sidetone"), (a.auto_off, "auto-off"),
                    (a.voice_prompts, "voice prompts"), (a.equalizer, "equaliser"),
                ] {
                    if has {
                        can.push(what.into());
                    }
                }
            }
            _ => {}
        }
        if m.has_live_pointer() {
            can.push("battery, live DPI, polling rate when the mouse allows it".into());
        } else if m.hardware_untested() {
            can.push("Not tested on real hardware".into());
        }
        say!("{:<24} {:<26} {}", m.slug, m.name, can.join(", "));
    }
}

pub(super) fn battery(m: &Manager) {
    let mut any = false;
    for d in m.devices() {
        let s = d.status();
        if let Some(b) = s.battery {
            any = true;
            let plug = if s.charging == Some(true) { ", charging" } else { "" };
            say!("{:<26} {b}%{plug}", d.name());
        }
    }
    if !any {
        say!("No connected device reports a battery level.");
    }
}

pub(super) fn note_live(p: &Profile) {
    if p.devices.values().any(|d| d.lighting.is_some()) {
        say!("Lighting shows while Rigsy is running: open the app or use `rigsy run`.");
    }
    if p.devices.get(engine::DEVICE).and_then(|d| d.sound.as_ref()).is_some() {
        say!("Sound processing needs the Rigsy window or `rigsy run`.");
    }
}

pub(super) fn sound_cmd(store: &Store, demo: bool, action: Option<SoundCmd>) -> Result<()> {
    let mut p = active(store)?;
    match action {
        Some(SoundCmd::Surround { setting }) => {
            p.devices.entry(engine::DEVICE.into()).or_default()
                .sound.get_or_insert_with(Default::default).surround = Some(setting.on());
            store.save(&p)?;
            say!("Saved to the {} profile.", p.name);
            say!("Sound processing needs the Rigsy window or `rigsy run` after this command exits.");
        }
        None => {
            say!("Sound engine: {}", engine::idle_state(demo));
            if let Some(sound) = p.devices.get(engine::DEVICE).and_then(|d| d.sound.as_ref()) {
                if sound.active() {
                    say!("The {} profile requests sound processing. Open Rigsy or use `rigsy run` to apply it.", p.name);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn light(m: &Manager, store: &Store, a: LightArgs) -> Result<()> {
    let d = find(m, &a.device)?;
    if !d.model.has_lights() {
        bail!("{} has no lights Rigsy can control", d.model.name);
    }
    let mut lighting = match a.effect {
        EffectName::Release => None,
        EffectName::Off => Some(Lighting::default()),
        e => {
            let name = e.to_possible_value().context("effect name")?;
            Effect::preset(name.get_name(), &a.colors).map(Lighting::single)
        }
    };
    if let Some(l) = &mut lighting {
        l.brightness = a.brightness as f32 / 100.0;
        for layer in &mut l.layers {
            if let (Some(v), Effect::Breathe { speed, .. }
                | Effect::Cycle { speed }
                | Effect::Wave { speed, .. }
                | Effect::Ripple { speed, .. }
                | Effect::Twinkle { speed, .. }) = (a.speed, &mut layer.effect)
            {
                *speed = v;
            }
        }
    }
    let mut p = active(store)?;
    p.devices.entry(d.id.clone()).or_default().lighting = lighting;
    store.save(&p)?;
    m.apply(&p);
    drain(m);
    say!("Saved to the {} profile.", p.name);
    note_live(&p);
    Ok(())
}

pub(super) fn pointer(m: &Manager, store: &Store, a: PointerArgs) -> Result<()> {
    let d = find(m, &a.device)?;
    if a.app.is_some() && !d.model.has_pointer_settings() {
        bail!("Pointer app scopes are available for the Pulsefire Dart.");
    }
    if d.model.has_live_pointer() {
        return live_pointer::command(m, store, &d, a);
    }
    if !d.model.has_pointer_settings() {
        bail!("DPI and polling rate cannot be changed on {}", d.model.name);
    }
    let mut p = active(store)?;
    edit_dart_profile(&mut p, &d.id, &a)?;
    store.save(&p)?;
    if let Some(app) = &a.app {
        say!("Saved to {app} in the {} profile.", p.name);
        if !a.save {
            return Ok(());
        }
    }
    m.apply(&p);
    drain(m);
    if a.app.is_none() {
        say!("Saved to the {} profile.", p.name);
    }
    if a.save {
        d.save_onboard();
        thread::sleep(Duration::from_millis(500));
        if d.status().saves == 0 {
            bail!("the mouse did not finish saving; check that it is awake and try again");
        }
        say!("Stored on the mouse.");
    }
    Ok(())
}

fn edit_dart_profile(profile: &mut Profile, id: &str, args: &PointerArgs) -> Result<()> {
    use rigsy_core::apps::{self, Scope, Setting};

    let fields = profile::PointerFields {
        dpi: !args.dpi.is_empty() || args.stage.is_some(),
        poll_rate: args.poll_rate.is_some(),
        low_battery_warning: false,
    };
    if let Some(app) = &args.app {
        let scope = Scope::App(app.clone());
        let mut edited = apps::effective(profile, &scope).map_err(anyhow::Error::msg)?;
        if fields.dpi || fields.poll_rate {
            edit_dart_pointer(edited.devices.entry(id.into()).or_default(), args, fields)?;
            let touched: Vec<_> = [(fields.dpi, Setting::Dpi), (fields.poll_rate, Setting::PollRate)]
                .into_iter()
                .filter_map(|(edited, setting)| edited.then_some((id, setting)))
                .collect();
            apps::set_for_settings(profile, &scope, &edited, &touched)?;
        }
    } else if fields.dpi || fields.poll_rate {
        edit_dart_pointer(profile.devices.entry(id.into()).or_default(), args, fields)?;
    }
    Ok(())
}

fn edit_dart_pointer(
    config: &mut profile::DeviceConfig, a: &PointerArgs, fields: profile::PointerFields,
) -> Result<()> {
    if config.pointer.is_none() {
        config.pointer_fields = Some(profile::PointerFields::default());
    }
    let ptr = config.pointer.get_or_insert_with(Default::default);
    if !a.dpi.is_empty() {
        if a.dpi.len() > STAGES {
            bail!("the mouse has {STAGES} DPI stages");
        }
        for dpi in &a.dpi {
            if !(DPI_MIN..=DPI_MAX).contains(dpi) || dpi % DPI_STEP != 0 {
                bail!("{dpi} is not usable: DPI runs from {DPI_MIN} to {DPI_MAX} in steps of {DPI_STEP}");
            }
        }
        for (i, s) in ptr.stages.iter_mut().enumerate() {
            s.enabled = i < a.dpi.len();
            s.dpi = a.dpi.get(i).copied().unwrap_or(s.dpi);
        }
        ptr.active_stage = ptr.active_stage.min(a.dpi.len() - 1);
    }
    if let Some(n) = a.stage {
        ptr.active_stage = n.checked_sub(1).context("stages count from 1")?;
    }
    if let Some(hz) = a.poll_rate {
        ptr.poll_rate = PollRate::from_hz(hz).context("polling rate must be 125, 250, 500 or 1000")?;
    }
    config.mark_pointer_fields(fields);
    Ok(())
}

fn change_headset(
    model: &catalog::Model,
    link: Link,
    a: HeadsetArgs,
    mut send: impl FnMut(Setting),
) -> Result<bool> {
    let mut settings = Vec::new();
    settings.extend(a.mute.map(|v| Setting::MicMuted(v.on())));
    settings.extend(a.sidetone.map(|v| Setting::Sidetone(v.on())));
    settings.extend(a.sidetone_volume.map(Setting::SidetoneVolume));
    settings.extend(a.auto_off.map(Setting::AutoOff));
    settings.extend(a.voice_prompts.map(|v| Setting::VoicePrompts(v.on())));
    if link == Link::Asleep && (!settings.is_empty() || a.equaliser.is_some()) {
        bail!("{} is off or asleep.", model.name);
    }
    if a.equaliser.is_some() && !headset::abilities(model.protocol).equalizer {
        bail!("{} has no equaliser Rigsy can set", model.name);
    }
    settings.extend(a.equaliser.iter().flat_map(|c| headset::curve_changes(None, &c.0)));
    for s in &settings {
        if headset::set(model.protocol, *s).is_empty() {
            bail!("{} does not support {s:?}", model.name);
        }
    }
    let changed = !settings.is_empty();
    for s in settings {
        send(s);
    }
    Ok(changed)
}

pub(super) fn headset_cmd(m: &Manager, a: HeadsetArgs) -> Result<()> {
    let d = find(m, &a.device)?;
    if change_headset(d.model, d.status().link, a, |s| d.set_headset(s))? {
        drain(m);
    }
    let s = d.status();
    if let Some(warning) = s.audio_warning {
        eprintln!("{warning}");
    }
    let yes = |v: Option<bool>| v.map(|v| if v { "on" } else { "off" }.to_string());
    for (what, v) in [
        ("Battery", s.battery.map(|b| format!("{b}%"))),
        ("Charging", yes(s.charging)),
        ("Microphone muted", yes(s.mic_muted)),
        ("Sidetone", yes(s.sidetone)),
        ("Sidetone volume", s.sidetone_volume.map(|v| v.to_string())),
        ("Turns off after", s.auto_off.map(|v| if v == 0 { "never".into() } else { format!("{v} min") })),
        ("Voice prompts", yes(s.voice_prompts)),
        ("Firmware", s.firmware),
        ("Polar pattern", s.polar_pattern.and_then(|pattern| {
            rigsy_core::protocol::quadcast::PolarPattern::OPTIONS.iter()
                .find(|(p, _)| *p == pattern).map(|(_, name)| (*name).to_string())
        })),
        ("Monitor balance", s.monitor_balance.map(|v| (i16::from(v) - 3).to_string())),
    ] {
        if let Some(v) = v {
            say!("{what:<18} {v}");
        }
    }
    Ok(())
}

mod follow;
pub(crate) use follow::run;

pub(super) fn list_apps(store: &Store) -> Result<()> {
    use rigsy_core::apps::{own_value, Scope, Setting};

    let profile = active(store)?;
    if profile.app_settings.is_empty() {
        say!("No app settings in {}.", profile.name);
    }
    for app in &profile.app_settings {
        let status = if app.enabled { "On" } else { "Off" };
        say!("{} ({status}) [{}]", app.name, app.exe_names.join(", "));
        let scope = Scope::App(app.name.clone());
        for (device, settings) in &app.devices {
            for (name, value) in settings {
                if let Some(&setting) = Setting::DEVICE_SETTINGS.iter().find(|s| s.key() == name) {
                    let shown = own_value(&profile, &scope, device, setting).flatten()
                        .map_or_else(|| "Unset".to_string(), |value| value.to_string());
                    say!("  {device}  {} = {shown}", setting.label());
                } else if !name.starts_with('@') {
                    say!("  {device}  {name} = {value}");
                }
            }
        }
        if let Some(Some(macros)) = own_value(&profile, &scope, "", Setting::Macros) {
            say!("  Macros = {macros}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asleep_headset_rejects_changes_but_allows_status() {
        let model = catalog::by_slug("cloud-alpha-2-wireless").unwrap();
        let args = |auto_off| HeadsetArgs {
            device: model.slug.into(),
            mute: None,
            sidetone: None,
            sidetone_volume: None,
            auto_off,
            voice_prompts: None,
            equaliser: None,
        };
        let mut settings = Vec::new();
        assert!(!change_headset(model, Link::Asleep, args(None), |s| settings.push(s)).unwrap());
        let result = change_headset(model, Link::Asleep, args(Some(10)), |s| settings.push(s));
        assert_eq!(result.unwrap_err().to_string(), "Cloud Alpha 2 Wireless is off or asleep.");
        assert!(settings.is_empty());
        assert!(change_headset(model, Link::Ready, args(Some(10)), |s| settings.push(s)).unwrap());
        assert_eq!(settings, [Setting::AutoOff(10)]);
    }
}
