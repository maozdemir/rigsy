use super::*;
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
    (Device::spawn(slug.into(), model, format!("sim:{slug}"), Ok(Box::new(sim)), None), log)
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
fn demo_lists_every_simulated_model() {
    let m = Manager::start(Source::Demo);
    m.settle();
    assert_eq!(m.devices().len(), DEMO_MODELS.len());
    assert!(m.devices().iter().all(|d| d.simulated && d.status().link == Link::Ready));
}
