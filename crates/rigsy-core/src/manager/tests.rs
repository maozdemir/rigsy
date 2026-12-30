use super::{worker::headset_questions, *};

mod per_app;
use crate::{
    effects::Effect,
    profile::Pointer,
    protocol::dart::{Binding, Buttons},
};

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn rig(slug: &str) -> (Arc<Device>, Arc<Mutex<Vec<Report>>>) {
    let model = catalog::by_slug(slug).unwrap();
    let sim = Sim::new(model.protocol);
    let log = sim.log();
    (Device::spawn(slug.into(), model, format!("sim:{slug}"), Ok(Box::new(sim))), log)
}

/// First byte of each settings message sent, ignoring queries and colours.
fn settings(log: &Mutex<Vec<Report>>) -> Vec<u8> {
    let l = log.lock().unwrap();
    l.iter().map(|r| r.bytes[1]).filter(|b| *b >= 0xd0 && *b != 0xd2).collect()
}

#[test]
fn nothing_is_changed_until_asked() {
    let (d, log) = rig("pulsefire-dart-wireless");
    configure(&d, &Profile::new("Empty"));
    wait("battery", || d.status().battery == Some(58));
    assert!(settings(&log).is_empty());
    assert!(d.status().frame.is_empty());
    assert_eq!(d.status().stored_stages.unwrap()[2].0, 1600);
    assert_eq!(d.status().firmware.as_deref(), Some("4.1.0.4"));
    d.stop();
}

#[test]
fn only_differences_are_sent() {
    let (d, log) = rig("pulsefire-dart");
    let mut p = Profile::new("P");
    let mut c = DeviceConfig { pointer: Some(Pointer::default()), ..Default::default() };
    p.devices.insert(d.id.clone(), c.clone());
    configure(&d, &p);
    wait("pointer", || settings(&log).len() == 1 + 1 + 11 + 1);
    log.lock().unwrap().clear();

    c.pointer.as_mut().unwrap().active_stage = 2;
    p.devices.insert(d.id.clone(), c.clone());
    configure(&d, &p);
    wait("stage", || settings(&log) == [0xd3]);
    log.lock().unwrap().clear();

    c.buttons = Some(Buttons { back: Binding::Key(4), ..Default::default() });
    p.devices.insert(d.id.clone(), c.clone());
    configure(&d, &p);
    wait("buttons", || settings(&log) == [0xd4; 6]);
    log.lock().unwrap().clear();

    c.buttons.as_mut().unwrap().back = Binding::Disabled;
    p.devices.insert(d.id.clone(), c);
    configure(&d, &p);
    wait("one button", || settings(&log) == [0xd4]);
    log.lock().unwrap().clear();

    d.save_onboard();
    wait("save", || d.status().saves == 1);
    assert_eq!(settings(&log).iter().filter(|b| **b == 0xde).count(), 1);
    assert_eq!(settings(&log).last(), Some(&0xde));
    d.stop();
}

#[test]
fn lights_stream_and_stop() {
    let (d, log) = rig("alloy-origins-60");
    let mut p = Profile::new("P");
    let c = DeviceConfig {
        lighting: Some(Lighting::single(Effect::Solid { color: Rgb(9, 8, 7) })),
        ..Default::default()
    };
    p.devices.insert(d.id.clone(), c);
    configure(&d, &p);
    wait("keepalive frames", || log.lock().unwrap().len() >= 18);
    assert_eq!(d.status().frame, vec![Rgb(9, 8, 7); 63]);
    configure(&d, &Profile::new("Hands off"));
    wait("release", || d.status().frame.is_empty());
    d.stop();
}

#[test]
fn headset_settings_round_trip() {
    let (d, _) = rig("cloud-alpha-wireless");
    wait("first reading", || d.status().voice_prompts == Some(true));
    assert_eq!(d.status().battery, Some(76));
    d.set_headset(Setting::MicMuted(true));
    wait("mute", || d.status().mic_muted == Some(true));
    let mut p = Profile::new("P");
    let prefs = HeadsetPrefs { auto_off: Some(30), ..Default::default() };
    p.devices.insert(d.id.clone(), DeviceConfig { headset: Some(prefs), ..Default::default() });
    configure(&d, &p);
    wait("auto off", || d.status().auto_off == Some(30));
    d.stop();
}

#[test]
fn shell_colour_is_asked_for_until_answered() {
    let (d, _) = rig("cloud-iii-s-wireless");
    wait("colour", || d.status().shell_colour == Some(ShellColour::BlackRed));
    d.stop();
    let asks = |colour| headset_questions(Protocol::CloudIIIS, colour).iter().any(|r| r.bytes[5] == 0x4d);
    assert!(asks(None));
    assert!(!asks(Some(ShellColour::BlackRed)));
    assert!(!asks(Some(ShellColour::Unknown)));
}

#[test]
fn equaliser_is_sent_by_band_and_again_after_waking() {
    let model = catalog::by_slug("cloud-iii-s-wireless").unwrap();
    let sim = Sim::new(model.protocol);
    let (log, off) = (sim.log(), sim.off_switch());
    let d = Device::spawn("h".into(), model, "sim:h".into(), Ok(Box::new(sim)));
    let bands = || -> Vec<u8> {
        log.lock().unwrap().iter().filter(|r| r.bytes[5] == 0x5f).map(|r| r.bytes[6]).collect()
    };
    wait("first reading", || d.status().battery == Some(85));
    let mut p = Profile::new("P");
    let mut curve = headset::CURVES[1].1;
    let mut set = |curve| {
        let prefs = HeadsetPrefs { equalizer: Some(curve), ..Default::default() };
        p.devices.insert(d.id.clone(), DeviceConfig { headset: Some(prefs), ..Default::default() });
        configure(&d, &p);
    };
    set(curve);
    wait("whole curve", || bands() == (0..10).collect::<Vec<u8>>());
    curve[4] = 3.0;
    set(curve);
    wait("one band", || bands().len() == 11 && bands()[10] == 4);

    off.store(true, Ordering::Relaxed);
    wait("asleep", || d.status().link == Link::Asleep);
    log.lock().unwrap().clear();
    off.store(false, Ordering::Relaxed);
    wait("curve again", || bands() == (0..10).collect::<Vec<u8>>());
    d.stop();
}

#[derive(Default, Clone)]
struct ScriptedAudio {
    inputs: Arc<Mutex<std::collections::VecDeque<Vec<u8>>>>,
    reports: Arc<Mutex<Vec<Report>>>,
}

impl ScriptedAudio {
    fn reply(&self, bytes: &[u8]) {
        self.inputs.lock().unwrap().push_back(bytes.to_vec());
    }
}

impl Transport for ScriptedAudio {
    fn send(&mut self, report: &Report) -> Result<(), TransportError> {
        self.reports.lock().unwrap().push(report.clone());
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        Ok(self.inputs.lock().unwrap().pop_front())
    }
}

#[test]
fn cloud_iii_wireless_reapplies_sidetone_after_waking() {
    assert_sidetone_restored(0x0fcc, &[0x66, 0x82, 0], &[0x66, 0x82, 1], &[0x66, 1, 1]);
}

#[test]
fn stinger_3_reapplies_sidetone_after_waking() {
    assert_sidetone_restored(0x01c6, &[0x0d, 0, 0, 0, 12, 0], &[0x0d, 0, 0, 0, 12, 1],
        &[0x0c, 2, 3, 0, 0, 0x0d, 1]);
}

fn assert_sidetone_restored(pid: u16, off: &[u8], on: &[u8], write: &[u8]) {
    let model = catalog::by_usb(catalog::VID_HP, pid).unwrap();
    let io = ScriptedAudio::default();
    let d = Device::spawn(model.slug.into(), model, "sim:h".into(), Ok(Box::new(io.clone())));
    let mut p = Profile::new("P");
    let prefs = HeadsetPrefs { sidetone: Some(true), ..Default::default() };
    p.devices.insert(d.id.clone(), DeviceConfig { headset: Some(prefs), ..Default::default() });
    configure(&d, &p);
    let writes = || io.reports.lock().unwrap().iter().filter(|r| r.bytes.starts_with(write)).count();
    wait("initial sidetone write", || writes() == 1);
    io.reply(off);
    wait("asleep", || d.status().link == Link::Asleep);
    io.reply(on);
    wait("sidetone after waking", || writes() == 2);
    d.stop();
}

#[test]
fn settle_waits_for_first_universal_link_answer() {
    let shared = Arc::new(Shared::default());
    let (stop, _) = mpsc::channel();
    let m = Manager {
        shared,
        stop,
        scanner: None,
        #[cfg(windows)]
        session: None,
    };
    let radios = ["cloud-alpha-2-wireless", "cloud-flight-2"].map(|slug| {
        let model = catalog::by_slug(slug).unwrap();
        let io = ScriptedAudio::default();
        add(&m.shared, model, format!("sim:{slug}"), Ok(Box::new(io.clone())));
        io
    });
    m.shared.scanned.store(true, Ordering::Release);
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(250));
            radios[0].reply(&[0x53, 1, 1]);
            radios[0].reply(&[0x51, 2, 82, 0, 20, 0, 0x60, 0x0f, 0, 0, 10]);
            thread::sleep(Duration::from_millis(200));
            radios[1].reply(&[0x53, 1, 0]);
        });
        let start = Instant::now();
        m.settle();
        assert_eq!(m.devices()[0].status().link, Link::Ready);
        let flight = m.devices()[1].status();
        assert_eq!(flight.link, Link::Asleep);
        assert!(!flight.awaiting_link);
        assert!(start.elapsed() < Duration::from_millis(1200));
    });
}

#[test]
fn demo_lists_every_simulated_model() {
    let m = Manager::start(Source::Demo);
    m.settle();
    assert_eq!(m.devices().len(), DEMO_MODELS.len());
    assert!(m.devices().iter().all(|d| d.simulated && d.status().link == Link::Ready));
}

#[test]
fn simulated_new_audio_round_trips() {
    use crate::protocol::{quadcast::PolarPattern, universal::AudioField};

    let (wired, _) = rig("cloud-iii");
    wait("wired readings", || wired.status().shell_colour == Some(ShellColour::BlackRed));
    wired.set_headset(Setting::Sidetone(false));
    wait("wired sidetone", || wired.status().sidetone == Some(false));

    let (wireless, _) = rig("cloud-iii-wireless");
    wait("wireless colour", || wireless.status().shell_colour == Some(ShellColour::BlackRed));

    for slug in ["cloud-stinger-3-wireless", "cloud-stinger-3-wireless-xbox", "cloud-stinger-3-wireless-ps"] {
        let (d, log) = rig(slug);
        wait("Stinger mute", || d.status().mic_muted == Some(false));
        d.set_headset(Setting::MicMuted(true));
        d.set_headset(Setting::AutoOff(30));
        wait("Stinger auto-off", || d.status().auto_off == Some(30));
        assert_eq!(d.status().mic_muted, Some(false));
        assert_eq!(log.lock().unwrap().iter().filter(|r| r.bytes.get(3) == Some(&0)).count(), 1);
    }

    for slug in ["cloud-alpha-2-wireless", "cloud-flight-2", "cloudx-flight-2"] {
        let (d, _) = rig(slug);
        wait("universal wireless audio", || d.status().audio.is_some());
        assert_eq!(d.status().battery, Some(82));
        assert_eq!(d.status().firmware.as_deref(), Some("0101"));
        d.set_headset(Setting::AutoOff(10));
        wait("universal auto-off", || d.status().auto_off == Some(10));
    }
    for slug in ["solocast-2-pro", "flipcast"] {
        let (d, _) = rig(slug);
        wait("universal microphone audio", || d.status().audio.is_some());
        assert_eq!(d.status().audio.unwrap().value(AudioField::Balance), Some(3));
    }
    let (solo, _) = rig("solocast-2");
    wait("SoloCast audio", || solo.status().audio.is_some());
    solo.set_headset(Setting::Filters(2));
    wait("verified filters", || solo.status().audio.unwrap().value(AudioField::Filters) == Some(2));
    assert_eq!(solo.status().audio_warning, None);

    let (quad, _) = rig("quadcast-2-s");
    wait("QuadCast polar pattern", || quad.status().polar_pattern == Some(PolarPattern::Cardioid));
    quad.set_headset(Setting::Polar(PolarPattern::Stereo));
    quad.set_headset(Setting::MonitorBalance(3));
    wait("QuadCast centre", || quad.status().monitor_balance == Some(3));
    assert_eq!(quad.status().polar_pattern, Some(PolarPattern::Stereo));
}
