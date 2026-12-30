use super::*;
use crate::{apps, profile::PointerFields};

fn manager() -> Manager {
    let (stop, stopped) = mpsc::channel();
    Manager {
        shared: Arc::new(Shared::default()),
        stop,
        scanner: Some(thread::spawn(move || {
            let _ = stopped.recv();
        })),
        #[cfg(windows)]
        session: None,
    }
}

fn connect(manager: &Manager, slug: &str) -> Arc<Mutex<Vec<Report>>> {
    let model = catalog::by_slug(slug).unwrap();
    let sim = Sim::new(model.protocol);
    let log = sim.log();
    add(
        &manager.shared,
        model,
        format!("sim:{slug}"),
        Ok(Box::new(sim)),
    );
    log
}

fn selected(log: &Mutex<Vec<Report>>) -> Vec<u8> {
    log.lock()
        .unwrap()
        .iter()
        .filter(|r| r.bytes.starts_with(&[0, 0xd3, 0, 0, 1]))
        .map(|r| r.bytes[5])
        .collect()
}

#[test]
fn late_dart_gets_everywhere_first_and_saves_everywhere_during_app_use() {
    let mut manager = manager();
    let slug = "pulsefire-dart";
    let mut base = Profile::new("Desktop");
    base.devices.insert(
        slug.into(),
        DeviceConfig {
            pointer: Some(Pointer::default()),
            pointer_fields: Some(PointerFields {
                dpi: true,
                poll_rate: false,
                low_battery_warning: false,
            }),
            buttons: Some(Buttons {
                back: Binding::Key(4),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let mut game = base.clone();
    let override_config = game.devices.get_mut(slug).unwrap();
    override_config.pointer.as_mut().unwrap().active_stage = 2;
    override_config.buttons.as_mut().unwrap().back = Binding::Key(5);
    manager.apply_scoped(&base, &game);
    let log = connect(&manager, slug);
    wait("Everywhere followed by app settings", || {
        selected(&log) == [1, 2]
    });
    let device = manager.devices().pop().unwrap();
    device.save_onboard();
    wait("memory save", || device.status().saves == 1);
    let reports = log.lock().unwrap();
    let save = reports.iter().position(|r| r.bytes[1] == 0xde).unwrap();
    let stage_before_save = reports[..save]
        .iter()
        .rev()
        .find(|r| r.bytes.starts_with(&[0, 0xd3, 0, 0, 1]))
        .unwrap();
    assert_eq!(stage_before_save.bytes[5], 1);
    let back = |r: &&Report| r.bytes.starts_with(&[0, 0xd4, Button::Back as u8, 2, 2]);
    assert_eq!(reports[..save].iter().rev().find(back).unwrap().bytes[5], 4);
    assert!(reports.iter().all(|r| !matches!(r.bytes[1], 0xd0 | 0xd1)));
    drop(reports);
    manager.shutdown();
    assert_eq!(selected(&log), [1, 2, 1, 2, 1]);
    assert_eq!(
        log.lock().unwrap().iter().rev().find(back).unwrap().bytes[5],
        4
    );
}

#[test]
fn a_reconnect_does_not_capture_the_app_as_its_original_value() {
    let manager = manager();
    let slug = "cloud-alpha-wireless";
    let base = Profile::new("Desktop");
    let mut game = base.clone();
    game.devices.insert(
        slug.into(),
        DeviceConfig {
            headset: Some(HeadsetPrefs {
                voice_prompts: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    manager.apply_scoped(&base, &game);
    connect(&manager, slug);
    let device = manager.devices().pop().unwrap();
    wait("first read followed by game value", || {
        device.status().voice_prompts == Some(false)
    });

    // Unplug and change scope before it returns.
    manager.shared.devices.lock().unwrap().clear();
    device.stop();
    manager.apply_scoped(&base, &base);
    let model = device.model;
    let mut sim = Sim::new(model.protocol);
    for report in headset::set(model.protocol, Setting::VoicePrompts(false)) {
        sim.send(&report).unwrap();
    }
    let log = sim.log();
    log.lock().unwrap().clear();
    add(&manager.shared, model, format!("sim:{slug}"), Ok(Box::new(sim)));
    wait("restored voice prompts on the new worker", || {
        log.lock()
            .unwrap()
            .iter()
            .any(|r| r.bytes.starts_with(&[0x21, 0xbb, 0x13, 1]))
    });
}

#[test]
fn a_headset_already_reporting_the_app_value_only_writes_on_exit() {
    let manager = manager();
    let id = crate::engine::DEVICE;
    let mut base = Profile::new("Desktop");
    base.devices.entry(id.into()).or_default().headset = Some(HeadsetPrefs {
        voice_prompts: Some(false),
        ..Default::default()
    });
    let mut game = base.clone();
    game.devices.get_mut(id).unwrap().headset.as_mut().unwrap().voice_prompts = Some(true);
    manager.apply_scoped(&base, &game);
    let model = catalog::by_slug(id).unwrap();
    let sim = Sim::new(model.protocol);
    let (log, off) = (sim.log(), sim.off_switch());
    add(&manager.shared, model, format!("sim:{id}"), Ok(Box::new(sim)));
    let device = manager.devices().pop().unwrap();
    wait("reported voice prompts on connect", || device.status().voice_prompts == Some(true));
    off.store(true, Ordering::Relaxed);
    wait("headset asleep", || device.status().link == Link::Asleep);
    off.store(false, Ordering::Relaxed);
    wait("headset queried again on wake", || {
        log.lock().unwrap().iter()
            .filter(|report| report.bytes[3] == 1 && report.bytes[5] == 0x14)
            .count() >= 2
    });
    manager.apply_scoped(&base, &base);
    wait("Everywhere voice prompts on exit", || device.status().voice_prompts == Some(false));
    let report = headset::set(model.protocol, Setting::VoicePrompts(false));
    let writes: Vec<_> = log.lock().unwrap().iter()
        .filter(|r| r.bytes[3] != 1 && r.bytes[5] == 0x0b)
        .cloned()
        .collect();
    assert_eq!(writes, report);
}

#[test]
fn late_reads_are_required_and_unowned_changes_become_the_next_baseline() {
    let mut baseline = apps::hardware::Baseline::default();
    let base = DeviceConfig::default();
    let app = DeviceConfig {
        headset: Some(HeadsetPrefs {
            voice_prompts: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut status = Status::new(Link::Ready);
    let voice = |config: DeviceConfig| config.headset.and_then(|h| h.voice_prompts);
    assert_eq!(voice(baseline.resolve(&base, &app, &status)), None);
    status.voice_prompts = Some(true);
    assert_eq!(voice(baseline.resolve(&base, &app, &status)), Some(false));
    status.voice_prompts = Some(false);
    assert_eq!(voice(baseline.resolve(&base, &base, &status)), Some(true));

    // The next idle reading comes from a hardware-side change.
    status.voice_prompts = Some(false);
    assert_eq!(voice(baseline.resolve(&base, &base, &status)), None);
    assert_eq!(voice(baseline.resolve(&base, &app, &status)), Some(false));
    assert_eq!(voice(baseline.resolve(&base, &base, &status)), Some(false));
}

#[test]
fn quitting_does_not_wait_for_a_device_with_locked_audio_writes() {
    let mut manager = manager();
    connect(&manager, crate::engine::DEVICE);
    let device = manager.devices().pop().unwrap();
    device.status.write().unwrap().audio_write_locked = true;
    let start = Instant::now();
    manager.shutdown();
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn touched_polling_rate_survives_snapshot_and_reaches_the_dart() {
    use crate::protocol::dart::PollRate;

    let mut manager = manager();
    let id = "pulsefire-dart";
    let mut profile = Profile::new("Desktop");
    let config = profile.devices.entry(id.into()).or_default();
    config.pointer = Some(Pointer::default());
    config.pointer_fields = Some(PointerFields {
        dpi: true,
        poll_rate: false,
        low_battery_warning: false,
    });
    let mut edit = profile.clone();
    edit.devices.get_mut(id).unwrap().pointer.as_mut().unwrap().poll_rate = PollRate::Hz250;
    let touched = [(id, apps::Setting::PollRate)];
    apps::set_for_settings(&mut profile, &apps::Scope::Everywhere, &edit, &touched).unwrap();
    let scope = apps::add(&mut profile, "Game", ["game.exe"]).unwrap();
    let mut edit = apps::effective(&profile, &scope).unwrap();
    edit.devices.get_mut(id).unwrap().pointer.as_mut().unwrap().poll_rate = PollRate::Hz500;
    edit.devices.get_mut(id).unwrap().pointer_fields.as_mut().unwrap().poll_rate = false;
    apps::set_for_settings(&mut profile, &scope, &edit, &touched).unwrap();
    let game = apps::effective(&profile, &scope).unwrap();
    manager.apply_scoped(&profile, &game);
    let log = connect(&manager, id);
    wait("edited polling rates", || {
        let reports = log.lock().unwrap();
        reports.contains(&dart::poll_rate(PollRate::Hz250))
            && reports.contains(&dart::poll_rate(PollRate::Hz500))
    });
    let mut edit = game;
    let pointer = edit.devices.get_mut(id).unwrap();
    pointer.pointer = None;
    pointer.pointer_fields = None;
    apps::set_for(&mut profile, &scope, &edit).unwrap();
    let game = apps::effective(&profile, &scope).unwrap();
    assert!(game.devices.get(id).is_none_or(|config| config.pointer.is_none()));
    assert_eq!(apps::own_value(&profile, &scope, id, apps::Setting::PollRate), Some(None));
    manager.shutdown();
}
